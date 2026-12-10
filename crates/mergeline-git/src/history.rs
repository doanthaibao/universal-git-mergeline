//! Branches and commit history.

use mergeline_core::diff::DiffFile;
use mergeline_core::repo::{Branch, Commit};

use crate::command::{GitResult, run};
use crate::diff;
use crate::repo::Repo;

/// Separates fields within one record of formatted Git output.
const FIELD: char = '\x1f';
/// Separates records of formatted Git output.
const RECORD: char = '\x1e';

/// Parses one `for-each-ref` line in the format [`Repo::branches`] asks for.
fn parse_branch(line: &str) -> Option<Branch> {
    let mut fields = line.split(FIELD);
    let refname = fields.next()?;
    let oid = fields.next()?.to_string();
    let upstream = fields.next()?;
    let track = fields.next()?;
    let current = fields.next()? == "*";
    let updated = fields.next()?.parse().unwrap_or(0);
    let subject = fields.next()?.to_string();
    let (name, remote) = match refname.strip_prefix("refs/heads/") {
        Some(name) => (name, false),
        None => (refname.strip_prefix("refs/remotes/")?, true),
    };
    // `origin/HEAD` is a pointer to the remote's default branch, not a branch.
    if remote && name.ends_with("/HEAD") {
        return None;
    }
    let mut branch = Branch {
        name: name.to_string(),
        remote,
        oid,
        upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
        ahead: 0,
        behind: 0,
        upstream_gone: track == "gone",
        current,
        updated,
        subject,
    };
    for part in track.split(", ") {
        if let Some(n) = part.strip_prefix("ahead ") {
            branch.ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            branch.behind = n.parse().unwrap_or(0);
        }
    }
    Some(branch)
}

/// Parses one `log` record in the format [`Repo::log`] asks for.
fn parse_commit(record: &str) -> Option<Commit> {
    let mut fields = record.trim_start_matches('\n').split(FIELD);
    Some(Commit {
        oid: fields.next().filter(|oid| !oid.is_empty())?.to_string(),
        short_oid: fields.next()?.to_string(),
        author: fields.next()?.to_string(),
        email: fields.next()?.to_string(),
        time: fields.next()?.parse().unwrap_or(0),
        parents: fields
            .next()?
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        subject: fields.next()?.to_string(),
        refs: fields
            .next()?
            .split(", ")
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect(),
    })
}

impl Repo {
    /// Local branches first, then remote-tracking ones; each group newest first.
    pub fn branches(&self) -> GitResult<Vec<Branch>> {
        let format = [
            "%(refname)",
            "%(objectname:short)",
            "%(upstream:short)",
            "%(upstream:track,nobracket)",
            "%(HEAD)",
            "%(committerdate:unix)",
            "%(subject)",
        ]
        .join("%1f");
        let output = self.git(&[
            "for-each-ref",
            "--sort=-committerdate",
            &format!("--format={format}"),
            "refs/heads",
            "refs/remotes",
        ])?;
        let mut branches: Vec<Branch> = output.stdout.lines().filter_map(parse_branch).collect();
        // Stable, so each group keeps Git's newest-first order.
        branches.sort_by_key(|b| b.remote);
        Ok(branches)
    }

    /// Creates a branch at the current commit and switches to it.
    pub fn create_branch(&self, name: &str) -> GitResult<()> {
        self.git(&["switch", "-c", name]).map(drop)
    }

    /// Switches to a branch. A remote-tracking branch gets a local branch of
    /// the same name that tracks it.
    pub fn switch_branch(&self, branch: &Branch) -> GitResult<()> {
        if branch.remote {
            self.git(&["switch", "--track", &branch.name]).map(drop)
        } else {
            self.git(&["switch", &branch.name]).map(drop)
        }
    }

    /// Deletes a local branch. Without `force`, Git refuses when the branch
    /// holds commits that are not merged anywhere else.
    pub fn delete_branch(&self, name: &str, force: bool) -> GitResult<()> {
        let flag = if force { "-D" } else { "-d" };
        self.git(&["branch", flag, "--", name]).map(drop)
    }

