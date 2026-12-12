//! GitLab, through its REST API (v4).

use std::collections::HashSet;
use std::fmt::Write as _;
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

pub struct GitLab {
    http: Http,
    host: String,
    token: String,
    viewer: OnceLock<String>,
}

#[derive(Deserialize)]
struct User {
    username: String,
}

#[derive(Deserialize)]
struct Project {
    path_with_namespace: String,
    #[serde(default)]
    description: Option<String>,
    http_url_to_repo: String,
    web_url: String,
    last_activity_at: String,
    #[serde(default)]
    visibility: String,
}

#[derive(Deserialize)]
struct MergeRequest {
    iid: u64,
    title: String,
    #[serde(default)]
    draft: bool,
    author: User,
    updated_at: String,
    web_url: String,
    references: References,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    source_branch: String,
    #[serde(default)]
    target_branch: String,
    #[serde(default)]
    diff_refs: Option<DiffRefs>,
    #[serde(default)]
    head_pipeline: Option<Pipeline>,
}

#[derive(Deserialize)]
struct References {
    /// `group/project!12`.
    full: String,
}

#[derive(Deserialize)]
struct DiffRefs {
    base_sha: String,
    head_sha: String,
    start_sha: String,
}

#[derive(Deserialize)]
struct Pipeline {
    status: String,
}

#[derive(Deserialize)]
struct Approvals {
    #[serde(default)]
    user_has_approved: bool,
    #[serde(default)]
    approved_by: Vec<Approver>,
}

#[derive(Deserialize)]
struct Approver {
    user: User,
}

#[derive(Deserialize)]
struct MrCommit {
    id: String,
    title: String,
    author_name: String,
}

#[derive(Deserialize)]
struct FileDiff {
    old_path: String,
    new_path: String,
    #[serde(default)]
    diff: String,
    #[serde(default)]
    new_file: bool,
    #[serde(default)]
    renamed_file: bool,
    #[serde(default)]
    deleted_file: bool,
}

#[derive(Deserialize)]
struct MrVersion {
    head_commit_sha: String,
    created_at: String,
}

#[derive(Deserialize)]
struct Comparison {
    diffs: Vec<FileDiff>,
}

#[derive(Deserialize)]
struct Discussion {
    id: String,
    #[serde(default)]
    individual_note: bool,
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    author: User,
    body: String,
    created_at: String,
    #[serde(default)]
    system: bool,
    #[serde(default)]
    position: Option<Position>,
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: Option<bool>,
}

#[derive(Deserialize)]
struct Position {
    old_path: Option<String>,
    new_path: Option<String>,
    old_line: Option<u32>,
    new_line: Option<u32>,
}

fn time(text: &str) -> i64 {
    parse_timestamp(text).unwrap_or(0)
}

/// GitLab serves one entry per file holding only its hunks. This puts the
/// file headers back so the result reads as one unified diff.
fn unified_text(files: &[FileDiff]) -> String {
    let mut text = String::new();
    for file in files {
        let _ = writeln!(text, "diff --git a/{} b/{}", file.old_path, file.new_path);
        if file.new_file {
            text.push_str("new file mode 100644\n");
        } else if file.deleted_file {
            text.push_str("deleted file mode 100644\n");
        } else if file.renamed_file {
            let _ = writeln!(text, "rename from {}", file.old_path);
            let _ = writeln!(text, "rename to {}", file.new_path);
        }
        if file.diff.is_empty() {
            continue;
        }
        if file.new_file {
            text.push_str("--- /dev/null\n");
        } else {
            let _ = writeln!(text, "--- a/{}", file.old_path);
        }
        if file.deleted_file {
            text.push_str("+++ /dev/null\n");
        } else {
            let _ = writeln!(text, "+++ b/{}", file.new_path);
        }
        text.push_str(&file.diff);
        if !file.diff.ends_with('\n') {
            text.push('\n');
        }
    }
    text
}

impl GitLab {
    /// A client for the API at `api_base`, signed in with `token`.
    pub fn new(api_base: &str, host: &str, token: &str) -> Self {
        let headers = vec![("Authorization", format!("Bearer {token}"))];
        Self {
            http: Http::new(ForgeKind::GitLab, host, api_base, headers),
            host: host.to_string(),
            token: token.to_string(),
            viewer: OnceLock::new(),
        }
    }

