//! Parser for unified diff text, as `git diff` prints it and as forges serve
//! it for a merge or pull request.

use crate::diff::{DiffFile, DiffLine, FileStatus, Hunk, LineKind};

/// Parses `git diff` output into one [`DiffFile`] per `diff --git` section.
///
/// Text before the first section (a commit header from `git show`, say) is
/// skipped. A section the parser cannot follow keeps the hunks read so far.
pub fn parse(text: &str) -> Vec<DiffFile> {
    let mut files = Vec::new();
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("diff --git ") else {
            continue;
        };
        let mut file = file_from_header(rest);
        while let Some(&next) = lines.peek() {
            if next.starts_with("diff --git ") {
                break;
            }
            lines.next();
            if let Some(header) = next.strip_prefix("@@ ") {
                if let Some(mut hunk) = hunk_from_header(header) {
                    read_hunk_lines(&mut hunk, &mut lines);
                    file.hunks.push(hunk);
                }
            } else {
                apply_extended_header(&mut file, next);
            }
        }
        files.push(file);
    }
    files
}

/// Builds a file from the text after `diff --git `, e.g. `a/src/x.rs b/src/x.rs`.
fn file_from_header(rest: &str) -> DiffFile {
    let (old_path, new_path) = split_header_paths(rest);
    DiffFile {
        old_path,
        new_path,
        status: FileStatus::Modified,
        binary: false,
        hunks: Vec::new(),
    }
}

/// Splits `a/<old> b/<new>`. An unquoted path may hold spaces, so when the two
/// sides are the same path the split point is the middle of the string.
fn split_header_paths(rest: &str) -> (String, String) {
    if rest.starts_with('"')
        && let Some((old, tail)) = take_quoted(rest)
    {
        let new = tail.trim_start();
        let new = take_quoted(new).map_or_else(|| new.to_string(), |(p, _)| p);
        return (strip_side(&old), strip_side(&new));
    }
    // Same path on both sides: `a/P b/P` has length 2 * len(P) + 5.
    if rest.len() >= 5
        && (rest.len() - 5).is_multiple_of(2)
        && let Some((left, right)) = rest.split_at_checked(2 + (rest.len() - 5) / 2)
        && let (Some(old), Some(new)) = (left.strip_prefix("a/"), right.strip_prefix(" b/"))
        && old == new
    {
        return (old.to_string(), new.to_string());
    }
    match rest.split_once(" b/") {
        Some((old, new)) => (strip_side(old), new.to_string()),
        None => (strip_side(rest), strip_side(rest)),
    }
}

/// Drops the `a/` or `b/` side marker git puts in front of a path.
fn strip_side(path: &str) -> String {
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .to_string()
}

/// Reads a C-style quoted path at the start of `s`; returns it and the rest.
fn take_quoted(s: &str) -> Option<(String, &str)> {
    let body = s.strip_prefix('"')?;
    let mut bytes = Vec::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((String::from_utf8_lossy(&bytes).into_owned(), &body[i + 1..])),
            '\\' => {
                let (_, esc) = chars.next()?;
                match esc {
                    'n' => bytes.push(b'\n'),
                    't' => bytes.push(b'\t'),
                    '0'..='7' => {
                        // Git writes non-ASCII bytes as three octal digits.
                        let mut value = esc.to_digit(8)?;
                        for _ in 0..2 {
                            let (_, d) = chars.next()?;
                            value = value * 8 + d.to_digit(8)?;
                        }
                        bytes.push(u8::try_from(value).ok()?);
                    }
                    other => {
                        let mut buf = [0; 4];
                        bytes.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
                    }
                }
            }
            other => {
                let mut buf = [0; 4];
                bytes.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    None
}

/// A path as written after `--- `, `+++ `, `rename from ` and similar.
fn header_path(raw: &str) -> String {
    let raw = raw.trim_end_matches('\r');
    match take_quoted(raw) {
        Some((path, _)) => path,
        // An unquoted `---`/`+++` path can carry a tab-separated timestamp.
        None => raw.split('\t').next().unwrap_or(raw).to_string(),
    }
}

/// Applies one of the lines between `diff --git` and the first hunk.
fn apply_extended_header(file: &mut DiffFile, line: &str) {
    if line.starts_with("new file mode ") {
        file.status = FileStatus::Added;
    } else if line.starts_with("deleted file mode ") {
        file.status = FileStatus::Deleted;
    } else if let Some(path) = line.strip_prefix("rename from ") {
        file.status = FileStatus::Renamed;
        file.old_path = header_path(path);
    } else if let Some(path) = line.strip_prefix("rename to ") {
        file.status = FileStatus::Renamed;
        file.new_path = header_path(path);
    } else if let Some(path) = line.strip_prefix("--- ") {
        let path = header_path(path);
        if path != "/dev/null" {
            file.old_path = strip_side(&path);
        }
    } else if let Some(path) = line.strip_prefix("+++ ") {
        let path = header_path(path);
        if path != "/dev/null" {
            file.new_path = strip_side(&path);
        }
    } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
        file.binary = true;
    }
}

