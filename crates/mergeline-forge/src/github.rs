//! GitHub, through its REST API.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use mergeline_core::diff::DiffFile;
use mergeline_core::review::{
    Anchor, Checks, Comment, ForgeKind, LineTarget, Request, RequestCommit, RequestDetail,
    RequestId, Resolution, Side, Thread, Version, parse_timestamp,
};
use mergeline_core::unified;
use serde::Deserialize;
use serde_json::json;

use crate::http::{Http, encode};
use crate::{Forge, ForgeError, ForgeResult, RepoSummary};

/// The API address for a GitHub host: github.com has its own; a GitHub
/// Enterprise server serves the API under `/api/v3`.
pub(crate) fn api_base(host: &str) -> String {
    if host == "github.com" {
        "https://api.github.com".to_string()
    } else {
        format!("https://{host}/api/v3")
    }
}

/// Where the GraphQL API lives for a REST API address. On github.com the two
/// sit side by side; a GitHub Enterprise server has REST under `/api/v3` and
/// GraphQL under `/api/graphql`.
fn graphql_address(api_base: &str) -> String {
    let base = api_base.trim_end_matches('/');
    match base.strip_suffix("/api/v3") {
        Some(root) => format!("{root}/api/graphql"),
        None => format!("{base}/graphql"),
    }
}

pub struct GitHub {
    http: Http,
    host: String,
    token: String,
    graphql: String,
    viewer: OnceLock<String>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

#[derive(Deserialize)]
struct SearchPage {
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    number: u64,
    title: String,
    #[serde(default)]
    draft: bool,
    user: User,
    /// `https://api.github.com/repos/<owner>/<name>`.
    repository_url: String,
    html_url: String,
    updated_at: String,
}

#[derive(Deserialize)]
struct UserRepo {
    full_name: String,
    #[serde(default)]
    description: Option<String>,
    clone_url: String,
    html_url: String,
    updated_at: String,
    #[serde(default)]
    private: bool,
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
    title: String,
    #[serde(default)]
    draft: bool,
    user: User,
    body: Option<String>,
    html_url: String,
    updated_at: String,
    head: PullRef,
    base: PullRef,
}

#[derive(Deserialize)]
struct PullRef {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
}

#[derive(Deserialize)]
struct PullCommit {
    sha: String,
    commit: CommitBody,
    author: Option<User>,
}

#[derive(Deserialize)]
struct CommitBody {
    message: String,
    author: Option<CommitAuthor>,
}

#[derive(Deserialize)]
struct CommitAuthor {
    name: String,
    #[serde(default)]
    date: Option<String>,
}

#[derive(Deserialize)]
struct Review {
    id: u64,
    user: Option<User>,
    state: String,
    body: Option<String>,
    submitted_at: Option<String>,
}

#[derive(Deserialize)]
struct CheckRuns {
    check_runs: Vec<CheckRun>,
}

#[derive(Deserialize)]
struct CheckRun {
    status: String,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct CombinedStatus {
    statuses: Vec<CommitStatus>,
}

#[derive(Deserialize)]
struct CommitStatus {
    state: String,
}

#[derive(Deserialize)]
struct IssueComment {
    id: u64,
    user: Option<User>,
    body: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct ReviewComment {
    id: u64,
    user: Option<User>,
    body: Option<String>,
    created_at: String,
    path: String,
    line: Option<u32>,
    original_line: Option<u32>,
    side: Option<String>,
    in_reply_to_id: Option<u64>,
}

fn login(user: Option<User>) -> String {
    user.map_or_else(|| "ghost".to_string(), |user| user.login)
}

fn time(text: &str) -> i64 {
    parse_timestamp(text).unwrap_or(0)
}

/// Each reviewer's standing verdict: their latest review that is not a plain
/// comment. A later comment does not cancel an earlier approval.
fn standing_verdicts(reviews: &[Review]) -> HashMap<String, (&str, u64)> {
    let mut verdicts = HashMap::new();
    for review in reviews {
        if matches!(
            review.state.as_str(),
            "APPROVED" | "CHANGES_REQUESTED" | "DISMISSED"
        ) && let Some(user) = &review.user
        {
            verdicts.insert(
                user.login.to_lowercase(),
                (review.state.as_str(), review.id),
            );
        }
    }
    verdicts
}

impl GitHub {
    /// A client for the API at `api_base`, signed in with `token`.
    pub fn new(api_base: &str, host: &str, token: &str) -> Self {
        let headers = vec![
            ("Authorization", format!("Bearer {token}")),
            ("Accept", "application/vnd.github+json".to_string()),
            ("X-GitHub-Api-Version", "2022-11-28".to_string()),
        ];
        Self {
            http: Http::new(ForgeKind::GitHub, host, api_base, headers),
            host: host.to_string(),
            token: token.to_string(),
            graphql: graphql_address(api_base),
            viewer: OnceLock::new(),
        }
    }

