//! The strip down the left edge: where you are, and the way to everywhere else.

use dioxus::prelude::*;

use crate::icons::{Glyph, Icon};
use crate::review_state::ReviewState;
use crate::settings::Section;
use crate::state::{AppState, UpdateStatus};

/// The screens the rail moves between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Home,
    Repository,
    Reviews,
    Help,
    Settings,
}

/// Which screen is showing, in the order the app decides it.
fn current(state: &AppState, reviews: &ReviewState) -> Place {
    if *state.guide_open.read() {
        Place::Help
    } else if *state.settings_open.read() {
        Place::Settings
    } else if *reviews.open.read() {
        Place::Reviews
    } else if state.repo.read().is_none() || *state.home_open.read() {
        Place::Home
    } else {
        Place::Repository
    }
}

fn go(mut state: AppState, reviews: ReviewState, place: Place) {
    state.account_menu.set(false);
    state.guide_open.set(place == Place::Help);
    state.settings_open.set(place == Place::Settings);
    match place {
        Place::Reviews => reviews.show(),
        Place::Home | Place::Repository => {
            reviews.hide();
            state.home_open.set(place == Place::Home);
        }
        Place::Help | Place::Settings => {}
    }
}

#[component]
pub fn Rail() -> Element {
    let mut state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    let here = current(&state, &reviews);
    let has_repo = state.repo.read().is_some();
    let fresh = reviews.fresh.read().len();
    let update = matches!(*state.update.read(), UpdateStatus::Available(_));
    let initial = initial(&reviews);
    let menu_open = *state.account_menu.read();

    rsx! {
        nav { class: "rail", aria_label: "Main", "data-testid": "rail",
            RailItem { place: Place::Home, here, testid: "rail-home", label: "Home", glyph: Glyph::Home }
            RailItem {
                place: Place::Repository,
                here,
                testid: "rail-repo",
                label: if has_repo { "Repository (⌘1)" } else { "Repository: open one from Home" },
                glyph: Glyph::Repository,
                disabled: !has_repo,
            }
            RailItem {
                place: Place::Reviews,
                here,
                testid: "open-reviews",
                label: "Pull and merge requests (⌘3)",
                glyph: Glyph::PullRequest,
                if fresh > 0 {
                    span {
                        class: "rail-badge",
                        "data-testid": "review-badge",
                        aria_label: "{fresh} new requests asking for your review",
                        "{fresh}"
                    }
                }
            }
            div { class: "spacer" }
            RailItem { place: Place::Help, here, testid: "open-guide", label: "Help (⌘/)", glyph: Glyph::Help }
            RailItem {
                place: Place::Settings,
                here,
                testid: "open-settings",
                label: if update { "Settings (⌘,): an update is available" } else { "Settings (⌘,)" },
                glyph: Glyph::Settings,
                if update {
                    span { class: "rail-dot", "data-testid": "update-tag" }
                }
            }
            button {
                class: "rail-avatar",
                "data-testid": "open-account",
                title: "Account",
                aria_label: "Account",
                aria_haspopup: "dialog",
                aria_expanded: "{menu_open}",
                onclick: move |_| {
                    state.account_menu.set(!menu_open);
                    if reviews.accounts.peek().is_empty() {
                        spawn(reviews.refresh());
                    }
                },
                match initial {
                    Some(letter) => rsx! { "{letter}" },
                    None => rsx! { Icon { glyph: Glyph::User } },
                }
            }
        }
        if menu_open {
            AccountMenu {}
        }
    }
}

/// The first letter of the first signed-in account, for the avatar.
fn initial(reviews: &ReviewState) -> Option<char> {
    reviews
        .accounts
        .read()
        .iter()
        .find_map(|status| status.outcome.as_ref().ok())
        .and_then(|(login, _)| login.chars().next())
        .map(|letter| letter.to_ascii_uppercase())
}

#[component]
fn RailItem(
    place: Place,
    here: Place,
    testid: &'static str,
    label: String,
    glyph: Glyph,
    #[props(default)] disabled: bool,
    children: Element,
) -> Element {
    let state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    rsx! {
        button {
            class: "rail-item",
            "data-testid": testid,
            title: "{label}",
            aria_label: "{label}",
            aria_current: if place == here { "page" } else { "false" },
            disabled,
            onclick: move |_| go(state, reviews, place),
            Icon { glyph }
            {children}
        }
    }
}

/// What the avatar opens: who is signed in where, and settings sync, which
/// is shown but not built yet.
#[component]
fn AccountMenu() -> Element {
    let mut state = use_context::<AppState>();
    let reviews = use_context::<ReviewState>();
    let accounts = reviews.accounts.read().clone();
    let loading = *reviews.loading.read();
    rsx! {
        div { class: "backdrop clear", onclick: move |_| state.account_menu.set(false),
            div {
                class: "account-menu",
                role: "dialog",
                aria_label: "Account",
                "data-testid": "account-menu",
                tabindex: "-1",
                onmounted: move |e| async move {
                    let _ = e.set_focus(true).await;
                },
                onclick: move |e| e.stop_propagation(),
                p { class: "account-menu-title", "Accounts" }
                if accounts.is_empty() {
                    p { class: "hint", if loading { "Checking who is signed in…" } else { "No account checked yet." } }
                }
                for status in accounts {
                    div { key: "{status.account.host}", class: "account-menu-row", "data-testid": "account-menu-row",
                        span { class: "account-menu-host",
                            "{status.account.kind.name()}"
                            if !matches!(status.account.host.as_str(), "github.com" | "gitlab.com") {
                                " ({status.account.host})"
                            }
                        }
                        match &status.outcome {
                            Ok((login, _)) => rsx! { span { "{login}" } },
                            Err(_) => rsx! { span { class: "account-menu-off", "Not signed in" } },
                        }
                    }
                }
                button {
                    class: "action",
                    "data-testid": "manage-accounts",
                    onclick: move |_| {
                        state.account_menu.set(false);
                        state.guide_open.set(false);
                        state.open_settings(Section::Accounts);
                    },
                    "Manage accounts…"
                }
                div { class: "account-menu-sync",
                    Icon { glyph: Glyph::Cloud }
                    div {
                        p { "Sync settings across your devices" }
                        p { class: "hint", "Not available yet." }
                    }
                    button { class: "action", "data-testid": "sync-settings", disabled: true, "Turn on" }
                }
            }
        }
    }
}
