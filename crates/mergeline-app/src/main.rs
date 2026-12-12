//! Mergeline's desktop application.

mod bench;
mod branches;
mod changes;
mod clone_state;
mod dialog;
mod diff_view;
mod e2e;
mod guide;
mod history;
mod icons;
mod menu;
mod platform;
mod rail;
mod review;
mod review_state;
mod settings;
mod state;
mod toolbar;
mod welcome;

use std::path::PathBuf;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;

use crate::branches::BranchMenu;
use crate::changes::ChangesTab;
use crate::clone_state::CloneState;
use crate::dialog::ConfirmDialog;
use crate::guide::GuideScreen;
use crate::history::HistoryTab;
use crate::rail::Rail;
use crate::review::ReviewScreen;
use crate::review_state::ReviewState;
use crate::settings::{Section, SettingsScreen};
use crate::state::{AppState, RemoteOp, Tab};
use crate::toolbar::Toolbar;
use crate::welcome::Welcome;

const THEME: &str = include_str!("../assets/theme.css");
/// The dark theme's colour declarations, without a selector.
const DARK: &str = include_str!("../assets/dark.css");

/// The page's head: the stylesheet, the dark colours under both the selector
/// for a forced dark theme and the system's dark appearance, and the saved
/// theme applied before anything is drawn.
fn head(settings: platform::Settings) -> String {
    let prefs = settings.prefs.script();
    let forced = match settings.theme.attribute() {
        "" => String::new(),
        name => format!("<script>document.documentElement.dataset.theme = '{name}';</script>"),
    };
    format!(
        "<style>{THEME}\n:root[data-theme=\"dark\"] {{ {DARK} }}\n\
         @media (prefers-color-scheme: dark) {{ :root:not([data-theme=\"light\"]) {{ {DARK} }} }}</style>{forced}<script>{prefs}</script>"
    )
}

fn main() {
    let settings = platform::load_settings();
    let dark = settings.theme == platform::Theme::Dark;
    let window = WindowBuilder::new()
        .with_title(platform::APP_NAME)
        // The title bar is drawn by macOS; it follows the app's theme.
        .with_theme(settings.theme.window())
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(820.0, 520.0));
    let config = Config::new()
        .with_window(window)
        .with_menu(menu::build())
        // Web and mail links open in the browser (the framework does that);
        // nothing else may take the window away from the app.
        .with_navigation_handler(|_| false)
        // What shows before the page first draws.
        .with_background_color(if dark {
            (0x19, 0x19, 0x19, 0xff)
        } else {
            (0xf8, 0xf8, 0xf8, 0xff)
        })
        .with_custom_head(head(settings));
    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(App);
}

/// The repository to open at launch: the first command-line argument, then
/// `MERGELINE_REPO`, then the most recently opened one.
fn startup_repo(state: &AppState) -> Option<PathBuf> {
    std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("MERGELINE_REPO"))
        .map(PathBuf::from)
        .or_else(|| {
            // Only "the last repository" reopens one; a path given on the
            // command line is always honoured.
            (*state.launch.peek() == platform::Launch::LastRepository)
                .then(|| state.recent.peek().first().cloned())
                .flatten()
        })
}

/// Listens for window focus and the app-wide shortcuts. The script never
/// returns: its channel to Rust closes as soon as it does.
const WINDOW_EVENTS: &str = r#"
    window.addEventListener('focus', () => dioxus.send('focus'));
    window.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            dioxus.send('escape');
        } else if ((e.metaKey || e.ctrlKey) && ['o', 'r', 'b', '1', '2', '3', ',', '/'].includes(e.key.toLowerCase())) {
            e.preventDefault();
            dioxus.send(e.key.toLowerCase());
        }
    });
    await new Promise(() => {});
"#;

