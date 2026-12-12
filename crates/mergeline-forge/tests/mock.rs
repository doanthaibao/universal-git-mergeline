//! Runs both forge clients against a small local HTTP server that answers
//! with canned JSON and records what it was sent. Covers what the live test
//! must not do (posting) and what it cannot rely on finding (errors, paging).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use mergeline_core::review::{ForgeKind, LineTarget, RequestId, Side};
use mergeline_forge::{Forge, ForgeError, GitHub, GitLab};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
struct Sent {
    method: String,
    /// Path and query, as the client wrote them.
    target: String,
    authorization: String,
    accept: String,
    body: Value,
}

struct Server {
    base: String,
    sent: Arc<Mutex<Vec<Sent>>>,
}

impl Server {
    /// Serves `routes`: `"METHOD /path?query"` (or without the query, to match
    /// any) mapped to a status and a body.
    fn start(routes: Vec<(&str, u16, String)>) -> Server {
        let routes: HashMap<String, (u16, String)> = routes
            .into_iter()
            .map(|(key, status, body)| (key.to_string(), (status, body)))
            .collect();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().unwrap());
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_string();
                let target = parts.next().unwrap_or_default().to_string();
                let mut headers = HashMap::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        headers.insert(name.to_lowercase(), value.trim().to_string());
                    }
                }
                let length: usize = headers
                    .get("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                log.lock().unwrap().push(Sent {
                    method: method.clone(),
                    target: target.clone(),
                    authorization: headers.get("authorization").cloned().unwrap_or_default(),
                    accept: headers.get("accept").cloned().unwrap_or_default(),
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                let path = target.split('?').next().unwrap_or_default();
                let (status, answer) = routes
                    .get(&format!("{method} {target}"))
                    .or_else(|| routes.get(&format!("{method} {path}")))
                    .cloned()
                    .unwrap_or((404, json!({ "message": "Not Found" }).to_string()));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        Server { base, sent }
    }

    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }

    /// The last request with this method whose path ends with `suffix`.
    fn last(&self, method: &str, suffix: &str) -> Sent {
        self.sent()
            .into_iter()
            .rev()
            .find(|s| s.method == method && s.target.split('?').next().unwrap().ends_with(suffix))
            .unwrap_or_else(|| panic!("no {method} …{suffix} was sent"))
    }
}

fn id(kind: ForgeKind, repo: &str, number: u64) -> RequestId {
    RequestId {
        kind,
        host: "example.test".to_string(),
        repo: repo.to_string(),
        number,
    }
}

// ---- GitHub ----------------------------------------------------------------

fn github_pull() -> Value {
    json!({
        "number": 7, "title": "Add search", "draft": false, "user": { "login": "ada" },
        "body": "Adds search.", "html_url": "https://example.test/acme/app/pull/7",
        "updated_at": "2026-01-02T03:04:05Z",
        "head": { "ref": "search", "sha": "h".repeat(40) },
        "base": { "ref": "main", "sha": "b".repeat(40) }
    })
}

fn github_routes() -> Vec<(&'static str, u16, String)> {
    let item = |number: u64, user: &str, title: &str| {
        json!({
            "number": number, "title": title, "draft": number == 9, "user": { "login": user },
            "repository_url": "https://example.test/api/repos/acme/app",
            "html_url": format!("https://example.test/acme/app/pull/{number}"),
            "updated_at": "2026-01-02T03:04:05Z"
        })
    };
    vec![
        ("GET /user", 200, json!({ "login": "Me" }).to_string()),
        (
            "GET /search/issues?q=is%3Apr%20is%3Aopen%20involves%3AMe&per_page=100",
            200,
            json!({ "items": [item(7, "ada", "Add search"), item(8, "me", "My own")] }).to_string(),
        ),
        (
            "GET /search/issues?q=is%3Apr%20is%3Aopen%20review-requested%3AMe&per_page=100",
            200,
            json!({ "items": [item(9, "bob", "Draft work"), item(7, "ada", "Add search")] })
                .to_string(),
        ),
        (
            "GET /search/issues?q=is%3Apr%20is%3Aopen%20reviewed-by%3AMe&per_page=100",
            200,
            json!({ "items": [item(7, "ada", "Add search"), item(10, "cy", "Approved silently")] })
                .to_string(),
        ),
        ("GET /repos/acme/app/pulls/7", 200, github_pull().to_string()),
        (
            "GET /repos/acme/app/pulls/7/commits",
            200,
            json!([
                { "sha": "c1", "commit": { "message": "First\n\nbody", "author": { "name": "Ada L" } }, "author": { "login": "ada" } },
                { "sha": "c2", "commit": { "message": "Second", "author": { "name": "Nobody" } }, "author": null }
            ])
            .to_string(),
        ),
        (
            "GET /repos/acme/app/pulls/7/reviews",
            200,
            json!([
                { "id": 41, "user": { "login": "me" }, "state": "APPROVED", "body": "", "submitted_at": "2026-01-03T00:00:00Z" },
                { "id": 42, "user": { "login": "bob" }, "state": "COMMENTED", "body": "Looks close.", "submitted_at": "2026-01-04T00:00:00Z" }
            ])
            .to_string(),
        ),
        (
            "GET /repos/acme/app/commits/hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh/check-runs",
            200,
            json!({ "check_runs": [
                { "status": "completed", "conclusion": "success" },
                { "status": "completed", "conclusion": "failure" },
                { "status": "in_progress", "conclusion": null }
            ] })
            .to_string(),
        ),
        (
            "GET /repos/acme/app/commits/hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh/status",
            200,
            json!({ "statuses": [{ "state": "success" }] }).to_string(),
        ),
        (
            "GET /repos/acme/app/issues/7/comments",
            200,
            json!([{ "id": 1, "user": { "login": "ada" }, "body": "Ready.", "created_at": "2026-01-02T00:00:00Z" }])
                .to_string(),
        ),
        (
            "GET /repos/acme/app/pulls/7/comments",
            200,
            json!([
                { "id": 100, "user": { "login": "bob" }, "body": "Rename?", "created_at": "2026-01-05T00:00:00Z",
                  "path": "src/a.rs", "line": 12, "original_line": 12, "side": "RIGHT", "in_reply_to_id": null },
                { "id": 101, "user": { "login": "ada" }, "body": "Done.", "created_at": "2026-01-06T00:00:00Z",
                  "path": "src/a.rs", "line": 12, "original_line": 12, "side": "RIGHT", "in_reply_to_id": 100 },
                { "id": 102, "user": null, "body": "Old line.", "created_at": "2026-01-01T00:00:00Z",
                  "path": "src/b.rs", "line": null, "original_line": 3, "side": "LEFT", "in_reply_to_id": null }
            ])
            .to_string(),
        ),
        ("POST /repos/acme/app/issues/7/comments", 201, "{}".to_string()),
        ("POST /repos/acme/app/pulls/7/comments", 201, "{}".to_string()),
        ("POST /repos/acme/app/pulls/7/comments/100/replies", 201, "{}".to_string()),
        ("POST /repos/acme/app/pulls/7/reviews", 200, "{}".to_string()),
        ("PUT /repos/acme/app/pulls/7/reviews/41/dismissals", 200, "{}".to_string()),
    ]
}

