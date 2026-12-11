//! Home: open a repository, or go back to a recent one.

use dioxus::prelude::*;

use crate::icons::{Glyph, Icon};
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
