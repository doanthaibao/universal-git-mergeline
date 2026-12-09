//! The diff view: a virtualised list of fixed-height rows. Only the rows near
//! the viewport exist in the page, so a diff of any length scrolls the same.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::prelude::*;
use mergeline_core::diff::{FileStatus, LineKind};

use mergeline_view::rows::{DiffModel, Row};

use crate::state::HunkOp;

/// Height of every row in CSS pixels; must match `--row` in the stylesheet.
pub const ROW_HEIGHT: f64 = 20.0;
/// Rows kept rendered above and below the viewport, so a fast scroll shows
/// content while the next window is on its way.
const OVERSCAN: usize = 40;
/// The window moves in steps of this many rows, not on every scrolled pixel.
const STEP: usize = 10;
/// The scroll container's element id.
pub const SCROLL_ID: &str = "diff-scroll";

/// First rendered row for a scroll offset.
fn window_start(scroll_top: f64) -> usize {
    let first_visible = (scroll_top.max(0.0) / ROW_HEIGHT) as usize;
    first_visible.saturating_sub(OVERSCAN) / STEP * STEP
}

/// One past the last rendered row.
fn window_end(start: usize, rows_in_view: usize, total: usize) -> usize {
    (start + rows_in_view + 2 * OVERSCAN + STEP).min(total)
}

/// Scrolls the diff so that it starts `top` pixels down.
pub fn scroll_to(top: f64) {
    document::eval(&format!(
        "const el = document.getElementById('{SCROLL_ID}'); el.scrollTop = {top}; el.focus();"
    ));
}

/// The scroll offset that brings `row` into view, or `None` if it already is.
fn offset_revealing(row: usize, scroll_top: f64, viewport: f64) -> Option<f64> {
    let top = row as f64 * ROW_HEIGHT;
    if top < scroll_top {
        Some(top)
    } else if top + ROW_HEIGHT > scroll_top + viewport {
        Some(top + ROW_HEIGHT - viewport)
    } else {
        None
    }
}

/// The hunk the cursor is in: the nearest hunk header at or above it, unless a
/// file header comes first.
fn hunk_at(model: &DiffModel, cursor: usize) -> Option<(usize, usize)> {
    model
        .rows
        .get(..=cursor)?
        .iter()
        .rev()
        .find_map(|row| match row {
            Row::Hunk { file, hunk, .. } => Some(Some((*file, *hunk))),
            Row::File { .. } => Some(None),
            Row::Line { .. } => None,
        })?
}

/// Where a key press moves the cursor, and whether the target goes to the top
/// of the view (file jumps) or is only brought into view.
fn key_target(key: &Key, cursor: usize, page: usize, model: &DiffModel) -> Option<(usize, bool)> {
    let last = model.rows.len().saturating_sub(1);
    let next_file = || model.file_rows.iter().copied().find(|&r| r > cursor);
    let prev_file = || model.file_rows.iter().rev().copied().find(|&r| r < cursor);
    let target = match key {
        Key::ArrowDown => (cursor + 1, false),
        Key::ArrowUp => (cursor.saturating_sub(1), false),
        Key::PageDown => (cursor + page, false),
        Key::PageUp => (cursor.saturating_sub(page), false),
        Key::Home => (0, false),
        Key::End => (last, false),
        Key::Character(c) => match c.as_str() {
            "j" => (cursor + 1, false),
            "k" => (cursor.saturating_sub(1), false),
            "n" => (next_file()?, true),
            "p" => (prev_file()?, true),
            _ => return None,
        },
        _ => return None,
    };
    Some((target.0.min(last), target.1))
}

