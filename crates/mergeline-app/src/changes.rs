//! The Changes tab: staged and unstaged files, the commit box, and the diff
//! of the selected file.

use dioxus::prelude::*;
use mergeline_core::repo::{Status, StatusEntry};
use mergeline_git::{DiffSide, supports_hunk_actions};

use crate::diff_view::DiffView;
use crate::state::{AppState, HunkOp, Selected};

/// The files in the order the lists show them: staged first, then unstaged.
fn ordered(status: &Status) -> Vec<(DiffSide, StatusEntry)> {
    let staged = status.staged().map(|e| (DiffSide::Staged, e.clone()));
    let unstaged = status.unstaged().map(|e| (DiffSide::Unstaged, e.clone()));
    staged.chain(unstaged).collect()
}

/// Where arrow keys move the selection within `items`.
fn neighbour(
    items: &[(DiffSide, StatusEntry)],
    current: &Option<Selected>,
    step: isize,
) -> Option<Selected> {
    let position = current.as_ref().and_then(|sel| {
        items
            .iter()
            .position(|(side, e)| *side == sel.side && e.path == sel.path)
    });
    let target = match position {
        Some(index) => index.checked_add_signed(step)?,
        None => 0,
    };
    let (side, entry) = items.get(target)?;
    Some(Selected {
        path: entry.path.clone(),
        side: *side,
    })
}

#[component]
pub fn ChangesTab() -> Element {
    let state = use_context::<AppState>();
    let items = ordered(&state.status.read());
    let staged: Vec<StatusEntry> = state.status.read().staged().cloned().collect();
    let unstaged: Vec<StatusEntry> = state.status.read().unstaged().cloned().collect();
    let keys = items.clone();

    rsx! {
        div { class: "changes",
            aside { class: "sidebar",
                div {
                    class: "file-lists",
                    tabindex: "0",
                    role: "listbox",
                    aria_label: "Changed files",
                    "data-testid": "file-lists",
                    onkeydown: move |e| {
                        let current = state.selected.peek().clone();
                        let chosen = current.as_ref().and_then(|sel| {
                            keys.iter().find(|(side, entry)| *side == sel.side && entry.path == sel.path)
                        });
                        match (e.key(), chosen) {
                            (Key::ArrowDown, _) | (Key::ArrowUp, _) => {
                                let step = if e.key() == Key::ArrowDown { 1 } else { -1 };
                                e.prevent_default();
                                if let Some(next) = neighbour(&keys, &current, step) {
                                    spawn(state.select(next));
                                }
                            }
                            (Key::Enter, Some((side, entry))) => {
                                e.prevent_default();
                                let entry = entry.clone();
                                match side {
                                    DiffSide::Staged => spawn(state.unstage(entry)),
                                    DiffSide::Unstaged => spawn(state.stage(entry)),
                                };
                            }
                            (Key::Backspace | Key::Delete, Some((DiffSide::Unstaged, entry))) => {
                                e.prevent_default();
                                state.ask_discard(entry.clone());
                            }
                            _ => {}
                        }
                    },
                    FileSection { title: "Staged", side: DiffSide::Staged, entries: staged }
                    FileSection { title: "Changes", side: DiffSide::Unstaged, entries: unstaged }
                }
                CommitBox {}
            }
            DiffPane {}
        }
    }
}

#[component]
fn FileSection(title: &'static str, side: DiffSide, entries: Vec<StatusEntry>) -> Element {
    let state = use_context::<AppState>();
    let selected = state.selected.read().clone();
    let count = entries.len();
    rsx! {
        section { class: "file-section",
            header { class: "section-head",
                h2 { "{title}" }
                span { class: "count", "{count}" }
                if count > 0 {
                    button {
                        class: "link",
                        tabindex: "-1",
                        "data-testid": if side == DiffSide::Staged { "unstage-all" } else { "stage-all" },
                        onclick: move |_| async move {
                            match side {
                                DiffSide::Staged => state.unstage_all().await,
                                DiffSide::Unstaged => state.stage_all().await,
                            }
                        },
                        if side == DiffSide::Staged { "Unstage all" } else { "Stage all" }
                    }
                }
            }
            if count == 0 {
                p { class: "hint",
                    if side == DiffSide::Staged { "Nothing staged yet." } else { "No unstaged changes." }
                }
            }
            for entry in entries {
                FileRow {
                    key: "{entry.path}",
                    is_selected: selected.as_ref().is_some_and(|s| s.side == side && s.path == entry.path),
                    entry,
                    side,
                }
            }
        }
    }
}

