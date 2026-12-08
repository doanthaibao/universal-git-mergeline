# 0001: Interface stack

Status: accepted, 2026-12-08.

## Decision

The interface is Dioxus desktop on the stable 0.7 line. Components are Rust;
they render as HTML and CSS in the system webview.

## What was measured

Milestone 0 built the hardest view first: a syntax-highlighted diff as a
virtualised list of HTML rows. Measured with the built-in benchmark
(`MERGELINE_BENCH=1`) on a release build, Apple M5, macOS, 1280x820 window.

| | 12,000-line sample | 60,000-line sample |
|---|---|---|
| Rows / files | 16,393 / 58 | 80,917 / 299 |
| Read and parse | 3 ms | 9 ms |
| Highlight (background) | 1.3 s | 6.4 s |
| Jump to a random offset until the rows update (150 jumps) | p50 28 ms, max 38 ms | p50 21 ms, max 38 ms |
| Steady scroll at 60 px per frame, time per frame (900 frames) | p50 17 ms, max 18 ms | p50 13 ms, max 15 ms |
| Frames over 20 ms | 0 | 0 |
| Frames that showed unrendered rows | 0 | 0 |
| Rows in the page | 129 | 129 |

The app process used about 120 MB of memory with the smaller sample and about
165 MB with the larger; the webview's helper processes are not included.

Reading the numbers:

- Scrolling does not depend on diff length. The page holds 129 rows whatever
  the size.
- Highlighting is the slow part. A hunk starts mid-file, so the grammar treats
  each line as top-level code, at roughly 40 µs a line per side. The diff is
  therefore shown plain at once and the highlighted rows replace it when
  ready. Highlighting the visible hunks first is the next improvement.
- The benchmark needs the window visible: a hidden window gets no animation
  frames.
- Two of five runs ended early without a report. The cause, found later, is a
  race in Dioxus desktop 0.7: a script's reply is freed when the webview
  garbage-collects the script's channel, which can happen before Rust reads
  the reply. The benchmark and the end-to-end check now hold the channel
  alive, and the check went from passing 2 of 8 runs to 10 of 10. The
  application itself never waits on a script's reply for anything it needs.

Not measured: Windows and Linux webviews, and diffs with very long lines.

## Tauri, reviewed as the alternative

Tauri would work. It was not chosen, for these reasons.

Dioxus desktop and Tauri sit on the same foundation: both use the `wry`
webview and `tao` windowing libraries. The rendering engine, and so the
measurements above, would be the same. The difference is where the interface
code runs.

| | Dioxus desktop | Tauri |
|---|---|---|
| Interface code runs | In the native process | In the webview (JavaScript, or Rust compiled to WebAssembly) |
| Calling the Git and forge crates | A direct function call | A command sent over a message channel, arguments and results serialised |
| Languages | Rust and CSS | Rust plus TypeScript, or Rust on two compile targets |
| Maturity | Pre-1.0 | 2.x, stable |
| Updater, signing and packaging | `dx bundle`; updater still to be chosen | Mature plugins for all three |
| Ecosystem and examples | Smaller | Larger |

Two ways to use Tauri, and why not:

- **Tauri with a TypeScript interface.** The fastest route to a polished
  interface, with the largest component ecosystem. It means two languages and
  a command layer between them, which is what this project set out to avoid.
- **Tauri with a Rust interface compiled to WebAssembly.** Keeps one language,
  but the interface cannot touch the file system or run `git` itself, so every
  operation crosses the command layer anyway, and the project builds for two
  targets.

What Tauri would give that Dioxus does not yet: a stable API and a
ready-made auto-updater.

## When to revisit

- A Dioxus upgrade costs more than a few days of rework.
- No workable auto-update path is found for Milestone 6.
- The Windows or Linux webview shows problems the macOS one does not.

Switching would replace `mergeline-app` only. `mergeline-core`,
`mergeline-git`, `mergeline-forge` and `mergeline-view` do not depend on the
interface toolkit.
