//! Parser for `git status --porcelain=v2 --branch -z`.

use mergeline_core::repo::{Change, Head, Status, StatusEntry};

fn change(code: u8) -> Option<Change> {
    match code {
        b'M' => Some(Change::Modified),
        b'A' => Some(Change::Added),
        b'D' => Some(Change::Deleted),
        b'R' => Some(Change::Renamed),
        b'C' => Some(Change::Copied),
        b'T' => Some(Change::TypeChanged),
        _ => None,
    }
}

/// Parses NUL-separated porcelain v2 output.
pub(crate) fn parse(output: &str) -> Status {
    let mut status = Status::default();
    let mut records = output.split('\0');
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix("# ") {
            read_header(&mut status.head, header);
            continue;
        }
        let Some((kind, rest)) = record.split_once(' ') else {
            continue;
        };
        let entry = match kind {
            // "1 XY sub mH mI mW hH hI path"
            "1" => changed_entry(rest, 7, None),
            // "2 XY sub mH mI mW hH hI Xscore path", then the original path.
            "2" => changed_entry(rest, 8, records.next()),
            // "u XY sub m1 m2 m3 mW h1 h2 h3 path"
            "u" => rest.splitn(10, ' ').nth(9).map(|path| StatusEntry {
                path: path.to_string(),
                orig_path: None,
                index: None,
                worktree: Some(Change::Modified),
                untracked: false,
                conflicted: true,
            }),
            "?" => Some(StatusEntry {
                path: rest.to_string(),
                orig_path: None,
                index: None,
                worktree: Some(Change::Added),
                untracked: true,
                conflicted: false,
            }),
            _ => None,
        };
        status.entries.extend(entry);
    }
    status
}

/// An ordinary or renamed entry; `path_field` is the path's field index.
fn changed_entry(rest: &str, path_field: usize, orig_path: Option<&str>) -> Option<StatusEntry> {
    let xy = rest.as_bytes().get(..2)?;
    let path = rest.splitn(path_field + 1, ' ').nth(path_field)?;
    Some(StatusEntry {
        path: path.to_string(),
        orig_path: orig_path.map(str::to_string),
        index: change(xy[0]),
        worktree: change(xy[1]),
        untracked: false,
        conflicted: false,
    })
}

fn read_header(head: &mut Head, header: &str) {
    let Some((key, value)) = header.split_once(' ') else {
        return;
    };
    match key {
        "branch.oid" if value != "(initial)" => head.oid = Some(value.to_string()),
        "branch.head" if value != "(detached)" => head.branch = Some(value.to_string()),
        "branch.upstream" => head.upstream = Some(value.to_string()),
        "branch.ab" => {
            for part in value.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    head.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    head.behind = n.parse().unwrap_or(0);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_and_every_entry_kind() {
        let output = [
            "# branch.oid 1234567890abcdef",
            "# branch.head feature/x",
            "# branch.upstream origin/feature/x",
            "# branch.ab +2 -3",
            "1 M. N... 100644 100644 100644 aaa bbb staged only.rs",
            "1 .M N... 100644 100644 100644 aaa bbb unstaged.rs",
            "1 MM N... 100644 100644 100644 aaa bbb both.rs",
            "1 D. N... 100644 000000 000000 aaa bbb gone.rs",
            "2 R. N... 100644 100644 100644 aaa bbb R100 new name.rs",
            "old name.rs",
            "u UU N... 100644 100644 100644 100644 aaa bbb ccc clash.rs",
            "? notes with space.txt",
            "! ignored.log",
            "",
        ]
        .join("\0");
        let status = parse(&output);
        assert_eq!(status.head.branch.as_deref(), Some("feature/x"));
        assert_eq!(status.head.upstream.as_deref(), Some("origin/feature/x"));
        assert_eq!((status.head.ahead, status.head.behind), (2, 3));
        let by_path = |path: &str| status.entries.iter().find(|e| e.path == path).unwrap();
        assert_eq!(by_path("staged only.rs").index, Some(Change::Modified));
        assert_eq!(by_path("staged only.rs").worktree, None);
        assert_eq!(by_path("unstaged.rs").worktree, Some(Change::Modified));
        assert_eq!(by_path("both.rs").index, Some(Change::Modified));
        assert_eq!(by_path("gone.rs").index, Some(Change::Deleted));
        let renamed = by_path("new name.rs");
        assert_eq!(renamed.index, Some(Change::Renamed));
        assert_eq!(renamed.orig_path.as_deref(), Some("old name.rs"));
        assert!(by_path("clash.rs").conflicted);
        assert!(by_path("notes with space.txt").untracked);
        assert_eq!(status.entries.len(), 7, "the ignored file is left out");
        assert_eq!(status.staged().count(), 4);
        assert_eq!(status.unstaged().count(), 4);
    }

    #[test]
    fn a_new_repository_has_no_commit_and_a_detached_head_has_no_branch() {
        let fresh = parse("# branch.oid (initial)\0# branch.head main\0");
        assert_eq!(fresh.head.oid, None);
        assert_eq!(fresh.head.branch.as_deref(), Some("main"));
        let detached = parse("# branch.oid abc\0# branch.head (detached)\0");
        assert_eq!(detached.head.branch, None);
        assert_eq!(detached.head.oid.as_deref(), Some("abc"));
    }
}