#[test]
fn github_inbox_merges_the_searches_and_marks_each_request() {
    let server = Server::start(github_routes());
    let forge = GitHub::new(&server.base, "example.test", "secret-token");
    let inbox = forge.inbox().unwrap();
    let summary: Vec<_> = inbox
        .iter()
        .map(|r| (r.id.label(), r.created_by_me, r.reviewed_by_me, r.draft))
        .collect();
    assert_eq!(
        summary,
        [
            ("acme/app#7".to_string(), false, true, false),
            ("acme/app#8".to_string(), true, false, false),
            ("acme/app#9".to_string(), false, false, true),
            ("acme/app#10".to_string(), false, true, false),
        ],
        "each request once; mine and reviewed marked; a silent approval still listed"
    );
    assert_eq!(inbox[0].updated, 1_767_323_045);
    assert!(
        server
            .sent()
            .iter()
            .all(|s| s.authorization == "Bearer secret-token")
    );
    assert_eq!(
        server.sent().iter().filter(|s| s.target == "/user").count(),
        1,
        "viewer is cached"
    );
}

#[test]
fn github_detail_reads_branches_commits_checks_and_approvals() {
    let server = Server::start(github_routes());
    let forge = GitHub::new(&server.base, "example.test", "t");
    let detail = forge.detail(&id(ForgeKind::GitHub, "acme/app", 7)).unwrap();
    assert_eq!(
        (detail.source_branch.as_str(), detail.target_branch.as_str()),
        ("search", "main")
    );
    assert_eq!(detail.body, "Adds search.");
    let commits: Vec<_> = detail
        .commits
        .iter()
        .map(|c| (c.title.as_str(), c.author.as_str()))
        .collect();
    assert_eq!(commits, [("First", "ada"), ("Second", "Nobody")]);
    assert_eq!(
        (
            detail.checks.passed,
            detail.checks.failed,
            detail.checks.pending
        ),
        (2, 1, 1),
        "check runs and commit statuses are counted together"
    );
    assert!(detail.approved_by_me);
    assert_eq!(detail.approvers, ["me"]);
    assert!(detail.request.reviewed_by_me && !detail.request.created_by_me);
}

#[test]
fn github_threads_group_replies_and_keep_outdated_comments() {
    let server = Server::start(github_routes());
    let forge = GitHub::new(&server.base, "example.test", "t");
    let threads = forge
        .threads(&id(ForgeKind::GitHub, "acme/app", 7))
        .unwrap();
    let shape: Vec<_> = threads
        .iter()
        .map(|t| {
            (
                t.comments[0].body.as_str(),
                t.comments.len(),
                t.anchor.as_ref().map(|a| (a.path.as_str(), a.line, a.side)),
                t.can_reply,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            ("Old line.", 1, Some(("src/b.rs", 3, Side::Old)), true),
            ("Ready.", 1, None, false),
            ("Looks close.", 1, None, false),
            ("Rename?", 2, Some(("src/a.rs", 12, Side::New)), true),
        ],
        "oldest first; the empty approval is not a comment; a reply joins its thread"
    );
    assert_eq!(threads[0].comments[0].author, "ghost", "a deleted account");
}

#[test]
fn github_writes_send_what_the_api_expects() {
    let server = Server::start(github_routes());
    let forge = GitHub::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitHub, "acme/app", 7);
    let detail = forge.detail(&request).unwrap();

    forge.comment(&request, "Thanks!").unwrap();
    assert_eq!(
        server.last("POST", "/issues/7/comments").body,
        json!({ "body": "Thanks!" })
    );

    let added = LineTarget {
        old_path: "src/old.rs".into(),
        new_path: "src/a.rs".into(),
        old_line: None,
        new_line: Some(12),
    };
    forge.comment_on_line(&detail, &added, "Why?").unwrap();
    assert_eq!(
        server.last("POST", "/pulls/7/comments").body,
        json!({ "body": "Why?", "commit_id": "h".repeat(40), "path": "src/a.rs", "line": 12, "side": "RIGHT" })
    );
    let removed = LineTarget {
        old_line: Some(4),
        new_line: None,
        ..added.clone()
    };
    forge.comment_on_line(&detail, &removed, "Gone?").unwrap();
    let body = server.last("POST", "/pulls/7/comments").body;
    assert_eq!(
        (&body["path"], &body["line"], &body["side"]),
        (&json!("src/old.rs"), &json!(4), &json!("LEFT"))
    );

    let threads = forge.threads(&request).unwrap();
    let thread = threads.iter().find(|t| t.id == "100").unwrap();
    forge.reply(&request, thread, "Agreed.").unwrap();
    assert_eq!(
        server.last("POST", "/comments/100/replies").body,
        json!({ "body": "Agreed." })
    );

    forge.approve(&request).unwrap();
    assert_eq!(
        server.last("POST", "/pulls/7/reviews").body,
        json!({ "event": "APPROVE" })
    );

    forge.revoke_approval(&request).unwrap();
    let dismissal = server.last("PUT", "/reviews/41/dismissals");
    assert_eq!(
        dismissal.body["event"], "DISMISS",
        "my standing approval, review 41, is dismissed"
    );
}

#[test]
fn github_diff_asks_for_the_diff_format() {
    let diff = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-one\n+two\n";
    let server = Server::start(vec![("GET /repos/acme/app/pulls/7", 200, diff.to_string())]);
    let forge = GitHub::new(&server.base, "example.test", "t");
    let files = forge.diff(&id(ForgeKind::GitHub, "acme/app", 7)).unwrap();
    assert_eq!(files[0].stats(), (1, 1));
    assert_eq!(server.sent()[0].accept, "application/vnd.github.diff");
}