    fn search(&self, query: &str) -> ForgeResult<Vec<SearchItem>> {
        let page: SearchPage = self
            .http
            .get(&format!("search/issues?q={}&per_page=100", encode(query)))?;
        Ok(page.items)
    }

    fn to_request(&self, item: SearchItem, viewer: &str, reviewed: bool) -> Request {
        let repo = item
            .repository_url
            .rsplit_once("/repos/")
            .map_or(item.repository_url.as_str(), |(_, repo)| repo)
            .to_string();
        Request {
            id: RequestId {
                kind: ForgeKind::GitHub,
                host: self.host.clone(),
                repo,
                number: item.number,
            },
            title: item.title,
            created_by_me: item.user.login.eq_ignore_ascii_case(viewer),
            reviewed_by_me: reviewed,
            author: item.user.login,
            draft: item.draft,
            updated: time(&item.updated_at),
            url: item.html_url,
        }
    }

    /// Runs a GraphQL query or mutation. GraphQL answers 200 even when it
    /// refuses, with the reason in `errors`.
    fn graphql(&self, query: &str, variables: serde_json::Value) -> ForgeResult<serde_json::Value> {
        let answer: serde_json::Value = self.http.post_json(
            &self.graphql,
            &json!({ "query": query, "variables": variables }),
        )?;
        let refused = answer
            .get("errors")
            .and_then(|errors| errors.as_array())
            .and_then(|errors| errors.first())
            .and_then(|error| error.get("message"))
            .and_then(|message| message.as_str());
        match refused {
            Some(message) => Err(ForgeError::Api {
                status: 422,
                message: message.to_string(),
            }),
            None => Ok(answer),
        }
    }

    /// For each line-comment thread of a pull request, keyed by the id of the
    /// comment that started it: the thread's GraphQL id and whether it is resolved.
    fn thread_states(&self, id: &RequestId) -> ForgeResult<HashMap<u64, (String, bool)>> {
        let (owner, name) = id
            .repo
            .split_once('/')
            .ok_or_else(|| ForgeError::Unexpected {
                detail: format!("{} is not an owner/name pair", id.repo),
            })?;
        let answer = self.graphql(
            "query($owner: String!, $name: String!, $number: Int!) { \
             repository(owner: $owner, name: $name) { pullRequest(number: $number) { \
             reviewThreads(first: 100) { nodes { id isResolved \
             comments(first: 1) { nodes { databaseId } } } } } } }",
            json!({ "owner": owner, "name": name, "number": id.number }),
        )?;
        let nodes = answer
            .pointer("/data/repository/pullRequest/reviewThreads/nodes")
            .and_then(|nodes| nodes.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(nodes
            .iter()
            .filter_map(|node| {
                let root = node.pointer("/comments/nodes/0/databaseId")?.as_u64()?;
                let thread = node.get("id")?.as_str()?.to_string();
                Some((root, (thread, node.get("isResolved")?.as_bool()?)))
            })
            .collect())
    }

    fn pull_path(id: &RequestId) -> String {
        format!("repos/{}/pulls/{}", id.repo, id.number)
    }

    fn reviews(&self, id: &RequestId) -> ForgeResult<Vec<Review>> {
        self.http
            .get_all(&format!("{}/reviews", Self::pull_path(id)))
    }

    fn checks(&self, repo: &str, sha: &str) -> ForgeResult<Checks> {
        let mut checks = Checks::default();
        let runs: CheckRuns = self.http.get(&format!(
            "repos/{repo}/commits/{sha}/check-runs?per_page=100"
        ))?;
        for run in runs.check_runs {
            match (run.status.as_str(), run.conclusion.as_deref()) {
                ("completed", Some("success" | "neutral" | "skipped")) => checks.passed += 1,
                ("completed", _) => checks.failed += 1,
                _ => checks.pending += 1,
            }
        }
        let combined: CombinedStatus = self
            .http
            .get(&format!("repos/{repo}/commits/{sha}/status"))?;
        for status in combined.statuses {
            match status.state.as_str() {
                "success" => checks.passed += 1,
                "pending" => checks.pending += 1,
                _ => checks.failed += 1,
            }
        }
        Ok(checks)
    }
}

impl Forge for GitHub {
    fn kind(&self) -> ForgeKind {
        ForgeKind::GitHub
    }

