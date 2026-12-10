//! Reading and changing the user's Git configuration, for the Settings page.

use std::path::PathBuf;

use crate::command::{GitResult, run};

/// How `git pull` combines the remote's commits with local ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullMode {
    /// Whatever Git does when nothing is configured.
    NotSet,
    Merge,
    Rebase,
    /// Refuse to pull when the two have diverged.
    FastForwardOnly,
}

impl PullMode {
    pub fn id(self) -> &'static str {
        match self {
            PullMode::NotSet => "",
            PullMode::Merge => "merge",
            PullMode::Rebase => "rebase",
            PullMode::FastForwardOnly => "ff-only",
        }
    }

    pub fn from_id(id: &str) -> PullMode {
        match id {
            "merge" => PullMode::Merge,
            "rebase" => PullMode::Rebase,
            "ff-only" => PullMode::FastForwardOnly,
            _ => PullMode::NotSet,
        }
    }
}

/// One Git configuration file: the user's own, or a named file in tests.
#[derive(Debug, Clone, Default)]
pub struct GitConfig {
    file: Option<PathBuf>,
}

impl GitConfig {
    /// The user's configuration (`git config --global`).
    pub fn global() -> Self {
        Self::default()
    }

    pub fn file(path: PathBuf) -> Self {
        Self { file: Some(path) }
    }

    fn git(&self, arguments: &[&str], accepted: &[i32]) -> GitResult<String> {
        let file = self.file.as_ref().map(|path| path.display().to_string());
        let mut all = vec!["config"];
        match &file {
            Some(path) => all.extend(["--file", path]),
            None => all.push("--global"),
        }
        all.extend(arguments);
        Ok(run(&std::env::temp_dir(), &all, None, accepted)?.stdout)
    }

    /// The value of `key`, or `None` if it is not set here.
    pub fn get(&self, key: &str) -> Option<String> {
        // `git config --get` exits 1 for a key that is not set.
        let value = self.git(&["--get", key], &[1]).ok()?;
        let value = value.trim_end_matches(['\n', '\r']);
        (!value.is_empty()).then(|| value.to_string())
    }

    /// Sets `key`, or removes it when `value` is empty.
    pub fn set(&self, key: &str, value: &str) -> GitResult<()> {
        if value.trim().is_empty() {
            // Exit 5: the key was not set to begin with.
            self.git(&["--unset", key], &[5]).map(drop)
        } else {
            self.git(&[key, value.trim()], &[]).map(drop)
        }
    }

    pub fn pull_mode(&self) -> PullMode {
        match (
            self.get("pull.ff").as_deref(),
            self.get("pull.rebase").as_deref(),
        ) {
            (Some("only"), _) => PullMode::FastForwardOnly,
            (_, Some("true")) => PullMode::Rebase,
            (_, Some("false")) => PullMode::Merge,
            _ => PullMode::NotSet,
        }
    }

    pub fn set_pull_mode(&self, mode: PullMode) -> GitResult<()> {
        let (ff, rebase) = match mode {
            PullMode::NotSet => ("", ""),
            PullMode::Merge => ("", "false"),
            PullMode::Rebase => ("", "true"),
            PullMode::FastForwardOnly => ("only", ""),
        };
        self.set("pull.ff", ff)?;
        self.set("pull.rebase", rebase)
    }
}

/// The installed Git's version, e.g. `2.54.0`.
pub fn version() -> Option<String> {
    let output = run(&std::env::temp_dir(), &["--version"], None, &[]).ok()?;
    let text = output
        .stdout
        .trim()
        .strip_prefix("git version ")?
        .to_string();
    Some(text)
}
