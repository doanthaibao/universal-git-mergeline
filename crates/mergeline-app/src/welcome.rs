//! The screen shown when no repository is open.

use dioxus::prelude::*;

use crate::review_state::ReviewState;
use crate::state::AppState;
use crate::toolbar::{GuideButton, NoticeBar, SettingsButton};

#[component]
pub fn Welcome() -> Element {
    let state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    let recent = state.recent.read().clone();
    rsx! {
        main { class: "welcome", "data-testid": "welcome",
            h1 { {crate::platform::APP_NAME} }
            p { class: "lede", "Open a folder that holds a Git repository." }
            button {
                class: "action primary",
                "data-testid": "open-folder",
                // Opening replaces this screen, so the work runs from the root.
                onclick: move |_| {
                    dioxus::core::spawn_forever(state.choose_and_open());
                },
                "Open a repository…"
            }
            button {
                class: "action",
                "data-testid": "open-reviews",
                onclick: move |_| reviews.show(),
                "Review requests on GitHub and GitLab"
            }
            div { class: "welcome-links",
                SettingsButton {}
                GuideButton {}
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
                                    dioxus::core::spawn_forever(state.open(path.clone()));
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