    fn host(&self) -> &str {
        &self.host
    }

    fn repositories(&self, query: &str) -> ForgeResult<Vec<RepoSummary>> {
        let repos: Vec<UserRepo> = self.http.get_all(
            "user/repos?sort=updated&affiliation=owner,collaborator,organization_member",
        )?;
        let needle = query.trim().to_lowercase();
        Ok(repos
            .into_iter()
            .filter(|repo| {
                needle.is_empty()
                    || repo.full_name.to_lowercase().contains(&needle)
                    || repo
                        .description
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(&needle)
            })
            .map(|repo| RepoSummary {
                full_name: repo.full_name,
                description: repo.description.unwrap_or_default(),
                clone_url: repo.clone_url,
                web_url: repo.html_url,
                updated: parse_timestamp(&repo.updated_at).unwrap_or(0),
                private: repo.private,
            })
            .collect())
    }

    fn clone_authorization(&self) -> String {
        use base64::Engine as _;
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD
                .encode(format!("x-access-token:{}", self.token))
        )
    }

    fn viewer(&self) -> ForgeResult<String> {
        if let Some(login) = self.viewer.get() {
            return Ok(login.clone());
        }
        let user: User = self.http.get("user")?;
        Ok(self.viewer.get_or_init(|| user.login).clone())
    }

    fn inbox(&self) -> ForgeResult<Vec<Request>> {
        let viewer = self.viewer()?;
        // `involves` covers author, assignee, mention and commenter. A review
        // request and a review left without a comment are separate searches.
        let reviewed = self.search(&format!("is:pr is:open reviewed-by:{viewer}"))?;
        let reviewed_urls: HashSet<String> =
            reviewed.iter().map(|item| item.html_url.clone()).collect();
        let mut items = self.search(&format!("is:pr is:open involves:{viewer}"))?;
        items.extend(self.search(&format!("is:pr is:open review-requested:{viewer}"))?);
        items.extend(reviewed);

        let mut seen = HashSet::new();
        let mut requests = Vec::new();
        for item in items {
            if seen.insert(item.html_url.clone()) {
                let reviewed = reviewed_urls.contains(&item.html_url);
                requests.push(self.to_request(item, &viewer, reviewed));
            }
        }
        Ok(requests)
    }

    fn review_requests(&self) -> ForgeResult<Vec<Request>> {
        let viewer = self.viewer()?;
        let items = self.search(&format!("is:pr is:open review-requested:{viewer}"))?;
        Ok(items
            .into_iter()
            .map(|item| self.to_request(item, &viewer, false))
            .collect())
    }

    fn detail(&self, id: &RequestId) -> ForgeResult<RequestDetail> {
        let viewer = self.viewer()?.to_lowercase();
        let pull: Pull = self.http.get(&Self::pull_path(id))?;
        let commits: Vec<PullCommit> = self
            .http
            .get_all(&format!("{}/commits", Self::pull_path(id)))?;
        let reviews = self.reviews(id)?;
        let verdicts = standing_verdicts(&reviews);
        let mut approvers: Vec<String> = verdicts
            .iter()
            .filter(|(_, (state, _))| *state == "APPROVED")
            .map(|(login, _)| login.clone())
            .collect();
        approvers.sort();
        let mut changes_requested_by: Vec<String> = verdicts
            .iter()
            .filter(|(_, (state, _))| *state == "CHANGES_REQUESTED")
            .map(|(login, _)| login.clone())
            .collect();
        changes_requested_by.sort();
        let reviewed_by_me = reviews.iter().any(|review| {
            review
                .user
                .as_ref()
                .is_some_and(|user| user.login.to_lowercase() == viewer)
        });
        Ok(RequestDetail {
            request: Request {
                id: RequestId {
                    number: pull.number,
                    ..id.clone()
                },
                title: pull.title,
                created_by_me: pull.user.login.to_lowercase() == viewer,
                reviewed_by_me,
                author: pull.user.login,
                draft: pull.draft,
                updated: time(&pull.updated_at),
                url: pull.html_url,
            },
            body: pull.body.unwrap_or_default(),
            source_branch: pull.head.name,
            target_branch: pull.base.name,
            checks: self.checks(&id.repo, &pull.head.sha)?,
            head_sha: pull.head.sha,
            base_sha: pull.base.sha,
            start_sha: None,
            commits: commits
                .into_iter()
                .map(|commit| RequestCommit {
                    sha: commit.sha,
                    title: commit
                        .commit
                        .message
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                    author: commit
                        .author
                        .map(|user| user.login)
                        .or(commit.commit.author.map(|author| author.name))
                        .unwrap_or_default(),
                })
                .collect(),
            approved_by_me: approvers.contains(&viewer),
            approvers,
            changes_requested_by,
        })
    }