#[test]
fn errors_carry_the_forges_own_words() {
    let server = Server::start(vec![
        (
            "GET /user",
            401,
            json!({ "message": "Bad credentials" }).to_string(),
        ),
        (
            "POST /repos/acme/app/pulls/7/reviews",
            422,
            // The shape GitHub really sends: a bare phrase, with the reason apart.
            json!({ "message": "Unprocessable Entity", "errors": ["Can not approve your own pull request"] })
                .to_string(),
        ),
    ]);
    let forge = GitHub::new(&server.base, "example.test", "expired");
    assert!(matches!(
        forge.viewer(),
        Err(ForgeError::Unauthorized { .. })
    ));
    let err = forge
        .approve(&id(ForgeKind::GitHub, "acme/app", 7))
        .unwrap_err();
    assert_eq!(err.to_string(), "You cannot approve your own pull request.");
    let err = forge
        .comment(&id(ForgeKind::GitHub, "acme/app", 7), "x")
        .unwrap_err();
    assert_eq!(
        err,
        ForgeError::Api {
            status: 404,
            message: String::new()
        }
    );
    assert!(
        err.to_string().starts_with("Not found."),
        "a bare status is explained: {err}"
    );

    let nowhere = GitHub::new("http://127.0.0.1:1", "example.test", "t");
    assert!(matches!(nowhere.viewer(), Err(ForgeError::Network { .. })));
}

// ---- GitLab ----------------------------------------------------------------

fn gitlab_mr(iid: u64, author: &str, title: &str) -> Value {
    json!({
        "iid": iid, "title": title, "draft": iid == 3, "author": { "username": author },
        "updated_at": "2026-01-02T03:04:05.678Z",
        "web_url": format!("https://example.test/group/sub/app/-/merge_requests/{iid}"),
        "references": { "full": format!("group/sub/app!{iid}") },
        "description": "Fixes the thing.", "source_branch": "fix", "target_branch": "main",
        "diff_refs": { "base_sha": "b".repeat(40), "head_sha": "h".repeat(40), "start_sha": "s".repeat(40) },
        "head_pipeline": { "status": "running" }
    })
}

fn gitlab_routes() -> Vec<(&'static str, u16, String)> {
    let list = |items: Vec<Value>| Value::Array(items).to_string();
    let project = "/projects/group%2Fsub%2Fapp/merge_requests/2";
    // Leaked on purpose: route keys must outlive the server, and tests are short.
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    vec![
        ("GET /user", 200, json!({ "username": "me" }).to_string()),
        (
            "GET /merge_requests?scope=all&state=opened&author_username=me&per_page=100&page=1",
            200,
            list(vec![gitlab_mr(1, "me", "Mine")]),
        ),
        (
            "GET /merge_requests?scope=all&state=opened&assignee_username=me&per_page=100&page=1",
            200,
            list(vec![gitlab_mr(1, "me", "Mine")]),
        ),
        (
            "GET /merge_requests?scope=all&state=opened&reviewer_username=me&per_page=100&page=1",
            200,
            list(vec![gitlab_mr(2, "ada", "Fix it"), gitlab_mr(3, "bob", "Draft")]),
        ),
        (
            "GET /merge_requests?scope=all&state=opened&approved_by_usernames[]=me&per_page=100&page=1",
            200,
            list(vec![gitlab_mr(2, "ada", "Fix it")]),
        ),
        (leak(format!("GET {project}")), 200, gitlab_mr(2, "ada", "Fix it").to_string()),
        (
            leak(format!("GET {project}/approvals")),
            200,
            json!({ "user_has_approved": true, "approved_by": [{ "user": { "username": "me" } }, { "user": { "username": "cy" } }] })
                .to_string(),
        ),
        (
            leak(format!("GET {project}/commits")),
            200,
            json!([
                { "id": "c2", "title": "Second", "author_name": "Ada L" },
                { "id": "c1", "title": "First", "author_name": "Ada L" }
            ])
            .to_string(),
        ),
        (
            leak(format!("GET {project}/diffs")),
            200,
            json!([
                { "old_path": "main.go", "new_path": "main.go", "diff": "@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n",
                  "new_file": false, "renamed_file": false, "deleted_file": false },
                { "old_path": "new.txt", "new_path": "new.txt", "diff": "@@ -0,0 +1 @@\n+hello\n",
                  "new_file": true, "renamed_file": false, "deleted_file": false }
            ])
            .to_string(),
        ),
        (
            leak(format!("GET {project}/discussions")),
            200,
            json!([
                { "id": "sys", "individual_note": true, "notes": [
                    { "author": { "username": "me" }, "body": "approved this merge request", "created_at": "2026-01-01T00:00:00Z", "system": true } ] },
                { "id": "plain", "individual_note": true, "notes": [
                    { "author": { "username": "ada" }, "body": "Good to go", "created_at": "2026-01-03T00:00:00Z", "system": false } ] },
                { "id": "line", "individual_note": false, "notes": [
                    { "author": { "username": "bob" }, "body": "Why?", "created_at": "2026-01-02T00:00:00Z", "system": false,
                      "position": { "old_path": null, "new_path": "main.go", "old_line": null, "new_line": 26 } },
                    { "author": { "username": "ada" }, "body": "Because.", "created_at": "2026-01-04T00:00:00Z", "system": false } ] },
                { "id": "removed", "individual_note": false, "notes": [
                    { "author": { "username": "bob" }, "body": "Keep this?", "created_at": "2026-01-05T00:00:00Z", "system": false,
                      "position": { "old_path": "main.go", "new_path": "main.go", "old_line": 4, "new_line": null } } ] }
            ])
            .to_string(),
        ),
        (leak(format!("POST {project}/notes")), 201, "{}".to_string()),
        (leak(format!("POST {project}/discussions")), 201, "{}".to_string()),
        (leak(format!("POST {project}/discussions/line/notes")), 201, "{}".to_string()),
        (leak(format!("POST {project}/approve")), 201, "{}".to_string()),
        (leak(format!("POST {project}/unapprove")), 201, "{}".to_string()),
    ]
}

#[test]
fn gitlab_inbox_merges_the_lists_and_marks_each_request() {
    let server = Server::start(gitlab_routes());
    let forge = GitLab::new(&server.base, "example.test", "secret-token");
    let inbox = forge.inbox().unwrap();
    let summary: Vec<_> = inbox
        .iter()
        .map(|r| (r.id.label(), r.created_by_me, r.reviewed_by_me, r.draft))
        .collect();
    assert_eq!(
        summary,
        [
            ("group/sub/app!1".to_string(), true, false, false),
            ("group/sub/app!2".to_string(), false, true, false),
            ("group/sub/app!3".to_string(), false, false, true),
        ]
    );
    assert_eq!(inbox[0].updated, 1_767_323_045);
    assert!(
        server
            .sent()
            .iter()
            .all(|s| s.authorization == "Bearer secret-token")
    );
}

