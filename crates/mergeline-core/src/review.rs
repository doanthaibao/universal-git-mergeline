//! Merge and pull requests on a forge, and the conversation around them.

/// Which kind of forge a request lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ForgeKind {
    GitHub,
    GitLab,
    Bitbucket,
}

impl ForgeKind {
    pub fn name(self) -> &'static str {
        match self {
            ForgeKind::GitHub => "GitHub",
            ForgeKind::GitLab => "GitLab",
            ForgeKind::Bitbucket => "Bitbucket",
        }
    }

    /// What this forge calls a request.
    pub fn request_word(self) -> &'static str {
        match self {
            ForgeKind::GitHub => "pull request",
            ForgeKind::GitLab => "merge request",
            ForgeKind::Bitbucket => "pull request",
        }
    }

    /// Whether a review on this forge can ask for changes through its API.
    pub fn has_change_requests(self) -> bool {
        matches!(self, ForgeKind::GitHub | ForgeKind::Bitbucket)
    }

    /// The character this forge writes before a request's number.
    pub fn sigil(self) -> char {
        match self {
            ForgeKind::GitHub => '#',
            ForgeKind::GitLab => '!',
            ForgeKind::Bitbucket => '#',
        }
    }
}

/// Identifies one request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId {
    pub kind: ForgeKind,
    /// The forge's host name, e.g. `github.com`.
    pub host: String,
    /// The repository's full path: `owner/name`, or a GitLab group path.
    pub repo: String,
    pub number: u64,
}

impl RequestId {
    /// The usual short reference: `owner/name#12` or `group/project!12`.
    pub fn label(&self) -> String {
        format!("{}{}{}", self.repo, self.kind.sigil(), self.number)
    }
}

/// A request as the inbox lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub id: RequestId,
    pub title: String,
    pub author: String,
    pub draft: bool,
    /// Last update, in seconds since the Unix epoch.
    pub updated: i64,
    /// The request's page on the forge.
    pub url: String,
    pub created_by_me: bool,
    /// The signed-in user has approved it (GitLab) or submitted a review of
    /// any kind (GitHub).
    pub reviewed_by_me: bool,
}

/// One commit of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestCommit {
    pub sha: String,
    pub title: String,
    pub author: String,
}

/// How a request's automated checks stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub pending: u32,
}

impl Checks {
    pub fn total(self) -> u32 {
        self.passed + self.failed + self.pending
    }
}

/// Everything shown when a request is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestDetail {
    pub request: Request,
    pub body: String,
    pub source_branch: String,
    pub target_branch: String,
    pub head_sha: String,
    pub base_sha: String,
    /// GitLab's third diff reference; `None` on GitHub.
    pub start_sha: Option<String>,
    pub commits: Vec<RequestCommit>,
    pub checks: Checks,
    pub approved_by_me: bool,
    /// Everyone whose approval currently stands.
    pub approvers: Vec<String>,
    /// Everyone whose latest review asks for changes.
    pub changes_requested_by: Vec<String>,
}

/// An earlier state of a request that its current state can be compared with:
/// a push on GitLab, a commit on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// What to call it in a list, e.g. `Version 2` or a commit's title.
    pub label: String,
    /// The request's head commit at that point.
    pub sha: String,
    /// When it was pushed or committed, in seconds since the Unix epoch.
    pub created: i64,
}

/// Which version of a file a line belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Old,
    New,
}

/// Where in the diff a thread is attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub path: String,
    pub line: u32,
    pub side: Side,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub author: String,
    pub body: String,
    /// When it was written, in seconds since the Unix epoch.
    pub created: i64,
}

/// A comment and its replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    /// The forge's identifier, used to reply.
    pub id: String,
    /// `None` for a comment on the request as a whole.
    pub anchor: Option<Anchor>,
    pub comments: Vec<Comment>,
    /// Whether the forge accepts a reply to this thread. A plain comment on a
    /// request has no replies on either forge.
    pub can_reply: bool,
    /// Whether the thread is settled. `None` for a thread that cannot be
    /// resolved, such as a plain comment.
    pub resolution: Option<Resolution>,
}

/// A thread's settled state, and what the forge needs to change it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The forge's identifier for resolving; not always the thread's `id`.
    pub id: String,
    pub resolved: bool,
}

/// A line of a request's diff to comment on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTarget {
    pub old_path: String,
    pub new_path: String,
    /// The line's number in the old file; `None` for an added line.
    pub old_line: Option<u32>,
    /// The line's number in the new file; `None` for a removed line.
    pub new_line: Option<u32>,
}

impl LineTarget {
    /// The side and line a comment is attached to: the new side, unless the
    /// line exists only in the old file.
    pub fn anchor(&self) -> Option<Anchor> {
        match (self.new_line, self.old_line) {
            (Some(line), _) => Some(Anchor {
                path: self.new_path.clone(),
                line,
                side: Side::New,
            }),
            (None, Some(line)) => Some(Anchor {
                path: self.old_path.clone(),
                line,
                side: Side::Old,
            }),
            (None, None) => None,
        }
    }
}

/// Parses an RFC 3339 timestamp such as `2026-12-03T22:33:15.941Z` or
/// `2026-02-03T14:09:40+01:00` into seconds since the Unix epoch.
pub fn parse_timestamp(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[13] != b':' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Skip fractional seconds, then read the zone: `Z` or `+hh:mm`.
    let zone = text[19..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.as_bytes() {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), ..] if zone.len() == 6 => {
            let minutes =
                zone.get(1..3)?.parse::<i64>().ok()? * 60 + zone.get(4..6)?.parse::<i64>().ok()?;
            if *sign == b'+' {
                minutes * 60
            } else {
                -minutes * 60
            }
        }
        _ => return None,
    };
    // Days since 1970-01-01, counting years from March so leap days fall last.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_parse_with_zones_and_fractions() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_timestamp("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(
            parse_timestamp("2026-12-03T22:33:15.941Z"),
            Some(1_796_337_195)
        );
        assert_eq!(
            parse_timestamp("2026-02-03T15:09:40+01:00"),
            parse_timestamp("2026-02-03T14:09:40Z")
        );
        assert_eq!(
            parse_timestamp("2026-02-03T09:09:40-05:00"),
            parse_timestamp("2026-02-03T14:09:40Z")
        );
        assert_eq!(parse_timestamp("yesterday"), None);
        assert_eq!(parse_timestamp("2026-13-03T22:33:15Z"), None);
        assert_eq!(
            parse_timestamp("2026-12-03T22:33:15"),
            None,
            "a zone is required"
        );
    }

    #[test]
    fn labels_use_each_forges_sigil() {
        let id = |kind| RequestId {
            kind,
            host: String::new(),
            repo: "group/app".into(),
            number: 7,
        };
        assert_eq!(id(ForgeKind::GitHub).label(), "group/app#7");
        assert_eq!(id(ForgeKind::GitLab).label(), "group/app!7");
    }

    #[test]
    fn a_comment_goes_on_the_new_side_unless_the_line_was_removed() {
        let target = |old_line, new_line| LineTarget {
            old_path: "old.rs".into(),
            new_path: "new.rs".into(),
            old_line,
            new_line,
        };
        let anchor = target(Some(3), Some(4)).anchor().unwrap();
        assert_eq!(
            (anchor.path.as_str(), anchor.line, anchor.side),
            ("new.rs", 4, Side::New)
        );
        let anchor = target(Some(3), None).anchor().unwrap();
        assert_eq!(
            (anchor.path.as_str(), anchor.line, anchor.side),
            ("old.rs", 3, Side::Old)
        );
        assert_eq!(target(None, None).anchor(), None);
    }
}
