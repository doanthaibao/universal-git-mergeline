//! Talks to forges. GitHub and GitLab sit behind one [`Forge`] trait, so the
//! rest of Mergeline never asks which one a request lives on.

mod bitbucket;
mod github;
mod gitlab;
mod http;
pub mod setup;
pub mod token;
pub mod updates;

use std::fmt;

use mergeline_core::diff::DiffFile;
use mergeline_core::review::{
    ForgeKind, LineTarget, Request, RequestDetail, RequestId, Thread, Version,
};

pub use bitbucket::Bitbucket;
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
        ForgeKind::Bitbucket => String::new(),
    }
}

/// What a status means when the forge sent no explanation with it.
fn status_meaning(status: u16) -> String {
    match status {
        400 => "The server did not understand the request.".to_string(),
        403 => "You are not allowed to do this. Your account, or the sign-in the app uses, \
                may lack the permission."
            .to_string(),
        404 => "Not found. It may have been removed, or your account cannot see it.".to_string(),
        409 => "This no longer matches what is on the server. Refresh and try again.".to_string(),
        422 => "The server could not accept this. It may no longer apply: refresh and try again."
            .to_string(),
        429 => "Too many requests in a short time. Wait a moment and try again.".to_string(),
        500..=599 => {
            format!("The server had a problem of its own (status {status}). Try again later.")
        }
        _ => format!("The server refused the request (status {status})."),
    }
}

/// A forge's explanation as a sentence: known terse phrases are reworded,
/// and any other gets a capital and a full stop.
fn plain_words(message: &str) -> String {
    let message = message.trim();
    let known = match message.to_lowercase().as_str() {
        "can not approve your own pull request" => "You cannot approve your own pull request.",
        "can not request changes on your own pull request" => {
            "You cannot request changes on your own pull request."
        }
        "review has already been submitted" => "You have already submitted this review.",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let mut sentence = String::with_capacity(message.len() + 1);
    let mut letters = message.chars();
    if let Some(first) = letters.next() {
        sentence.extend(first.to_uppercase());
        sentence.push_str(letters.as_str());
    }
    if !sentence.ends_with(['.', '!', '?']) {
        sentence.push('.');
    }
    sentence
}

impl fmt::Display for ForgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ForgeError::NotSignedIn { kind, host } if kind == &ForgeKind::Bitbucket => write!(
                f,
                "Not signed in to Bitbucket ({host}). Add an API token in Settings > Accounts,                  then refresh."
            ),
            ForgeError::NotSignedIn { kind, host } => write!(
                f,
                "Not signed in to {} ({host}). Run `{}` in a terminal, then refresh.",
                kind.name(),
                sign_in_command(*kind, host)
            ),
            ForgeError::Unauthorized { kind, host } if kind == &ForgeKind::Bitbucket => write!(
                f,
                "{host} refused the saved sign-in. Check the API token in Settings > Accounts,                  then refresh."
            ),
            ForgeError::Unauthorized { kind, host } => write!(
                f,
                "{host} refused the saved sign-in. Run `{}` in a terminal, then refresh.",
                sign_in_command(*kind, host)
            ),
            ForgeError::Api { status, message } if message.is_empty() => {
                f.write_str(&status_meaning(*status))
            }
            ForgeError::Api { message, .. } => f.write_str(&plain_words(message)),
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
/// A repository on a forge that the signed-in user can clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSummary {
    /// `owner/name`, as the forge writes it.
    pub full_name: String,
    /// What the owner wrote about it; empty when there is nothing.
    pub description: String,
    /// The address to clone over HTTPS, without any sign-in embedded.
    pub clone_url: String,
    pub web_url: String,
    pub updated: i64,
    pub private: bool,
}

pub trait Forge: Send + Sync {
    fn kind(&self) -> ForgeKind;

    fn host(&self) -> &str;

    /// Repositories the signed-in user owns or belongs to, recently active
    /// first. `query` keeps only what it matches; empty keeps everything.
    fn repositories(&self, query: &str) -> ForgeResult<Vec<RepoSummary>>;

    /// The `Authorization` header value with which Git clones a repository
    /// from this forge, built from the sign-in the client holds.
    fn clone_authorization(&self) -> String;

    /// The signed-in user's name on this forge.
    fn viewer(&self) -> ForgeResult<String>;

    /// Open requests that involve the signed-in user: written by them,
    /// assigned to them, or waiting for or carrying their review.
    fn inbox(&self) -> ForgeResult<Vec<Request>>;

    /// Open requests that ask the signed-in user for a review. Their
    /// `reviewed_by_me` is not filled in; use [`Forge::inbox`] for that.
    fn review_requests(&self) -> ForgeResult<Vec<Request>>;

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

