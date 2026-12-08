//! A generated diff for trying the diff view at size, and for the benchmark.
//! It is emitted as unified diff text so it goes through the real parser.

use std::fmt::Write as _;

/// Small deterministic generator, so every run draws the same diff.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % bound
    }
}

const LINES: &[&str] = &[
    "    let total = items.iter().map(|item| item.price * item.count).sum::<u64>();",
    "    if let Some(entry) = cache.get(&key) {",
    "        return Ok(entry.clone());",
    "    }",
    "    // Retry once: the first read can race the writer.",
    "    let response = client.get(&url).timeout(Duration::from_secs(30)).send()?;",
    "    for (index, line) in text.lines().enumerate() {",
    "        tracing::debug!(index, len = line.len(), \"read line\");",
    "    match state {",
    "        State::Idle => start(&mut queue),",
    "        State::Running { since } if since.elapsed() > LIMIT => cancel(),",
    "        _ => {}",
    "    pub fn with_capacity(capacity: usize) -> Self {",
    "        Self { buffer: Vec::with_capacity(capacity), cursor: 0 }",
    "    const DEFAULT_PORT: u16 = 8080;",
    "    let name = format!(\"{prefix}-{}\", id.to_string().to_uppercase());",
    "    #[derive(Debug, Clone, PartialEq)]",
    "    struct Settings { retries: u32, verbose: bool, label: String }",
    "",
    "    impl Default for Settings {",
];

/// Returns unified diff text with roughly `target_lines` hunk lines.
pub fn diff_text(target_lines: usize) -> String {
    let mut rng = Lcg(0x4d65_7267_656c_696e);
    let mut out = String::new();
    let mut written = 0usize;
    let mut file_no = 0usize;
    while written < target_lines {
        file_no += 1;
        let path = format!("src/module_{file_no:03}/handler.rs");
        let _ = writeln!(out, "diff --git a/{path} b/{path}");
        let _ = writeln!(out, "index 1a2b3c4..5d6e7f8 100644");
        let _ = writeln!(out, "--- a/{path}");
        let _ = writeln!(out, "+++ b/{path}");
        let mut old_no = 1u32;
        let mut new_no = 1u32;
        for _ in 0..(3 + rng.next(4)) {
            let mut body = String::new();
            let (mut old_len, mut new_len) = (0u32, 0u32);
            for _ in 0..(4 + rng.next(8)) {
                for _ in 0..3 {
                    let _ = writeln!(body, " {}", pick(&mut rng));
                    old_len += 1;
                    new_len += 1;
                }
                for _ in 0..rng.next(5) {
                    let _ = writeln!(body, "-{}", pick(&mut rng));
                    old_len += 1;
                }
                for _ in 0..rng.next(7) {
                    let _ = writeln!(body, "+{}", pick(&mut rng));
                    new_len += 1;
                }
            }
            let _ = writeln!(
                out,
                "@@ -{old_no},{old_len} +{new_no},{new_len} @@ fn handle_{file_no}()"
            );
            out.push_str(&body);
            written += (old_len.max(new_len)) as usize;
            let gap = 20 + rng.next(60) as u32;
            old_no += old_len + gap;
            new_no += new_len + gap;
        }
    }
    out
}

fn pick(rng: &mut Lcg) -> &'static str {
    LINES[rng.next(LINES.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_parses_cleanly_and_reaches_the_requested_size() {
        let files = mergeline_git::diff::parse(&diff_text(2_000));
        assert!(files.len() > 3);
        let lines: usize = files
            .iter()
            .flat_map(|f| &f.hunks)
            .map(|h| h.lines.len())
            .sum();
        assert!(lines >= 2_000, "got {lines} lines");
        for hunk in files.iter().flat_map(|f| &f.hunks) {
            let old = hunk.lines.iter().filter(|l| l.old_no.is_some()).count() as u32;
            let new = hunk.lines.iter().filter(|l| l.new_no.is_some()).count() as u32;
            assert_eq!((old, new), (hunk.old_len, hunk.new_len));
        }
    }
}
