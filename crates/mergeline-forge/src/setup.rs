//! Helping the user get a forge's command-line tool installed and signed in,
//! since that sign-in is the one Mergeline uses.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use mergeline_core::review::ForgeKind;

/// Folders checked for tools besides `PATH`: an app started from the Finder
/// gets a short `PATH` without Homebrew's folders.
const EXTRA_FOLDERS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// The command-line tool each forge publishes.
pub fn tool_name(kind: ForgeKind) -> Option<&'static str> {
    match kind {
        ForgeKind::GitHub => Some("gh"),
        ForgeKind::GitLab => Some("glab"),
        ForgeKind::Bitbucket => None,
    }
}

/// Where to read about installing the tool by hand.
pub fn install_page(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::GitHub => "https://cli.github.com",
        ForgeKind::GitLab => "https://docs.gitlab.com/cli/",
        // Bitbucket has no tool to install; sign-in is a pasted token.
        ForgeKind::Bitbucket => "https://bitbucket.org",
    }
}

/// The folders searched for tools. `MERGELINE_TOOL_DIRS` (colon-separated)
/// replaces them all, so a test can present a machine with nothing installed.
fn search_folders() -> Vec<PathBuf> {
    if let Some(only) = std::env::var_os("MERGELINE_TOOL_DIRS") {
        return std::env::split_paths(&only).collect();
    }
    let mut folders: Vec<PathBuf> = EXTRA_FOLDERS.iter().map(PathBuf::from).collect();
    if let Some(path) = std::env::var_os("PATH") {
        folders.extend(std::env::split_paths(&path));
    }
    folders
}

/// The full path of `tool`, if it is installed.
pub fn find_tool(tool: &str) -> Option<PathBuf> {
    search_folders()
        .into_iter()
        .map(|folder| folder.join(tool))
        .find(|path| path.is_file())
}

/// What stands between the user and a working sign-in for one forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolStatus {
    pub kind: ForgeKind,
    /// The forge tool's path, if it is installed.
    pub tool: Option<PathBuf>,
    /// Homebrew's path, if it is installed; it can install the tool.
    pub homebrew: Option<PathBuf>,
}

pub fn tool_status(kind: ForgeKind) -> ToolStatus {
    ToolStatus {
        kind,
        tool: tool_name(kind).and_then(find_tool),
        homebrew: find_tool("brew"),
    }
}

/// Installs the forge's tool with Homebrew. Returns what Homebrew printed if
/// it fails.
pub fn install_with_homebrew(kind: ForgeKind) -> Result<(), String> {
    let brew = find_tool("brew").ok_or("Homebrew is not installed.")?;
    let Some(tool) = tool_name(kind) else {
        return Err("This forge has no tool to install.".to_string());
    };
    let output = Command::new(brew)
        .args(["install", tool])
        .stdin(Stdio::null())
        // Homebrew's own housekeeping can take minutes and is not needed here.
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .output()
        .map_err(|err| format!("Homebrew could not be started: {err}."))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let last = said
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    Err(format!("Homebrew could not install {tool}. {last}"))
}

/// A shell script that signs in to `host` with the tool at `tool`. Signing in
/// asks questions and opens a browser, so it has to run in a terminal.
pub fn sign_in_script(kind: ForgeKind, tool: &Path, host: &str) -> String {
    let tool = tool.display().to_string().replace('\'', r"'\''");
    let host = host.replace('\'', r"'\''");
    let what = kind.name();
    format!(
        "#!/bin/sh\n\
         echo 'Signing in to {what} ({host}) for Universal Git Mergeline.'\n\
         echo\n\
         '{tool}' auth login --hostname '{host}'\n\
         echo\n\
         echo 'Done. Go back to the app and press \"Check accounts\". You can close this window.'\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_forge_names_its_tool_and_sign_in_command() {
        assert_eq!(tool_name(ForgeKind::GitHub), Some("gh"));
        assert_eq!(tool_name(ForgeKind::GitLab), Some("glab"));
        assert_eq!(tool_name(ForgeKind::Bitbucket), None);
        let script = sign_in_script(
            ForgeKind::GitLab,
            Path::new("/opt/homebrew/bin/glab"),
            "gitlab.com",
        );
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains("'/opt/homebrew/bin/glab' auth login --hostname 'gitlab.com'\n"));
        assert!(script.contains("Signing in to GitLab (gitlab.com)"));
    }

    #[test]
    fn a_quote_in_a_path_cannot_break_out_of_the_script() {
        let script = sign_in_script(ForgeKind::GitHub, Path::new("/odd'dir/gh"), "github.com");
        assert!(script.contains(r"'/odd'\''dir/gh' auth login"));
    }

    #[test]
    fn a_tool_is_found_only_where_it_exists() {
        // `sh` is on every machine these tests run on; the other name is not.
        assert!(find_tool("sh").is_some());
        assert!(find_tool("no-such-tool-zz").is_none());
    }
}
