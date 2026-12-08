//! The screen shown when no repository is open.

use dioxus::prelude::*;

use crate::state::AppState;
use crate::toolbar::NoticeBar;

#[component]
pub fn Welcome() -> Element {
    let state = use_context::<AppState>();
    let recent = state.recent.read().clone();
    rsx! {
        main { class: "welcome", "data-testid": "welcome",
            h1 { "Mergeline" }
            p { class: "lede", "Open a folder that holds a Git repository." }
            button {
                class: "action primary",
                "data-testid": "open-folder",
                onclick: move |_| async move { state.choose_and_open().await },
                "Open a repository…"
            }
            NoticeBar {}
            if !recent.is_empty() {
                section { class: "recent", aria_label: "Recent repositories",
                    h2 { "Recent" }
                    for path in recent {
                        button {
                            key: "{path.display()}",
                            class: "recent-item",
                            "data-testid": "recent-item",
                            onclick: {
                                let path = path.clone();
                                move |_| {
                                    let path = path.clone();
                                    async move { state.open(path).await }
                                }
                            },
                            span { class: "recent-name",
                                {path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()}
                            }
                            span { class: "recent-path", "{path.display()}" }
                        }
                    }
                }
            }
        }
    }
}
