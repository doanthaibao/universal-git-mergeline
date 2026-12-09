//! Services the operating system provides: the folder picker and the place
//! where the list of recent repositories is kept.

use std::path::PathBuf;

/// How many recent repositories are remembered.
const RECENT_LIMIT: usize = 12;

/// Asks the user for a folder. `None` if they cancel.
pub async fn pick_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Open a repository")
        .pick_folder()
        .await
        .map(|folder| folder.path().to_path_buf())
}

/// Where Mergeline keeps its own files. `MERGELINE_CONFIG_DIR` overrides the
/// system location, so tests never touch the user's real list.
fn config_dir() -> Option<PathBuf> {
    match std::env::var_os("MERGELINE_CONFIG_DIR") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => dirs::config_dir().map(|dir| dir.join("Mergeline")),
    }
}

/// Recently opened repositories, most recent first.
pub fn load_recent() -> Vec<PathBuf> {
    config_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("recent.json")).ok())
        .and_then(|text| serde_json::from_str::<Vec<PathBuf>>(&text).ok())
        .unwrap_or_default()
}

/// Returns `recent` with `path` moved to the front, and saves the list.
/// Failing to save only costs the convenience, so it is not reported.
pub fn remember(mut recent: Vec<PathBuf>, path: PathBuf) -> Vec<PathBuf> {
    recent.retain(|other| *other != path);
    recent.insert(0, path);
    recent.truncate(RECENT_LIMIT);
    if let Some(dir) = config_dir()
        && std::fs::create_dir_all(&dir).is_ok()
        && let Ok(text) = serde_json::to_string_pretty(&recent)
    {
        let _ = std::fs::write(dir.join("recent.json"), text);
    }
    recent
}

/// Opens `url` in the user's default browser. Only web addresses are opened:
/// the address comes from a forge's answer, and anything else could start
/// another program.
pub fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    let (program, arguments): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(target_os = "windows") {
        ("cmd", &["/C", "start", ""])
    } else {
        ("xdg-open", &[])
    };
    let _ = std::process::Command::new(program)
        .args(arguments)
        .arg(url)
        .spawn();
}
