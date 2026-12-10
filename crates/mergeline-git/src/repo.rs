//! A repository on disk: opening it, and reading its status and diffs.

use std::path::{Path, PathBuf};

use mergeline_core::diff::DiffFile;
use mergeline_core::repo::{Status, StatusEntry};

use crate::command::{GitError, GitResult, Output, run};
use crate::{diff, status};

/// Which comparison a file's diff shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffSide {
    /// Staged changes: the index against the last commit.
    Staged,
    /// Unstaged changes: the working tree against the index.
    Unstaged,
}

/// A Git repository, identified by the top folder of its working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    root: PathBuf,
}

impl Repo {
    /// Opens the repository that contains `path`.
    pub fn open(path: &Path) -> GitResult<Repo> {
        let not_a_repo = || GitError::NotARepository(path.to_path_buf());
        if !path.is_dir() {
            return Err(not_a_repo());
        }
        let output =
            run(path, &["rev-parse", "--show-toplevel"], None, &[]).map_err(|err| match err {
                GitError::Failed { .. } => not_a_repo(),
                other => other,
            })?;
        let root = output.stdout.trim_end_matches(['\n', '\r']);
        if root.is_empty() {
            // A bare repository has no working tree to show.
            return Err(not_a_repo());
        }
        Ok(Repo {
            root: PathBuf::from(root),
        })
    }

    /// The top folder of the working tree.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder's name, for titles.
    pub fn name(&self) -> String {
        self.root.file_name().map_or_else(
            || self.root.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    pub(crate) fn git(&self, args: &[&str]) -> GitResult<Output> {
        run(&self.root, args, None, &[])
    }

    pub(crate) fn git_with_input(&self, args: &[&str], input: &[u8]) -> GitResult<Output> {
        run(&self.root, args, Some(input), &[])
    }

    /// The working tree status, untracked files listed one by one.
    pub fn status(&self) -> GitResult<Status> {
        // Reading status must not take the index lock away from a Git command
        // the user is running in a terminal at the same moment.
        let output = run(
            &self.root,
            &[
                "--no-optional-locks",
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
            ],
            None,
            &[],
        )?;
        Ok(status::parse(&output.stdout))
    }

    /// The diff of one status entry on the given side.
    pub fn diff_entry(&self, entry: &StatusEntry, side: DiffSide) -> GitResult<Vec<DiffFile>> {
        self.diff_entry_with(entry, side, false)
    }

    /// As [`Repo::diff_entry`]; with `ignore_whitespace`, lines that differ
    /// only in spacing are left out. Such a diff is for reading: its hunks do
    /// not apply.
    pub fn diff_entry_with(
        &self,
        entry: &StatusEntry,
        side: DiffSide,
        ignore_whitespace: bool,
    ) -> GitResult<Vec<DiffFile>> {
        let mut base = vec!["diff", "--no-color", "--no-ext-diff", "-M"];
        if ignore_whitespace {
            base.push("-w");
        }
        let output = match side {
            DiffSide::Staged => {
                let mut args = base.clone();
                args.extend(["--cached", "--", &entry.path]);
                // Both names, or Git shows a rename as an unrelated add.
                args.extend(entry.orig_path.as_deref());
                self.git(&args)?
            }
            DiffSide::Unstaged if entry.untracked => {
                // Git has no index entry to compare with, so compare with
                // nothing. `--no-index` exits 1 when the files differ.
                let mut args = base.clone();
                args.extend(["--no-index", "--", "/dev/null", &entry.path]);
                run(&self.root, &args, None, &[1])?
            }
            DiffSide::Unstaged => {
                let mut args = base.clone();
                args.extend(["--", &entry.path]);
                self.git(&args)?
            }
        };
        Ok(diff::parse(&output.stdout))
    }
}
