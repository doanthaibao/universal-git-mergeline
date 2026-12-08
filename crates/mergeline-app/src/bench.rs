//! A scripted scroll through a large generated diff that reports how the view
//! kept up. Run with `MERGELINE_BENCH=1`; the app prints the numbers and exits.

use std::rc::Rc;

use dioxus::prelude::*;
use mergeline_view::rows::{self, DiffModel, Highlight};
use mergeline_view::sample;
use serde::Deserialize;

use crate::diff_view::{DiffView, ROW_HEIGHT, SCROLL_ID};

/// Shows the generated sample diff (`MERGELINE_SAMPLE_LINES` lines, 12,000 by
/// default) and runs the scroll script against it.
#[component]
pub fn BenchScreen() -> Element {
    let mut model = use_signal(|| None::<Rc<DiffModel>>);
    use_future(move || async move {
        let lines = std::env::var("MERGELINE_SAMPLE_LINES")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(12_000);
        let built = tokio::task::spawn_blocking(move || {
            let files = mergeline_git::diff::parse(&sample::diff_text(lines));
            let started = std::time::Instant::now();
            let model = rows::build(&files, Highlight::Apply);
            (model, started.elapsed().as_millis())
        })
        .await;
        let Ok((built, highlight_ms)) = built else {
            return;
        };
        println!(
            "loaded {} rows in {} files, highlighted in {highlight_ms} ms",
            built.rows.len(),
            built.file_rows.len()
        );
        model.set(Some(Rc::new(built)));
        run().await;
    });
    rsx! {
        div { class: "app",
            if let Some(model) = model() {
                section { class: "diff-pane",
                    DiffView { model }
                }
            } else {
                p { class: "empty", "Building the sample diff…" }
            }
        }
    }
}

/// Prefix for a script whose result Rust reads.
///
/// Dioxus desktop 0.7 frees a script's reply as soon as the webview
/// garbage-collects the script's channel object, which can happen before Rust
/// has read the reply; the read then fails with `Finished`. Holding the last
/// few channels in a page-level list keeps each alive long enough to be read.
pub const KEEP_CHANNEL: &str = "{ const kept = (window.__mergelineChannels ??= []); \
    kept.push(dioxus); if (kept.length > 64) kept.shift(); }\n";

#[derive(Debug, Deserialize)]
struct Report {
    /// Milliseconds from a jump to the rendered window catching up, per jump.
    jump_ms: Vec<f64>,
    /// Milliseconds between animation frames while scrolling steadily.
    frame_ms: Vec<f64>,
    /// Frames of the steady scroll where the viewport showed unrendered rows.
    uncovered_frames: u32,
    /// Rows in the page at the end, to confirm the list stays virtualised.
    dom_rows: u32,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

fn summary(label: &str, mut values: Vec<f64>) -> String {
    values.sort_by(f64::total_cmp);
    format!(
        "{label}: n={} p50={:.1}ms p95={:.1}ms max={:.1}ms",
        values.len(),
        percentile(&values, 0.5),
        percentile(&values, 0.95),
        percentile(&values, 1.0),
    )
}

/// Drives the scroll script and prints the report.
async fn run() {
    let script = format!(
        r#"
        try {{
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        const frame = () => new Promise((r) => requestAnimationFrame(r));
        const ROW = {ROW_HEIGHT};
        // The view is rendered after this script starts, so wait for it.
        await sleep(600);
        const el = document.getElementById('{SCROLL_ID}');
        const win = () => document.querySelector('.diff-window');
        const max = el.scrollHeight - el.clientHeight;
        dioxus.send({{ note: `visible=${{document.visibilityState}} viewport=${{el.clientHeight}}px scrollable=${{max}}px` }});
        const t = performance.now();
        await frame();
        dioxus.send({{ note: `first frame after ${{(performance.now() - t).toFixed(1)}}ms` }});

        // Jumps to scattered offsets: how long until the window catches up.
        const jump_ms = [];
        let seed = 12345;
        for (let i = 0; i < 150; i++) {{
            seed = (seed * 1103515245 + 12345) % 2147483648;
            const before = win().dataset.start;
            const t0 = performance.now();
            el.scrollTop = Math.floor((seed / 2147483648) * max);
            while (win().dataset.start === before && performance.now() - t0 < 1000) {{
                await frame();
            }}
            jump_ms.push(performance.now() - t0);
            await sleep(5);
        }}

        // A steady fast scroll: frame pacing, and whether blank rows showed.
        el.scrollTop = 0;
        await sleep(300);
        const frame_ms = [];
        let uncovered_frames = 0;
        let last = performance.now();
        for (let i = 0; i < 900; i++) {{
            el.scrollTop += 60;
            await frame();
            const now = performance.now();
            frame_ms.push(now - last);
            last = now;
            const top = el.scrollTop / ROW;
            const bottom = (el.scrollTop + el.clientHeight) / ROW;
            const start = Number(win().dataset.start);
            const end = Number(win().dataset.end);
            if (top < start || bottom > end) uncovered_frames++;
        }}
        dioxus.send({{ jump_ms, frame_ms, uncovered_frames, dom_rows: win().children.length }});
        }} catch (err) {{
            dioxus.send({{ note: `script error: ${{err}}` }});
        }}
        "#
    );
    let mut eval = document::eval(&format!("{KEEP_CHANNEL}{script}"));
    let report = loop {
        match eval.recv::<serde_json::Value>().await {
            Ok(value) => match value.get("note").and_then(|n| n.as_str()) {
                Some(note) => println!("bench: {note}"),
                None => break serde_json::from_value::<Report>(value).map_err(|e| e.to_string()),
            },
            Err(err) => break Err(format!("{err:?}")),
        }
    };
    match report {
        Ok(report) => {
            let frames = report.frame_ms.len();
            let slow = report.frame_ms.iter().filter(|ms| **ms > 20.0).count();
            println!("{}", summary("jump to window update", report.jump_ms));
            println!("{}", summary("steady scroll frame time", report.frame_ms));
            println!("frames over 20ms: {slow} of {frames}");
            println!(
                "frames showing unrendered rows: {} of {frames}",
                report.uncovered_frames
            );
            println!("rows in the page: {}", report.dom_rows);
        }
        Err(err) => println!("bench failed: {err}"),
    }
    std::process::exit(0);
}
