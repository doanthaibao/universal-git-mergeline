//! The Settings dialog: appearance, forge accounts, the keyboard shortcuts,
//! and where Mergeline keeps its files.

use dioxus::prelude::*;

use crate::platform::{self, Theme};
use crate::review_state::ReviewState;
use crate::state::AppState;

/// Every shortcut: where it applies, the keys, and what it does.
pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("Anywhere", "⌘O", "Open a repository"),
    (
        "Anywhere",
        "⌘R",
        "Re-read the repository, or the review inbox",
    ),
    ("Anywhere", "⌘1  ⌘2", "Changes and History"),
    ("Anywhere", "⌘3", "Reviews"),
    ("Anywhere", "⌘B", "Branch menu"),
    ("Anywhere", "⌘,", "Settings"),
    ("Anywhere", "Esc", "Close a dialog or menu; leave Reviews"),
    ("File list", "↑  ↓", "Select a file"),
    ("File list", "Enter", "Stage or unstage the file"),
    (
        "File list",
        "Delete",
        "Discard the file's changes (asks first)",
    ),
    ("Commit message", "⌘↩", "Commit"),
    ("Diff", "↑  ↓  j  k", "Move by line"),
    (
        "Diff",
        "Page Up  Page Down  Home  End",
        "Move by page, or to either end",
    ),
    ("Diff", "n  p", "Next or previous file"),
    ("Diff", "s", "Stage or unstage the hunk under the cursor"),
    ("Diff", "d", "Discard that hunk (asks first)"),
    ("Request diff", "c", "Comment on the line under the cursor"),
    (
        "Request diff",
        "v",
        "Mark the file under the cursor as viewed, or clear the mark",
    ),
    ("Comment box", "⌘↩", "Send"),
    (
        "Branch menu",
        "↑  ↓  Enter",
        "Pick a branch; a new name creates one",
    ),
    ("History, Reviews", "↑  ↓", "Select a commit or a request"),
];

#[component]
pub fn SettingsDialog() -> Element {
    let mut state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    if !*state.settings_open.read() {
        return rsx! {};
    }
    let theme = *state.theme.read();
    let accounts = reviews.accounts.read().clone();
    let checking = *reviews.loading.read();

    rsx! {
        div { class: "backdrop", onclick: move |_| state.settings_open.set(false),
            div {
                class: "dialog wide",
                role: "dialog",
                aria_modal: "true",
                aria_labelledby: "settings-title",
                "data-testid": "settings",
                onclick: move |e| e.stop_propagation(),
                h2 { id: "settings-title", "Settings" }

                section { class: "settings-section",
                    h3 { "Appearance" }
                    label { class: "settings-row",
                        "Theme"
                        select {
                            "data-testid": "theme",
                            onmounted: move |e| async move {
                                let _ = e.set_focus(true).await;
                            },
                            onchange: move |e| state.set_theme(Theme::from_attribute(&e.value())),
                            option { value: "", selected: theme == Theme::System, "Match the system" }
                            option { value: "light", selected: theme == Theme::Light, "Light" }
                            option { value: "dark", selected: theme == Theme::Dark, "Dark" }
                        }
                    }
                }

                section { class: "settings-section",
                    h3 { "Accounts" }
                    p { class: "hint",
                        "The app uses the sign-in that gh and glab hold. Sign in or out with those tools, then check again."
                    }
                    if accounts.is_empty() {
                        p { class: "account", "Not checked yet." }
                    }
                    for status in accounts {
                        p {
                            key: "{status.account.host}",
                            class: if status.outcome.is_err() { "account error" } else { "account" },
                            b { "{status.account.kind.name()}" }
                            match &status.outcome {
                                Ok((viewer, _)) => format!(" · signed in as {viewer}"),
                                Err(problem) => format!(" · {problem}"),
                            }
                        }
                    }
                    button {
                        class: "action",
                        "data-testid": "check-accounts",
                        disabled: checking,
                        onclick: move |_| async move { reviews.refresh().await },
                        if checking { "Checking…" } else { "Check accounts" }
                    }
                }

                section { class: "settings-section",
                    h3 { "Keyboard" }
                    table { class: "keys",
                        tbody {
                            for (place, keys, what) in SHORTCUTS.iter().copied() {
                                tr { key: "{place}{keys}",
                                    td { "{place}" }
                                    td { kbd { "{keys}" } }
                                    td { "{what}" }
                                }
                            }
                        }
                    }
                }

                section { class: "settings-section",
                    h3 { "About" }
                    p { class: "account", "{platform::APP_NAME} {env!(\"CARGO_PKG_VERSION\")}" }
                    p { class: "account", "Settings and recent repositories are kept in {platform::config_path()}" }
                }

                div { class: "dialog-actions",
                    button {
                        class: "action",
                        "data-testid": "settings-close",
                        onclick: move |_| state.settings_open.set(false),
                        "Done"
                    }
                }
            }
        }
    }
}