#[test]
fn gitlab_detail_diff_and_threads() {
    let server = Server::start(gitlab_routes());
    let forge = GitLab::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitLab, "group/sub/app", 2);

    let detail = forge.detail(&request).unwrap();
    assert_eq!(detail.request.id.label(), "group/sub/app!2");
    assert_eq!(
        (detail.source_branch.as_str(), detail.target_branch.as_str()),
        ("fix", "main")
    );
    assert_eq!(detail.start_sha.as_deref(), Some("s".repeat(40).as_str()));
    let titles: Vec<_> = detail.commits.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, ["First", "Second"], "oldest first");
    assert_eq!(
        (
            detail.checks.passed,
            detail.checks.failed,
            detail.checks.pending
        ),
        (0, 0, 1)
    );
    assert!(detail.approved_by_me);
    assert_eq!(detail.approvers, ["me", "cy"]);

    let files = forge.diff(&request).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].stats(), (1, 1));
    assert_eq!(files[1].hunks[0].lines[0].text, "hello");

    let threads = forge.threads(&request).unwrap();
    let shape: Vec<_> = threads
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.comments.len(),
                t.anchor.as_ref().map(|a| (a.path.as_str(), a.line, a.side)),
                t.can_reply,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            ("line", 2, Some(("main.go", 26, Side::New)), true),
            ("plain", 1, None, false),
            ("removed", 1, Some(("main.go", 4, Side::Old)), true),
        ],
        "system notes are left out; oldest thread first"
    );
}

#[test]
fn gitlab_writes_send_what_the_api_expects() {
    let server = Server::start(gitlab_routes());
    let forge = GitLab::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitLab, "group/sub/app", 2);
    let detail = forge.detail(&request).unwrap();

    forge.comment(&request, "Thanks!").unwrap();
    assert_eq!(
        server.last("POST", "/merge_requests/2/notes").body,
        json!({ "body": "Thanks!" })
    );

    let unchanged = LineTarget {
        old_path: "main.go".into(),
        new_path: "main.go".into(),
        old_line: Some(10),
        new_line: Some(11),
    };
    forge.comment_on_line(&detail, &unchanged, "Hm.").unwrap();
    let sent = server.last("POST", "/merge_requests/2/discussions").body;
    assert_eq!(sent["body"], "Hm.");
    assert_eq!(
        sent["position"],
        json!({
            "position_type": "text",
            "base_sha": "b".repeat(40), "head_sha": "h".repeat(40), "start_sha": "s".repeat(40),
            "old_path": "main.go", "new_path": "main.go", "old_line": 10, "new_line": 11
        }),
        "an unchanged line is named by both of its numbers"
    );
    let added = LineTarget {
        old_line: None,
        ..unchanged.clone()
    };
    forge.comment_on_line(&detail, &added, "New.").unwrap();
    let position = &server.last("POST", "/merge_requests/2/discussions").body["position"];
    assert_eq!(
        (&position["old_line"], &position["new_line"]),
        (&Value::Null, &json!(11))
    );
    let nothing = LineTarget {
        old_line: None,
        new_line: None,
        ..unchanged
    };
    assert!(forge.comment_on_line(&detail, &nothing, "x").is_err());

    let threads = forge.threads(&request).unwrap();
    let thread = threads.iter().find(|t| t.id == "line").unwrap();
    forge.reply(&request, thread, "Agreed.").unwrap();
    assert_eq!(
        server.last("POST", "/discussions/line/notes").body,
        json!({ "body": "Agreed." })
    );

    forge.approve(&request).unwrap();
    forge.revoke_approval(&request).unwrap();
    let posts: Vec<_> = server
        .sent()
        .into_iter()
        .filter(|s| s.method == "POST")
        .map(|s| s.target.rsplit('/').next().unwrap().to_string())
        .collect();
    assert_eq!(&posts[posts.len() - 2..], ["approve", "unapprove"]);
}

#[test]
fn long_lists_are_read_page_by_page() {
    let page = |from: u64, count: u64| {
        Value::Array(
            (from..from + count)
                .map(|n| gitlab_mr(n, "me", "x"))
                .collect(),
        )
        .to_string()
    };
    let empty = "[]".to_string();
    let server = Server::start(vec![
        ("GET /user", 200, json!({ "username": "me" }).to_string()),
        (
            "GET /merge_requests?scope=all&state=opened&author_username=me&per_page=100&page=1",
            200,
            page(1, 100),
        ),
        (
            "GET /merge_requests?scope=all&state=opened&author_username=me&per_page=100&page=2",
            200,
            page(101, 30),
        ),
        ("GET /merge_requests", 200, empty),
    ]);
    let forge = GitLab::new(&server.base, "example.test", "t");
    assert_eq!(forge.inbox().unwrap().len(), 130);
}

// ---- Comparing versions ----------------------------------------------------

#[test]
fn github_versions_are_the_commits_before_the_last() {
    let commit = |sha: &str, message: &str, date: &str| json!({ "sha": sha, "commit": { "message": message, "author": { "name": "Ada", "date": date } }, "author": null });
    let diff = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-two\n+three\n";
    let server = Server::start(vec![
        (
            "GET /repos/acme/app/pulls/7/commits",
            200,
            json!([
                commit("1111111aaaa", "First\n\nbody", "2026-01-01T00:00:00Z"),
                commit("2222222bbbb", "Second", "2026-01-02T00:00:00Z"),
                commit("3333333cccc", "Third", "2026-01-03T00:00:00Z")
            ])
            .to_string(),
        ),
        (
            "GET /repos/acme/app/compare/2222222bbbb...3333333cccc",
            200,
            diff.to_string(),
        ),
    ]);
    let forge = GitHub::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitHub, "acme/app", 7);
    let versions = forge.versions(&request).unwrap();
    let labels: Vec<_> = versions
        .iter()
        .map(|v| (v.label.as_str(), v.sha.as_str()))
        .collect();
    assert_eq!(
        labels,
        [
            ("After 2222222 Second", "2222222bbbb"),
            ("After 1111111 First", "1111111aaaa")
        ],
        "newest first, and the head commit is not a point to compare from"
    );
    assert_eq!(versions[0].created, 1_767_312_000);

    let files = forge
        .diff_since(&request, "2222222bbbb", "3333333cccc")
        .unwrap();
    assert_eq!(files[0].hunks[0].lines[1].text, "three");
    assert_eq!(
        server
            .last("GET", "/compare/2222222bbbb...3333333cccc")
            .accept,
        "application/vnd.github.diff"
    );
}

