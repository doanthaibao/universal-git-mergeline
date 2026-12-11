#!/usr/bin/env python3
"""A stand-in for GitHub and GitLab, for scripts/e2e.sh.

Serves one pull request (acme/app#7) and one merge request (group/app!2) in
full, plus one more of each for the inbox, and remembers approvals and
comments so the app sees its own changes. GitHub lives under /gh, GitLab
under /gl. Usage: mock_forge.py PORT
"""
import json
import os
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, unquote, urlparse

SHA = "a" * 40
NOW = "2026-12-01T10:00:00Z"

GH_DIFF = """diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,4 @@
 fn main() {
+    let found = search("needle");
     run();
 }
"""

GH_COMPARE = """diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -2,2 +2,2 @@
-    let found = search("x");
+    let found = search("needle");
     run();
"""
FIRST = "1" * 40
OLD_HEAD = "d" * 40

state = {
    "gh_reviews": [],
    "gh_issue_comments": [
        {"id": 1, "user": {"login": "ada"}, "body": "Ready for review.", "created_at": NOW}
    ],
    "gh_review_comments": [
        {"id": 100, "user": {"login": "bob"}, "body": "Rename this?", "created_at": NOW,
         "path": "src/a.rs", "line": 2, "original_line": 2, "side": "RIGHT", "in_reply_to_id": None}
    ],
    "gh_resolved": False,
    "gl_approved": True,
    "gl_discussions": [
        {"id": "d1", "individual_note": True, "notes": [
            {"author": {"username": "bob"}, "body": "Please look.", "created_at": NOW, "system": False}]}
    ],
    "next_id": 200,
}


def next_id():
    state["next_id"] += 1
    return state["next_id"]


def gh_item(number, user, title, draft=False):
    return {"number": number, "title": title, "draft": draft, "user": {"login": user},
            "repository_url": "http://mock/repos/acme/app",
            "html_url": f"https://example.test/acme/app/pull/{number}", "updated_at": NOW}


def gh_reviewed():
    return any(r["user"]["login"] == "me" for r in state["gh_reviews"])


def gl_mr(iid, author, title):
    return {"iid": iid, "title": title, "draft": False, "author": {"username": author},
            "updated_at": NOW, "web_url": f"https://example.test/group/app/-/merge_requests/{iid}",
            "references": {"full": f"group/app!{iid}"}, "description": "Fixes the log line.",
            "source_branch": "fix-log", "target_branch": "main",
            "diff_refs": {"base_sha": "b" * 40, "head_sha": SHA, "start_sha": "c" * 40},
            "head_pipeline": {"status": "success"}}


