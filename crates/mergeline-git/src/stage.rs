//! Changing what is staged, discarding work, and committing.

use std::fmt::Write as _;

use mergeline_core::diff::{DiffFile, FileStatus, Hunk, LineKind};
use mergeline_core::repo::StatusEntry;

use crate::command::{GitError, GitResult};
use crate::repo::Repo;

/// Whether single hunks of this file can be staged, unstaged or discarded.
///
/// Only a modified text file qualifies. A new or deleted file is one hunk that
/// creates or removes the whole file, so the file-level actions cover it.
pub fn supports_hunk_actions(file: &DiffFile) -> bool {
    file.status == FileStatus::Modified && !file.binary
}

/// A patch that carries exactly one hunk of `file`.
pub(crate) fn hunk_patch(file: &DiffFile, hunk: &Hunk) -> String {
    let mut patch = String::new();
    let _ = writeln!(patch, "diff --git a/{} b/{}", file.old_path, file.new_path);
    let _ = writeln!(patch, "--- a/{}", file.old_path);
    let _ = writeln!(patch, "+++ b/{}", file.new_path);
    let _ = writeln!(
        patch,
        "@@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len
    );
    for line in &hunk.lines {
        let marker = match line.kind {
            LineKind::Context => ' ',
            LineKind::Added => '+',
            LineKind::Removed => '-',
        };
        let _ = writeln!(patch, "{marker}{}", line.text);
        if line.no_newline {
            patch.push_str("\\ No newline at end of file\n");
        }
    }
    patch
}

impl Repo {
    /// Stages everything about one path: an edit, a new file or a deletion.
    pub fn stage(&self, entry: &StatusEntry) -> GitResult<()> {
        self.git(&["add", "-A", "--", &entry.path]).map(drop)
    }

    /// Stages every change in the working tree.
    pub fn stage_all(&self) -> GitResult<()> {
        self.git(&["add", "-A"]).map(drop)
    }

    /// Takes one path's changes back out of the index; the files keep them.
    pub fn unstage(&self, entry: &StatusEntry) -> GitResult<()> {
        let mut args = vec!["reset", "-q", "--", entry.path.as_str()];
        // A staged rename is two index changes: the new path and the old one.
        args.extend(entry.orig_path.as_deref());
        self.git(&args).map(drop)
    }

    /// Empties the index of staged changes; the files keep them.
    pub fn unstage_all(&self) -> GitResult<()> {
        self.git(&["reset", "-q"]).map(drop)
    }

    /// Throws away one path's unstaged changes. An untracked file is deleted.
    /// This cannot be undone, so callers confirm with the user first.
    pub fn discard(&self, entry: &StatusEntry) -> GitResult<()> {
        if entry.untracked {
            self.git(&["clean", "-f", "-q", "--", &entry.path])
                .map(drop)
        } else {
            self.git(&["checkout", "--", &entry.path]).map(drop)
        }
    }

    /// Stages one hunk of an unstaged diff.
    pub fn stage_hunk(&self, file: &DiffFile, hunk: &Hunk) -> GitResult<()> {
        self.apply(
            &["apply", "--cached", "--whitespace=nowarn", "-"],
            file,
            hunk,
        )
    }

    /// Unstages one hunk of a staged diff.
    pub fn unstage_hunk(&self, file: &DiffFile, hunk: &Hunk) -> GitResult<()> {
        self.apply(
            &["apply", "--cached", "--reverse", "--whitespace=nowarn", "-"],
            file,
            hunk,
        )
    }

    /// Removes one hunk of an unstaged diff from the working tree. This cannot
    /// be undone, so callers confirm with the user first.
    pub fn discard_hunk(&self, file: &DiffFile, hunk: &Hunk) -> GitResult<()> {
        self.apply(
            &["apply", "--reverse", "--whitespace=nowarn", "-"],
            file,
            hunk,
        )
    }

    fn apply(&self, args: &[&str], file: &DiffFile, hunk: &Hunk) -> GitResult<()> {
        if !supports_hunk_actions(file) {
            return Err(GitError::Failed {
                command: "apply".to_string(),
                message: "This file can only be changed as a whole.".to_string(),
            });
        }
        self.git_with_input(args, hunk_patch(file, hunk).as_bytes())
            .map(drop)
    }

    /// Commits what is staged, or rewrites the last commit when `amend` is set.
    /// Returns the new commit's id.
    pub fn commit(&self, message: &str, amend: bool) -> GitResult<String> {
        if message.trim().is_empty() {
            return Err(GitError::Failed {
                command: "commit".to_string(),
                message: "Write a commit message first.".to_string(),
            });
        }
        let mut args = vec!["commit", "-q", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        self.git_with_input(&args, message.as_bytes())?;
        let head = self.git(&["rev-parse", "HEAD"])?;
        Ok(head.stdout.trim().to_string())
    }

    /// The full message of the last commit, to start an amend from.
    pub fn last_commit_message(&self) -> GitResult<String> {
        let output = self.git(&["log", "-1", "--format=%B"])?;
        Ok(output.stdout.trim_end().to_string())
    }
}
