//! Talking to remotes: fetch, pull and push.

use crate::command::{GitError, GitResult, run_with_progress};
use crate::repo::Repo;

impl Repo {
    /// Fetches every remote and drops remote branches that no longer exist.
    pub fn fetch(&self, on_progress: impl FnMut(&str)) -> GitResult<String> {
        run_with_progress(
            self.root(),
            &["fetch", "--all", "--prune", "--progress"],
            on_progress,
        )
    }

    /// Pulls the current branch from its upstream, the way the user's Git
    /// configuration says to combine the two.
    pub fn pull(&self, on_progress: impl FnMut(&str)) -> GitResult<String> {
        run_with_progress(self.root(), &["pull", "--progress"], on_progress)
    }

    /// Pushes the current branch. A branch with no upstream is published to
    /// `origin` (or the only remote) and set to track it.
    pub fn push(&self, on_progress: impl FnMut(&str)) -> GitResult<String> {
        if self.status()?.head.upstream.is_some() {
            return run_with_progress(self.root(), &["push", "--progress"], on_progress);
        }
        let remotes = self.git(&["remote"])?.stdout;
        let remote = remotes
            .lines()
            .find(|name| *name == "origin")
            .or_else(|| remotes.lines().next())
            .ok_or_else(|| GitError::Failed {
                command: "push".to_string(),
                message: "This repository has no remote to push to.".to_string(),
            })?;
        run_with_progress(
            self.root(),
            &["push", "--progress", "-u", remote, "HEAD"],
            on_progress,
        )
    }
}
