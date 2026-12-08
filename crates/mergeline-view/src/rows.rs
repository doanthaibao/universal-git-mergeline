//! Flattens a parsed diff into the rows the diff view draws, one per line of
//! screen, with syntax highlighting already applied.

use mergeline_core::diff::{DiffFile, FileStatus, LineKind};

use crate::highlight::{Highlighter, Span};

/// One fixed-height row of the diff view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    File {
        path: String,
        status: FileStatus,
        added: usize,
        removed: usize,
        binary: bool,
    },
    Hunk {
        header: String,
        /// Index of the file in the diff this model was built from.
        file: usize,
        /// Index of the hunk within that file.
        hunk: usize,
    },
    Line {
        kind: LineKind,
        old_no: Option<u32>,
        new_no: Option<u32>,
        text: String,
        spans: Vec<Span>,
    },
}

/// Everything the view needs about a loaded diff.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DiffModel {
    pub rows: Vec<Row>,
    /// Index into `rows` of each file's header row, in order.
    pub file_rows: Vec<usize>,
    pub added: usize,
    pub removed: usize,
}

/// Whether [`build`] computes syntax highlighting.
///
/// A hunk starts mid-file, where the grammar has to treat every line as
/// top-level code, and that is slow enough (roughly 40µs a line) that a large
/// diff is first shown plain and then swapped for its highlighted model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    Skip,
    Apply,
}

/// Builds the row list for `files`. When highlighting, each side of each file
/// has its own parser state so removed and added lines do not confuse each other.
pub fn build(files: &[DiffFile], highlight: Highlight) -> DiffModel {
    let mut hl = Highlighter::new();
    let mut model = DiffModel::default();
    for (file_index, file) in files.iter().enumerate() {
        let (added, removed) = file.stats();
        model.added += added;
        model.removed += removed;
        model.file_rows.push(model.rows.len());
        model.rows.push(Row::File {
            path: file.display_path().to_string(),
            status: file.status,
            added,
            removed,
            binary: file.binary,
        });
        let (old_state, new_state) = match highlight {
            Highlight::Apply => (hl.start(&file.old_path), hl.start(&file.new_path)),
            Highlight::Skip => (None, None),
        };
        for (hunk_index, hunk) in file.hunks.iter().enumerate() {
            model.rows.push(Row::Hunk {
                file: file_index,
                hunk: hunk_index,
                header: format!(
                    "@@ -{},{} +{},{} @@ {}",
                    hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len, hunk.section
                ),
            });
            // A hunk starts mid-file, so each one begins from a fresh state.
            let mut old_side = old_state.clone();
            let mut new_side = new_state.clone();
            for line in &hunk.lines {
                // Shown without a CRLF file's carriage return.
                let text = line.text.trim_end_matches('\r');
                let old_spans = match (&mut old_side, line.kind) {
                    (Some(state), LineKind::Removed | LineKind::Context) => hl.line(state, text),
                    _ => Vec::new(),
                };
                let new_spans = match (&mut new_side, line.kind) {
                    (Some(state), LineKind::Added | LineKind::Context) => hl.line(state, text),
                    _ => Vec::new(),
                };
                model.rows.push(Row::Line {
                    kind: line.kind,
                    old_no: line.old_no,
                    new_no: line.new_no,
                    text: text.to_string(),
                    spans: if line.kind == LineKind::Removed {
                        old_spans
                    } else {
                        new_spans
                    },
                });
            }
        }
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_file_hunk_line_order_and_totals_add_up() {
        let files = mergeline_git::diff::parse(
            "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,2 +1,2 @@
-let a = 1;
+let a = 2;
 // same
diff --git a/b.txt b/b.txt
new file mode 100644
--- /dev/null
+++ b/b.txt
@@ -0,0 +1 @@
+hello
",
        );
        let model = build(&files, Highlight::Apply);
        let plain = build(&files, Highlight::Skip);
        assert_eq!(plain.rows.len(), model.rows.len());
        assert!(matches!(&plain.rows[2], Row::Line { spans, .. } if spans.is_empty()));
        assert_eq!(model.file_rows, [0, 5]);
        assert_eq!((model.added, model.removed), (2, 1));
        assert!(matches!(model.rows[1], Row::Hunk { .. }));
        match &model.rows[2] {
            Row::Line { kind, spans, .. } => {
                assert_eq!(*kind, LineKind::Removed);
                assert!(!spans.is_empty(), "rust lines are highlighted");
            }
            other => panic!("expected a line row, got {other:?}"),
        }
        match &model.rows[7] {
            Row::Line { spans, .. } => assert!(spans.is_empty(), "plain text has no spans"),
            other => panic!("expected a line row, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod timing {
    #[test]
    #[ignore = "prints timings; run by hand with --release -- --ignored --nocapture"]
    fn where_highlighting_time_goes() {
        use std::time::Instant;
        let files = mergeline_git::diff::parse(&crate::sample::diff_text(12_000));
        let t = Instant::now();
        let mut hl = crate::highlight::Highlighter::new();
        println!("load grammars: {:?}", t.elapsed());
        let t = Instant::now();
        let mut state = hl.start("a.rs").unwrap();
        hl.line(&mut state, "fn main() {}");
        println!("first line (compiles regexes): {:?}", t.elapsed());
        let t = Instant::now();
        let mut n = 0;
        for line in files.iter().flat_map(|f| &f.hunks).flat_map(|h| &h.lines) {
            hl.line(&mut state, &line.text);
            n += 1;
        }
        println!("{n} lines, one pass: {:?}", t.elapsed());
        let t = Instant::now();
        let mut starts = 0;
        for _ in 0..400 {
            let mut fresh = hl.start("a.rs").unwrap();
            hl.line(&mut fresh, "    let total = items.len();");
            starts += 1;
        }
        println!("{starts} fresh states, one line each: {:?}", t.elapsed());
        let t = Instant::now();
        let base = hl.start("a.rs").unwrap();
        for _ in 0..400 {
            let mut fresh = base.clone();
            hl.line(&mut fresh, "    let total = items.len();");
        }
        println!("400 cloned states, one line each: {:?}", t.elapsed());
        let t = Instant::now();
        super::build(&files, super::Highlight::Apply);
        println!("full build: {:?}", t.elapsed());
    }
}
