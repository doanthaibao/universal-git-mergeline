//! Runs the Git layer against real repositories created in a temporary folder.

use std::fs;
use std::path::Path;
use std::process::Command;

use mergeline_core::diff::{FileStatus, LineKind};
use mergeline_core::repo::Change;
use mergeline_git::config::{GitConfig, PullMode};
use mergeline_git::{DiffSide, GitError, Repo, supports_hunk_actions};
use tempfile::TempDir;

/// Runs plain `git` for test setup and returns its stdout.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A new repository on branch `main` with a committer identity.
fn init(dir: &Path) -> Repo {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test User"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    Repo::open(dir).expect("opens")
}

fn write(dir: &Path, name: &str, content: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

/// Twenty numbered lines, so edits far apart land in separate hunks.
fn numbered() -> String {
    (1..=20).map(|n| format!("line {n}\n")).collect()
}

#[test]
fn open_finds_the_root_from_a_subfolder_and_rejects_other_folders() {
    let tmp = TempDir::new().unwrap();
    let repo = init(tmp.path());
    fs::create_dir_all(tmp.path().join("a/b")).unwrap();
    let nested = Repo::open(&tmp.path().join("a/b")).unwrap();
    assert_eq!(nested.root(), repo.root());

    let plain = TempDir::new().unwrap();
    assert!(matches!(
        Repo::open(plain.path()),
        Err(GitError::NotARepository(_))
    ));
    assert!(matches!(
        Repo::open(&plain.path().join("missing")),
        Err(GitError::NotARepository(_))
    ));
}

#[test]
fn status_and_diffs_cover_staged_unstaged_and_untracked() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    assert_eq!(repo.status().unwrap().head.oid, None, "no commits yet");

    write(dir, "kept.txt", "one\ntwo\n");
    write(dir, "staged.txt", "a\n");
    commit_all(dir, "first");

    write(dir, "kept.txt", "one\nTWO\n");
    write(dir, "staged.txt", "a\nb\n");
    git(dir, &["add", "staged.txt"]);
    write(dir, "new file.txt", "hello\n");

    let status = repo.status().unwrap();
    assert_eq!(status.head.branch.as_deref(), Some("main"));
    assert!(status.head.oid.is_some());
    let entry = |path: &str| {
        status
            .entries
            .iter()
            .find(|e| e.path == path)
            .unwrap()
            .clone()
    };

    let kept = entry("kept.txt");
    assert_eq!((kept.index, kept.worktree), (None, Some(Change::Modified)));
    let diff = repo.diff_entry(&kept, DiffSide::Unstaged).unwrap();
    assert_eq!(diff[0].stats(), (1, 1));

    let staged = entry("staged.txt");
    assert_eq!(staged.index, Some(Change::Modified));
    let diff = repo.diff_entry(&staged, DiffSide::Staged).unwrap();
    assert_eq!(diff[0].stats(), (1, 0));

    let untracked = entry("new file.txt");
    assert!(untracked.untracked);
    let diff = repo.diff_entry(&untracked, DiffSide::Unstaged).unwrap();
    assert_eq!(diff[0].status, FileStatus::Added);
    assert_eq!(diff[0].new_path, "new file.txt");
    assert_eq!(diff[0].hunks[0].lines[0].text, "hello");
}

#[test]
fn stage_unstage_and_discard_whole_files() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "a.txt", "one\n");
    write(dir, "doomed.txt", "bye\n");
    commit_all(dir, "first");

    write(dir, "a.txt", "one\ntwo\n");
    write(dir, "fresh.txt", "new\n");
    fs::remove_file(dir.join("doomed.txt")).unwrap();
    let find = |repo: &Repo, path: &str| {
        repo.status()
            .unwrap()
            .entries
            .into_iter()
            .find(|e| e.path == path)
    };

    // Stage an edit, a new file and a deletion.
    for path in ["a.txt", "fresh.txt", "doomed.txt"] {
        repo.stage(&find(&repo, path).unwrap()).unwrap();
    }
    let status = repo.status().unwrap();
    assert_eq!(status.staged().count(), 3);
    assert_eq!(status.unstaged().count(), 0);
    assert_eq!(
        find(&repo, "doomed.txt").unwrap().index,
        Some(Change::Deleted)
    );

    // Unstage one, then all.
    repo.unstage(&find(&repo, "a.txt").unwrap()).unwrap();
    assert_eq!(find(&repo, "a.txt").unwrap().index, None);
    repo.unstage_all().unwrap();
    assert_eq!(repo.status().unwrap().staged().count(), 0);
    repo.stage_all().unwrap();
    assert_eq!(repo.status().unwrap().staged().count(), 3);
    repo.unstage_all().unwrap();

    // Discard: the edit is reverted, the deleted file returns, the new file goes.
    for path in ["a.txt", "doomed.txt", "fresh.txt"] {
        repo.discard(&find(&repo, path).unwrap()).unwrap();
    }
    assert!(repo.status().unwrap().entries.is_empty());
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one\n");
    assert!(dir.join("doomed.txt").exists());
    assert!(!dir.join("fresh.txt").exists());
}