#[component]
fn FileRow(entry: StatusEntry, side: DiffSide, is_selected: bool) -> Element {
    let state = use_context::<AppState>();
    let (letter, word) = match side {
        _ if entry.conflicted => ('!', "Conflicted"),
        DiffSide::Unstaged if entry.untracked => ('U', "Untracked"),
        DiffSide::Staged => entry
            .index
            .map_or(('?', "Changed"), |c| (c.letter(), c.word())),
        DiffSide::Unstaged => entry
            .worktree
            .map_or(('?', "Changed"), |c| (c.letter(), c.word())),
    };
    let (folder, name) = match entry.path.rsplit_once('/') {
        Some((folder, name)) => (format!("{folder}/"), name.to_string()),
        None => (String::new(), entry.path.clone()),
    };
    let side_name = if side == DiffSide::Staged {
        "staged"
    } else {
        "unstaged"
    };
    let select = Selected {
        path: entry.path.clone(),
        side,
    };
    let for_toggle = entry.clone();
    let for_discard = entry.clone();
    rsx! {
        div {
            class: if is_selected { "change selected" } else { "change" },
            role: "option",
            aria_selected: "{is_selected}",
            "data-testid": "change-row",
            "data-path": "{entry.path}",
            "data-side": side_name,
            onclick: move |_| {
                let select = select.clone();
                async move { state.select(select).await }
            },
            span { class: "letter kind-{letter}", title: word, aria_label: word, "{letter}" }
            span { class: "path", title: "{entry.path}",
                span { class: "folder", "{folder}" }
                "{name}"
            }
            span { class: "row-actions",
                if side == DiffSide::Unstaged {
                    button {
                        class: "mini danger",
                        tabindex: "-1",
                        "data-testid": "discard-file",
                        title: "Discard changes",
                        aria_label: "Discard changes to {entry.path}",
                        onclick: move |e| {
                            e.stop_propagation();
                            state.ask_discard(for_discard.clone());
                        },
                        "Discard"
                    }
                }
                button {
                    class: "mini",
                    tabindex: "-1",
                    "data-testid": "toggle-stage",
                    aria_label: if side == DiffSide::Staged { "Unstage {entry.path}" } else { "Stage {entry.path}" },
                    onclick: move |e| {
                        e.stop_propagation();
                        let entry = for_toggle.clone();
                        async move {
                            match side {
                                DiffSide::Staged => state.unstage(entry).await,
                                DiffSide::Unstaged => state.stage(entry).await,
                            }
                        }
                    },
                    if side == DiffSide::Staged { "Unstage" } else { "Stage" }
                }
            }
        }
    }
}

#[component]
fn CommitBox() -> Element {
    let mut state = use_context::<AppState>();
    let message = state.message.read().clone();
    let amend = *state.amend.read();
    let staged = state.status.read().staged().count();
    let has_commits = state.status.read().head.oid.is_some();
    let branch = state.status.read().head.branch.clone();
    let ready = !message.trim().is_empty() && (staged > 0 || amend);
    let label = match (&branch, amend) {
        (_, true) => "Amend last commit".to_string(),
        (Some(branch), false) => format!("Commit to {branch}"),
        (None, false) => "Commit".to_string(),
    };
    rsx! {
        form {
            class: "commit-box",
            onsubmit: move |e| async move {
                e.prevent_default();
                state.commit().await;
            },
            label { r#for: "commit-message", "Commit message" }
            textarea {
                id: "commit-message",
                "data-testid": "commit-message",
                rows: "4",
                placeholder: "Summary of the change",
                value: "{message}",
                oninput: move |e| state.message.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Enter && e.modifiers().meta() {
                        e.prevent_default();
                        spawn(state.commit());
                    }
                },
            }
            if has_commits {
                label { class: "check",
                    input {
                        r#type: "checkbox",
                        "data-testid": "amend",
                        checked: amend,
                        onchange: move |e| async move { state.set_amend(e.checked()).await },
                    }
                    "Amend the last commit"
                }
            }
            button {
                class: "action primary",
                r#type: "submit",
                "data-testid": "commit",
                disabled: !ready,
                title: "Commit (⌘↩)",
                "{label}"
            }
            if !ready && staged == 0 && !amend {
                p { class: "hint", "Stage a change to commit it." }
            }
        }
    }
}

