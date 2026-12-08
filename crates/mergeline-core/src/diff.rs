//! A parsed diff: files, their hunks, and the lines inside each hunk.

/// What a single diff line does to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

/// One line of a hunk, with its position on each side of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    /// 1-based line number in the old file; `None` for an added line.
    pub old_no: Option<u32>,
    /// 1-based line number in the new file; `None` for a removed line.
    pub new_no: Option<u32>,
    /// The line's content without its `+`, `-` or space marker and newline.
    pub text: String,
    /// The file ends at this line with no trailing newline.
    pub no_newline: bool,
}

/// A contiguous block of changes, as introduced by an `@@` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    /// The text after the second `@@`, usually the enclosing function.
    pub section: String,
    pub lines: Vec<DiffLine>,
}

/// How a file changed as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
}

/// One file's part of a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffFile {
    /// Path before the change; equals `new_path` unless the file was renamed.
    pub old_path: String,
    pub new_path: String,
    pub status: FileStatus,
    /// Git reported the file as binary, so it carries no hunks.
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

impl DiffFile {
    /// The path to show for this file: the new one, or the old one if deleted.
    pub fn display_path(&self) -> &str {
        if self.status == FileStatus::Deleted {
            &self.old_path
        } else {
            &self.new_path
        }
    }

    /// Counts of added and removed lines across all hunks.
    pub fn stats(&self) -> (usize, usize) {
        let mut added = 0;
        let mut removed = 0;
        for line in self.hunks.iter().flat_map(|h| &h.lines) {
            match line.kind {
                LineKind::Added => added += 1,
                LineKind::Removed => removed += 1,
                LineKind::Context => {}
            }
        }
        (added, removed)
    }
}
