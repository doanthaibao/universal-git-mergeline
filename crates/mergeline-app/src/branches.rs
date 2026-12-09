//! The branch menu: filter, switch, create and delete branches.

use dioxus::prelude::*;
use mergeline_core::repo::Branch;

use crate::state::AppState;

/// One row of the menu.
#[derive(Clone, PartialEq)]
enum Item {
    Create(String),
    Switch(Branch),
}

/// The rows to show for the text typed into the filter.
fn items(branches: &[Branch], filter: &str) -> Vec<Item> {
    let wanted = filter.trim();
    let needle = wanted.to_lowercase();
    let mut items = Vec::new();
    // Offered whenever the typed name is not already a local branch.
    if !wanted.is_empty() && !branches.iter().any(|b| !b.remote && b.name == wanted) {
        items.push(Item::Create(wanted.to_string()));
    }
    items.extend(
        branches
            .iter()
            .filter(|b| b.name.to_lowercase().contains(&needle))
            .cloned()
            .map(Item::Switch),
    );
    items
}

#[component]
pub fn BranchMenu() -> Element {
    let mut state = use_context::<AppState>();
    let mut filter = use_signal(String::new);
    let mut active = use_signal(|| 0usize);
    let shown = items(&state.branches.read(), &filter.read());
    let highlighted = active().min(shown.len().saturating_sub(1));
    let for_keys = shown.clone();

    // Run from the app's root: a successful switch closes this menu, and a
    // task dies with the component that began it.
    let activate = move |item: Item| async move {
        match item {
            Item::Create(name) => state.create_branch(name).await,
            Item::Switch(branch) if branch.current => state.branch_menu.set(false),
            Item::Switch(branch) => state.switch_branch(branch).await,
        }
    };

    rsx! {
        div { class: "backdrop clear", onclick: move |_| state.branch_menu.set(false),
            div {
                class: "menu",
                role: "dialog",
                aria_label: "Branches",
                "data-testid": "branch-menu",
                onclick: move |e| e.stop_propagation(),
                input {
                    class: "menu-filter",
                    r#type: "text",
                    "data-testid": "branch-filter",
                    placeholder: "Find a branch, or type a new name",
                    aria_label: "Find or create a branch",
                    spellcheck: "false",
                    value: "{filter}",
                    onmounted: move |e| async move {
                        let _ = e.set_focus(true).await;
                    },
                    oninput: move |e| {
                        filter.set(e.value());
                        active.set(0);
                    },
                    onkeydown: move |e| {
                        let count = for_keys.len();
                        match e.key() {
                            Key::ArrowDown if count > 0 => {
                                e.prevent_default();
                                active.set((highlighted + 1).min(count - 1));
                            }
                            Key::ArrowUp => {
                                e.prevent_default();
                                active.set(highlighted.saturating_sub(1));
                            }
                            Key::Enter => {
                                e.prevent_default();
                                if let Some(item) = for_keys.get(highlighted) {
                                    dioxus::core::spawn_forever(activate(item.clone()));
                                }
                            }
                            _ => {}
                        }
                    },
                }
                div { class: "menu-list", role: "listbox", aria_label: "Branches",
                    if shown.is_empty() {
                        p { class: "hint", "No branch matches." }
                    }
                    for (index, item) in shown.into_iter().enumerate() {
                        BranchRow {
                            key: "{index}",
                            item: item.clone(),
                            highlighted: index == highlighted,
                            on_activate: move |_| {
                                dioxus::core::spawn_forever(activate(item.clone()));
                            },
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn BranchRow(item: Item, highlighted: bool, on_activate: EventHandler<()>) -> Element {
    let state = use_context::<AppState>();
    let class = if highlighted {
        "menu-item active"
    } else {
        "menu-item"
    };
    match item {
        Item::Create(name) => rsx! {
            div {
                class,
                role: "option",
                aria_selected: "{highlighted}",
                "data-testid": "branch-create",
                onclick: move |_| on_activate.call(()),
                span { class: "menu-main", "Create branch " b { "{name}" } }
                span { class: "menu-side", "from the current commit" }
            }
        },
        Item::Switch(branch) => {
            let tracking = match (&branch.upstream, branch.upstream_gone) {
                (Some(_), true) => "upstream gone".to_string(),
                (Some(_), false) if branch.ahead + branch.behind > 0 => {
                    format!("↑{} ↓{}", branch.ahead, branch.behind)
                }
                (None, _) if !branch.remote => "local only".to_string(),
                _ => String::new(),
            };
            let name = branch.name.clone();
            rsx! {
                div {
                    class,
                    role: "option",
                    aria_selected: "{highlighted}",
                    "data-testid": "branch-row",
                    "data-branch": "{branch.name}",
                    onclick: move |_| on_activate.call(()),
                    span { class: "menu-main",
                        if branch.current {
                            span { class: "tag", "Current" }
                        }
                        if branch.remote {
                            span { class: "tag quiet", "Remote" }
                        }
                        "{branch.name}"
                    }
                    span { class: "menu-side", "{tracking}" }
                    if !branch.remote && !branch.current {
                        button {
                            class: "mini danger",
                            tabindex: "-1",
                            "data-testid": "branch-delete",
                            aria_label: "Delete branch {branch.name}",
                            onclick: move |e| {
                                e.stop_propagation();
                                let name = name.clone();
                                async move { state.delete_branch(name).await }
                            },
                            "Delete"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, remote: bool) -> Branch {
        Branch {
            name: name.to_string(),
            remote,
            oid: String::new(),
            upstream: None,
            ahead: 0,
            behind: 0,
            upstream_gone: false,
            current: false,
            updated: 0,
            subject: String::new(),
        }
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Create(name) => format!("create {name}"),
                Item::Switch(branch) => branch.name.clone(),
            })
            .collect()
    }

    #[test]
    fn filter_matches_any_part_and_offers_to_create_new_names() {
        let branches = [
            branch("main", false),
            branch("fix/login", false),
            branch("origin/main", true),
        ];
        assert_eq!(
            labels(&items(&branches, "")),
            ["main", "fix/login", "origin/main"]
        );
        assert_eq!(
            labels(&items(&branches, "MAIN")),
            ["create MAIN", "main", "origin/main"]
        );
        assert_eq!(
            labels(&items(&branches, " main ")),
            ["main", "origin/main"],
            "exact local name"
        );
        assert_eq!(
            labels(&items(&branches, "origin/main")),
            ["create origin/main", "origin/main"]
        );
        assert_eq!(labels(&items(&branches, "new-idea")), ["create new-idea"]);
    }
}
