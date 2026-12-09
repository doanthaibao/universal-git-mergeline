//! Finds the token a forge's own command-line tool already holds, so signing
//! in once with `gh` or `glab` is enough.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use mergeline_core::review::ForgeKind;

use crate::Account;

/// The token for `account`, from the environment or the forge's tool.
pub(crate) fn find(account: &Account) -> Option<String> {
    let (variables, tool, arguments): (&[&str], &str, Vec<&str>) = match account.kind {
        ForgeKind::GitHub => (
            &["GITHUB_TOKEN", "GH_TOKEN"],
            "gh",
            vec!["auth", "token", "--hostname", &account.host],
        ),
        ForgeKind::GitLab => (
            &["GITLAB_TOKEN"],
            "glab",
            vec!["config", "get", "token", "--host", &account.host],
        ),
    };
    variables
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .or_else(|| run(tool, &arguments))
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

/// Runs `tool` and returns its output, or `None` if it is missing or fails.
fn run(tool: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(locate(tool))
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Where `tool` lives. An app started from the Finder gets a short `PATH`
/// without Homebrew's folders, so those are checked as well.
fn locate(tool: &str) -> PathBuf {
    ["/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .map(|folder| PathBuf::from(folder).join(tool))
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(tool))
}
