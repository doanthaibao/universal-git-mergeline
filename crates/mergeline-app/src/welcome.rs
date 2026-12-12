//! Home: open a repository, or go back to a recent one.

use dioxus::prelude::*;

use crate::clone_state::{CloneState, Hit, host_label};
use crate::icons::{Glyph, Icon};
use crate::review_state::ReviewState;
use crate::state::AppState;
use crate::toolbar::NoticeBar;

#[component]
pub fn Welcome() -> Element {
    let state = use_context::<AppState>();
    let recent = state.recent.read().clone();
    let current = state
        .repo
        .read()
        .as_ref()
        .map(|repo| repo.root().to_path_buf());
    rsx! {
        header { class: "toolbar",
            h1 { class: "screen-title", "Home" }
        }
        main { class: "welcome", "data-testid": "welcome",
            button {
                class: "home-open",
                "data-testid": "open-folder",
                title: "Open a repository (⌘O)",
                // Opening replaces this screen, so the work runs from the root.
                onclick: move |_| {
                    dioxus::core::spawn_forever(state.choose_and_open());
                },
                Icon { glyph: Glyph::Plus }
                "Open a repository…"
            }
            NoticeBar {}
            CloneSection {}
            section { class: "recent", aria_label: "Recent repositories",
                h2 { "Recent" }
                if recent.is_empty() {
                    p { class: "hint", "Repositories you open are listed here." }
                }
                for path in recent {
                    button {
                        key: "{path.display()}",
                        class: "recent-item",
                        "data-testid": "recent-item",
                        onclick: {
                            let path = path.clone();
                            move |_| {
                                dioxus::core::spawn_forever(state.open(path.clone()));
                            }
                        },
                        Icon { glyph: Glyph::Folder }
                        span { class: "recent-text",
                            span { class: "recent-name",
                                {path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()}
                                if current.as_ref() == Some(&path) {
                                    span { class: "tag quiet", "data-testid": "recent-open", "Open" }
                                }
                            }
                            span { class: "recent-path", "{path.display()}" }
                        }
                    }
                }
            }
        }
    }
}

/// The clone-from-a-server panel: search the signed-in forges for a
/// repository, pick one, clone it here and open it.
#[component]
fn CloneSection() -> Element {
    let state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    let mut clone = use_context::<CloneState>();
    let hits = clone.hits.read().clone();
    let searching = *clone.searching.read();
    let progress = clone.progress.read().clone();
    let busy = progress.is_some();
    rsx! {
        section { class: "clone", aria_label: "Clone from a server",
            h2 { "Clone from a server" }
            form {
                class: "clone-search",
                onsubmit: move |event| {
                    event.prevent_default();
                    dioxus::core::spawn_forever(clone.search(state, reviews));
                },
                input {
                    r#type: "text",
                    "data-testid": "clone-search-input",
                    placeholder: "Search your repositories on GitHub, GitLab, Bitbucket…",
                    aria_label: "Search your repositories",
                    disabled: busy,
                    value: "{clone.query}",
                    oninput: move |event| clone.query.set(event.value()),
                }
                button {
                    r#type: "submit",
                    class: "action",
                    "data-testid": "clone-search-submit",
                    disabled: searching || busy,
                    if searching { "Searching…" } else { "Search" }
                }
            }
            if let Some(line) = progress {
                p { class: "hint", "data-testid": "clone-progress", "{line}" }
            }
            for hit in hits {
                CloneHitRow { key: "{hit.account.host}/{hit.repo.full_name}", hit, busy }
            }
        }
    }
}

#[component]
fn CloneHitRow(hit: Hit, busy: bool) -> Element {
    let state = use_context::<AppState>();
    let clone = use_context::<CloneState>();
    let hit_label = host_label(hit.account.kind, &hit.account.host);
    rsx! {
        div { class: "clone-hit", "data-testid": "clone-hit",
            Icon { glyph: Glyph::Cloud }
            span { class: "recent-text",
                span { class: "recent-name",
                    "{hit.repo.full_name}"
                    if hit.repo.private {
                        span { class: "tag quiet", "Private" }
                    }
                    span { class: "tag quiet", "{hit_label}" }
                }
                if !hit.repo.description.is_empty() {
                    span { class: "recent-path", "{hit.repo.description}" }
                }
            }
            button {
                class: "action clone-hit-button",
                "data-testid": "clone-button",
                disabled: busy,
                onclick: {
                    let hit = hit.clone();
                    move |_| {
                        let hit = hit.clone();
                        dioxus::core::spawn_forever(async move {
                            if let Some(parent) = crate::platform::pick_folder_for("Choose where to clone").await {
                                clone.clone(state, hit, parent).await;
                            }
                        });
                    }
                },
                "Clone"
            }
        }
    }
}