#[test]
fn staging_works_before_the_first_commit() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "a.txt", "one\n");
    let entry = repo.status().unwrap().entries.remove(0);
    repo.stage(&entry).unwrap();
    let staged = repo.status().unwrap().entries.remove(0);
    assert_eq!(staged.index, Some(Change::Added));
    repo.unstage(&staged).unwrap();
    assert!(repo.status().unwrap().entries[0].untracked);
    assert!(repo.log(10, 0).unwrap().is_empty());
}

#[test]
fn a_staged_rename_unstages_both_names() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "old.txt", &numbered());
    commit_all(dir, "first");
    git(dir, &["mv", "old.txt", "new.txt"]);

    let entry = repo.status().unwrap().entries.remove(0);
    assert_eq!(entry.index, Some(Change::Renamed));
    assert_eq!(entry.orig_path.as_deref(), Some("old.txt"));
    let diff = repo.diff_entry(&entry, DiffSide::Staged).unwrap();
    assert_eq!(diff.len(), 1);
    assert_eq!(diff[0].status, FileStatus::Renamed);

    repo.unstage(&entry).unwrap();
    assert_eq!(repo.status().unwrap().staged().count(), 0);
}

#[test]
fn hunks_stage_unstage_and_discard_one_at_a_time() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "f.txt", &numbered());
    commit_all(dir, "first");
    let edited = numbered()
        .replace("line 2\n", "line two\n")
        .replace("line 19\n", "line nineteen\n");
    write(dir, "f.txt", &edited);

    let entry = repo.status().unwrap().entries.remove(0);
    let unstaged = repo
        .diff_entry(&entry, DiffSide::Unstaged)
        .unwrap()
        .remove(0);
    assert_eq!(unstaged.hunks.len(), 2);
    assert!(supports_hunk_actions(&unstaged));

    // Stage only the second hunk.
    repo.stage_hunk(&unstaged, &unstaged.hunks[1]).unwrap();
    let entry = repo.status().unwrap().entries.remove(0);
    let staged = repo.diff_entry(&entry, DiffSide::Staged).unwrap().remove(0);
    assert_eq!(staged.hunks.len(), 1);
    let added: Vec<_> = staged.hunks[0]
        .lines
        .iter()
        .filter(|l| l.kind == LineKind::Added)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(added, ["line nineteen"]);
    let left = repo
        .diff_entry(&entry, DiffSide::Unstaged)
        .unwrap()
        .remove(0);
    assert_eq!(left.hunks.len(), 1);

    // Unstage it again.
    repo.unstage_hunk(&staged, &staged.hunks[0]).unwrap();
    let entry = repo.status().unwrap().entries.remove(0);
    assert_eq!(entry.index, None);

    // Discard the first hunk: only the second edit remains in the file.
    let unstaged = repo
        .diff_entry(&entry, DiffSide::Unstaged)
        .unwrap()
        .remove(0);
    repo.discard_hunk(&unstaged, &unstaged.hunks[0]).unwrap();
    let content = fs::read_to_string(dir.join("f.txt")).unwrap();
    assert!(content.contains("line 2\n") && content.contains("line nineteen\n"));
}

#[test]
fn hunks_apply_to_crlf_files_and_files_without_a_final_newline() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    git(dir, &["config", "core.autocrlf", "false"]);
    write(dir, "crlf.txt", "one\r\ntwo\r\nthree\r\n");
    write(dir, "tail.txt", "one\ntwo");
    commit_all(dir, "first");
    write(dir, "crlf.txt", "one\r\nTWO\r\nthree\r\n");
    write(dir, "tail.txt", "one\nTWO");

    for path in ["crlf.txt", "tail.txt"] {
        let status = repo.status().unwrap();
        let entry = status.entries.iter().find(|e| e.path == path).unwrap();
        let diff = repo
            .diff_entry(entry, DiffSide::Unstaged)
            .unwrap()
            .remove(0);
        repo.stage_hunk(&diff, &diff.hunks[0]).unwrap();
        let status = repo.status().unwrap();
        let entry = status.entries.iter().find(|e| e.path == path).unwrap();
        assert_eq!(
            (entry.index, entry.worktree),
            (Some(Change::Modified), None),
            "{path}"
        );
    }
}

#[test]
fn hunk_actions_are_refused_for_new_files() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "seed.txt", "x\n");
    commit_all(dir, "first");
    write(dir, "new.txt", "hello\n");
    let entry = repo.status().unwrap().entries.remove(0);
    let diff = repo
        .diff_entry(&entry, DiffSide::Unstaged)
        .unwrap()
        .remove(0);
    assert!(!supports_hunk_actions(&diff));
    assert!(repo.stage_hunk(&diff, &diff.hunks[0]).is_err());
}