#[component]
fn DiffPane() -> Element {
    let state = use_context::<AppState>();
    let selected = state.selected.read().clone();
    let diff = state.diff.read().clone();
    let clean = state.status.read().entries.is_empty();

    let Some(selected) = selected else {
        return rsx! {
            section { class: "diff-pane",
                p { class: "empty",
                    if clean { "No changes. The working tree is clean." } else { "Select a file to see its changes." }
                }
            }
        };
    };
    let side_label = if selected.side == DiffSide::Staged {
        "Staged"
    } else {
        "Unstaged"
    };
    let ops: Vec<HunkOp> = match (&diff, selected.side) {
        // A diff that leaves whitespace out is for reading: its hunks do not apply.
        (Some(diff), side)
            if diff.files.first().is_some_and(supports_hunk_actions)
                && !state.prefs.read().hide_whitespace =>
        {
            match side {
                DiffSide::Unstaged => vec![HunkOp::Stage, HunkOp::Discard],
                DiffSide::Staged => vec![HunkOp::Unstage],
            }
        }
        _ => Vec::new(),
    };
    rsx! {
        section { class: "diff-pane", aria_label: "Diff of {selected.path}",
            header { class: "pane-head",
                h2 { "{selected.path}" }
                button {
                    class: "mini",
                    "data-testid": "open-file",
                    title: "Open this file in your editor",
                    onclick: {
                        let path = selected.path.clone();
                        move |_| state.open_in_editor(Some(path.clone()))
                    },
                    "Open in editor"
                }
                span { class: "tag", "{side_label}" }
                if let Some(diff) = &diff {
                    span { class: "plus", "+{diff.model.added}" }
                    span { class: "minus", "−{diff.model.removed}" }
                }
            }
            match diff {
                Some(diff) if diff.model.rows.len() > 1 => rsx! {
                    // A one-item keyed list: a new key makes a new view, so the cursor
                    // and scroll position start over instead of carrying across files.
                    for view in [format!("{}|{side_label}", selected.path)] {
                        DiffView {
                            key: "{view}",
                            model: diff.model.clone(),
                            ops: ops.clone(),
                            on_hunk: move |(op, file, hunk)| {
                                spawn(state.hunk(op, file, hunk));
                            },
                        }
                    }
                },
                Some(_) => rsx! {
                    p { class: "empty", "This file has no text changes to show." }
                },
                None => rsx! {
                    p { class: "empty", "Loading…" }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergeline_core::repo::Change;

    fn entry(path: &str, staged: bool, unstaged: bool) -> StatusEntry {
        StatusEntry {
            path: path.to_string(),
            orig_path: None,
            index: staged.then_some(Change::Modified),
            worktree: unstaged.then_some(Change::Modified),
            untracked: false,
            conflicted: false,
        }
    }

    #[test]
    fn arrows_walk_staged_then_unstaged_and_stop_at_the_ends() {
        let status = Status {
            entries: vec![entry("a", true, true), entry("b", false, true)],
            ..Status::default()
        };
        let items = ordered(&status);
        let order: Vec<_> = items
            .iter()
            .map(|(side, e)| (*side, e.path.as_str()))
            .collect();
        assert_eq!(
            order,
            [
                (DiffSide::Staged, "a"),
                (DiffSide::Unstaged, "a"),
                (DiffSide::Unstaged, "b")
            ]
        );
        let at = |path: &str, side| {
            Some(Selected {
                path: path.to_string(),
                side,
            })
        };
        assert_eq!(neighbour(&items, &None, 1), at("a", DiffSide::Staged));
        assert_eq!(
            neighbour(&items, &at("a", DiffSide::Staged), 1),
            at("a", DiffSide::Unstaged)
        );
        assert_eq!(neighbour(&items, &at("a", DiffSide::Staged), -1), None);
        assert_eq!(neighbour(&items, &at("b", DiffSide::Unstaged), 1), None);
    }
}