    fn request_path(id: &RequestId) -> String {
        format!("projects/{}/merge_requests/{}", encode(&id.repo), id.number)
    }

    fn to_request(&self, mr: &MergeRequest, viewer: &str, approved: bool) -> Request {
        let repo = mr
            .references
            .full
            .rsplit_once('!')
            .map_or(mr.references.full.as_str(), |(repo, _)| repo)
            .to_string();
        Request {
            id: RequestId {
                kind: ForgeKind::GitLab,
                host: self.host.clone(),
                repo,
                number: mr.iid,
            },
            title: mr.title.clone(),
            author: mr.author.username.clone(),
            draft: mr.draft,
            updated: time(&mr.updated_at),
            url: mr.web_url.clone(),
            created_by_me: mr.author.username.eq_ignore_ascii_case(viewer),
            reviewed_by_me: approved,
        }
    }
}

impl Forge for GitLab {
    fn kind(&self) -> ForgeKind {
        ForgeKind::GitLab
    }

    fn host(&self) -> &str {
        &self.host
    }

    fn repositories(&self, query: &str) -> ForgeResult<Vec<RepoSummary>> {
        let needle = query.trim();
        let search = if needle.is_empty() {
            String::new()
        } else {
            format!("&search={}", encode(needle))
        };
        let projects: Vec<Project> = self.http.get_all(&format!(
            "projects?membership=true&order_by=updated_at&simple=true{search}"
        ))?;
        Ok(projects
            .into_iter()
            .map(|project| RepoSummary {
                full_name: project.path_with_namespace,
                description: project.description.unwrap_or_default(),
                clone_url: project.http_url_to_repo,
                web_url: project.web_url,
                updated: parse_timestamp(&project.last_activity_at).unwrap_or(0),
                private: project.visibility != "public",
            })
            .collect())
    }