#[test]
fn gitlab_versions_are_the_pushes_before_the_current_one() {
    let version =
        |head: &str, at: &str| json!({ "id": 1, "head_commit_sha": head, "created_at": at });
    let server = Server::start(vec![
        (
            "GET /projects/group%2Fsub%2Fapp/merge_requests/2/versions",
            200,
            json!([
                version("head3", "2026-01-03T00:00:00Z"),
                version("head2", "2026-01-02T00:00:00Z"),
                version("head1", "2026-01-01T00:00:00Z")
            ])
            .to_string(),
        ),
        (
            "GET /projects/group%2Fsub%2Fapp/repository/compare?from=head2&to=head3&straight=true",
            200,
            json!({ "diffs": [{ "old_path": "main.go", "new_path": "main.go", "diff": "@@ -1 +1 @@\n-two\n+three\n" }] })
                .to_string(),
        ),
    ]);
    let forge = GitLab::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitLab, "group/sub/app", 2);
    let versions = forge.versions(&request).unwrap();
    let labels: Vec<_> = versions
        .iter()
        .map(|v| (v.label.as_str(), v.sha.as_str()))
        .collect();
    assert_eq!(labels, [("Version 2", "head2"), ("Version 1", "head1")]);

    let files = forge.diff_since(&request, "head2", "head3").unwrap();
    assert_eq!(files[0].stats(), (1, 1));
}

#[test]
fn gitlab_explains_a_refused_approval_and_a_missing_one() {
    let project = "/projects/group%2Fsub%2Fapp/merge_requests/2";
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let server = Server::start(vec![
        (
            leak(format!("POST {project}/approve")),
            401,
            json!({ "message": "401 Unauthorized" }).to_string(),
        ),
        (
            leak(format!("POST {project}/unapprove")),
            404,
            json!({ "message": "404 Not Found" }).to_string(),
        ),
    ]);
    let forge = GitLab::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitLab, "group/sub/app", 2);
    let refused = forge.approve(&request).unwrap_err().to_string();
    assert!(
        refused.starts_with("GitLab did not allow this approval."),
        "{refused}"
    );
    assert!(
        !refused.contains("auth login"),
        "the sign-in is fine, so it is not blamed"
    );
    let nothing = forge.revoke_approval(&request).unwrap_err().to_string();
    assert_eq!(
        nothing,
        "You have no approval on this merge request to take back."
    );
}

#[test]
fn review_requests_are_the_requests_that_name_the_user_as_reviewer() {
    let server = Server::start(github_routes());
    let forge = GitHub::new(&server.base, "example.test", "t");
    let labels: Vec<_> = forge
        .review_requests()
        .unwrap()
        .iter()
        .map(|r| r.id.label())
        .collect();
    assert_eq!(labels, ["acme/app#9", "acme/app#7"]);

    let server = Server::start(gitlab_routes());
    let forge = GitLab::new(&server.base, "example.test", "t");
    let requests = forge.review_requests().unwrap();
    let labels: Vec<_> = requests.iter().map(|r| r.id.label()).collect();
    assert_eq!(labels, ["group/sub/app!2", "group/sub/app!3"]);
    assert!(requests.iter().all(|r| !r.created_by_me));
}

// ---- Resolving threads and asking for changes ---------------------------------

#[test]
fn github_threads_carry_their_resolved_state_and_can_be_resolved() {
    let mut routes = github_routes();
    routes.push((
        "POST /graphql",
        200,
        json!({ "data": { "repository": { "pullRequest": { "reviewThreads": { "nodes": [
            { "id": "T_one", "isResolved": true, "comments": { "nodes": [{ "databaseId": 100 }] } },
            { "id": "T_gone", "isResolved": false, "comments": { "nodes": [] } }
        ] } } } } })
        .to_string(),
    ));
    let server = Server::start(routes);
    let forge = GitHub::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitHub, "acme/app", 7);
    let threads = forge.threads(&request).unwrap();
    let asked = server.last("POST", "/graphql").body;
    assert_eq!(
        asked["variables"],
        json!({ "owner": "acme", "name": "app", "number": 7 })
    );

    let by_id = |wanted: &str| threads.iter().find(|t| t.id == wanted).unwrap();
    let resolution = by_id("100")
        .resolution
        .clone()
        .expect("the thread GraphQL knows");
    assert_eq!(
        (resolution.id.as_str(), resolution.resolved),
        ("T_one", true)
    );
    assert_eq!(
        by_id("102").resolution,
        None,
        "a thread GraphQL did not list"
    );
    assert_eq!(by_id("issue-1").resolution, None, "a plain comment");

    forge.set_resolved(&request, by_id("100"), false).unwrap();
    let sent = server.last("POST", "/graphql").body;
    assert!(
        sent["query"]
            .as_str()
            .unwrap()
            .contains("unresolveReviewThread")
    );
    assert_eq!(sent["variables"], json!({ "id": "T_one" }));
    forge.set_resolved(&request, by_id("100"), true).unwrap();
    let sent = server.last("POST", "/graphql").body;
    assert!(
        sent["query"]
            .as_str()
            .unwrap()
            .contains(" resolveReviewThread")
    );
    assert!(
        forge
            .set_resolved(&request, by_id("issue-1"), true)
            .is_err()
    );
}

#[test]
fn github_threads_still_load_when_graphql_does_not_answer() {
    let server = Server::start(github_routes());
    let forge = GitHub::new(&server.base, "example.test", "t");
    let threads = forge
        .threads(&id(ForgeKind::GitHub, "acme/app", 7))
        .unwrap();
    assert_eq!(threads.len(), 4);
    assert!(threads.iter().all(|t| t.resolution.is_none()));
}

#[test]
fn a_graphql_refusal_is_an_error_with_githubs_reason() {
    let mut routes = github_routes();
    routes.push((
        "POST /graphql",
        200,
        json!({ "data": null, "errors": [{ "message": "Resource not accessible by personal access token" }] })
            .to_string(),
    ));
    let server = Server::start(routes);
    let forge = GitHub::new(&server.base, "example.test", "t");
    let thread = mergeline_core::review::Thread {
        id: "100".into(),
        anchor: None,
        comments: Vec::new(),
        can_reply: true,
        resolution: Some(mergeline_core::review::Resolution {
            id: "T_one".into(),
            resolved: false,
        }),
    };
    let err = forge
        .set_resolved(&id(ForgeKind::GitHub, "acme/app", 7), &thread, true)
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Resource not accessible by personal access token."
    );
}

