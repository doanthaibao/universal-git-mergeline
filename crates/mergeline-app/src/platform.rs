//! Services the operating system provides: the folder picker and the place
//! where the list of recent repositories is kept.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The app's name, as shown to the user.
pub const APP_NAME: &str = "Universal Git Mergeline";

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
        None => {
            let base = dirs::config_dir()?;
            let folder = base.join(APP_NAME);
            // Carry over what was saved under the app's first name.
            let earlier = base.join("Mergeline");
            if !folder.exists() && earlier.is_dir() {
                let _ = std::fs::rename(&earlier, &folder);
            }
            Some(folder)
        }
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

/// Runs a shell script in a new Terminal window, for steps that ask the user
/// questions. A `.command` file opens in Terminal by itself, so the app needs
/// no permission to control another program.
pub fn run_in_terminal(name: &str, script: &str) -> std::io::Result<()> {
    let path = std::env::temp_dir().join(format!("mergeline-{name}.command"));
    std::fs::write(&path, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    std::process::Command::new("open")
        .arg(&path)
        .spawn()
        .map(drop)
}

/// Which colours the app uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follow the operating system's light or dark appearance.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    /// The value of the page's `data-theme` attribute; empty for `System`,
    /// which leaves the choice to the stylesheet's media query.
    pub fn attribute(self) -> &'static str {
        match self {
            Theme::System => "",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn from_attribute(value: &str) -> Theme {
        match value {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        }
    }
}

/// Editors the app can open files in, by the name macOS knows them by.
pub const EDITORS: &[&str] = &[
    "Visual Studio Code",
    "Cursor",
    "Zed",
    "Sublime Text",
    "Xcode",
];
/// Terminal apps the app can open a repository in.
pub const TERMINALS: &[&str] = &["Terminal", "iTerm", "Warp", "Ghostty"];

/// Whether an app of this name is installed. With `MERGELINE_OPEN_LOG` set
/// (tests), every app counts as installed.
pub fn app_installed(name: &str) -> bool {
    if std::env::var_os("MERGELINE_OPEN_LOG").is_some() {
        return true;
    }
    let home = dirs::home_dir().unwrap_or_default();
    [
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        home.join("Applications"),
    ]
    .iter()
    .any(|folder| folder.join(format!("{name}.app")).exists())
}

/// The app to use from `apps`: the chosen one if it is installed, otherwise
/// the first that is.
pub fn chosen_app(apps: &'static [&'static str], choice: u8) -> Option<&'static str> {
    let picked = usize::from(choice)
        .checked_sub(1)
        .and_then(|index| apps.get(index).copied());
    picked
        .filter(|name| app_installed(name))
        .or_else(|| apps.iter().copied().find(|name| app_installed(name)))
}

/// Opens `path` in the app called `app`. With `MERGELINE_OPEN_LOG` set, the
/// request is written to that file and nothing is opened.
pub fn open_in_app(app: &str, path: &std::path::Path) -> Result<(), String> {
    if let Some(log) = std::env::var_os("MERGELINE_OPEN_LOG") {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|err| err.to_string())?;
        return writeln!(file, "{app}\t{}", path.display()).map_err(|err| err.to_string());
    }
    let status = std::process::Command::new("open")
        .arg("-a")
        .arg(app)
        .arg(path)
        .status()
        .map_err(|err| format!("{app} could not be started: {err}."))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{app} did not open {}.", path.display()))
    }
}

/// How text and code are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Size of the interface's text, in pixels.
    pub text_size: u8,
    /// Size of code in diffs, in pixels.
    pub code_size: u8,
    /// Tighter rows in lists.
    pub compact: bool,
    /// Colour code by its syntax.
    pub highlight: bool,
    /// How many columns a tab takes in a diff.
    pub tab_width: u8,
    /// Leave lines that differ only in spacing out of local diffs.
    pub hide_whitespace: bool,
    /// The editor to open files in: a position in [`EDITORS`] counted from
    /// one, or zero for the first one installed.
    pub editor: u8,
    /// The terminal app, chosen the same way from [`TERMINALS`].
    pub terminal: u8,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            text_size: 13,
            code_size: 12,
            compact: false,
            highlight: true,
            tab_width: 4,
            hide_whitespace: false,
            editor: 0,
            terminal: 0,
        }
    }
}

impl Prefs {
    pub const TEXT_SIZES: [u8; 4] = [12, 13, 14, 15];
    /// A diff row is 20 pixels tall, which bounds the code that fits in it.
    pub const CODE_SIZES: [u8; 4] = [11, 12, 13, 14];
    pub const TAB_WIDTHS: [u8; 3] = [2, 4, 8];

    /// The same preferences with any value outside its choices put back to
    /// the default, so a hand-edited file cannot break the layout.
    pub fn checked(self) -> Prefs {
        let default = Prefs::default();
        let pick = |value: u8, allowed: &[u8], fallback: u8| {
            if allowed.contains(&value) {
                value
            } else {
                fallback
            }
        };
        Prefs {
            text_size: pick(self.text_size, &Self::TEXT_SIZES, default.text_size),
            code_size: pick(self.code_size, &Self::CODE_SIZES, default.code_size),
            tab_width: pick(self.tab_width, &Self::TAB_WIDTHS, default.tab_width),
            editor: if usize::from(self.editor) > EDITORS.len() {
                0
            } else {
                self.editor
            },
            terminal: if usize::from(self.terminal) > TERMINALS.len() {
                0
            } else {
                self.terminal
            },
            ..self
        }
    }