    /// Marks a thread settled, or reopens it. For a thread that has a
    /// [`Thread::resolution`].
    fn set_resolved(&self, id: &RequestId, thread: &Thread, resolved: bool) -> ForgeResult<()>;

    /// Sends a review that asks for changes, with `body` saying which. Only
    /// where [`ForgeKind::has_change_requests`] holds.
    fn request_changes(&self, id: &RequestId, body: &str) -> ForgeResult<()>;

    fn approve(&self, id: &RequestId) -> ForgeResult<()>;

    fn revoke_approval(&self, id: &RequestId) -> ForgeResult<()>;
}

/// A forge host Mergeline looks for a sign-in on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Account {
    pub kind: ForgeKind,
    pub host: String,
}

/// Bitbucket Cloud's only host.
pub const BITBUCKET_HOST: &str = "bitbucket.org";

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

/// Turns what someone typed for a host into a bare host name:
/// `https://GitLab.Example.com/group/` becomes `gitlab.example.com`.
/// `None` if what is left cannot be a host name.
pub fn clean_host(typed: &str) -> Option<String> {
    let text = typed.trim().to_lowercase();
    let text = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(&text);
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let name_ok = !name.is_empty()
        && name.contains('.')
        && !name.starts_with(['.', '-'])
        && !name.ends_with(['.', '-'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    (name_ok && port_ok).then(|| host.to_string())
}

/// Finds the sign-in for `account` and returns a client for it.
///
/// The token comes from the environment, the forge's command-line tool (`gh`
/// or `glab`), or one pasted and kept in the system's credential store.
/// `MERGELINE_GITHUB_API` and the like point the client at another API
/// address, for tests.
pub fn connect(account: &Account) -> ForgeResult<Box<dyn Forge>> {
    use token::Secret;
    let secret = token::find(account).ok_or_else(|| ForgeError::NotSignedIn {
        kind: account.kind,
        host: account.host.clone(),
    })?;
    Ok(match (account.kind, secret) {
        (ForgeKind::GitHub, Secret::Token(token)) => {
            let base = std::env::var("MERGELINE_GITHUB_API")
                .unwrap_or_else(|_| github::api_base(&account.host));
            Box::new(GitHub::new(&base, &account.host, &token)) as Box<dyn Forge>
        }
        (ForgeKind::GitLab, Secret::Token(token)) => {
            let base = std::env::var("MERGELINE_GITLAB_API")
                .unwrap_or_else(|_| format!("https://{}/api/v4", account.host));
            Box::new(GitLab::new(&base, &account.host, &token))
        }
        (ForgeKind::Bitbucket, Secret::UserToken(user, token)) => {
            let base = std::env::var("MERGELINE_BITBUCKET_API")
                .unwrap_or_else(|_| "https://api.bitbucket.org/2.0".to_string());
            Box::new(Bitbucket::new(&base, &account.host, &user, &token))
        }
        // A stored token in the wrong shape for its forge counts as no sign-in.
        _ => {
            return Err(ForgeError::NotSignedIn {
                kind: account.kind,
                host: account.host.clone(),
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(status: u16, message: &str) -> String {
        ForgeError::Api {
            status,
            message: message.to_string(),
        }
        .to_string()
    }

    #[test]
    fn typed_hosts_are_reduced_to_a_host_name_or_refused() {
        assert_eq!(
            clean_host(" https://GitLab.Example.com/group/app "),
            Some("gitlab.example.com".into())
        );
        assert_eq!(
            clean_host("git.example.com:8443"),
            Some("git.example.com:8443".into())
        );
        assert_eq!(
            clean_host("gitlab.example.com?x=1"),
            Some("gitlab.example.com".into())
        );
        for bad in [
            "",
            "   ",
            "localhost",
            "exa mple.com",
            "example.com:port",
            "-x.com",
            "x.com.",
            "a..b;rm -rf",
            "ex'ample.com",
        ] {
            assert_eq!(clean_host(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn errors_read_as_sentences() {
        assert_eq!(
            api(422, "Can not approve your own pull request"),
            "You cannot approve your own pull request."
        );
        assert_eq!(api(422, "branch is protected"), "Branch is protected.");
        assert_eq!(
            api(403, "Resource not accessible by integration."),
            "Resource not accessible by integration."
        );
        assert!(api(422, "").starts_with("The server could not accept this."));
        assert!(api(404, "").starts_with("Not found."));
        assert!(api(403, "").starts_with("You are not allowed to do this."));
        assert_eq!(
            api(503, ""),
            "The server had a problem of its own (status 503). Try again later."
        );
        assert_eq!(api(418, ""), "The server refused the request (status 418).");
    }
}