#[test]
fn commit_amend_and_log() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "a.txt", "one\n");
    repo.stage_all().unwrap();

    assert!(
        repo.commit("   ", false).is_err(),
        "an empty message is refused"
    );
    let first = repo.commit("First commit\n\nWith a body.", false).unwrap();
    assert_eq!(first.len(), 40);
    assert_eq!(
        repo.last_commit_message().unwrap(),
        "First commit\n\nWith a body."
    );
    assert!(repo.commit("Nothing staged", false).is_err());

    write(dir, "a.txt", "one\ntwo\n");
    repo.stage_all().unwrap();
    let amended = repo.commit("First commit, amended", true).unwrap();
    assert_ne!(amended, first);

    write(dir, "b.txt", "bee\n");
    repo.stage_all().unwrap();
    let second = repo.commit("Second commit", false).unwrap();

    let log = repo.log(10, 0).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].oid, second);
    assert_eq!(log[0].subject, "Second commit");
    assert_eq!(log[0].author, "Test User");
    assert_eq!(log[0].parents, std::slice::from_ref(&amended));
    assert!(log[0].refs.iter().any(|r| r == "HEAD -> main"));
    assert_eq!(log[1].subject, "First commit, amended");
    assert_eq!(
        repo.log(10, 1).unwrap().len(),
        1,
        "skip pages through history"
    );

    let diff = repo.commit_diff(&second).unwrap();
    assert_eq!(diff.len(), 1);
    assert_eq!(diff[0].new_path, "b.txt");
    let root_diff = repo.commit_diff(&amended).unwrap();
    assert_eq!(
        root_diff[0].stats(),
        (2, 0),
        "the first commit shows its whole content"
    );
    assert_eq!(
        repo.commit_message(&amended).unwrap(),
        "First commit, amended"
    );
}

#[test]
fn branches_create_switch_and_delete() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "a.txt", "one\n");
    commit_all(dir, "first");

    repo.create_branch("feature/one").unwrap();
    assert_eq!(
        repo.status().unwrap().head.branch.as_deref(),
        Some("feature/one")
    );
    assert!(repo.create_branch("bad name").is_err());

    write(dir, "a.txt", "one\ntwo\n");
    commit_all(dir, "on the feature");

    let branches = repo.branches().unwrap();
    let names: Vec<_> = branches.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["feature/one", "main"], "newest first");
    assert!(branches[0].current);
    assert_eq!(branches[0].subject, "on the feature");

    let main = branches.iter().find(|b| b.name == "main").unwrap();
    repo.switch_branch(main).unwrap();
    assert_eq!(repo.status().unwrap().head.branch.as_deref(), Some("main"));

    assert!(
        repo.delete_branch("feature/one", false).is_err(),
        "unmerged work is protected"
    );
    repo.delete_branch("feature/one", true).unwrap();
    assert_eq!(repo.branches().unwrap().len(), 1);
    assert!(
        repo.delete_branch("main", true).is_err(),
        "the current branch stays"
    );
}

#[test]
fn fetch_pull_and_push_against_a_local_remote() {
    let tmp = TempDir::new().unwrap();
    let origin = tmp.path().join("origin.git");
    let ours = tmp.path().join("ours");
    let theirs = tmp.path().join("theirs");
    fs::create_dir_all(&ours).unwrap();
    git(
        tmp.path(),
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    );

    let repo = init(&ours);
    write(&ours, "a.txt", "one\n");
    commit_all(&ours, "first");
    assert!(repo.push(|_| {}).is_err(), "no remote yet");
    git(
        &ours,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );

    // The first push publishes the branch and sets its upstream.
    repo.push(|_| {}).unwrap();
    let head = repo.status().unwrap().head;
    assert_eq!(head.upstream.as_deref(), Some("origin/main"));
    assert_eq!((head.ahead, head.behind), (0, 0));

    // Someone else pushes a commit.
    git(
        tmp.path(),
        &["clone", "-q", origin.to_str().unwrap(), "theirs"],
    );
    git(&theirs, &["config", "user.name", "Other"]);
    git(&theirs, &["config", "user.email", "other@example.com"]);
    write(&theirs, "b.txt", "theirs\n");
    commit_all(&theirs, "from them");
    git(&theirs, &["push", "-q"]);

    repo.fetch(|_| {}).unwrap();
    assert_eq!(repo.status().unwrap().head.behind, 1);
    let remote_branch = repo
        .branches()
        .unwrap()
        .into_iter()
        .find(|b| b.remote)
        .unwrap();
    assert_eq!(remote_branch.name, "origin/main");

    repo.pull(|_| {}).unwrap();
    assert!(ours.join("b.txt").exists());
    assert_eq!(repo.status().unwrap().head.behind, 0);

    // A second push goes to the upstream that is now set.
    write(&ours, "c.txt", "ours\n");
    commit_all(&ours, "from us");
    assert_eq!(repo.status().unwrap().head.ahead, 1);
    repo.push(|_| {}).unwrap();
    assert_eq!(repo.status().unwrap().head.ahead, 0);

    // A push the remote rejects reports Git's reason.
    git(&theirs, &["commit", "-q", "--allow-empty", "-m", "diverge"]);
    git(&theirs, &["push", "-q", "--force"]);
    write(&ours, "d.txt", "more\n");
    commit_all(&ours, "will be rejected");
    let err = repo.push(|_| {}).unwrap_err().to_string();
    assert!(err.contains("rejected"), "{err}");
}