/// Draws `model`. `ops` are the actions offered on each hunk, in order; the
/// first is also bound to the `s` key and a `Discard` to the `d` key, for the
/// hunk under the cursor.
///
/// `marks` gives, per row, how many comments are attached to it. `on_cursor`
/// hears the row the cursor moves to, by key or by click, and `on_comment`
/// hears the row when `c` is pressed. `viewed` holds the file-header rows
/// to mark as viewed, and `on_viewed` hears the row when `v` is pressed.
#[component]
pub fn DiffView(
    model: Rc<DiffModel>,
    #[props(default)] ops: Vec<HunkOp>,
    #[props(default)] on_hunk: Option<EventHandler<(HunkOp, usize, usize)>>,
    #[props(default)] marks: Rc<HashMap<usize, usize>>,
    #[props(default)] on_cursor: Option<EventHandler<usize>>,
    #[props(default)] on_comment: Option<EventHandler<usize>>,
    #[props(default)] viewed: Rc<HashSet<usize>>,
    #[props(default)] on_viewed: Option<EventHandler<usize>>,
) -> Element {
    let mut cursor = use_signal(|| 0usize);
    let mut first = use_signal(|| 0usize);
    let mut rows_in_view = use_signal(|| 60usize);
    // Read only from handlers, so scrolling a pixel does not re-render.
    let mut scroll_top = use_signal(|| 0.0f64);

    let total = model.rows.len();
    let start = first().min(total);
    let end = window_end(start, rows_in_view(), total);
    let current = cursor().min(total.saturating_sub(1));
    let keys_model = model.clone();
    let key_ops = ops.clone();

    rsx! {
        div {
            id: SCROLL_ID,
            class: "diff-scroll",
            tabindex: "0",
            role: "list",
            aria_label: "Changed lines",
            onmounted: move |e| async move {
                if let Ok(rect) = e.get_client_rect().await {
                    rows_in_view.set((rect.height() / ROW_HEIGHT).ceil() as usize);
                }
                let _ = e.set_focus(true).await;
            },
            onscroll: move |e| {
                let top = e.scroll_top();
                scroll_top.set(top);
                let visible = (f64::from(e.client_height()) / ROW_HEIGHT).ceil() as usize;
                if visible != *rows_in_view.peek() {
                    rows_in_view.set(visible);
                }
                let start = window_start(top);
                if start != *first.peek() {
                    first.set(start);
                }
            },
            onkeydown: move |e| {
                if let (Key::Character(c), Some(handler)) = (e.key(), on_hunk) {
                    let op = match c.as_str() {
                        "s" => key_ops.first().copied(),
                        "d" => key_ops.iter().copied().find(|op| *op == HunkOp::Discard),
                        _ => None,
                    };
                    if let (Some(op), Some((file, hunk))) = (op, hunk_at(&keys_model, *cursor.peek())) {
                        e.prevent_default();
                        handler.call((op, file, hunk));
                        return;
                    }
                }
                if let (Key::Character(c), Some(handler)) = (e.key(), on_viewed)
                    && c == "v"
                {
                    e.prevent_default();
                    handler.call(*cursor.peek());
                    return;
                }
                if let (Key::Character(c), Some(handler)) = (e.key(), on_comment)
                    && c == "c"
                {
                    e.prevent_default();
                    handler.call(*cursor.peek());
                    return;
                }
                let page = rows_in_view.peek().saturating_sub(2).max(1);
                let Some((row, to_top)) = key_target(&e.key(), *cursor.peek(), page, &keys_model)
                else {
                    return;
                };
                e.prevent_default();
                cursor.set(row);
                if let Some(handler) = on_cursor {
                    handler.call(row);
                }
                let viewport = *rows_in_view.peek() as f64 * ROW_HEIGHT;
                let offset = if to_top {
                    Some(row as f64 * ROW_HEIGHT)
                } else {
                    offset_revealing(row, *scroll_top.peek(), viewport)
                };
                if let Some(top) = offset {
                    scroll_to(top);
                }
            },
            div {
                class: "diff-canvas",
                style: "height: {total as f64 * ROW_HEIGHT}px",
                div {
                    class: "diff-window",
                    style: "transform: translateY({start as f64 * ROW_HEIGHT}px)",
                    "data-start": "{start}",
                    "data-end": "{end}",
                    for (index, row) in model.rows[start..end].iter().enumerate().map(|(i, r)| (start + i, r)) {
                        RowView {
                            key: "{index}",
                            row: row.clone(),
                            cursor: index == current,
                            ops: ops.clone(),
                            on_hunk,
                            comments: marks.get(&index).copied().unwrap_or(0),
                            viewed: viewed.contains(&index),
                            on_pick: move |_| {
                                cursor.set(index);
                                if let Some(handler) = on_cursor {
                                    handler.call(index);
                                }
                            },
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn RowView(
    row: Row,
    cursor: bool,
    ops: Vec<HunkOp>,
    on_hunk: Option<EventHandler<(HunkOp, usize, usize)>>,
    comments: usize,
    viewed: bool,
    on_pick: EventHandler<()>,
) -> Element {
    let cursor_class = if cursor { " cursor" } else { "" };
    match row {
        Row::File {
            path,
            status,
            added,
            removed,
            binary,
        } => {
            let status = match status {
                FileStatus::Modified => "Modified",
                FileStatus::Added => "Added",
                FileStatus::Deleted => "Deleted",
                FileStatus::Renamed => "Renamed",
            };
            rsx! {
                div {
                    class: "row file{cursor_class}",
                    role: "listitem",
                    onclick: move |_| on_pick.call(()),
                    if viewed {
                        span { class: "tag", "data-testid": "viewed-tag", "Viewed" }
                    }
                    span { class: "status", "{status}" }
                    span { "{path}" }
                    if binary {
                        span { class: "status", "Binary" }
                    } else {
                        span { class: "plus", "+{added}" }
                        span { class: "minus", "−{removed}" }
                    }
                }
            }
        }
        Row::Hunk { header, file, hunk } => rsx! {
            div { class: "row hunk{cursor_class}", role: "listitem",
                span { class: "hunk-header", "{header}" }
                if let Some(handler) = on_hunk {
                    for op in ops {
                        button {
                            class: if op == HunkOp::Discard { "hunk-action danger" } else { "hunk-action" },
                            "data-testid": "hunk-action",
                            "data-op": "{op:?}",
                            tabindex: "-1",
                            onclick: move |_| handler.call((op, file, hunk)),
                            {op.label()}
                        }
                    }
                }
            }
        },
        Row::Line {
            kind,
            old_no,
            new_no,
            text,
            spans,
        } => {
            let (class, mark, label) = match kind {
                LineKind::Context => ("", " ", "Unchanged"),
                LineKind::Added => (" added", "+", "Added"),
                LineKind::Removed => (" removed", "−", "Removed"),
            };
            let old_no = old_no.map(|n| n.to_string()).unwrap_or_default();
            let new_no = new_no.map(|n| n.to_string()).unwrap_or_default();
            let mut from = 0usize;
            let pieces: Vec<(&'static str, &str)> = spans
                .iter()
                .map(|span| {
                    let piece = &text[from..span.end as usize];
                    from = span.end as usize;
                    (span.token.class(), piece)
                })
                .collect();
            rsx! {
                div {
                    class: "row{class}{cursor_class}",
                    role: "listitem",
                    onclick: move |_| on_pick.call(()),
                    span { class: "no", "{old_no}" }
                    span { class: "no", "{new_no}" }
                    span { class: "mark", aria_label: label, "{mark}" }
                    if comments > 0 {
                        span {
                            class: "thread-mark",
                            "data-testid": "thread-mark",
                            title: "{comments} comments on this line",
                            aria_label: "{comments} comments on this line",
                            "{comments}"
                        }
                    }
                    span { class: "code",
                        if pieces.is_empty() {
                            "{text}"
                        } else {
                            for (class, piece) in pieces {
                                if class.is_empty() {
                                    "{piece}"
                                } else {
                                    span { class, "{piece}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_moves_in_steps_and_keeps_overscan_above() {
        assert_eq!(window_start(0.0), 0);
        assert_eq!(window_start(39.0 * ROW_HEIGHT), 0);
        assert_eq!(window_start(55.0 * ROW_HEIGHT), 10);
        assert_eq!(window_start(1000.0 * ROW_HEIGHT), 960);
        assert_eq!(window_end(960, 50, 5000), 960 + 50 + 80 + 10);
        assert_eq!(window_end(960, 50, 1000), 1000);
    }

    #[test]
    fn a_row_is_revealed_only_when_outside_the_viewport() {
        let viewport = 10.0 * ROW_HEIGHT;
        assert_eq!(offset_revealing(5, 0.0, viewport), None);
        assert_eq!(offset_revealing(2, 100.0, viewport), Some(40.0));
        assert_eq!(offset_revealing(10, 0.0, viewport), Some(ROW_HEIGHT));
    }

    #[test]
    fn the_cursor_belongs_to_the_hunk_above_it_within_its_file() {
        let line = || Row::Line {
            kind: LineKind::Context,
            old_no: None,
            new_no: None,
            text: String::new(),
            spans: Vec::new(),
        };
        let file = || Row::File {
            path: String::new(),
            status: FileStatus::Modified,
            added: 0,
            removed: 0,
            binary: false,
        };
        let hunk = |file, hunk| Row::Hunk {
            header: String::new(),
            file,
            hunk,
        };
        let model = DiffModel {
            rows: vec![
                file(),
                hunk(0, 0),
                line(),
                hunk(0, 1),
                line(),
                file(),
                hunk(1, 0),
                line(),
            ],
            file_rows: vec![0, 5],
            added: 0,
            removed: 0,
        };
        assert_eq!(hunk_at(&model, 0), None, "a file header is in no hunk");
        assert_eq!(hunk_at(&model, 1), Some((0, 0)));
        assert_eq!(hunk_at(&model, 2), Some((0, 0)));
        assert_eq!(hunk_at(&model, 4), Some((0, 1)));
        assert_eq!(hunk_at(&model, 5), None);
        assert_eq!(hunk_at(&model, 7), Some((1, 0)));
        assert_eq!(hunk_at(&model, 99), None);
    }

    #[test]
    fn keys_move_by_line_page_and_file() {
        let model = DiffModel {
            rows: vec![
                Row::Hunk {
                    header: String::new(),
                    file: 0,
                    hunk: 0
                };
                100
            ],
            file_rows: vec![0, 30, 70],
            added: 0,
            removed: 0,
        };
        let go = |key: Key, cursor| key_target(&key, cursor, 20, &model);
        assert_eq!(go(Key::ArrowDown, 5), Some((6, false)));
        assert_eq!(go(Key::ArrowUp, 0), Some((0, false)));
        assert_eq!(go(Key::PageDown, 95), Some((99, false)));
        assert_eq!(go(Key::End, 5), Some((99, false)));
        assert_eq!(go(Key::Character("n".into()), 30), Some((70, true)));
        assert_eq!(go(Key::Character("p".into()), 30), Some((0, true)));
        assert_eq!(go(Key::Character("n".into()), 70), None);
        assert_eq!(go(Key::Character("x".into()), 5), None);
    }
}
