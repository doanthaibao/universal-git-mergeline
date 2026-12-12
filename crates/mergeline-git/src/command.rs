//! Runs the `git` binary. Every Git operation in Mergeline goes through here.

use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Why a Git operation did not succeed.
#[derive(Debug)]
pub enum GitError {
    /// The folder is not inside a Git repository.
    NotARepository(PathBuf),
    /// `git` could not be started at all.
    Spawn(std::io::Error),
    /// `git` ran and reported failure.
    Failed {
        /// The subcommand that failed, e.g. `commit`.
        command: String,
        /// What Git printed to explain itself.
        message: String,
    },
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::NotARepository(path) => {
                write!(f, "{} is not a Git repository.", path.display())
            }
            GitError::Spawn(err) => write!(f, "Git could not be started: {err}."),
            GitError::Failed { command, message } if message.is_empty() => {
                write!(f, "git {command} failed.")
            }
            GitError::Failed { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for GitError {}

pub type GitResult<T> = Result<T, GitError>;

/// What a finished `git` process printed.
#[derive(Debug)]
pub(crate) struct Output {
    pub stdout: String,
    pub code: i32,
}

/// Builds a `git` invocation in `dir` with the settings every call shares.
fn base(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        // Paths come back as written, not octal-escaped; output is never coloured.
        .args(["-c", "core.quotePath=false", "-c", "color.ui=false"])
        // Never wait on a terminal or an editor that the app does not have.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_MERGE_AUTOEDIT", "no")
        // Messages are parsed and shown in one language.
        .env("LC_ALL", "C");
    command
}

/// Git's explanation with the `error:`/`fatal:` tags and hint lines removed.
fn clean_message(stderr: &str) -> String {
    stderr
        .lines()
        .filter(|line| !line.starts_with("hint:"))
        .map(|line| {
            line.strip_prefix("fatal: ")
                .or_else(|| line.strip_prefix("error: "))
                .unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn failure(args: &[&str], stderr: &str) -> GitError {
    GitError::Failed {
        command: args.first().copied().unwrap_or_default().to_string(),
        message: clean_message(stderr),
    }
}

/// Runs `git <args>` in `dir`, feeding `stdin` if given. Exit codes listed in
/// `accepted` count as success alongside zero.
pub(crate) fn run(
    dir: &Path,
    args: &[&str],
    stdin: Option<&[u8]>,
    accepted: &[i32],
) -> GitResult<Output> {
    let mut command = base(dir);
    command
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(GitError::Spawn)?;
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        // A failed write means git exited early; its stderr says why.
        let _ = pipe.write_all(input);
    }
    let output = child.wait_with_output().map_err(GitError::Spawn)?;
    let code = output.status.code().unwrap_or(-1);
    if code != 0 && !accepted.contains(&code) {
        return Err(failure(args, &String::from_utf8_lossy(&output.stderr)));
    }
    Ok(Output {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        code,
    })
}

/// Runs a long operation (fetch, pull, push), passing each progress line Git
/// writes to `on_progress` as it arrives. Returns Git's closing messages.
pub(crate) fn run_with_progress(
    dir: &Path,
    args: &[&str],
    on_progress: impl FnMut(&str),
) -> GitResult<String> {
    run_with_progress_env(dir, args, &[], on_progress)
}

/// `run_with_progress` with extra environment, for one-off settings that must
/// not be visible in the command line.
pub(crate) fn run_with_progress_env(
    dir: &Path,
    args: &[&str],
    env: &[(String, String)],
    mut on_progress: impl FnMut(&str),
) -> GitResult<String> {
    let mut command = base(dir);
    command
        .args(args)
        .envs(env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(GitError::Spawn)?;
    let mut stderr = child.stderr.take().expect("stderr was piped");
    // Progress is rewritten in place with carriage returns; lasting messages
    // end with a newline. Only the lasting ones are kept for the result.
    let mut kept = String::new();
    let mut segment = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = stderr.read(&mut buffer).map_err(GitError::Spawn)?;
        if read == 0 {
            break;
        }
        for &byte in &buffer[..read] {
            if byte == b'\r' || byte == b'\n' {
                let text = String::from_utf8_lossy(&segment);
                let text = text.trim();
                if !text.is_empty() {
                    on_progress(text);
                    if byte == b'\n' {
                        kept.push_str(text);
                        kept.push('\n');
                    }
                }
                segment.clear();
            } else {
                segment.push(byte);
            }
        }
    }
    let status = child.wait().map_err(GitError::Spawn)?;
    if status.success() {
        Ok(kept.trim().to_string())
    } else {
        Err(failure(args, &kept))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_lose_tags_and_hints() {
        let stderr = "error: pathspec 'x' did not match\nhint: try something\nfatal: giving up\n";
        assert_eq!(
            clean_message(stderr),
            "pathspec 'x' did not match\ngiving up"
        );
    }

    #[test]
    fn a_failed_command_reports_gits_words() {
        let dir = std::env::temp_dir();
        let err = run(
            &dir,
            &["rev-parse", "--verify", "no-such-ref-zz"],
            None,
            &[],
        )
        .unwrap_err();
        assert!(matches!(err, GitError::Failed { ref command, .. } if command == "rev-parse"));
    }
}