    /// Up to `limit` commits reachable from `HEAD`, newest first, after
    /// skipping `skip`. Empty in a repository with no commits.
    pub fn log(&self, limit: usize, skip: usize) -> GitResult<Vec<Commit>> {
        let has_commits = run(
            self.root(),
            &["rev-parse", "--verify", "-q", "HEAD"],
            None,
            &[1],
        )?;
        if has_commits.code != 0 {
            return Ok(Vec::new());
        }
        let output = self.git(&[
            "log",
            "--format=%H%x1f%h%x1f%an%x1f%ae%x1f%at%x1f%P%x1f%s%x1f%D%x1e",
            &format!("--max-count={limit}"),
            &format!("--skip={skip}"),
        ])?;
        Ok(output
            .stdout
            .split(RECORD)
            .filter_map(parse_commit)
            .collect())
    }

    /// A commit's full message.
    pub fn commit_message(&self, oid: &str) -> GitResult<String> {
        let output = self.git(&["show", "-s", "--format=%B", oid])?;
        Ok(output.stdout.trim_end().to_string())
    }

    /// What a commit changed. A merge is compared with its first parent.
    pub fn commit_diff(&self, oid: &str) -> GitResult<Vec<DiffFile>> {
        self.commit_diff_with(oid, false)
    }

    /// As [`Repo::commit_diff`]; with `ignore_whitespace`, lines that differ
    /// only in spacing are left out.
    pub fn commit_diff_with(&self, oid: &str, ignore_whitespace: bool) -> GitResult<Vec<DiffFile>> {
        let whitespace = if ignore_whitespace {
            "-w"
        } else {
            "--no-ext-diff"
        };
        let output = self.git(&[
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "-M",
            "--diff-merges=first-parent",
            whitespace,
            oid,
        ])?;
        Ok(diff::parse(&output.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_lines_parse_tracking_and_skip_remote_head() {
        let line = |fields: &[&str]| fields.join("\x1f");
        let local = parse_branch(&line(&[
            "refs/heads/feature/x",
            "abc1234",
            "origin/feature/x",
            "ahead 2, behind 1",
            "*",
            "1700000000",
            "Add the thing",
        ]))
        .unwrap();
        assert_eq!(local.name, "feature/x");
        assert!(local.current && !local.remote);
        assert_eq!((local.ahead, local.behind), (2, 1));
        assert_eq!(local.upstream.as_deref(), Some("origin/feature/x"));

        let gone = parse_branch(&line(&[
            "refs/heads/old",
            "abc",
            "origin/old",
            "gone",
            " ",
            "1",
            "s",
        ]))
        .unwrap();
        assert!(gone.upstream_gone);

        let remote = parse_branch(&line(&[
            "refs/remotes/origin/main",
            "abc",
            "",
            "",
            " ",
            "1",
            "s",
        ]))
        .unwrap();
        assert!(remote.remote);
        assert_eq!(remote.name, "origin/main");
        assert_eq!(remote.upstream, None);

        assert!(
            parse_branch(&line(&[
                "refs/remotes/origin/HEAD",
                "abc",
                "",
                "",
                " ",
                "1",
                "s"
            ]))
            .is_none()
        );
    }

    #[test]
    fn commit_records_parse_parents_and_refs() {
        let record = [
            "\nfull",
            "short",
            "Ada",
            "ada@example.com",
            "1700000000",
            "p1 p2",
            "Merge it",
            "HEAD -> main, origin/main, tag: v1",
        ]
        .join("\x1f");
        let commit = parse_commit(&record).unwrap();
        assert_eq!(commit.oid, "full");
        assert_eq!(commit.parents, ["p1", "p2"]);
        assert_eq!(commit.refs, ["HEAD -> main", "origin/main", "tag: v1"]);
        assert!(parse_commit("\n").is_none());
    }
}
