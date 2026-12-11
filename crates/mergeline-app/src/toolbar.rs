//! The bar across the top: repository, branch, tabs and remote actions, with
//! the line of feedback underneath it.

use dioxus::prelude::*;

use crate::review_state::ReviewState;
use crate::state::{AppState, RemoteOp, Tab, UpdateStatus};

#[component]
pub fn Toolbar() -> Element {
    let state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    let repo_name = state
        .repo
        .read()
        .as_ref()
        .map(|repo| repo.name())
        .unwrap_or_default();
    let head = state.status.read().head.clone();
    let branch_label = match (&head.branch, &head.oid) {
        (Some(branch), _) => branch.clone(),
        (None, Some(oid)) => format!("detached at {}", &oid[..oid.len().min(7)]),
        (None, None) => "no branch".to_string(),
    };
    let changes = state.status.read().entries.len();
    let tab = *state.tab.read();
    let busy = state.busy.read().is_some();
    let menu_open = *state.branch_menu.read();

    rsx! {
        header { class: "toolbar",
            button {
                class: "tool",
                "data-testid": "repo-button",
                title: "Close this repository and show the list",
                onclick: move |_| state.close(),
                span { class: "tool-label", "Repository" }
                span { class: "tool-value", "{repo_name}" }
            }
            button {
                class: "tool",
                "data-testid": "branch-button",
                aria_haspopup: "dialog",
                aria_expanded: "{menu_open}",
                title: "Switch, create or delete branches (⌘B)",
                onclick: move |_| async move { state.open_branch_menu().await },
                span { class: "tool-label", "Branch" }
                span { class: "tool-value", "{branch_label}" }
            }
            nav { class: "tabs", role: "tablist", aria_label: "Views",
                button {
                    class: "tab",
                    role: "tab",
                    "data-testid": "tab-changes",
                    aria_selected: "{tab == Tab::Changes}",
                    title: "Changes (⌘1)",
                    onclick: move |_| async move { state.show_tab(Tab::Changes).await },
                    "Changes"
                    if changes > 0 {
                        span { class: "count", "{changes}" }
                    }
                }
                button {
                    class: "tab",
                    role: "tab",
                    "data-testid": "tab-history",
                    aria_selected: "{tab == Tab::History}",
                    title: "History (⌘2)",
                    onclick: move |_| async move { state.show_tab(Tab::History).await },
                    "History"
                }
            }
            button {
                class: "action quiet",
                "data-testid": "open-editor",
                title: "Open this repository in your editor (⇧⌘E)",
                onclick: move |_| state.open_in_editor(None),
                "Editor"
            }
            button {
                class: "action quiet",
                "data-testid": "open-terminal",
                title: "Open this repository in your terminal app (⇧⌘T)",
                onclick: move |_| state.open_in_terminal(),
                "Terminal"
            }
            button {
                class: "action quiet",
                "data-testid": "open-reviews",
                title: "Open requests on GitHub and GitLab (⌘3)",
                onclick: move |_| reviews.show(),
                "Reviews"
                if !reviews.fresh.read().is_empty() {
                    span {
                        class: "tag approved update-tag",
                        "data-testid": "review-badge",
                        title: "New requests asking for your review",
                        aria_label: "{reviews.fresh.read().len()} new requests asking for your review",
                        "{reviews.fresh.read().len()}"
                    }
                }
            }
            div { class: "spacer" }
            div { class: "remote", role: "group", aria_label: "Remote",
                button {
                    class: "action",
                    "data-testid": "fetch",
                    disabled: busy,
                    onclick: move |_| async move { state.remote(RemoteOp::Fetch).await },
                    "Fetch"
                }
                button {
                    class: "action",
                    "data-testid": "pull",
                    disabled: busy,
                    title: "Pull {head.behind} commits",
                    onclick: move |_| async move { state.remote(RemoteOp::Pull).await },
                    "Pull"
                    if head.behind > 0 {
                        span { class: "count", "↓{head.behind}" }
                    }
                }
                button {
                    class: "action",
                    "data-testid": "push",
                    disabled: busy,
                    title: if head.upstream.is_some() { "Push {head.ahead} commits" } else { "Publish this branch" },
                    onclick: move |_| async move { state.remote(RemoteOp::Push).await },
                    if head.upstream.is_some() { "Push" } else { "Publish" }
                    if head.ahead > 0 {
                        span { class: "count", "↑{head.ahead}" }
                    }
                }
                button {
                    class: "action quiet",
                    "data-testid": "refresh",
                    title: "Re-read the repository (⌘R)",
                    onclick: move |_| async move { state.refresh().await },
                    "Refresh"
                }
            }
            SettingsButton {}
            GuideButton {}
        }
        NoticeBar {}
    }
}

/// Opens Settings. Shown on every screen.
#[component]
pub fn SettingsButton() -> Element {
    let mut state = use_context::<AppState>();
    rsx! {
        button {
            class: "action quiet",
            "data-testid": "open-settings",
            title: "Settings (⌘,)",
            onclick: move |_| state.settings_open.set(true),
            "Settings"
            if matches!(*state.update.read(), UpdateStatus::Available(_)) {
                span { class: "tag approved update-tag", "data-testid": "update-tag", "Update" }
            }
        }
    }
}

/// Opens the user guide.
#[component]
pub fn GuideButton() -> Element {
    let mut state = use_context::<AppState>();
    rsx! {
        button {
            class: "action quiet",
            "data-testid": "open-guide",
            title: "User guide (⌘/)",
            onclick: move |_| state.guide_open.set(true),
            "Help"
        }
    }
}

/// Progress of a remote operation, or the result of the last action.
#[component]
pub fn NoticeBar() -> Element {
    let mut state = use_context::<AppState>();
    let busy = state.busy.read().clone();
    let notice = state.notice.read().clone();
    rsx! {
        div { class: "notice-bar", role: "status", aria_live: "polite", "data-testid": "notice",
            if let Some(progress) = busy {
                span { class: "notice busy", "{progress}" }
            } else if let Some(notice) = notice {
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
