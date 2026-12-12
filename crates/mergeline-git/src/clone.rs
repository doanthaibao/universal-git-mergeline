//! Cloning a repository from a forge.

use std::path::Path;

use crate::command::{GitError, GitResult, run_with_progress_env};

/// Clones `url` into `dest`, reporting progress as it happens.
///
/// `authorization` — the value of an `Authorization` header, when the forge
/// needs one — travels in the process environment as a one-off Git setting,
/// so the token is never written into the new repository's configuration and
/// never appears in the command line that other tools can observe.
pub fn clone_repository(
    url: &str,
    dest: &Path,
    authorization: Option<&str>,
    on_progress: impl FnMut(&str),
) -> GitResult<()> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("/"));
    if !parent.is_dir() {
        return Err(GitError::Failed {
            command: "clone".to_string(),
            message: format!("The folder {} does not exist.", parent.display()),
        });
    }
    let env: Vec<(String, String)> = match authorization {
        Some(value) if !value.is_empty() => vec![
            ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
            (
                "GIT_CONFIG_KEY_0".to_string(),
                "http.extraHeader".to_string(),
            ),
            (
                "GIT_CONFIG_VALUE_0".to_string(),
                format!("Authorization: {value}"),
            ),
        ],
        _ => Vec::new(),
    };
    let target = dest.to_string_lossy().to_string();
    run_with_progress_env(
        parent,
        &["clone", "--progress", url, &target],
        &env,
        on_progress,
    )?;
    Ok(())
}
