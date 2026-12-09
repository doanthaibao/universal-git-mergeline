//! Talks to forges. GitHub and GitLab sit behind one [`Forge`] trait, so the
//! rest of Mergeline never asks which one a request lives on.

mod github;
mod gitlab;
mod http;
mod token;

use std::fmt;

use mergeline_core::diff::DiffFile;
use mergeline_core::review::{
    ForgeKind, LineTarget, Request, RequestDetail, RequestId, Thread, Version,
};

pub use github::GitHub;
pub use gitlab::GitLab;

/// Why a forge operation did not succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeError {
    /// No sign-in was found for this forge.
    NotSignedIn { kind: ForgeKind, host: String },
    /// The forge refused the sign-in that was found.
    Unauthorized { kind: ForgeKind, host: String },
    /// The forge answered with an error.
    Api { status: u16, message: String },
    /// The forge could not be reached.
    Network { host: String, detail: String },
    /// The answer was not in the form Mergeline expects.
    Unexpected { detail: String },
}

/// How to sign in with each forge's command-line tool.
fn sign_in_command(kind: ForgeKind, host: &str) -> String {
    match kind {
        ForgeKind::GitHub => format!("gh auth login --hostname {host}"),
        ForgeKind::GitLab => format!("glab auth login --hostname {host}"),
    }
}

impl fmt::Display for ForgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ForgeError::NotSignedIn { kind, host } => write!(
                f,
                "Not signed in to {} ({host}). Run `{}` in a terminal, then refresh.",
                kind.name(),
                sign_in_command(*kind, host)
            ),
            ForgeError::Unauthorized { kind, host } => write!(
                f,
                "{host} refused the saved sign-in. Run `{}` in a terminal, then refresh.",
                sign_in_command(*kind, host)
            ),
            ForgeError::Api { status, message } if message.is_empty() => {
                write!(f, "The server answered with status {status}.")
            }
            ForgeError::Api { message, .. } => f.write_str(message),
            ForgeError::Network { host, detail } => write!(f, "Could not reach {host}: {detail}"),
            ForgeError::Unexpected { detail } => {
                write!(
                    f,
                    "The server's answer was not in the expected form: {detail}"
                )
            }
        }
    }
}

impl std::error::Error for ForgeError {}

pub type ForgeResult<T> = Result<T, ForgeError>;

/// One forge, signed in as one user.
pub trait Forge: Send + Sync {
    fn kind(&self) -> ForgeKind;

    fn host(&self) -> &str;

    /// The signed-in user's name on this forge.
    fn viewer(&self) -> ForgeResult<String>;

    /// Open requests that involve the signed-in user: written by them,
    /// assigned to them, or waiting for or carrying their review.
    fn inbox(&self) -> ForgeResult<Vec<Request>>;

    fn detail(&self, id: &RequestId) -> ForgeResult<RequestDetail>;

    /// What the request changes, against its target branch.
    fn diff(&self, id: &RequestId) -> ForgeResult<Vec<DiffFile>>;

    /// Earlier states of the request to compare its current state with,
    /// newest first. The current state itself is not listed.
    fn versions(&self, id: &RequestId) -> ForgeResult<Vec<Version>>;

    /// What changed between an earlier state (`from`, a [`Version::sha`]) and
    /// the request's current head.
    fn diff_since(&self, id: &RequestId, from: &str, head: &str) -> ForgeResult<Vec<DiffFile>>;

    /// The conversation, oldest thread first.
    fn threads(&self, id: &RequestId) -> ForgeResult<Vec<Thread>>;

    /// Adds a comment on the request as a whole.
    fn comment(&self, id: &RequestId, body: &str) -> ForgeResult<()>;

    /// Starts a thread on one line of the request's diff.
    fn comment_on_line(
        &self,
        detail: &RequestDetail,
        target: &LineTarget,
        body: &str,
    ) -> ForgeResult<()>;

    /// Replies in a thread for which [`Thread::can_reply`] is set.
    fn reply(&self, id: &RequestId, thread: &Thread, body: &str) -> ForgeResult<()>;

    fn approve(&self, id: &RequestId) -> ForgeResult<()>;

    fn revoke_approval(&self, id: &RequestId) -> ForgeResult<()>;
}

/// A forge host Mergeline looks for a sign-in on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Account {
    pub kind: ForgeKind,
    pub host: String,
}

/// The hosts checked when none are configured.
pub fn default_accounts() -> Vec<Account> {
    vec![
        Account {
            kind: ForgeKind::GitHub,
            host: "github.com".to_string(),
        },
        Account {
            kind: ForgeKind::GitLab,
            host: "gitlab.com".to_string(),
        },
    ]
}

/// Finds the sign-in for `account` and returns a client for it.
///
/// The token comes from the forge's command-line tool (`gh` or `glab`), or
/// from `GITHUB_TOKEN` / `GITLAB_TOKEN`. `MERGELINE_GITHUB_API` and
/// `MERGELINE_GITLAB_API` point the client at another API address, for tests.
pub fn connect(account: &Account) -> ForgeResult<Box<dyn Forge>> {
    let token = token::find(account).ok_or_else(|| ForgeError::NotSignedIn {
        kind: account.kind,
        host: account.host.clone(),
    })?;
    Ok(match account.kind {
        ForgeKind::GitHub => {
            let base = std::env::var("MERGELINE_GITHUB_API")
                .unwrap_or_else(|_| github::api_base(&account.host));
            Box::new(GitHub::new(&base, &account.host, &token))
        }
        ForgeKind::GitLab => {
            let base = std::env::var("MERGELINE_GITLAB_API")
                .unwrap_or_else(|_| format!("https://{}/api/v4", account.host));
            Box::new(GitLab::new(&base, &account.host, &token))
        }
    })
}