    fn clone_authorization(&self) -> String {
        use base64::Engine as _;
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("oauth2:{}", self.token))
        )
    }

    fn viewer(&self) -> ForgeResult<String> {
        if let Some(username) = self.viewer.get() {
            return Ok(username.clone());
        }
        let user: User = self.http.get("user")?;
        Ok(self.viewer.get_or_init(|| user.username).clone())
    }

    fn inbox(&self) -> ForgeResult<Vec<Request>> {
        let viewer = self.viewer()?;
        let who = encode(&viewer);
        let list = |filter: &str| -> ForgeResult<Vec<MergeRequest>> {
            self.http.get_all(&format!(
                "merge_requests?scope=all&state=opened&{filter}={who}"
            ))
        };
        let approved = list("approved_by_usernames[]")?;
        let approved_urls: HashSet<String> = approved.iter().map(|mr| mr.web_url.clone()).collect();
        let mut all = list("author_username")?;
        all.extend(list("assignee_username")?);
        all.extend(list("reviewer_username")?);
        all.extend(approved);

        let mut seen = HashSet::new();
        Ok(all
            .iter()
            .filter(|mr| seen.insert(mr.web_url.clone()))
            .map(|mr| self.to_request(mr, &viewer, approved_urls.contains(&mr.web_url)))
            .collect())
    }

    fn review_requests(&self) -> ForgeResult<Vec<Request>> {
        let viewer = self.viewer()?;
        let listed: Vec<MergeRequest> = self.http.get_all(&format!(
            "merge_requests?scope=all&state=opened&reviewer_username={}",
            encode(&viewer)
        ))?;
        Ok(listed
            .iter()
            .map(|mr| self.to_request(mr, &viewer, false))
            .collect())
    }

    fn detail(&self, id: &RequestId) -> ForgeResult<RequestDetail> {
        let viewer = self.viewer()?;
        let path = Self::request_path(id);
        let mr: MergeRequest = self.http.get(&path)?;
        let approvals: Approvals = self.http.get(&format!("{path}/approvals"))?;
        let commits: Vec<MrCommit> = self.http.get_all(&format!("{path}/commits"))?;
        let refs = mr
            .diff_refs
            .as_ref()
            .ok_or_else(|| ForgeError::Unexpected {
                detail: "the merge request has no diff yet".to_string(),
            })?;
        let mut checks = Checks::default();
        match mr
            .head_pipeline
            .as_ref()
            .map(|pipeline| pipeline.status.as_str())
        {
            None => {}
            Some("success") => checks.passed = 1,
            Some("failed" | "canceled") => checks.failed = 1,
            Some(_) => checks.pending = 1,
        }
        Ok(RequestDetail {
            request: self.to_request(&mr, &viewer, approvals.user_has_approved),
            body: mr.description.clone().unwrap_or_default(),
            source_branch: mr.source_branch.clone(),
            target_branch: mr.target_branch.clone(),
            head_sha: refs.head_sha.clone(),
            base_sha: refs.base_sha.clone(),
            start_sha: Some(refs.start_sha.clone()),
            // GitLab lists commits newest first.
            commits: commits
                .into_iter()
                .rev()
                .map(|commit| RequestCommit {
                    sha: commit.id,
                    title: commit.title,
                    author: commit.author_name,
                })
                .collect(),
            checks,
            approved_by_me: approvals.user_has_approved,
            approvers: approvals
                .approved_by
                .into_iter()
                .map(|a| a.user.username)
                .collect(),
            changes_requested_by: Vec::new(),
        })
    }

    fn diff(&self, id: &RequestId) -> ForgeResult<Vec<DiffFile>> {
        let files: Vec<FileDiff> = self
            .http
            .get_all(&format!("{}/diffs", Self::request_path(id)))?;
        Ok(unified::parse(&unified_text(&files)))
    }

    /// GitLab stores a version of the request for every push, so a head that
    /// was later replaced by a force-push can still be compared with.
    fn versions(&self, id: &RequestId) -> ForgeResult<Vec<Version>> {
        // Newest first; the first is the request as it stands now.
        let versions: Vec<MrVersion> = self
            .http
            .get_all(&format!("{}/versions", Self::request_path(id)))?;
        let count = versions.len();
        Ok(versions
            .into_iter()
            .enumerate()
            .skip(1)
            .map(|(index, version)| Version {
                label: format!("Version {}", count - index),
                sha: version.head_commit_sha,
                created: time(&version.created_at),
            })
            .collect())
    }

    fn diff_since(&self, id: &RequestId, from: &str, head: &str) -> ForgeResult<Vec<DiffFile>> {
        // `straight` compares the two commits themselves, not from their
        // common ancestor, which is what "since that version" means.
        let comparison: Comparison = self.http.get(&format!(
            "projects/{}/repository/compare?from={}&to={}&straight=true",
            encode(&id.repo),
            encode(from),
            encode(head)
        ))?;
        Ok(unified::parse(&unified_text(&comparison.diffs)))
    }

    fn threads(&self, id: &RequestId) -> ForgeResult<Vec<Thread>> {
        let discussions: Vec<Discussion> = self
            .http
            .get_all(&format!("{}/discussions", Self::request_path(id)))?;
        let mut threads = Vec::new();
        for discussion in discussions {
            // System notes record events ("approved this merge request").
            let notes: Vec<&Note> = discussion
                .notes
                .iter()
                .filter(|note| !note.system)
                .collect();
            let Some(first) = notes.first() else { continue };
            let anchor = first.position.as_ref().and_then(|position| {
                match (position.new_line, position.old_line) {
                    (Some(line), _) => Some(Anchor {
                        path: position.new_path.clone()?,
                        line,
                        side: Side::New,
                    }),
                    (None, Some(line)) => Some(Anchor {
                        path: position
                            .old_path
                            .clone()
                            .or_else(|| position.new_path.clone())?,
                        line,
                        side: Side::Old,
                    }),
                    (None, None) => None,
                }
            });
            threads.push(Thread {
                id: discussion.id.clone(),
                anchor,
                comments: notes
                    .iter()
                    .map(|note| Comment {
                        author: note.author.username.clone(),
                        body: note.body.clone(),
                        created: time(&note.created_at),
                    })
                    .collect(),
                can_reply: !discussion.individual_note,
                resolution: first.resolvable.then(|| Resolution {
                    id: discussion.id.clone(),
                    resolved: first.resolved.unwrap_or(false),
                }),
            });
        }
        threads.sort_by_key(|thread| thread.comments.first().map_or(0, |c| c.created));
        Ok(threads)
    }

    fn set_resolved(&self, id: &RequestId, thread: &Thread, resolved: bool) -> ForgeResult<()> {
        let resolution = thread
            .resolution
            .as_ref()
            .ok_or_else(|| ForgeError::Unexpected {
                detail: "this thread cannot be resolved".to_string(),
            })?;
        self.http.put(
            &format!("{}/discussions/{}", Self::request_path(id), resolution.id),
            &json!({ "resolved": resolved }),
        )
    }

    fn request_changes(&self, _id: &RequestId, _body: &str) -> ForgeResult<()> {
        Err(ForgeError::Api {
            status: 400,
            message: "Asking for changes on GitLab is not supported yet. Leave a comment instead."
                .to_string(),
        })
    }

    fn comment(&self, id: &RequestId, body: &str) -> ForgeResult<()> {
        self.http.post(
            &format!("{}/notes", Self::request_path(id)),
            Some(&json!({ "body": body })),
        )
    }

    fn comment_on_line(
        &self,
        detail: &RequestDetail,
        target: &LineTarget,
        body: &str,
    ) -> ForgeResult<()> {
        if target.old_line.is_none() && target.new_line.is_none() {
            return Err(ForgeError::Unexpected {
                detail: "the line has no number to attach a comment to".to_string(),
            });
        }
        // An unchanged line is named by both of its numbers; a changed line by
        // the one side it exists on.
        self.http.post(
            &format!("{}/discussions", Self::request_path(&detail.request.id)),
            Some(&json!({
                "body": body,
                "position": {
                    "position_type": "text",
                    "base_sha": detail.base_sha,
                    "head_sha": detail.head_sha,
                    "start_sha": detail.start_sha.as_deref().unwrap_or(&detail.base_sha),
                    "old_path": target.old_path,
                    "new_path": target.new_path,
                    "old_line": target.old_line,
                    "new_line": target.new_line,
                },
            })),
        )
    }

    fn reply(&self, id: &RequestId, thread: &Thread, body: &str) -> ForgeResult<()> {
        self.http.post(
            &format!("{}/discussions/{}/notes", Self::request_path(id), thread.id),
            Some(&json!({ "body": body })),
        )
    }

    fn approve(&self, id: &RequestId) -> ForgeResult<()> {
        self.http
            .post(&format!("{}/approve", Self::request_path(id)), None)
            .map_err(|err| match err {
                // GitLab answers 401 here when the sign-in is fine but this
                // user may not approve this merge request.
                ForgeError::Unauthorized { .. } => ForgeError::Api {
                    status: 401,
                    message: "GitLab did not allow this approval. You may have approved it \
                              already, or the project does not let authors approve their own \
                              merge requests."
                        .to_string(),
                },
                other => other,
            })
    }

    fn revoke_approval(&self, id: &RequestId) -> ForgeResult<()> {
        self.http
            .post(&format!("{}/unapprove", Self::request_path(id)), None)
            .map_err(|err| match err {
                ForgeError::Api { status: 404, .. } => ForgeError::Api {
                    status: 404,
                    message: "You have no approval on this merge request to take back.".to_string(),
                },
                other => other,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergeline_core::diff::FileStatus;

    fn file(old: &str, new: &str, diff: &str) -> FileDiff {
        FileDiff {
            old_path: old.to_string(),
            new_path: new.to_string(),
            diff: diff.to_string(),
            new_file: false,
            renamed_file: false,
            deleted_file: false,
        }
    }

    #[test]
    fn per_file_hunks_become_one_parseable_diff() {
        let files = [
            file("main.go", "main.go", "@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n"),
            FileDiff {
                new_file: true,
                ..file("new.txt", "new.txt", "@@ -0,0 +1 @@\n+hello")
            },
            FileDiff {
                deleted_file: true,
                ..file("gone.txt", "gone.txt", "@@ -1 +0,0 @@\n-bye\n")
            },
            FileDiff {
                renamed_file: true,
                ..file("old name.txt", "new name.txt", "")
            },
        ];
        let parsed = unified::parse(&unified_text(&files));
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].stats(), (1, 1));
        assert_eq!(parsed[1].status, FileStatus::Added);
        assert_eq!(parsed[1].hunks[0].lines[0].text, "hello");
        assert_eq!(parsed[2].status, FileStatus::Deleted);
        assert_eq!(parsed[3].status, FileStatus::Renamed);
        assert_eq!(parsed[3].old_path, "old name.txt");
        assert_eq!(parsed[3].new_path, "new name.txt");
    }
}