def github(method, path, query, body, accept):
    pull = "/repos/acme/app/pulls/7"
    if path == "/user":
        return {"login": "me"}
    if path == "/search/issues":
        q = query.get("q", [""])[0]
        if "reviewed-by" in q:
            return {"items": [gh_item(7, "ada", "Add search")] if gh_reviewed() else []}
        if "review-requested" in q:
            asked = [gh_item(7, "ada", "Add search")]
            # The end-to-end check creates this file to make a new request arrive.
            if os.path.exists(os.environ.get("MOCK_TRIGGER", "")):
                asked.append(gh_item(11, "cy", "Needs your eyes"))
            return {"items": asked}
        return {"items": [gh_item(7, "ada", "Add search"), gh_item(8, "me", "My draft", True)]}
    if path == pull and method == "GET":
        if "diff" in accept:
            return GH_DIFF
        return {**gh_item(7, "ada", "Add search"), "body": "Adds a **search** helper.\n\n- [docs](https://example.test/docs)\n- <img src=x onerror=\"document.title='pwned'\">\n- [bad](javascript:document.title='pwned')",
                "head": {"ref": "search", "sha": SHA}, "base": {"ref": "main", "sha": "b" * 40}}
    if path == pull + "/commits":
        return [{"sha": FIRST, "commit": {"message": "Start search", "author": {"name": "Ada", "date": NOW}},
                 "author": {"login": "ada"}},
                {"sha": SHA, "commit": {"message": "Add search", "author": {"name": "Ada", "date": NOW}},
                 "author": {"login": "ada"}}]
    if path == f"/repos/acme/app/compare/{FIRST}...{SHA}":
        return GH_COMPARE
    if path == "/graphql" and method == "POST":
        if "unresolveReviewThread" in body["query"]:
            state["gh_resolved"] = False
        elif "resolveReviewThread" in body["query"]:
            state["gh_resolved"] = True
        return {"data": {"repository": {"pullRequest": {"reviewThreads": {"nodes": [
            {"id": "T_100", "isResolved": state["gh_resolved"],
             "comments": {"nodes": [{"databaseId": 100}]}}]}}}}}
    if path == pull + "/reviews":
        if method == "POST":
            asked = body.get("event") == "REQUEST_CHANGES"
            state["gh_reviews"].append({"id": next_id(), "user": {"login": "me"},
                                        "state": "CHANGES_REQUESTED" if asked else "APPROVED",
                                        "body": body.get("body", ""), "submitted_at": NOW})
            return {}
        return state["gh_reviews"]
    if method == "PUT" and path.startswith(pull + "/reviews/") and path.endswith("/dismissals"):
        review = int(path.split("/")[-2])
        for entry in state["gh_reviews"]:
            if entry["id"] == review:
                entry["state"] = "DISMISSED"
        return {}
    if path == f"/repos/acme/app/commits/{SHA}/check-runs":
        return {"check_runs": [{"status": "completed", "conclusion": "success"},
                               {"status": "completed", "conclusion": "failure"}]}
    if path == f"/repos/acme/app/commits/{SHA}/status":
        return {"statuses": []}
    if path == "/repos/acme/app/issues/7/comments":
        if method == "POST" and body["body"] == "refuse this":
            # The shape GitHub sends for a refused action: a bare status
            # phrase, with the reason in a separate list.
            return (422, {"message": "Unprocessable Entity", "errors": ["body is too long"]})
        if method == "POST":
            state["gh_issue_comments"].append({"id": next_id(), "user": {"login": "me"},
                                               "body": body["body"], "created_at": NOW})
            return {}
        return state["gh_issue_comments"]
    if path == pull + "/comments":
        if method == "POST":
            state["gh_review_comments"].append(
                {"id": next_id(), "user": {"login": "me"}, "body": body["body"], "created_at": NOW,
                 "path": body["path"], "line": body["line"], "original_line": body["line"],
                 "side": body["side"], "in_reply_to_id": None})
            return {}
        return state["gh_review_comments"]
    if method == "POST" and path.startswith(pull + "/comments/") and path.endswith("/replies"):
        root = int(path.split("/")[-2])
        first = next(c for c in state["gh_review_comments"] if c["id"] == root)
        state["gh_review_comments"].append({**first, "id": next_id(), "user": {"login": "me"},
                                            "body": body["body"], "in_reply_to_id": root})
        return {}
    return None