async fn handle_window_event(mut state: AppState, reviews: ReviewState, event: &str) {
    let open = state.repo.peek().is_some();
    let reviewing = *reviews.open.peek();
    match event {
        "escape" if *state.account_menu.peek() => state.account_menu.set(false),
        "," => {
            state.guide_open.set(false);
            state.settings_open.set(true);
        }
        "shortcuts" => state.open_settings(Section::Keyboard),
        "guide" | "/" => {
            state.settings_open.set(false);
            state.guide_open.set(true);
        }
        "update" => {
            state.open_settings(Section::Updates);
            state.check_for_update().await;
        }
        "project" => platform::open_url(menu::PROJECT_URL),
        "issue" => platform::open_url(&format!("{}/issues/new", menu::PROJECT_URL)),
        "escape" if *state.guide_open.peek() => state.guide_open.set(false),
        "escape" if *state.settings_open.peek() => state.settings_open.set(false),
        "3" => reviews.show(),
        "r" if reviewing => reviews.refresh().await,
        "escape" if reviewing => reviews.hide(),
        "focus" if reviewing => {}
        "o" => {
            reviews.hide();
            state.choose_and_open().await;
        }
        "escape" if state.confirm.peek().is_some() => state.cancel_confirm(),
        "escape" => state.branch_menu.set(false),
        _ if !open => {}
        "focus" | "r" => state.refresh().await,
        "b" if !reviewing => state.open_branch_menu().await,
        "close-repository" => {
            reviews.hide();
            state.close();
        }
        "editor" => state.open_in_editor(None),
        "terminal" => state.open_in_terminal(),
        "fetch" => state.remote(RemoteOp::Fetch).await,
        "pull" => state.remote(RemoteOp::Pull).await,
        "push" => state.remote(RemoteOp::Push).await,
        "1" | "2" => {
            reviews.hide();
            state.home_open.set(false);
            let tab = if event == "1" {
                Tab::Changes
            } else {
                Tab::History
            };
            state.show_tab(tab).await;
        }
        _ => {}
    }
}

#[component]
fn App() -> Element {
    if std::env::var_os("MERGELINE_BENCH").is_some() {
        return rsx! { bench::BenchScreen {} };
    }
    let state = use_hook(AppState::new);
    use_context_provider(|| state);
    let reviews = use_hook(ReviewState::new);
    use_context_provider(|| reviews);
    let clone = use_hook(CloneState::new);
    use_context_provider(|| clone);

    use_future(move || async move {
        if let Some(path) = startup_repo(&state) {
            state.open(path).await;
        }
        if *state.launch.peek() == platform::Launch::Reviews {
            reviews.show();
        }
        // A section can be opened directly, for development and screenshots.
        if let Ok(id) = std::env::var("MERGELINE_OPEN_SETTINGS")
            && let Some(section) = Section::from_id(&id)
        {
            state.open_settings(section);
        }
        if *state.check_updates.peek() {
            spawn(state.check_for_update());
        }
        if std::env::var_os("MERGELINE_E2E").is_some() {
            e2e::run(state).await;
        }
        match std::env::var("MERGELINE_PROBE").as_deref() {
            Ok("reviews") => e2e::probe_reviews().await,
            Ok("accounts") => e2e::probe_accounts().await,
            _ => {}
        }
    });
    use_future(move || async move {
        let mut events = document::eval(WINDOW_EVENTS);
        while let Ok(event) = events.recv::<String>().await {
            handle_window_event(state, reviews, &event).await;
        }
    });

    // Looks for new review requests while the app runs.
    use_future(move || async move {
        let test_seconds = std::env::var("MERGELINE_NOTIFY_SECONDS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok());
        tokio::time::sleep(std::time::Duration::from_secs(test_seconds.unwrap_or(5))).await;
        loop {
            let prefs = *state.prefs.peek();
            if prefs.notify_review {
                reviews.poll_review_requests().await;
            }
            let wait = test_seconds.unwrap_or(u64::from(prefs.notify_minutes) * 60);
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        }
    });

    // The menu bar sends the id of the item that was chosen.
    dioxus::desktop::use_muda_event_handler(move |event| {
        let id = event.id().0.clone();
        spawn(async move { handle_window_event(state, reviews, &id).await });
    });

    let open = state.repo.read().is_some() && !*state.home_open.read();
    let tab = *state.tab.read();
    rsx! {
        div { class: "app",
            Rail {}
            div { class: "stage",
                if *state.guide_open.read() {
                    GuideScreen {}
                } else if *state.settings_open.read() {
                    SettingsScreen {}
                } else if *reviews.open.read() {
                    ReviewScreen {}
                } else if open {
                    Toolbar {}
                    match tab {
                        Tab::Changes => rsx! { ChangesTab {} },
                        Tab::History => rsx! { HistoryTab {} },
                    }
                    if *state.branch_menu.read() {
                        BranchMenu {}
                    }
                } else {
                    Welcome {}
                }
            }
            ConfirmDialog {}
        }
    }
}