    /// JavaScript that applies the sizes and density to the page.
    pub fn script(self) -> String {
        let prefs = self.checked();
        format!(
            "{{ const root = document.documentElement; \
             root.style.setProperty('--ui-size', '{}px'); \
             root.style.setProperty('--code-size', '{}px'); \
             root.style.setProperty('--tab', '{}'); \
             root.dataset.density = '{}'; }}",
            prefs.text_size,
            prefs.code_size,
            prefs.tab_width,
            if prefs.compact {
                "compact"
            } else {
                "comfortable"
            }
        )
    }
}

/// The preferences in force, for code that is not a component.
static PREFS: std::sync::RwLock<Option<Prefs>> = std::sync::RwLock::new(None);

pub fn prefs() -> Prefs {
    PREFS.read().ok().and_then(|held| *held).unwrap_or_default()
}

pub fn set_prefs(prefs: Prefs) {
    if let Ok(mut held) = PREFS.write() {
        *held = Some(prefs.checked());
    }
}

/// What the app shows when it starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Launch {
    /// Reopen the repository that was open last.
    #[default]
    #[serde(rename = "last")]
    LastRepository,
    Welcome,
    Reviews,
}

impl Launch {
    pub fn from_id(value: &str) -> Launch {
        match value {
            "welcome" => Launch::Welcome,
            "reviews" => Launch::Reviews,
            _ => Launch::LastRepository,
        }
    }
}

/// Forgets every recent repository.
pub fn clear_recent() {
    if let Some(dir) = config_dir() {
        let _ = std::fs::remove_file(dir.join("recent.json"));
    }
}

/// Shows a folder in the Finder.
pub fn reveal(path: &str) {
    if !path.is_empty() {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
}

/// What the user has chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: Theme,
    /// Look for a newer version each time the app starts.
    #[serde(default = "yes")]
    pub check_updates: bool,
    #[serde(default)]
    pub launch: Launch,
    #[serde(default)]
    pub prefs: Prefs,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::default(),
            check_updates: true,
            launch: Launch::default(),
            prefs: Prefs::default(),
        }
    }
}

/// The saved settings, or the defaults if none were saved or they are unreadable.
pub fn load_settings() -> Settings {
    let mut settings: Settings = config_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("settings.json")).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    settings.prefs = settings.prefs.checked();
    set_prefs(settings.prefs);
    settings
}

/// Saves the settings. Failing to save only costs the choice at next launch.
pub fn save_settings(settings: Settings) {
    if let Some(dir) = config_dir()
        && std::fs::create_dir_all(&dir).is_ok()
        && let Ok(text) = serde_json::to_string_pretty(&settings)
    {
        let _ = std::fs::write(dir.join("settings.json"), text);
    }
}

/// Viewed marks: request label → file path → fingerprint of the diff that
/// was marked.
pub type ViewedStore = std::collections::HashMap<String, std::collections::HashMap<String, String>>;

pub fn load_viewed() -> ViewedStore {
    config_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("viewed.json")).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Saves the viewed marks. Failing to save only costs the marks at next launch.
pub fn save_viewed(store: &ViewedStore) {
    if let Some(dir) = config_dir()
        && std::fs::create_dir_all(&dir).is_ok()
        && let Ok(text) = serde_json::to_string(store)
    {
        let _ = std::fs::write(dir.join("viewed.json"), text);
    }
}

/// The folder Mergeline keeps its files in, for display.
pub fn config_path() -> String {
    config_dir().map_or_else(String::new, |dir| dir.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_tolerate_missing_or_unknown_fields() {
        let dark = Settings {
            theme: Theme::Dark,
            check_updates: false,
            launch: Launch::Reviews,
            prefs: Prefs::default(),
        };
        let text = serde_json::to_string(&dark).unwrap();
        assert!(
            text.starts_with(
                r#"{"theme":"dark","check_updates":false,"launch":"reviews","prefs":{"#
            )
        );
        let odd: Settings =
            serde_json::from_str(r#"{"prefs":{"text_size":90,"tab_width":3,"compact":true}}"#)
                .unwrap();
        let checked = odd.prefs.checked();
        assert_eq!(
            (checked.text_size, checked.tab_width, checked.compact),
            (13, 4, true)
        );
        assert_eq!(checked.code_size, 12, "a missing field takes its default");
        assert!(
            Prefs {
                compact: true,
                ..Prefs::default()
            }
            .script()
            .contains("density = 'compact'")
        );
        assert_eq!(Launch::from_id("welcome"), Launch::Welcome);
        assert_eq!(Launch::from_id("anything else"), Launch::LastRepository);
        assert!(
            serde_json::from_str::<Settings>(r#"{"theme":"dark"}"#)
                .unwrap()
                .check_updates
        );
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), dark);
        assert_eq!(
            serde_json::from_str::<Settings>("{}").unwrap(),
            Settings::default()
        );
        assert_eq!(
            serde_json::from_str::<Settings>(r#"{"theme":"light","later":1}"#)
                .unwrap()
                .theme,
            Theme::Light
        );
        assert_eq!(Theme::from_attribute(Theme::Dark.attribute()), Theme::Dark);
        assert_eq!(Theme::from_attribute(""), Theme::System);
    }
}
