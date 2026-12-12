//! Finds how to sign in to a forge: a token the environment or the forge's
//! own command-line tool already holds, or one the user pasted, kept in the
//! system's credential store.

use std::process::{Command, Stdio};

use mergeline_core::review::ForgeKind;

use crate::Account;

/// How one account is signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Secret {
    /// A bearer token, as GitHub and GitLab take.
    Token(String),
    /// A user name and token together, as Bitbucket's basic auth asks.
    UserToken(String, String),
}

/// The credential store for `account`, as JSON with a `token` and, where the
/// forge needs one, a `user`. Tests (`MERGELINE_NO_KEYRING`) use files under
/// the configuration folder instead of the real store, so the paste flow can
/// be exercised without touching anyone's keychain.
fn keychain(account: &Account) -> Option<Secret> {
    let text = read_store(account)?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let token = value.get("token")?.as_str()?.to_string();
    match value.get("user").and_then(serde_json::Value::as_str) {
        Some(user) => Some(Secret::UserToken(user.to_string(), token)),
        None => Some(Secret::Token(token)),
    }
}

fn read_store(account: &Account) -> Option<String> {
    let key = format!("{}:{}", kind_key(account.kind), account.host);
    if std::env::var_os("MERGELINE_NO_KEYRING").is_some() {
        let dir = std::env::var_os("MERGELINE_CONFIG_DIR")?;
        let path = std::path::Path::new(&dir).join("secrets").join(&key);
        return std::fs::read_to_string(path).ok();
    }
    let entry = keyring::Entry::new("universal-git-desktop", &key).ok()?;
    entry.get_password().ok()
}

fn write_store(account: &Account, value: &str) -> Result<(), String> {
    let key = format!("{}:{}", kind_key(account.kind), account.host);
    if std::env::var_os("MERGELINE_NO_KEYRING").is_some() {
        let Some(dir) = std::env::var_os("MERGELINE_CONFIG_DIR") else {
            return Err("The credential store is not available.".to_string());
        };
        let folder = std::path::Path::new(&dir).join("secrets");
        std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
        return std::fs::write(folder.join(&key), value).map_err(|err| err.to_string());
    }
    let entry = keyring::Entry::new("universal-git-desktop", &key)
        .map_err(|err| format!("The credential store is not available: {err}"))?;
    entry
        .set_password(value)
        .map_err(|err| format!("The token could not be saved: {err}"))
}

fn clear_store(account: &Account) -> Result<(), String> {
    let key = format!("{}:{}", kind_key(account.kind), account.host);
    if std::env::var_os("MERGELINE_NO_KEYRING").is_some() {
        if let Some(dir) = std::env::var_os("MERGELINE_CONFIG_DIR") {
            let path = std::path::Path::new(&dir).join("secrets").join(&key);
            if path.exists() {
                std::fs::remove_file(path).map_err(|err| err.to_string())?;
            }
        }
        return Ok(());
    }
    let entry = keyring::Entry::new("universal-git-desktop", &key)
        .map_err(|err| format!("The credential store is not available: {err}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(format!("The token could not be removed: {err}")),
    }
}

/// Saves `token` (and `user`, for forges that need one) in the system's
/// credential store.
pub fn store(account: &Account, user: Option<&str>, token: &str) -> Result<(), String> {
    let mut value = serde_json::json!({ "token": token });
    if let Some(user) = user {
        value["user"] = serde_json::json!(user);
    }
    write_store(account, &value.to_string())
}

/// Removes a token saved with [`store`]. Absence is not an error.
pub fn remove(account: &Account) -> Result<(), String> {
    clear_store(account)
}

/// Whether any sign-in for `account` can be found, without using it. The
/// review inbox only asks about forges that pass this, so a forge the user
/// has never set up stays quiet.
pub fn available(account: &Account) -> bool {
    find(account).is_some()
}

/// The keychain key fragment for each forge.
fn kind_key(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::GitHub => "github",
        ForgeKind::GitLab => "gitlab",
        ForgeKind::Bitbucket => "bitbucket",
    }
}

/// The token for `account`: from the environment, from the forge's tool, or
/// from the credential store, in that order.
pub(crate) fn find(account: &Account) -> Option<Secret> {
    environment(account)
        .or_else(|| cli_tool(account))
        .or_else(|| keychain(account))
}

/// Tokens handed to the process directly. Bitbucket's is `user:token` in one
/// variable, or the two parts in `BITBUCKET_USER` and `BITBUCKET_TOKEN`.
fn environment(account: &Account) -> Option<Secret> {
    let read = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    match account.kind {
        ForgeKind::GitHub => read("GITHUB_TOKEN")
            .or_else(|| read("GH_TOKEN"))
            .map(Secret::Token),
        ForgeKind::GitLab => read("GITLAB_TOKEN").map(Secret::Token),
        ForgeKind::Bitbucket => {
            let token = read("BITBUCKET_TOKEN")?;
            if let Some((user, token)) = token.split_once(':') {
                return Some(Secret::UserToken(user.to_string(), token.to_string()));
            }
            read("BITBUCKET_USER").map(|user| Secret::UserToken(user, token))
        }
    }
}

/// The sign-in the forge's command-line tool already holds. Bitbucket has no
/// such tool.
fn cli_tool(account: &Account) -> Option<Secret> {
    let (tool, arguments): (&str, Vec<&str>) = match account.kind {
        ForgeKind::GitHub => ("gh", vec!["auth", "token", "--hostname", &account.host]),
        ForgeKind::GitLab => (
            "glab",
            vec!["config", "get", "token", "--host", &account.host],
        ),
        ForgeKind::Bitbucket => return None,
    };
    run(tool, &arguments)
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
        .map(Secret::Token)
}

/// Runs `tool` and returns its output, or `None` if it is missing or fails.
fn run(tool: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(crate::setup::find_tool(tool)?)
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