    fn diff(&self, id: &RequestId) -> ForgeResult<Vec<DiffFile>> {
        let text = self
            .http
            .get_text(&Self::pull_path(id), "application/vnd.github.diff")?;
        Ok(unified::parse(&text))
    }

    /// GitHub keeps no record of pushes, so each commit but the last is a
    /// point to compare from: "what changed after this commit".
    fn versions(&self, id: &RequestId) -> ForgeResult<Vec<Version>> {
        let commits: Vec<PullCommit> = self
            .http
            .get_all(&format!("{}/commits", Self::pull_path(id)))?;
        let earlier = commits.len().saturating_sub(1);
        Ok(commits
            .into_iter()
            .take(earlier)
            .rev()
            .map(|commit| Version {
                label: format!(
                    "After {} {}",
                    &commit.sha[..commit.sha.len().min(7)],
                    commit.commit.message.lines().next().unwrap_or_default()
                ),
                created: commit
                    .commit
                    .author
                    .and_then(|author| author.date)
                    .map_or(0, |date| time(&date)),
                sha: commit.sha,
            })
            .collect())
    }

    fn diff_since(&self, id: &RequestId, from: &str, head: &str) -> ForgeResult<Vec<DiffFile>> {
        let text = self.http.get_text(
            &format!(
                "repos/{}/compare/{}...{}",
                id.repo,
                encode(from),
                encode(head)
            ),
            "application/vnd.github.diff",
        )?;
        Ok(unified::parse(&text))
    }

    fn threads(&self, id: &RequestId) -> ForgeResult<Vec<Thread>> {
        let mut threads = Vec::new();
        let plain: Vec<IssueComment> = self
            .http
            .get_all(&format!("repos/{}/issues/{}/comments", id.repo, id.number))?;
        for comment in plain {
            threads.push(Thread {
                id: format!("issue-{}", comment.id),
                anchor: None,
                comments: vec![Comment {
                    author: login(comment.user),
                    body: comment.body.unwrap_or_default(),
                    created: time(&comment.created_at),
                }],
                can_reply: false,
                resolution: None,
            });
        }
        // A review's summary is shown as a comment; one without text is only
        // a verdict or a container for line comments.
        for review in self.reviews(id)? {
            let body = review.body.unwrap_or_default();
            if body.trim().is_empty() {
                continue;
            }
            threads.push(Thread {
                id: format!("review-{}", review.id),
                anchor: None,
                comments: vec![Comment {
                    author: login(review.user),
                    body,
                    created: review.submitted_at.as_deref().map_or(0, time),
                }],
                can_reply: false,
                resolution: None,
            });
        }
        // Line comments: a reply names the comment that started its thread.
        let on_lines: Vec<ReviewComment> = self
            .http
            .get_all(&format!("{}/comments", Self::pull_path(id)))?;
        let mut by_root: HashMap<u64, usize> = HashMap::new();
        for comment in on_lines {
            let entry = Comment {
                author: login(comment.user),
                body: comment.body.unwrap_or_default(),
                created: time(&comment.created_at),
            };
            match comment.in_reply_to_id.and_then(|root| by_root.get(&root)) {
                Some(&index) => threads[index].comments.push(entry),
                None => {
                    by_root.insert(comment.id, threads.len());
                    threads.push(Thread {
                        id: comment.id.to_string(),
                        // An outdated comment keeps only the line it was made on.
                        anchor: comment.line.or(comment.original_line).map(|line| Anchor {
                            path: comment.path,
                            line,
                            side: if comment.side.as_deref() == Some("LEFT") {
                                Side::Old
                            } else {
                                Side::New
                            },
                        }),
                        comments: vec![entry],
                        can_reply: true,
                        resolution: None,
                    });
                }
            }
        }
        // Whether a thread is resolved is known only to the GraphQL API. Without
        // an answer the threads are still shown, just not as resolvable.
        let states = self.thread_states(id).unwrap_or_default();
        for (root, index) in by_root {
            if let Some((node, resolved)) = states.get(&root) {
                threads[index].resolution = Some(Resolution {
                    id: node.clone(),
                    resolved: *resolved,
                });
            }
        }
        threads.sort_by_key(|thread| thread.comments.first().map_or(0, |c| c.created));
        Ok(threads)
    }