#[test]
fn github_asks_for_changes_and_reports_who_did() {
    let mut routes = github_routes();
    let reviews = routes
        .iter()
        .position(|(key, _, _)| *key == "GET /repos/acme/app/pulls/7/reviews")
        .unwrap();
    routes[reviews].2 = json!([
        { "id": 41, "user": { "login": "me" }, "state": "APPROVED", "body": "", "submitted_at": "2026-01-03T00:00:00Z" },
        { "id": 43, "user": { "login": "me" }, "state": "CHANGES_REQUESTED", "body": "Rename it.", "submitted_at": "2026-01-05T00:00:00Z" }
    ])
    .to_string();
    let server = Server::start(routes);
    let forge = GitHub::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitHub, "acme/app", 7);
    let detail = forge.detail(&request).unwrap();
    assert_eq!(detail.changes_requested_by, ["me"]);
    assert!(
        !detail.approved_by_me,
        "a later request for changes replaces the approval"
    );

    forge.request_changes(&request, "Rename it.").unwrap();
    assert_eq!(
        server.last("POST", "/pulls/7/reviews").body,
        json!({ "event": "REQUEST_CHANGES", "body": "Rename it." })
    );
}

#[test]
fn gitlab_threads_carry_their_resolved_state_and_can_be_resolved() {
    let project = "/projects/group%2Fsub%2Fapp/merge_requests/2";
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let server = Server::start(vec![
        (
            leak(format!("GET {project}/discussions")),
            200,
            json!([
                { "id": "plain", "individual_note": true, "notes": [
                    { "author": { "username": "ada" }, "body": "Good", "created_at": "2026-01-01T00:00:00Z", "system": false, "resolvable": false } ] },
                { "id": "open", "individual_note": false, "notes": [
                    { "author": { "username": "bob" }, "body": "Why?", "created_at": "2026-01-02T00:00:00Z", "system": false, "resolvable": true, "resolved": false } ] },
                { "id": "done", "individual_note": false, "notes": [
                    { "author": { "username": "bob" }, "body": "Fixed?", "created_at": "2026-01-03T00:00:00Z", "system": false, "resolvable": true, "resolved": true } ] }
            ])
            .to_string(),
        ),
        (leak(format!("PUT {project}/discussions/open")), 200, "{}".to_string()),
    ]);
    let forge = GitLab::new(&server.base, "example.test", "t");
    let request = id(ForgeKind::GitLab, "group/sub/app", 2);
    let threads = forge.threads(&request).unwrap();
    let states: Vec<_> = threads
        .iter()
        .map(|t| t.resolution.as_ref().map(|r| r.resolved))
        .collect();
    assert_eq!(states, [None, Some(false), Some(true)]);

    forge.set_resolved(&request, &threads[1], true).unwrap();
    assert_eq!(
        server.last("PUT", "/discussions/open").body,
        json!({ "resolved": true })
    );
    assert!(forge.set_resolved(&request, &threads[0], true).is_err());
    assert!(
        forge.request_changes(&request, "x").is_err(),
        "not offered on GitLab"
    );
}

// ---- Bitbucket -------------------------------------------------------------

use base64::Engine as _;
use mergeline_forge::Bitbucket;

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn bb_user(nick: &str) -> Value {
    json!({
        "nickname": nick,
        "display_name": format!("{nick} display"),
        "uuid": format!("{{u-{nick}}}")
    })
}

fn bb_pull(number: u64, author: Value, participants: Vec<Value>) -> Value {
    json!({
        "id": number,
        "title": format!("Pull {number}"),
        "description": "The body.",
        "draft": number == 9,
        "state": "OPEN",
        "author": author,
        "participants": participants,
        "source": {
            "branch": { "name": "feature" },
            "commit": { "hash": "h1" },
            "repository": { "full_name": "acme/app" }
        },
        "destination": {
            "branch": { "name": "main" },
            "commit": { "hash": "b1" },
            "repository": { "full_name": "acme/app" }
        },
        "links": { "html": { "href": format!("https://example.test/acme/app/pull-requests/{number}") } },
        "updated_on": "2026-01-02T03:04:05.000000+00:00"
    })
}

fn bb_page(values: Vec<Value>) -> String {
    json!({ "values": values }).to_string()
}

fn bb_routes() -> Vec<(&'static str, u16, String)> {
    let participant = |user: Value, approved: bool, state: Option<&str>| json!({ "user": user, "role": "REVIEWER", "approved": approved, "state": state });
    let fields = "fields=%2Bvalues.participants%2C%2Bvalues.reviewers";
    vec![
        ("GET /user", 200, bb_user("me").to_string()),
        (
            "GET /workspaces?role=member&pagelen=100",
            200,
            bb_page(vec![json!({ "slug": "acme" })]),
        ),
        (
            leak(format!(
                "GET /workspaces/acme/pullrequests/%7Bu-me%7D?state=OPEN&{fields}&pagelen=100"
            )),
            200,
            bb_page(vec![bb_pull(8, bb_user("me"), vec![])]),
        ),
        (
            "GET /repositories/acme?role=member&pagelen=100",
            200,
            bb_page(vec![json!({ "slug": "app" })]),
        ),
        (
            leak(format!(
                "GET /repositories/acme/app/pullrequests?state=OPEN&q=reviewers.uuid%3D%22%7Bu-me%7D%22&{fields}&pagelen=100"
            )),
            200,
            bb_page(vec![
                bb_pull(
                    7,
                    bb_user("ada"),
                    vec![participant(bb_user("me"), true, None)],
                ),
                bb_pull(8, bb_user("me"), vec![]),
            ]),
        ),
        (
            "GET /repositories/acme/app/pullrequests/7?fields=%2Bparticipants%2C%2Breviewers",
            200,
            bb_pull(
                7,
                bb_user("ada"),
                vec![
                    participant(bb_user("me"), true, None),
                    participant(bb_user("bob"), false, Some("changes_requested")),
                ],
            )
            .to_string(),
        ),
        (
            "GET /repositories/acme/app/pullrequests/7",
            200,
            bb_pull(7, bb_user("ada"), vec![]).to_string(),
        ),
        (
            "GET /repositories/acme/app/pullrequests/7/commits?pagelen=100",
            200,
            bb_page(vec![
                json!({ "hash": "h1", "message": "Second\n\nbody", "date": "2026-01-03T00:00:00+00:00", "author": { "raw": "Ada <a@x>", "user": bb_user("ada") } }),
                json!({ "hash": "c1", "message": "First", "date": "2026-01-02T00:00:00+00:00", "author": null }),
            ]),
        ),
        (
            "GET /repositories/acme/app/pullrequests/7/statuses?pagelen=100",
            200,
            bb_page(vec![
                json!({ "state": "SUCCESSFUL" }),
                json!({ "state": "FAILED" }),
                json!({ "state": "INPROGRESS" }),
            ]),
        ),
        (
            "GET /repositories/acme/app/pullrequests/7/comments?sort=created_on&pagelen=100",
            200,
            bb_page(vec![
                json!({ "id": 50, "content": { "raw": "Ready?" }, "user": bb_user("ada"),
                        "created_on": "2026-01-02T00:00:00+00:00" }),
                json!({ "id": 51, "content": { "raw": "Rename?" }, "user": bb_user("bob"),
                        "created_on": "2026-01-03T00:00:00+00:00",
                        "inline": { "path": "src/a.rs", "to": 12 } }),
                json!({ "id": 52, "content": { "raw": "Done." }, "user": bb_user("ada"),
                        "created_on": "2026-01-04T00:00:00+00:00", "parent": { "id": 51 } }),
                json!({ "id": 53, "content": { "raw": "Fixed." }, "user": bb_user("me"),
                        "created_on": "2026-01-05T00:00:00+00:00",
                        "inline": { "path": "src/b.rs", "from": 3 },
                        "resolution": { "type": "comment_resolution" } }),
            ]),
        ),
        (
            "POST /repositories/acme/app/pullrequests/7/comments",
            200,
            "{}".to_string(),
        ),
        (
            "POST /repositories/acme/app/pullrequests/7/approve",
            200,
            "{}".to_string(),
        ),
        (
            "DELETE /repositories/acme/app/pullrequests/7/approve",
            204,
            "{}".to_string(),
        ),
        (
            "POST /repositories/acme/app/pullrequests/7/request-changes",
            200,
            "{}".to_string(),
        ),
        (
            "POST /repositories/acme/app/pullrequests/7/comments/51/resolve",
            200,
            "{}".to_string(),
        ),
        (
            "DELETE /repositories/acme/app/pullrequests/7/comments/53/resolve",
            204,
            "{}".to_string(),
        ),
    ]
}

