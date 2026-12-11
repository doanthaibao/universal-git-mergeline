//! The review screen: the inbox of open requests across forges, and the
//! request that is open.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use dioxus::prelude::*;
use mergeline_core::review::{Checks, Request, RequestDetail, Side, Thread};
use mergeline_view::time::ago;

use crate::diff_view::{DiffView, ROW_HEIGHT, scroll_to};
use crate::platform;
use crate::review_state::{
    AuthorFilter, Pane, ReviewFilter, ReviewState, file_at, filtered, line_target, reviewed_word,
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
            crate::toolbar::GuideButton {}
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
                        key: "{request.id.host}/{request.id.label()}",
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
                        if !matches!(status.account.host.as_str(), "github.com" | "gitlab.com") {
                            " ({status.account.host})"
                        }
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
                    span { class: "tag approved", "data-testid": "reviewed-tag", "{reviewed_word(request.id.kind)}" }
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
    // GitHub never accepts an approval from the author, so it is not offered.
    let own_on_github = request.id.kind == mergeline_core::review::ForgeKind::GitHub
        && request.created_by_me
        && !detail.approved_by_me;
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
                span {
                    class: if detail.approvers.is_empty() { "" } else { "approved-text" },
                    "data-testid": "approvers",
                    "{approvers}"
                }
                if !detail.changes_requested_by.is_empty() {
                    " · "
                    span { class: "changes-text", "data-testid": "changes-requested",
                        "Changes requested by {detail.changes_requested_by.join(\", \")}"
                    }
                }
            }
            div { class: "request-actions",
                button {
                    class: if detail.approved_by_me { "action" } else { "action primary" },
                    "data-testid": "approve",
                    disabled: sending || own_on_github,
                    title: if own_on_github { "GitHub does not let you approve your own pull request." } else { "" },
                    onclick: move |_| async move { state.toggle_approval().await },
                    if detail.approved_by_me { "Revoke my approval" } else { "Approve" }
                }
                button {
                    class: "action",
                    "data-testid": "open-browser",
                    onclick: move |_| platform::open_url(&url),
                    "Open on {request.id.kind.name()}"
                }
                if own_on_github {
                    span { class: "request-meta", "data-testid": "own-note",
                        "This is your pull request, so GitHub will not take your approval."
                    }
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
                    Prose { text: detail.body.clone() }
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

/// A description or comment, written in Markdown by someone on the forge.
/// The renderer shows raw HTML as text, keeps only web and mail links, and
/// loads no images, so the result is safe to place in the page.
#[component]
fn Prose(text: String) -> Element {
    let html = use_memo(use_reactive!(|text| mergeline_view::markdown::to_html(
        &text
    )));
    rsx! {
        div { class: "prose md", "data-testid": "prose", dangerous_inner_html: "{html}" }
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
    let state = use_context::<ReviewState>();
    let sending = *state.sending.read();
    let resolved = thread
        .resolution
        .as_ref()
        .map(|resolution| resolution.resolved);
    let for_toggle = thread.clone();
    rsx! {
        article {
            class: if resolved == Some(true) { "thread resolved" } else { "thread" },
            "data-testid": "thread",
            div { class: "thread-head",
                if let Some(place) = place {
                    span { class: "thread-place", "{place}" }
                }
                if resolved == Some(true) {
                    span { class: "tag approved", "data-testid": "resolved-tag", "Resolved" }
                }
                if let Some(resolved) = resolved {
                    button {
                        class: "mini",
                        "data-testid": "resolve-thread",
                        disabled: sending,
                        onclick: move |_| {
                            let thread = for_toggle.clone();
                            async move { state.set_resolved(thread, !resolved).await }
                        },
                        if resolved { "Reopen thread" } else { "Resolve thread" }
                    }
                }
            }
            for (index, comment) in thread.comments.iter().enumerate() {
                div { key: "{index}", class: "comment",
                    p { class: "comment-by",
                        b { "{comment.author}" }
                        " · {ago(now(), comment.created)}"
                    }
                    Prose { text: comment.body.clone() }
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
    // Asking for changes is a review of the whole request, where the forge
    // takes one, and never on a request the user wrote.
    let can_ask = *to.read() == SendTo::Request
        && state.detail.read().as_ref().is_some_and(|detail| {
            detail.request.id.kind.has_change_requests() && !detail.request.created_by_me
        });
    let ask = move || async move {
        let body = text.peek().trim().to_string();
        if !body.is_empty() && state.request_changes(body).await {
            text.set(String::new());
        }
    };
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
            if can_ask {
                button {
                    class: "action",
                    r#type: "button",
                    "data-testid": "{testid}-changes",
                    disabled: empty || sending,
                    title: "Send this text as a review that asks for changes",
                    onclick: move |_| async move { ask().await },
                    "Request changes"
                }
            }
        }
    }
}

/// The bar above a request's diff: which comparison is shown, and how many
/// files have been marked viewed.
#[component]
fn FilesBar(total: usize, viewed: usize) -> Element {
    let state = use_context::<ReviewState>();
    let versions = state.versions.read().clone();
    let no_versions = versions.is_empty();
    let since = state
        .since
        .read()
        .as_ref()
        .map(|version| version.sha.clone());
    rsx! {
        div { class: "files-bar",
            label { class: "filter",
                span { "Showing" }
                select {
                    "data-testid": "showing",
                    disabled: no_versions,
                    onchange: move |e| {
                        let sha = Some(e.value()).filter(|value| !value.is_empty());
                        // From the app's root: this bar is redrawn while the diff
                        // reloads, and a task dies with the component that began it.
                        dioxus::core::spawn_forever(state.compare_since(sha));
                    },
                    option { value: "", selected: since.is_none(), "All changes" }
                    for version in versions {
                        option {
                            key: "{version.sha}",
                            value: "{version.sha}",
                            selected: since.as_ref() == Some(&version.sha),
                            {format!("Changes since {} ({})", version.label, ago(now(), version.created))}
                        }
                    }
                }
            }
            div { class: "spacer" }
            if since.is_none() {
                span { class: "request-meta", "data-testid": "viewed-count", "{viewed} / {total} files viewed" }
            } else {
                span { class: "request-meta", "data-testid": "viewed-count",
                    "Comparing with an earlier version. Comments and viewed marks are on All changes."
                }
            }
        }
    }
}

#[component]
fn Files() -> Element {
    let mut state = use_context::<ReviewState>();
    let comparing = state.since.read().is_some();
    let viewed_paths = state.viewed_paths();
    let Some(diff) = state.diff.read().clone() else {
        return rsx! {
            div { class: "files-pane",
                FilesBar { total: 0, viewed: 0 }
                p { class: "empty", "Loading the diff…" }
            }
        };
    };
    if diff.model.rows.is_empty() {
        return rsx! {
            div { class: "files-pane",
                FilesBar { total: 0, viewed: 0 }
                p { class: "empty",
                    if comparing { "Nothing changed since that version." } else { "This request changes no files." }
                }
            }
        };
    }
    // While comparing, line numbers belong to another diff, so threads and
    // the comment box are left out.
    let threads = if comparing {
        Vec::new()
    } else {
        state.threads.read().clone()
    };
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
    let files: Vec<(usize, String, bool)> = diff
        .files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let path = file.display_path().to_string();
            let seen = viewed_paths.contains(&path);
            (index, path, seen)
        })
        .collect();
    let viewed_rows: Rc<HashSet<usize>> = Rc::new(
        files
            .iter()
            .filter(|(_, _, seen)| *seen)
            .filter_map(|(index, _, _)| diff.model.file_rows.get(*index).copied())
            .collect(),
    );
    let request_label = state
        .selected
        .read()
        .as_ref()
        .map(|id| id.label())
        .unwrap_or_default();
    let view_key = format!(
        "{request_label}|{:?}",
        state.since.read().as_ref().map(|v| &v.sha)
    );
    let row = *state.cursor_row.read();
    let target = line_target(&diff, row);
    let here: Vec<Thread> = by_row
        .get(&row)
        .map(|found| found.iter().map(|index| threads[*index].clone()).collect())
        .unwrap_or_default();
    let for_keys = diff.clone();
    let file_rows = diff.model.file_rows.clone();

    rsx! {
        div { class: "files-pane",
            FilesBar { total: files.len(), viewed: viewed_rows.len() }
            div { class: "files-body",
                nav { class: "file-index", aria_label: "Files in this request",
                    for (index, path, seen) in files {
                        div { key: "{path}", class: "file-entry", "data-testid": "file-entry", "data-path": "{path}",
                            if !comparing {
                                input {
                                    r#type: "checkbox",
                                    "data-testid": "viewed-box",
                                    aria_label: "Viewed: {path}",
                                    checked: seen,
                                    onchange: move |_| state.toggle_viewed(index),
                                }
                            }
                            button {
                                class: if seen { "file-jump seen" } else { "file-jump" },
                                title: "{path}",
                                onclick: {
                                    let row = file_rows.get(index).copied().unwrap_or(0);
                                    move |_| scroll_to(row as f64 * ROW_HEIGHT)
                                },
                                "{path}"
                            }
                        }
                    }
                }
                // Keyed, so each request's or comparison's diff starts at the top.
                for view in [view_key] {
                    DiffView {
                        key: "{view}",
                        model: diff.model.clone(),
                        marks: marks.clone(),
                        viewed: viewed_rows.clone(),
                        on_cursor: move |row| state.cursor_row.set(row),
                        on_comment: move |row| {
                            state.cursor_row.set(row);
                            document::eval(
                                "document.querySelector('[data-testid=line-comment-box]')?.focus();",
                            );
                        },
                        on_viewed: {
                            let diff = for_keys.clone();
                            move |row| {
                                if let Some(index) = file_at(&diff, row) {
                                    state.toggle_viewed(index);
                                }
                            }
                        },
                    }
                }
            }
            if !comparing {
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
                            p { class: "hint",
                                "Select a line to read or add comments. Press c to write one, v to mark the file viewed."
                            }
                        },
                    }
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