    fn set_resolved(&self, _id: &RequestId, thread: &Thread, resolved: bool) -> ForgeResult<()> {
        let node = thread
            .resolution
            .as_ref()
            .ok_or_else(|| ForgeError::Unexpected {
                detail: "this thread cannot be resolved".to_string(),
            })?;
        let mutation = if resolved {
            "resolveReviewThread"
        } else {
            "unresolveReviewThread"
        };
        self.graphql(
            &format!("mutation($id: ID!) {{ {mutation}(input: {{threadId: $id}}) {{ thread {{ isResolved }} }} }}"),
            json!({ "id": node.id }),
        )
        .map(drop)
    }

    fn request_changes(&self, id: &RequestId, body: &str) -> ForgeResult<()> {
        self.http.post(
            &format!("{}/reviews", Self::pull_path(id)),
            Some(&json!({ "event": "REQUEST_CHANGES", "body": body })),
        )
    }

    fn comment(&self, id: &RequestId, body: &str) -> ForgeResult<()> {
        self.http.post(
            &format!("repos/{}/issues/{}/comments", id.repo, id.number),
            Some(&json!({ "body": body })),
        )
    }

    fn comment_on_line(
        &self,
        detail: &RequestDetail,
        target: &LineTarget,
        body: &str,
    ) -> ForgeResult<()> {
        let anchor = target.anchor().ok_or_else(|| ForgeError::Unexpected {
            detail: "the line has no number to attach a comment to".to_string(),
        })?;
        self.http.post(
            &format!("{}/comments", Self::pull_path(&detail.request.id)),
            Some(&json!({
                "body": body,
                "commit_id": detail.head_sha,
                "path": anchor.path,
                "line": anchor.line,
                "side": if anchor.side == Side::Old { "LEFT" } else { "RIGHT" },
            })),
        )
    }

    fn reply(&self, id: &RequestId, thread: &Thread, body: &str) -> ForgeResult<()> {
        self.http.post(
            &format!("{}/comments/{}/replies", Self::pull_path(id), thread.id),
            Some(&json!({ "body": body })),
        )
    }

    fn approve(&self, id: &RequestId) -> ForgeResult<()> {
        self.http.post(
            &format!("{}/reviews", Self::pull_path(id)),
            Some(&json!({ "event": "APPROVE" })),
        )
    }

    /// GitHub has no "unapprove": the approving review is dismissed instead.
    fn revoke_approval(&self, id: &RequestId) -> ForgeResult<()> {
        let viewer = self.viewer()?.to_lowercase();
        let reviews = self.reviews(id)?;
        let review = match standing_verdicts(&reviews).get(&viewer) {
            Some(("APPROVED", review)) => *review,
            _ => {
                return Err(ForgeError::Api {
                    status: 422,
                    message: "You have no standing approval on this pull request.".to_string(),
                });
            }
        };
        self.http.put(
            &format!("{}/reviews/{review}/dismissals", Self::pull_path(id)),
            &json!({ "message": "Approval revoked.", "event": "DISMISS" }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review(id: u64, user: &str, state: &str) -> Review {
        Review {
            id,
            user: Some(User {
                login: user.to_string(),
            }),
            state: state.to_string(),
            body: None,
            submitted_at: None,
        }
    }

    #[test]
    fn the_latest_decisive_review_stands_and_comments_do_not_cancel_it() {
        let reviews = [
            review(1, "Ada", "APPROVED"),
            review(2, "ada", "COMMENTED"),
            review(3, "bob", "APPROVED"),
            review(4, "bob", "CHANGES_REQUESTED"),
            review(5, "cy", "APPROVED"),
            review(6, "cy", "DISMISSED"),
        ];
        let verdicts = standing_verdicts(&reviews);
        assert_eq!(verdicts["ada"], ("APPROVED", 1));
        assert_eq!(verdicts["bob"], ("CHANGES_REQUESTED", 4));
        assert_eq!(verdicts["cy"], ("DISMISSED", 6));
    }

    #[test]
    fn graphql_sits_beside_rest_or_under_its_own_path() {
        assert_eq!(
            graphql_address("https://api.github.com"),
            "https://api.github.com/graphql"
        );
        assert_eq!(
            graphql_address("https://git.example.com/api/v3"),
            "https://git.example.com/api/graphql"
        );
        assert_eq!(
            graphql_address("http://127.0.0.1:9/gh/"),
            "http://127.0.0.1:9/gh/graphql"
        );
    }

    #[test]
    fn enterprise_hosts_serve_the_api_under_a_path() {
        assert_eq!(api_base("github.com"), "https://api.github.com");
        assert_eq!(
            api_base("git.example.com"),
            "https://git.example.com/api/v3"
        );
    }
}