def gitlab(method, path, query, body):
    mr = "/projects/group%2Fapp/merge_requests/2"
    if path == "/user":
        return {"username": "me"}
    if path == "/merge_requests":
        if int(query.get("page", ["1"])[0]) > 1:
            return []
        if "author_username" in query:
            return [gl_mr(3, "me", "My change")]
        if "reviewer_username" in query:
            return [gl_mr(2, "bob", "Fix the log line")]
        if "approved_by_usernames[]" in query:
            return [gl_mr(2, "bob", "Fix the log line")] if state["gl_approved"] else []
        return []
    if path == mr:
        return gl_mr(2, "bob", "Fix the log line")
    if path == mr + "/approvals":
        people = [{"user": {"username": "me"}}] if state["gl_approved"] else []
        return {"user_has_approved": state["gl_approved"], "approved_by": people}
    if path == mr + "/approve":
        state["gl_approved"] = True
        return {}
    if path == mr + "/unapprove":
        state["gl_approved"] = False
        return {}
    if path == mr + "/versions":
        return [{"id": 2, "head_commit_sha": SHA, "created_at": NOW},
                {"id": 1, "head_commit_sha": OLD_HEAD, "created_at": NOW}]
    if path == "/projects/group%2Fapp/repository/compare":
        if query.get("from") == [OLD_HEAD] and query.get("to") == [SHA] and query.get("straight") == ["true"]:
            return {"diffs": [{"old_path": "main.go", "new_path": "main.go",
                               "diff": "@@ -2 +2 @@\n-// newer log\n+// new log\n",
                               "new_file": False, "renamed_file": False, "deleted_file": False}]}
        return None
    if path == mr + "/commits":
        return [{"id": SHA, "title": "Fix the log line", "author_name": "Bob"}]
    if path == mr + "/diffs":
        return [{"old_path": "main.go", "new_path": "main.go",
                 "diff": "@@ -1,3 +1,3 @@\n package main\n-// old log\n+// new log\n func main() {}\n",
                 "new_file": False, "renamed_file": False, "deleted_file": False}]
    if path == mr + "/notes" and method == "POST":
        state["gl_discussions"].append({"id": f"d{next_id()}", "individual_note": True, "notes": [
            {"author": {"username": "me"}, "body": body["body"], "created_at": NOW, "system": False}]})
        return {}
    if path == mr + "/discussions":
        if method == "POST":
            state["gl_discussions"].append({"id": f"d{next_id()}", "individual_note": False, "notes": [
                {"author": {"username": "me"}, "body": body["body"], "created_at": NOW,
                 "system": False, "position": body["position"],
                 "resolvable": True, "resolved": False}]})
            return {}
        return state["gl_discussions"]
    if method == "PUT" and path.startswith(mr + "/discussions/"):
        wanted = path.split("/")[-1]
        thread = next(d for d in state["gl_discussions"] if d["id"] == wanted)
        for note in thread["notes"]:
            note["resolved"] = body["resolved"]
        return {}
    if method == "POST" and path.startswith(mr + "/discussions/") and path.endswith("/notes"):
        wanted = path.split("/")[-2]
        thread = next(d for d in state["gl_discussions"] if d["id"] == wanted)
        thread["notes"].append({"author": {"username": "me"}, "body": body["body"],
                                "created_at": NOW, "system": False})
        return {}
    return None


class Handler(BaseHTTPRequestHandler):
    def answer(self):
        parsed = urlparse(self.path)
        query = {unquote(k): v for k, v in parse_qs(parsed.query).items()}
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        body = json.loads(raw) if raw else {}
        if parsed.path == "/gh/repos/doanthaibao/universal-git-mergeline/releases/latest":
            # The update check signs in to nothing.
            result, status = {
                "tag_name": "v99.0.0", "body": "- A newer version, for the test.",
                "html_url": "https://example.test/releases/v99.0.0",
                "assets": [{"name": "notes.txt", "browser_download_url": "https://example.test/notes.txt"},
                           {"name": "Universal-Git-Mergeline-99.0.0-universal.dmg",
                            "browser_download_url": "https://example.test/app.dmg"}],
            }, 200
        elif self.headers.get("Authorization") != "Bearer mock-token":
            result, status = {"message": "Bad credentials"}, 401
        elif parsed.path.startswith("/gh/"):
            result = github(self.command, parsed.path[3:], query, body, self.headers.get("Accept", ""))
            status = 200
        elif parsed.path.startswith("/gl/"):
            result, status = gitlab(self.command, parsed.path[3:], query, body), 200
        else:
            result, status = None, 200
        if result is None:
            result, status = {"message": "Not Found"}, 404
        elif isinstance(result, tuple):
            status, result = result
        data = (result if isinstance(result, str) else json.dumps(result)).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_PUT = answer

    def log_message(self, *args):
        pass


if __name__ == "__main__":
    HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
