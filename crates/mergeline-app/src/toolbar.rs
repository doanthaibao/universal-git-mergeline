//! The bar across the top: repository, branch, tabs and remote actions, with
//! the line of feedback underneath it.

use dioxus::prelude::*;

use crate::icons::{Glyph, Icon};
use crate::state::{AppState, RemoteOp, Tab};

#[component]
pub fn Toolbar() -> Element {
    let mut state = use_context::<AppState>();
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
                title: "Switch to another repository",
                onclick: move |_| state.home_open.set(true),
                Icon { glyph: Glyph::Repository }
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
                Icon { glyph: Glyph::Branch }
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
                Icon { glyph: Glyph::Code }
                "Editor"
            }
            button {
                class: "action quiet",
                "data-testid": "open-terminal",
                title: "Open this repository in your terminal app (⇧⌘T)",
                onclick: move |_| state.open_in_terminal(),
                Icon { glyph: Glyph::Terminal }
                "Terminal"
            }
            div { class: "spacer" }
            div { class: "remote", role: "group", aria_label: "Remote",
                button {
                    class: "action",
                    "data-testid": "fetch",
                    disabled: busy,
                    onclick: move |_| async move { state.remote(RemoteOp::Fetch).await },
                    Icon { glyph: Glyph::Fetch }
                    "Fetch"
                }
                button {
                    class: "action",
                    "data-testid": "pull",
                    disabled: busy,
                    title: "Pull {head.behind} commits",
                    onclick: move |_| async move { state.remote(RemoteOp::Pull).await },
                    Icon { glyph: Glyph::ArrowDown }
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
                    Icon { glyph: Glyph::ArrowUp }
                    if head.upstream.is_some() { "Push" } else { "Publish" }
                    if head.ahead > 0 {
                        span { class: "count", "↑{head.ahead}" }
                    }
                }
                button {
                    class: "action quiet",
                    "data-testid": "refresh",
                    title: "Re-read the repository (⌘R)",
                    aria_label: "Refresh",
                    onclick: move |_| async move { state.refresh().await },
                    Icon { glyph: Glyph::Refresh }
                }
            }
        }
        NoticeBar {}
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
