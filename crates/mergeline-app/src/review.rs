//! The review screen: the inbox of open requests across forges, and the
//! request that is open.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use dioxus::prelude::*;
use mergeline_core::review::{Checks, Request, RequestDetail, Side, Thread};
use mergeline_view::time::ago;

use crate::diff_view::DiffView;
use crate::platform;
use crate::review_state::{
    AuthorFilter, Pane, ReviewFilter, ReviewState, filtered, line_target, reviewed_word,
    thread_rows,
};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// "2 passed, 1 failed, 1 running", naming only what there is.
fn checks_text(checks: Checks) -> String {
    let parts: Vec<String> = [
        (checks.passed, "passed"),
        (checks.failed, "failed"),
        (checks.pending, "running"),
    ]
    .iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, word)| format!("{count} {word}"))
    .collect();
    if parts.is_empty() {
        "No checks".to_string()
    } else {
        parts.join(", ")
    }
}

#[component]
pub fn ReviewScreen() -> Element {
    let mut state = use_context::<ReviewState>();
    let review_filter = *state.review_filter.read();
    let author_filter = *state.author_filter.read();
    let loading = *state.loading.read();
    let selected = state.selected.read().clone();

    rsx! {
        header { class: "toolbar",
            button {
                class: "tool",
                "data-testid": "review-back",
                title: "Back to the repository (Esc)",
                onclick: move |_| state.hide(),
                span { class: "tool-label", "Back to" }
                span { class: "tool-value", "Repository" }
            }
            h1 { class: "screen-title", "Reviews" }
            label { class: "filter",
                span { "Review state" }
                select {
                    "data-testid": "filter-review",
                    onchange: move |e| {
                        state.review_filter.set(match e.value().as_str() {
                            "reviewed" => ReviewFilter::Reviewed,
                            "waiting" => ReviewFilter::NotReviewed,
                            _ => ReviewFilter::Any,
                        });
                    },
                    option { value: "any", selected: review_filter == ReviewFilter::Any, "Any review state" }
                    option { value: "reviewed", selected: review_filter == ReviewFilter::Reviewed, "Reviewed or approved by me" }
                    option { value: "waiting", selected: review_filter == ReviewFilter::NotReviewed, "Not reviewed by me yet" }
                }
            }
            label { class: "filter",
                span { "Author" }
                select {
                    "data-testid": "filter-author",
                    onchange: move |e| {
                        state.author_filter.set(match e.value().as_str() {
                            "mine" => AuthorFilter::Mine,
                            "others" => AuthorFilter::Others,
                            _ => AuthorFilter::Any,
                        });
                    },
                    option { value: "any", selected: author_filter == AuthorFilter::Any, "Any author" }
                    option { value: "mine", selected: author_filter == AuthorFilter::Mine, "Created by me" }
                    option { value: "others", selected: author_filter == AuthorFilter::Others, "Created by others" }
                }
            }
            div { class: "spacer" }
            button {
                class: "action quiet",
                "data-testid": "review-refresh",
                disabled: loading,
                onclick: move |_| async move { state.refresh().await },
                if loading { "Loading…" } else { "Refresh" }
            }
            crate::toolbar::SettingsButton {}
        }
        ReviewNotice {}
        div { class: "reviews",
            Inbox {}
            section { class: "request", aria_label: "Request",
                if selected.is_some() {
                    RequestView {}
                } else {
                    p { class: "empty", "Select a request to review it." }
                }
            }
        }
    }
}

#[component]
fn ReviewNotice() -> Element {
    let mut state = use_context::<ReviewState>();
    let notice = state.notice.read().clone();
    rsx! {
        div { class: "notice-bar", role: "status", aria_live: "polite", "data-testid": "review-notice",
            if let Some(notice) = notice {
                span { class: if notice.error { "notice error" } else { "notice" },
                    if notice.error {
                        b { "Problem: " }
                    }
                    "{notice.text}"
                }
                button {
                    class: "dismiss",
                    aria_label: "Dismiss message",
                    onclick: move |_| state.notice.set(None),
                    "Dismiss"
                }
            }
        }
    }
}

