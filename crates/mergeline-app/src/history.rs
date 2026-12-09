//! The History tab: the commit list and what the selected commit changed.

use std::time::{SystemTime, UNIX_EPOCH};

use dioxus::prelude::*;
use mergeline_view::time::ago;

use crate::diff_view::DiffView;
use crate::state::AppState;

#[component]
pub fn HistoryTab() -> Element {
    let state = use_context::<AppState>();
    let commits = state.commits.read().clone();
    let selected = state.selected_commit.read().clone();
    let complete = *state.commits_complete.read();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let oids: Vec<String> = commits.iter().map(|c| c.oid.clone()).collect();
    let current = commits
        .iter()
        .find(|c| Some(&c.oid) == selected.as_ref())
        .cloned();
    let message = state.commit_message.read().clone();
    let (subject, body) = match message.split_once('\n') {
        Some((subject, body)) => (subject.to_string(), body.trim().to_string()),
        None => (message.clone(), String::new()),
    };
    let diff = state.commit_diff.read().clone();

    rsx! {
        div { class: "history",
            div {
                class: "commit-list",
                tabindex: "0",
                role: "listbox",
                aria_label: "Commits",
                "data-testid": "commit-list",
                onkeydown: move |e| {
                    let step: isize = match e.key() {
                        Key::ArrowDown => 1,
                        Key::ArrowUp => -1,
                        _ => return,
                    };
                    e.prevent_default();
                    let position = state
                        .selected_commit
                        .peek()
                        .as_ref()
                        .and_then(|oid| oids.iter().position(|other| other == oid));
                    let target = match position {
                        Some(index) => index.checked_add_signed(step),
                        None => Some(0),
                    };
                    if let Some(oid) = target.and_then(|index| oids.get(index)) {
                        spawn(state.select_commit(oid.clone()));
                    }
                },
                if commits.is_empty() {
                    p { class: "hint", "No commits yet." }
                }
                for commit in commits {
                    div {
                        key: "{commit.oid}",
                        class: if Some(&commit.oid) == selected.as_ref() { "commit selected" } else { "commit" },
                        role: "option",
                        aria_selected: "{Some(&commit.oid) == selected.as_ref()}",
                        "data-testid": "commit-row",
                        onclick: {
                            let oid = commit.oid.clone();
                            move |_| {
                                let oid = oid.clone();
                                async move { state.select_commit(oid).await }
                            }
                        },
                        div { class: "commit-subject",
                            "{commit.subject}"
                            for name in commit.refs.iter() {
                                span { class: "ref", "{name}" }
                            }
                        }
                        div { class: "commit-meta",
                            {format!("{} · {} · ", commit.author, ago(now, commit.time))}
                            span { class: "oid", "{commit.short_oid}" }
                        }
                    }
                }
                if !complete {
                    button {
                        class: "link more",
                        "data-testid": "load-more",
                        onclick: move |_| async move { state.load_commits(false).await },
                        "Load older commits"
                    }
                }
            }
            section { class: "diff-pane", aria_label: "Commit details",
                if let Some(commit) = current {
                    header { class: "commit-head",
                        h2 { "{subject}" }
                        if !body.is_empty() {
                            pre { class: "commit-body", "{body}" }
                        }
                        p { class: "commit-meta",
                            {format!("{} <{}> · {} · ", commit.author, commit.email, ago(now, commit.time))}
                            span { class: "oid", "{commit.oid}" }
                        }
                    }
                    match diff {
                        Some(diff) if !diff.model.rows.is_empty() => rsx! {
                            // Keyed, so each commit's diff starts at the top.
                            for view in [commit.oid.clone()] {
                                DiffView { key: "{view}", model: diff.model.clone() }
                            }
                        },
                        Some(_) => rsx! {
                            p { class: "empty", "This commit changes no files." }
                        },
                        None => rsx! {
                            p { class: "empty", "Loading…" }
                        },
                    }
                } else {
                    p { class: "empty", "Select a commit to see what it changed." }
                }
            }
        }
    }
}