#[test]
fn bitbucket_inbox_joins_authored_and_reviewing_once() {
    let server = Server::start(bb_routes());
    let forge = Bitbucket::new(&server.base, "example.test", "me@example.test", "secret");
    let inbox = forge.inbox().unwrap();
    let summary: Vec<_> = inbox
        .iter()
        .map(|r| (r.id.label(), r.created_by_me, r.reviewed_by_me, r.draft))
        .collect();
    assert_eq!(
        summary,
        [
            ("acme/app#8".to_string(), true, false, false),
            ("acme/app#7".to_string(), false, true, false),
        ],
        "authored and reviewing, each once even when both lists hold it"
    );
    // Basic auth of user:token goes with every call.
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("me@example.test:secret")
    );
    assert!(server.sent().iter().all(|s| s.authorization == expected));
    assert_eq!(
        server.sent().iter().filter(|s| s.target == "/user").count(),
        1,
        "the viewer is read once for the whole scan"
    );
}

#[test]
fn bitbucket_detail_reads_participants_checks_and_sorted_commits() {
    let server = Server::start(bb_routes());
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let detail = forge
        .detail(&id(ForgeKind::Bitbucket, "acme/app", 7))
        .unwrap();
    assert_eq!(
        (detail.source_branch.as_str(), detail.target_branch.as_str()),
        ("feature", "main")
    );
    assert_eq!(detail.body, "The body.");
    assert!(detail.approved_by_me);
    assert_eq!(detail.approvers, ["me"]);
    assert_eq!(detail.changes_requested_by, ["bob"]);
    assert_eq!(
        (
            detail.checks.passed,
            detail.checks.failed,
            detail.checks.pending
        ),
        (1, 1, 1)
    );
    let shas: Vec<_> = detail.commits.iter().map(|c| c.sha.as_str()).collect();
    assert_eq!(shas, ["c1", "h1"], "oldest first whatever the order sent");
    assert_eq!(detail.commits[1].author, "ada");
    assert_eq!(detail.commits[0].title, "First");
}

#[test]
fn bitbucket_threads_group_replies_and_resolution() {
    let server = Server::start(bb_routes());
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let threads = forge
        .threads(&id(ForgeKind::Bitbucket, "acme/app", 7))
        .unwrap();
    assert_eq!(threads.len(), 3);
    let inline = &threads[1];
    assert_eq!(inline.id, "51");
    assert_eq!(inline.comments.len(), 2, "the reply joins its root");
    assert_eq!(inline.comments[1].body, "Done.");
    assert_eq!(
        inline.anchor,
        Some(mergeline_core::review::Anchor {
            path: "src/a.rs".to_string(),
            line: 12,
            side: Side::New,
        })
    );
    assert_eq!(
        inline.resolution,
        Some(mergeline_core::review::Resolution {
            id: "51".to_string(),
            resolved: false,
        })
    );
    let resolved = &threads[2];
    assert_eq!(
        resolved.anchor.as_ref().map(|a| (a.line, a.side)),
        Some((3, Side::Old)),
        "a comment on a removed line anchors to the old side"
    );
    assert!(resolved.resolution.as_ref().unwrap().resolved);
    assert!(
        threads[0].resolution.is_none(),
        "a plain comment cannot be resolved"
    );
}

#[test]
fn bitbucket_writes_send_the_shapes_the_api_expects() {
    let server = Server::start(bb_routes());
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let request = id(ForgeKind::Bitbucket, "acme/app", 7);
    forge.comment(&request, "Looks good").unwrap();
    assert_eq!(
        server.last("POST", "/comments").body,
        json!({ "content": { "raw": "Looks good" } })
    );
    let detail = forge.detail(&request).unwrap();
    let target = LineTarget {
        old_path: "src/a.rs".into(),
        new_path: "src/a.rs".into(),
        old_line: None,
        new_line: Some(12),
    };
    forge.comment_on_line(&detail, &target, "Here").unwrap();
    assert_eq!(
        server.last("POST", "/comments").body,
        json!({ "content": { "raw": "Here" }, "inline": { "path": "src/a.rs", "to": 12 } })
    );
    let threads = forge.threads(&request).unwrap();
    forge.reply(&request, &threads[1], "Agreed").unwrap();
    assert_eq!(
        server.last("POST", "/comments").body,
        json!({ "content": { "raw": "Agreed" }, "parent": { "id": 51 } })
    );
    forge.set_resolved(&request, &threads[1], true).unwrap();
    assert_eq!(server.last("POST", "/comments/51/resolve").method, "POST");
    forge.set_resolved(&request, &threads[2], false).unwrap();
    assert_eq!(
        server.last("DELETE", "/comments/53/resolve").method,
        "DELETE"
    );
    forge.approve(&request).unwrap();
    assert_eq!(server.last("POST", "/approve").method, "POST");
    forge.revoke_approval(&request).unwrap();
    assert_eq!(server.last("DELETE", "/approve").method, "DELETE");
}

