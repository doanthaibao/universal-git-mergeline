//! Read-only checks against the real forges, using whatever sign-in `gh` and
//! `glab` hold on this machine. They change nothing on the forge.
//!
//! Run by hand: `cargo test -p mergeline-forge --test live -- --ignored --nocapture`

use mergeline_forge::{Forge, connect, default_accounts};

fn read_everything(forge: &dyn Forge) {
    let name = forge.kind().name();
    let viewer = forge.viewer().expect("viewer");
    let inbox = forge.inbox().expect("inbox");
    println!(
        "{name}: signed in as {viewer}, {} open requests",
        inbox.len()
    );
    for request in &inbox {
        println!(
            "  {}  {:?}  by {}  mine={} reviewed={} draft={} updated={}",
            request.id.label(),
            request.title,
            request.author,
            request.created_by_me,
            request.reviewed_by_me,
            request.draft,
            request.updated
        );
        assert!(request.updated > 1_500_000_000, "a real timestamp");
        assert!(request.url.starts_with("https://"));
    }
    let asked = forge.review_requests().expect("review requests");
    println!("  {} requests ask for {viewer}'s review", asked.len());
    let Some(first) = inbox.first() else {
        println!("  (nothing to open)");
        return;
    };
    let detail = forge.detail(&first.id).expect("detail");
    println!(
        "  opened {}: {} -> {}, {} commits, checks {:?}, approved_by_me={}, approvers={:?}",
        first.id.label(),
        detail.source_branch,
        detail.target_branch,
        detail.commits.len(),
        detail.checks,
        detail.approved_by_me,
        detail.approvers
    );
    assert_eq!(detail.request.id, first.id);
    assert_eq!(detail.head_sha.len(), 40);
    let diff = forge.diff(&first.id).expect("diff");
    let lines: usize = diff
        .iter()
        .flat_map(|f| &f.hunks)
        .map(|h| h.lines.len())
        .sum();
    println!("  diff: {} files, {lines} lines", diff.len());
    assert!(!diff.is_empty(), "an open request changes something");
    for request in &inbox {
        let versions = forge.versions(&request.id).expect("versions");
        println!(
            "  {}: {} earlier versions",
            request.id.label(),
            versions.len()
        );
        if let Some(version) = versions.first() {
            let head = forge.detail(&request.id).expect("detail").head_sha;
            let since = forge
                .diff_since(&request.id, &version.sha, &head)
                .expect("diff since");
            println!(
                "    since {:?}: {} files changed",
                version.label,
                since.len()
            );
        }
    }
    let threads = forge.threads(&first.id).expect("threads");
    println!("  {} threads", threads.len());
    for thread in threads.iter().take(5) {
        let first = &thread.comments[0];
        println!(
            "    {:?} by {} ({} comments, can_reply={}): {:?}",
            thread
                .anchor
                .as_ref()
                .map(|a| format!("{}:{}", a.path, a.line)),
            first.author,
            thread.comments.len(),
            thread.can_reply,
            first.body.chars().take(40).collect::<String>()
        );
    }
}

#[test]
#[ignore = "talks to the real forges; needs gh and glab signed in"]
fn the_real_forges_answer_in_the_expected_shape() {
    for account in default_accounts() {
        match connect(&account) {
            Ok(forge) => read_everything(forge.as_ref()),
            Err(err) => println!("{}: skipped: {err}", account.kind.name()),
        }
    }
}

#[test]
#[ignore = "talks to the real GitHub"]
fn the_latest_published_release_can_be_read() {
    let release = mergeline_forge::updates::latest_release().expect("latest release");
    println!(
        "latest release: {} | download: {:?} | notes start: {:?}",
        release.version,
        release.download,
        release.notes.lines().next()
    );
    assert!(
        release
            .version
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    );
    assert!(release.download.is_some_and(|url| url.ends_with(".dmg")));
}
