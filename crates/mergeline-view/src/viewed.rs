//! Remembering which files of a request the user has looked at.
//!
//! A file counts as viewed only while its diff is the one that was marked: a
//! fingerprint of the diff is stored with the mark, so new changes to the
//! file bring it back as unviewed.

use mergeline_core::diff::{DiffFile, LineKind};

/// A short, stable fingerprint of one file's diff. It is stored on disk, so
/// it is computed by hand (FNV-1a) and not by a hasher the standard library
/// may change between versions.
pub fn fingerprint(file: &DiffFile) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Keeps "ab" + "c" apart from "a" + "bc".
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    };
    feed(file.old_path.as_bytes());
    feed(file.new_path.as_bytes());
    feed(&[file.status as u8, u8::from(file.binary)]);
    for hunk in &file.hunks {
        for line in &hunk.lines {
            let marker = match line.kind {
                LineKind::Context => b' ',
                LineKind::Added => b'+',
                LineKind::Removed => b'-',
            };
            feed(&[marker]);
            feed(line.text.as_bytes());
        }
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergeline_core::unified::parse;

    fn file(body: &str) -> DiffFile {
        let text =
            format!("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n{body}");
        parse(&text).remove(0)
    }

    #[test]
    fn the_same_diff_keeps_its_fingerprint_and_any_change_alters_it() {
        let original = fingerprint(&file(" keep\n-old\n+new\n"));
        assert_eq!(original, fingerprint(&file(" keep\n-old\n+new\n")));
        assert_eq!(original.len(), 16);
        assert_ne!(
            original,
            fingerprint(&file(" keep\n-old\n+newer\n")),
            "a changed line"
        );
        assert_ne!(
            original,
            fingerprint(&file(" keep\n+old\n-new\n")),
            "the same text, other side"
        );
        assert_ne!(
            original,
            fingerprint(&file(" keep\n-oldn\n+ew\n")),
            "text moved across lines"
        );
    }

    #[test]
    fn the_fingerprint_does_not_depend_on_where_the_hunk_sits() {
        // Lines added above a hunk shift its numbers; the change itself is the same.
        let shifted = parse(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -41,2 +44,2 @@\n keep\n-old\n+new\n",
        )
        .remove(0);
        assert_eq!(
            fingerprint(&file(" keep\n-old\n+new\n")),
            fingerprint(&shifted)
        );
    }

    #[test]
    fn the_value_is_pinned_because_it_is_stored_on_disk() {
        assert_eq!(
            fingerprint(&file(" keep\n-old\n+new\n")),
            "fea1a0a3074ef496"
        );
    }
}