#[test]
fn bitbucket_request_changes_posts_the_words_then_the_status() {
    let server = Server::start(bb_routes());
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let request = id(ForgeKind::Bitbucket, "acme/app", 7);
    forge.request_changes(&request, "Needs work").unwrap();
    let sent = server.sent();
    let targets: Vec<_> = sent
        .iter()
        .map(|s| {
            (
                s.method.as_str(),
                s.target.split('?').next().unwrap().to_string(),
            )
        })
        .collect();
    let comment_at = targets
        .iter()
        .position(|(m, t)| *m == "POST" && t.ends_with("/comments"))
        .expect("the words are posted as a comment");
    let status_at = targets
        .iter()
        .position(|(m, t)| *m == "POST" && t.ends_with("/request-changes"))
        .expect("the status follows");
    assert!(comment_at < status_at);
}

#[test]
fn bitbucket_versions_skip_the_head() {
    let server = Server::start(bb_routes());
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let versions = forge
        .versions(&id(ForgeKind::Bitbucket, "acme/app", 7))
        .unwrap();
    let shas: Vec<_> = versions.iter().map(|v| v.sha.as_str()).collect();
    assert_eq!(shas, ["c1"], "the head h1 is not a version");
    assert!(versions[0].label.starts_with("After c1 "));
}

#[test]
fn bitbucket_errors_read_the_nested_message() {
    let mut routes = bb_routes();
    routes.push((
        "POST /repositories/acme/app/pullrequests/7/approve",
        403,
        json!({ "error": { "message": "You cannot approve your own pull request." } }).to_string(),
    ));
    let server = Server::start(routes);
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let err = forge
        .approve(&id(ForgeKind::Bitbucket, "acme/app", 7))
        .unwrap_err();
    assert_eq!(err.to_string(), "You cannot approve your own pull request.");
}

// ---- repository search (clone from server) --------------------------------

#[test]
fn github_repositories_filter_and_shape_the_list() {
    let mut routes = github_routes();
    routes.push((
        "GET /user/repos",
        200,
        json!([
            { "full_name": "me/app", "description": "The app.", "clone_url": "https://example.test/me/app.git",
              "html_url": "https://example.test/me/app", "updated_at": "2026-01-02T03:04:05Z", "private": true },
            { "full_name": "me/blog", "description": null, "clone_url": "https://example.test/me/blog.git",
              "html_url": "https://example.test/me/blog", "updated_at": "2026-01-01T00:00:00Z", "private": false },
        ])
        .to_string(),
    ));
    let server = Server::start(routes);
    let forge = GitHub::new(&server.base, "example.test", "t");
    let all = forge.repositories("").unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].full_name, "me/app");
    assert_eq!(all[0].description, "The app.");
    assert_eq!(all[0].clone_url, "https://example.test/me/app.git");
    assert!(all[0].private);
    assert!(!all[1].private);
    assert_eq!(all[1].description, "", "a missing description is empty");

    let filtered = forge.repositories("BLOG").unwrap();
    assert_eq!(filtered.len(), 1, "the filter is case-insensitive");
    assert_eq!(filtered[0].full_name, "me/blog");
    let none = forge.repositories("zzz").unwrap();
    assert!(none.is_empty());
}

#[test]
fn gitlab_repositories_ask_the_server_to_search() {
    let mut routes = gitlab_routes();
    routes.push((
        "GET /projects?membership=true&order_by=updated_at&simple=true&search=app&per_page=100&page=1",
        200,
        json!([
            { "path_with_namespace": "group/app", "description": "The app.",
              "http_url_to_repo": "https://example.test/group/app.git",
              "web_url": "https://example.test/group/app",
              "last_activity_at": "2026-01-02T03:04:05Z", "visibility": "private" },
            { "path_with_namespace": "group/site", "description": null,
              "http_url_to_repo": "https://example.test/group/site.git",
              "web_url": "https://example.test/group/site",
              "last_activity_at": "2026-01-01T00:00:00Z", "visibility": "public" },
        ])
        .to_string(),
    ));
    let server = Server::start(routes);
    let forge = GitLab::new(&server.base, "example.test", "t");
    let all = forge.repositories("app").unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].full_name, "group/app");
    assert_eq!(all[0].clone_url, "https://example.test/group/app.git");
    assert!(all[0].private);
    assert!(!all[1].private, "public visibility is not private");
}

#[test]
fn bitbucket_repositories_read_https_clone_links_per_workspace() {
    let server = Server::start(vec![
        (
            "GET /workspaces?role=member&pagelen=100",
            200,
            bb_page(vec![json!({ "slug": "acme" })]),
        ),
        (
            "GET /repositories/acme",
            200,
            bb_page(vec![
                json!({
                    "full_name": "acme/app", "description": "The app.", "is_private": true,
                    "updated_on": "2026-01-02T03:04:05.000000+00:00",
                    "links": {
                        "html": { "href": "https://example.test/acme/app" },
                        "clone": [
                            { "name": "ssh", "href": "git@example.test:acme/app.git" },
                            { "name": "https", "href": "https://me@example.test/acme/app.git" }
                        ]
                    }
                }),
                json!({
                    "full_name": "acme/lab", "description": "", "is_private": false,
                    "updated_on": "2026-01-01T00:00:00.000000+00:00",
                    "links": {
                        "html": { "href": "https://example.test/acme/lab" },
                        "clone": [ { "name": "ssh", "href": "git@example.test:acme/lab.git" } ]
                    }
                }),
            ]),
        ),
    ]);
    let forge = Bitbucket::new(&server.base, "example.test", "me", "t");
    let all = forge.repositories("").unwrap();
    assert_eq!(
        all.len(),
        1,
        "a repository without an https link is skipped"
    );
    assert_eq!(all[0].full_name, "acme/app");
    assert_eq!(all[0].clone_url, "https://me@example.test/acme/app.git");
    assert_eq!(all[0].web_url, "https://example.test/acme/app");
    assert!(all[0].private);

    // The clone authorization is the same basic auth the API calls use.
    assert_eq!(
        forge.clone_authorization(),
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("me:t")
        )
    );
}

#[test]
fn clone_authorization_headers_encode_each_forges_scheme() {
    let github = GitHub::new("http://unused", "h", "ghtoken");
    assert_eq!(
        github.clone_authorization(),
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("x-access-token:ghtoken")
        )
    );
    let gitlab = GitLab::new("http://unused", "h", "gltoken");
    assert_eq!(
        gitlab.clone_authorization(),
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("oauth2:gltoken")
        )
    );
}