/// Parses the text after `@@ `, e.g. `-12,7 +12,9 @@ fn main() {`.
fn hunk_from_header(header: &str) -> Option<Hunk> {
    let (ranges, section) = header.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    let (old_start, old_len) = range(old.strip_prefix('-')?)?;
    let (new_start, new_len) = range(new.strip_prefix('+')?)?;
    Some(Hunk {
        old_start,
        old_len,
        new_start,
        new_len,
        section: section.trim().to_string(),
        lines: Vec::new(),
    })
}

/// Parses `start,len`; a bare `start` means a length of one line.
fn range(text: &str) -> Option<(u32, u32)> {
    match text.split_once(',') {
        Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// Reads a hunk's body. The header's line counts decide where it ends, so a
/// removed line whose content starts with `-- ` is not taken for a file header.
fn read_hunk_lines<'a>(
    hunk: &mut Hunk,
    lines: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
) {
    let mut old_left = hunk.old_len;
    let mut new_left = hunk.new_len;
    let mut old_no = hunk.old_start;
    let mut new_no = hunk.new_start;
    while old_left > 0 || new_left > 0 {
        // A carriage return stays in the text: a patch rebuilt from these lines
        // has to match a CRLF file byte for byte.
        let Some(&line) = lines.peek() else { break };
        let (kind, text) = match line.as_bytes().first() {
            Some(b'+') if new_left > 0 => (LineKind::Added, &line[1..]),
            Some(b'-') if old_left > 0 => (LineKind::Removed, &line[1..]),
            Some(b' ') if old_left > 0 && new_left > 0 => (LineKind::Context, &line[1..]),
            // Some tools strip the lone space of an empty context line.
            None if old_left > 0 && new_left > 0 => (LineKind::Context, ""),
            Some(b'\\') => {
                mark_no_newline(hunk);
                lines.next();
                continue;
            }
            _ => break,
        };
        lines.next();
        let mut entry = DiffLine {
            kind,
            old_no: None,
            new_no: None,
            text: text.to_string(),
            no_newline: false,
        };
        if kind != LineKind::Added {
            entry.old_no = Some(old_no);
            old_no += 1;
            old_left -= 1;
        }
        if kind != LineKind::Removed {
            entry.new_no = Some(new_no);
            new_no += 1;
            new_left -= 1;
        }
        hunk.lines.push(entry);
    }
    // "\ No newline at end of file" can follow the last line of the hunk.
    if lines.peek().is_some_and(|l| l.starts_with('\\')) {
        mark_no_newline(hunk);
        lines.next();
    }
}

/// Records that the line just read is the file's last and has no newline.
fn mark_no_newline(hunk: &mut Hunk) {
    if let Some(previous) = hunk.lines.last_mut() {
        previous.no_newline = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODIFIED: &str = "\
diff --git a/src/main.rs b/src/main.rs
index 1111111..2222222 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,4 +1,5 @@ fn main() {
 fn main() {
-    println!(\"old\");
+    println!(\"new\");
+    println!(\"more\");
 }
 
";

    #[test]
    fn modified_file_numbers_each_side() {
        let files = parse(MODIFIED);
        assert_eq!(files.len(), 1);
        let file = &files[0];
        assert_eq!(file.display_path(), "src/main.rs");
        assert_eq!(file.status, FileStatus::Modified);
        assert_eq!(file.stats(), (2, 1));
        let hunk = &file.hunks[0];
        assert_eq!(hunk.section, "fn main() {");
        let numbers: Vec<_> = hunk.lines.iter().map(|l| (l.old_no, l.new_no)).collect();
        assert_eq!(
            numbers,
            [
                (Some(1), Some(1)),
                (Some(2), None),
                (None, Some(2)),
                (None, Some(3)),
                (Some(3), Some(4)),
                (Some(4), Some(5)),
            ]
        );
        assert_eq!(hunk.lines[1].text, "    println!(\"old\");");
    }

    #[test]
    fn added_deleted_and_renamed_files() {
        let text = "\
diff --git a/new.txt b/new.txt
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/new.txt
@@ -0,0 +1 @@
+hello
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
index 3333333..0000000
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/old name.txt b/new name.txt
similarity index 100%
rename from old name.txt
rename to new name.txt
";
        let files = parse(text);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].status, FileStatus::Added);
        assert_eq!(files[0].hunks[0].lines[0].new_no, Some(1));
        assert_eq!(files[1].status, FileStatus::Deleted);
        assert_eq!(files[1].display_path(), "gone.txt");
        assert_eq!(files[2].status, FileStatus::Renamed);
        assert_eq!(files[2].old_path, "old name.txt");
        assert_eq!(files[2].new_path, "new name.txt");
        assert!(files[2].hunks.is_empty());
    }

    #[test]
    fn removed_line_that_looks_like_a_header_stays_in_the_hunk() {
        let text = "\
diff --git a/notes.md b/notes.md
--- a/notes.md
+++ b/notes.md
@@ -1,2 +1,2 @@
--- old rule
+++ new rule
 kept
";
        let file = &parse(text)[0];
        assert_eq!(file.new_path, "notes.md");
        let lines = &file.hunks[0].lines;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "-- old rule");
        assert_eq!(lines[1].text, "++ new rule");
    }

    #[test]
    fn no_newline_marker_and_binary_files() {
        let text = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1 +1 @@
-one
\\ No newline at end of file
+two
\\ No newline at end of file
diff --git a/logo.png b/logo.png
index 1111111..2222222 100644
Binary files a/logo.png and b/logo.png differ
";
        let files = parse(text);
        assert_eq!(files[0].hunks[0].lines.len(), 2);
        assert!(files[0].hunks[0].lines.iter().all(|l| l.no_newline));
        assert!(files[1].binary);
        assert!(files[1].hunks.is_empty());
    }

    #[test]
    fn paths_with_spaces_and_quoted_paths() {
        let text = "\
diff --git a/my file.txt b/my file.txt
index 1111111..2222222 100644
Binary files a/my file.txt and b/my file.txt differ
diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"
--- \"a/caf\\303\\251.txt\"
+++ \"b/caf\\303\\251.txt\"
@@ -1 +1 @@
-a
+b
";
        let files = parse(text);
        assert_eq!(files[0].new_path, "my file.txt");
        assert_eq!(files[1].new_path, "café.txt");
        assert_eq!(files[1].old_path, "café.txt");
        // Unquoted non-ASCII paths (core.quotePath=false) must not split mid-character.
        let renamed = parse("diff --git a/é b/éé\nsimilarity index 90%\n");
        assert_eq!(renamed[0].old_path, "é");
        assert_eq!(renamed[0].new_path, "éé");
    }

    #[test]
    fn text_before_the_first_file_is_skipped() {
        let text = format!("commit abc\nAuthor: someone\n\n    message\n\n{MODIFIED}");
        assert_eq!(parse(&text).len(), 1);
    }
}