#[test]
fn whitespace_only_changes_can_be_left_out_of_a_diff() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let repo = init(dir);
    write(dir, "a.txt", "one\ntwo\nthree\n");
    commit_all(dir, "first");
    write(dir, "a.txt", "one\n    two\nTHREE\n");
    let entry = repo.status().unwrap().entries.remove(0);
    let all = repo
        .diff_entry(&entry, DiffSide::Unstaged)
        .unwrap()
        .remove(0);
    assert_eq!(all.stats(), (2, 2));
    let quiet = repo
        .diff_entry_with(&entry, DiffSide::Unstaged, true)
        .unwrap()
        .remove(0);
    assert_eq!(
        quiet.stats(),
        (1, 1),
        "the re-indented line is not a change"
    );
    commit_all(dir, "second");
    let head = repo.log(1, 0).unwrap().remove(0).oid;
    assert_eq!(
        repo.commit_diff_with(&head, true).unwrap()[0].stats(),
        (1, 1)
    );
}

#[test]
fn git_configuration_reads_writes_and_clears() {
    let tmp = TempDir::new().unwrap();
    let config = GitConfig::file(tmp.path().join("gitconfig"));
    assert_eq!(config.get("user.name"), None);
    config.set("user.name", "  Ada Lovelace ").unwrap();
    assert_eq!(config.get("user.name").as_deref(), Some("Ada Lovelace"));
    config.set("user.name", "").unwrap();
    assert_eq!(config.get("user.name"), None);
    config.set("user.name", "").unwrap();

    assert_eq!(config.pull_mode(), PullMode::NotSet);
    for mode in [
        PullMode::Rebase,
        PullMode::FastForwardOnly,
        PullMode::Merge,
        PullMode::NotSet,
    ] {
        config.set_pull_mode(mode).unwrap();
        assert_eq!(config.pull_mode(), mode);
        assert_eq!(PullMode::from_id(mode.id()), mode);
    }
    assert!(
        mergeline_git::config::version()
            .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
    );
}

// ---- clone ----------------------------------------------------------------

#[test]
fn clone_makes_a_working_repository_without_leaking_the_token() {
    use mergeline_git::clone_repository;
    let tmp = TempDir::new().unwrap();
    let source = tmp.path().join("source");
    fs::create_dir_all(&source).unwrap();
    init(&source);
    write(&source, "a.txt", "hello\n");
    commit_all(&source, "First");

    let dest = tmp.path().join("copy");
    let mut progress = Vec::new();
    // The header is offered even for a file clone; nothing may be written
    // into the new repository because of it.
    clone_repository(
        source.to_str().unwrap(),
        &dest,
        Some("Basic c2VjcmV0"),
        |line| progress.push(line.to_string()),
    )
    .unwrap();
    assert!(!progress.is_empty(), "progress reaches the caller");

    let repo = Repo::open(&dest).unwrap();
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "hello\n");
    assert!(repo.status().is_ok(), "the clone is a working repository");
    let config = fs::read_to_string(dest.join(".git/config")).unwrap();
    assert!(
        !config.contains("c2VjcmV0") && !config.contains("extraHeader"),
        "the authorization never lands in the repository: {config}"
    );
}

#[test]
fn clone_reports_failure_in_plain_words() {
    use mergeline_git::clone_repository;
    let tmp = TempDir::new().unwrap();
    let err = clone_repository(
        "https://example.test/no/such-repo.git",
        &tmp.path().join("nowhere"),
        None,
        |_| {},
    )
    .unwrap_err();
    let message = err.to_string();
    assert!(
        !message.is_empty() && !message.starts_with("fatal:"),
        "the message is cleaned: {message}"
    );

    // A destination whose parent does not exist is refused before Git runs.
    let err = clone_repository(
        "https://example.test/x.git",
        &tmp.path().join("missing-parent/child"),
        None,
        |_| {},
    )
    .unwrap_err();
    assert!(err.to_string().contains("does not exist"));
}