#[component]
fn Inbox() -> Element {
    let state = use_context::<ReviewState>();
    let all = state.requests.read().clone();
    let shown = filtered(
        &all,
        *state.review_filter.read(),
        *state.author_filter.read(),
    );
    let selected = state.selected.read().clone();
    let accounts = state.accounts.read().clone();
    let loading = *state.loading.read();
    let ids: Vec<_> = shown.iter().map(|r| r.id.clone()).collect();

    rsx! {
        aside { class: "inbox",
            div {
                class: "inbox-list",
                tabindex: "0",
                role: "listbox",
                aria_label: "Open requests",
                "data-testid": "inbox",
                onkeydown: move |e| {
                    let step: isize = match e.key() {
                        Key::ArrowDown => 1,
                        Key::ArrowUp => -1,
                        _ => return,
                    };
                    e.prevent_default();
                    let position = state
                        .selected
                        .peek()
                        .as_ref()
                        .and_then(|id| ids.iter().position(|other| other == id));
                    let target = match position {
                        Some(index) => index.checked_add_signed(step),
                        None => Some(0),
                    };
                    if let Some(id) = target.and_then(|index| ids.get(index)) {
                        spawn(state.select(id.clone()));
                    }
                },
                if shown.is_empty() {
                    p { class: "hint",
                        if loading {
                            "Loading requests…"
                        } else if all.is_empty() {
                            "No open requests involve you."
                        } else {
                            "No request matches these filters."
                        }
                    }
                }
                for request in shown {
                    RequestRow {
                        key: "{request.id.label()}",
                        is_selected: selected.as_ref() == Some(&request.id),
                        request,
                    }
                }
            }
            footer { class: "accounts", aria_label: "Accounts",
                for status in accounts {
                    p {
                        key: "{status.account.host}",
                        class: if status.outcome.is_err() { "account error" } else { "account" },
                        "data-testid": "account",
                        b { "{status.account.kind.name()}" }
                        match &status.outcome {
                            Ok((viewer, count)) => format!(" · {viewer} · {count} open"),
                            Err(problem) => format!(" · {problem}"),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn RequestRow(request: Request, is_selected: bool) -> Element {
    let state = use_context::<ReviewState>();
    let id = request.id.clone();
    let meta = format!(
        "{} · {} · {}",
        request.id.label(),
        request.author,
        ago(now(), request.updated)
    );
    rsx! {
        div {
            class: if is_selected { "request-row selected" } else { "request-row" },
            role: "option",
            aria_selected: "{is_selected}",
            "data-testid": "request-row",
            "data-id": "{request.id.label()}",
            onclick: move |_| {
                let id = id.clone();
                async move { state.select(id).await }
            },
            div { class: "request-title", "{request.title}" }
            div { class: "request-meta", "{meta}" }
            div { class: "request-tags",
                span { class: "tag quiet", "{request.id.kind.name()}" }
                if request.draft {
                    span { class: "tag quiet", "Draft" }
                }
                if request.created_by_me {
                    span { class: "tag quiet", "Mine" }
                }
                if request.reviewed_by_me {
                    span { class: "tag", "data-testid": "reviewed-tag", "{reviewed_word(request.id.kind)}" }
                }
            }
        }
    }
}

#[component]
fn RequestView() -> Element {
    let mut state = use_context::<ReviewState>();
    let Some(detail) = state.detail.read().clone() else {
        return rsx! {
            p { class: "empty", "Loading…" }
        };
    };
    let pane = *state.pane.read();
    let sending = *state.sending.read();
    let request = detail.request.clone();
    let files = state.diff.read().as_ref().map(|diff| diff.files.len());
    let url = request.url.clone();
    let meta = format!(
        "{} · {} wants to merge {} into {} · updated {}",
        request.id.label(),
        request.author,
        detail.source_branch,
        detail.target_branch,
        ago(now(), request.updated)
    );
    let approvers = if detail.approvers.is_empty() {
        "No approvals yet".to_string()
    } else {
        format!("Approved by {}", detail.approvers.join(", "))
    };

    rsx! {
        header { class: "request-head",
            h2 { "data-testid": "request-title",
                if request.draft {
                    span { class: "tag quiet", "Draft" }
                }
                "{request.title}"
            }
            p { class: "request-meta", "{meta}" }
            p { class: "request-meta",
                span { "data-testid": "checks", "Checks: {checks_text(detail.checks)}" }
                " · "
                span { "data-testid": "approvers", "{approvers}" }
            }
            div { class: "request-actions",
                button {
                    class: if detail.approved_by_me { "action" } else { "action primary" },
                    "data-testid": "approve",
                    disabled: sending,
                    onclick: move |_| async move { state.toggle_approval().await },
                    if detail.approved_by_me { "Revoke my approval" } else { "Approve" }
                }
                button {
                    class: "action",
                    "data-testid": "open-browser",
                    onclick: move |_| platform::open_url(&url),
                    "Open on {request.id.kind.name()}"
                }
                nav { class: "tabs", role: "tablist", aria_label: "Request views",
                    button {
                        class: "tab",
                        role: "tab",
                        "data-testid": "pane-conversation",
                        aria_selected: "{pane == Pane::Conversation}",
                        onclick: move |_| state.pane.set(Pane::Conversation),
                        "Conversation"
                    }
                    button {
                        class: "tab",
                        role: "tab",
                        "data-testid": "pane-files",
                        aria_selected: "{pane == Pane::Files}",
                        onclick: move |_| state.pane.set(Pane::Files),
                        "Files"
                        if let Some(count) = files {
                            span { class: "count", "{count}" }
                        }
                    }
                }
            }
        }
        match pane {
            Pane::Conversation => rsx! { Conversation { detail: detail.clone() } },
            Pane::Files => rsx! { Files {} },
        }
    }
}

#[component]
fn Conversation(detail: RequestDetail) -> Element {
    let state = use_context::<ReviewState>();
    let threads = state.threads.read().clone();
    rsx! {
        div { class: "conversation", "data-testid": "conversation",
            section { class: "card",
                h3 { "Description" }
                if detail.body.trim().is_empty() {
                    p { class: "hint", "No description." }
                } else {
                    pre { class: "prose", "{detail.body}" }
                }
            }
            section { class: "card",
                h3 { "Commits" span { class: "count", "{detail.commits.len()}" } }
                for commit in detail.commits.iter() {
                    p { key: "{commit.sha}", class: "commit-line",
                        span { class: "oid", {commit.sha.chars().take(7).collect::<String>()} }
                        " {commit.title} "
                        span { class: "request-meta", "{commit.author}" }
                    }
                }
            }
            section { class: "card",
                h3 { "Comments" span { class: "count", "{threads.len()}" } }
                if threads.is_empty() {
                    p { class: "hint", "No comments yet." }
                }
                for thread in threads {
                    ThreadView { key: "{thread.id}", thread }
                }
            }
            CommentForm { label: "Comment on this request", testid: "comment", to: SendTo::Request }
        }
    }
}

/// One thread: where it is attached, its comments, and a reply box when the
/// forge allows a reply.
#[component]
fn ThreadView(thread: Thread) -> Element {
    let place = thread.anchor.as_ref().map(|anchor| {
        let side = if anchor.side == Side::Old {
            " (old side)"
        } else {
            ""
        };
        format!("{}:{}{side}", anchor.path, anchor.line)
    });
    rsx! {
        article { class: "thread", "data-testid": "thread",
            if let Some(place) = place {
                p { class: "thread-place", "{place}" }
            }
            for (index, comment) in thread.comments.iter().enumerate() {
                div { key: "{index}", class: "comment",
                    p { class: "comment-by",
                        b { "{comment.author}" }
                        " · {ago(now(), comment.created)}"
                    }
                    pre { class: "prose", "{comment.body}" }
                }
            }
            if thread.can_reply {
                CommentForm {
                    label: "Reply",
                    testid: "reply",
                    compact: true,
                    to: SendTo::Thread(Box::new(thread.clone())),
                }
            }
        }
    }
}

/// Where a comment form sends its text.
#[derive(Clone, PartialEq)]
enum SendTo {
    /// The request as a whole.
    Request,
    /// The diff line under the cursor.
    Line,
    /// A reply in this thread.
    Thread(Box<Thread>),
}

/// A text box and a send button. The text is cleared once the forge has
/// accepted it, and kept if it has not.
#[component]
fn CommentForm(
    label: &'static str,
    testid: &'static str,
    #[props(default)] compact: bool,
    to: SendTo,
) -> Element {
    let state = use_context::<ReviewState>();
    let mut text = use_signal(String::new);
    let sending = *state.sending.read();
    let empty = text.read().trim().is_empty();
    let to = use_signal(|| to.clone());
    let submit = move || async move {
        let body = text.peek().trim().to_string();
        if body.is_empty() {
            return;
        }
        let target = to.peek().clone();
        let sent = match target {
            SendTo::Request => state.comment(body).await,
            SendTo::Line => state.comment_on_line(body).await,
            SendTo::Thread(thread) => state.reply(*thread, body).await,
        };
        if sent {
            text.set(String::new());
        }
    };
    rsx! {
        form {
            class: if compact { "comment-form compact" } else { "comment-form" },
            onsubmit: move |e| async move {
                e.prevent_default();
                submit().await;
            },
            textarea {
                "data-testid": "{testid}-box",
                aria_label: label,
                placeholder: label,
                rows: if compact { "2" } else { "3" },
                value: "{text}",
                oninput: move |e| text.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Enter && e.modifiers().meta() {
                        e.prevent_default();
                        spawn(submit());
                    }
                },
            }
            button {
                class: "action",
                r#type: "submit",
                "data-testid": "{testid}-send",
                disabled: empty || sending,
                title: "Send (⌘↩)",
                if sending { "Sending…" } else { "Send" }
            }
        }
    }
}

#[component]
fn Files() -> Element {
    let mut state = use_context::<ReviewState>();
    let Some(diff) = state.diff.read().clone() else {
        return rsx! {
            p { class: "empty", "Loading the diff…" }
        };
    };
    if diff.model.rows.is_empty() {
        return rsx! {
            p { class: "empty", "This request changes no files." }
        };
    }
    let threads = state.threads.read().clone();
    let by_row = thread_rows(&diff, &threads);
    let marks: Rc<HashMap<usize, usize>> = Rc::new(
        by_row
            .iter()
            .map(|(row, found)| {
                let comments = found
                    .iter()
                    .map(|index| threads[*index].comments.len())
                    .sum();
                (*row, comments)
            })
            .collect(),
    );
    let request_label = state
        .selected
        .read()
        .as_ref()
        .map(|id| id.label())
        .unwrap_or_default();
    let row = *state.cursor_row.read();
    let target = line_target(&diff, row);
    let here: Vec<Thread> = by_row
        .get(&row)
        .map(|found| found.iter().map(|index| threads[*index].clone()).collect())
        .unwrap_or_default();

    rsx! {
        div { class: "files-pane",
            // Keyed, so each request's diff starts at the top.
            for view in [request_label] {
                DiffView {
                    key: "{view}",
                    model: diff.model.clone(),
                    marks: marks.clone(),
                    on_cursor: move |row| state.cursor_row.set(row),
                    on_comment: move |row| {
                        state.cursor_row.set(row);
                        document::eval(
                            "document.querySelector('[data-testid=line-comment-box]')?.focus();",
                        );
                    },
                }
            }
            section { class: "line-panel", aria_label: "Comments on the selected line", "data-testid": "line-panel",
                match target.as_ref().and_then(|target| target.anchor()) {
                    Some(anchor) => rsx! {
                        p { class: "thread-place", "data-testid": "line-place",
                            "{anchor.path}:{anchor.line}"
                            if anchor.side == Side::Old {
                                " (old side)"
                            }
                        }
                        for thread in here {
                            ThreadView { key: "{thread.id}", thread }
                        }
                        CommentForm {
                            label: "Comment on this line",
                            testid: "line-comment",
                            compact: true,
                            to: SendTo::Line,
                        }
                    },
                    None => rsx! {
                        p { class: "hint", "Select a line to read or add comments. Press c to write one." }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_name_only_what_there_is() {
        let checks = |passed, failed, pending| Checks {
            passed,
            failed,
            pending,
        };
        assert_eq!(checks_text(checks(0, 0, 0)), "No checks");
        assert_eq!(checks_text(checks(2, 0, 0)), "2 passed");
        assert_eq!(
            checks_text(checks(2, 1, 3)),
            "2 passed, 1 failed, 3 running"
        );
    }
}
