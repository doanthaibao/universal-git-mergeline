//! Mergeline's desktop application.

mod bench;
mod diff_view;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;

use crate::diff_view::{DiffView, ROW_HEIGHT, scroll_to};
use mergeline_view::rows::{self, DiffModel, Highlight, Row};
use mergeline_view::sample;

const THEME: &str = include_str!("../assets/theme.css");

fn main() {
    let window = WindowBuilder::new()
        .with_title("Mergeline")
        .with_inner_size(LogicalSize::new(1280.0, 820.0));
    let config = Config::new()
        .with_window(window)
        .with_background_color((0xf6, 0xf1, 0xe7, 0xff))
        .with_custom_head(format!("<style>{THEME}</style>"));
    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(App);
}

/// Reads the diff named by `MERGELINE_DIFF_FILE`, or generates the sample.
fn read_diff() -> Result<String, String> {
    match std::env::var("MERGELINE_DIFF_FILE") {
        Ok(path) => std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}")),
        Err(_) => {
            let lines = std::env::var("MERGELINE_SAMPLE_LINES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(12_000);
            Ok(sample::diff_text(lines))
        }
    }
}

/// Runs `work` off the interface thread and reports how long it took.
async fn timed<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<(T, f64)> {
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let value = work();
        (value, started.elapsed().as_secs_f64() * 1000.0)
    })
    .await
    .ok()
}

#[component]
fn App() -> Element {
    let mut model = use_signal(|| None::<Rc<DiffModel>>);
    let mut status = use_signal(|| "Loading…".to_string());
    let cursor = use_signal(|| 0usize);

    use_future(move || async move {
        // Plain rows first, so the diff is readable while colours are computed.
        let parsed = timed(|| {
            read_diff().map(|text| {
                let files = Arc::new(mergeline_git::diff::parse(&text));
                let plain = rows::build(&files, Highlight::Skip);
                (files, plain)
            })
        })
        .await;
        let (files, parse_ms) = match parsed {
            Some((Ok((files, plain)), ms)) => {
                model.set(Some(Rc::new(plain)));
                (files, ms)
            }
            Some((Err(message), _)) => return status.set(message),
            None => return status.set("loading failed".to_string()),
        };
        status.set(format!("read in {parse_ms:.0} ms, highlighting…"));

        let Some((highlighted, highlight_ms)) =
            timed(move || rows::build(&files, Highlight::Apply)).await
        else {
            return;
        };
        let summary = format!("read in {parse_ms:.0} ms, highlighted in {highlight_ms:.0} ms");
        println!(
            "loaded {} rows in {} files: {summary}",
            highlighted.rows.len(),
            highlighted.file_rows.len()
        );
        status.set(summary);
        model.set(Some(Rc::new(highlighted)));
        if std::env::var_os("MERGELINE_BENCH").is_some() {
            bench::run().await;
        }
    });

    let loaded = model();
    rsx! {
        div { class: "app",
            header { class: "topbar",
                h1 { "Mergeline" }
                if let Some(model) = &loaded {
                    span { class: "meta",
                        b { "{model.file_rows.len()}" }
                        " files   "
                        span { class: "plus", "+{model.added}" }
                        " "
                        span { class: "minus", "−{model.removed}" }
                    }
                }
                span { class: "meta", "{status}" }
            }
            div { class: "body",
                if let Some(model) = loaded {
                    FileList { model: model.clone(), cursor }
                    DiffView { model, cursor }
                } else {
                    p { class: "empty", "{status}" }
                }
            }
        }
    }
}

#[component]
fn FileList(model: Rc<DiffModel>, cursor: Signal<usize>) -> Element {
    rsx! {
        nav { class: "files", aria_label: "Changed files",
            h2 { "Files" }
            for row in model.file_rows.iter().copied() {
                if let Row::File { path, added, removed, .. } = &model.rows[row] {
                    button {
                        key: "{row}",
                        class: "file-link",
                        title: "{path}",
                        onclick: move |_| {
                            cursor.set(row);
                            scroll_to(row as f64 * ROW_HEIGHT);
                        },
                        span { class: "name", "{path}" }
                        span { class: "counts",
                            span { class: "plus", "+{added}" }
                            " "
                            span { class: "minus", "−{removed}" }
                        }
                    }
                }
            }
        }
    }
}
