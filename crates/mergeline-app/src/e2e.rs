//! An end-to-end check that drives the real window: it clicks and types
//! through the page, then asks Git whether the repository changed as it
//! should. Run it with `scripts/e2e.sh`, which prepares the repository this
//! expects and sets `MERGELINE_E2E`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use dioxus::prelude::*;
use serde_json::Value;

use crate::state::AppState;

type Step = Result<(), String>;

/// Runs JavaScript in the page and returns what it returns.
async fn js(script: &str) -> Result<Value, String> {
    let script = format!("{}{script}", crate::bench::KEEP_CHANNEL);
    document::eval(&script)
        .await
        .map_err(|err| format!("script failed: {err:?}"))
}

/// Waits until `condition` (a JavaScript expression) is true.
async fn wait_for(what: &str, condition: &str) -> Step {
    for _ in 0..100 {
        if js(&format!("return !!({condition});")).await? == Value::Bool(true) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(format!("timed out waiting for {what}"))
}

/// Waits until `check` passes; for results that only Git can confirm.
async fn wait_until(what: &str, check: impl Fn() -> bool) -> Step {
    for _ in 0..100 {
        if check() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(format!("timed out waiting for {what}"))
}

/// Runs `action` (JavaScript with the element bound to `el`) on the first
/// element matching `selector`, waiting for it to appear.
async fn on_element(selector: &str, action: &str) -> Step {
    let script = format!(
        "const el = document.querySelector({selector:?}); if (!el) return false; {action}; return true;"
    );
    for _ in 0..100 {
        if js(&script).await? == Value::Bool(true) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(format!("nothing matches {selector}"))
}

async fn click(selector: &str) -> Step {
    on_element(selector, "el.click()").await
}

/// Types `text` into a field the way a user's input event would.
async fn fill(selector: &str, text: &str) -> Step {
    let action = format!(
        "const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
         Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, {text:?});
         el.dispatchEvent(new Event('input', {{ bubbles: true }}))"
    );
    on_element(selector, &action).await
}

async fn press(selector: &str, key: &str) -> Step {
    let action = format!(
        "el.focus();
         el.dispatchEvent(new KeyboardEvent('keydown', {{ key: {key:?}, bubbles: true, cancelable: true }}))"
    );
    on_element(selector, &action).await
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(dir).args(args).output();
    output.map_or_else(
        |err| format!("<git did not run: {err}>"),
        |out| String::from_utf8_lossy(&out.stdout).trim().to_string(),
    )
}

fn row(path: &str, side: &str) -> String {
    format!("[data-testid=change-row][data-path={path:?}][data-side={side:?}]")
}

fn exists(selector: &str) -> String {
    format!("document.querySelector({selector:?})")
}

fn count(selector: &str, expected: usize) -> String {
    format!("document.querySelectorAll({selector:?}).length === {expected}")
}

async fn steps(repo: PathBuf, report: &mut impl FnMut(&str)) -> Step {
    let staged = |repo: &Path| git(repo, &["diff", "--cached", "--numstat"]);

    wait_for("three changed files", &count("[data-testid=change-row]", 3)).await?;
    wait_for("a diff for the first file", &exists(".diff-window .row"))
        .await
        .map_err(|e| format!("{e} (the first file should be selected and shown by itself)"))?;
    report("opens the repository, lists its changes and shows the first diff");

    click(&row("notes.txt", "unstaged")).await?;
    wait_for(
        "the notes.txt diff",
        "document.querySelector('.pane-head h2')?.textContent === 'notes.txt'",
    )
    .await?;
    wait_for(
        "two hunks with stage and discard buttons",
        &count("[data-testid=hunk-action]", 4),
    )
    .await?;
    wait_for(
        "highlighted or plain lines",
        &exists(".diff-window .row.added"),
    )
    .await?;
    wait_for(
        "the diff to scroll inside the window, not stretch past it",
        "document.getElementById('diff-scroll').clientHeight < window.innerHeight",
    )
    .await?;
    report("selecting a file shows its diff with hunk actions");

    click("[data-testid=hunk-action][data-op=Stage]").await?;
    wait_until("one hunk of notes.txt staged", || {
        staged(&repo) == "1\t1\tnotes.txt"
    })
    .await?;
    wait_for(
        "notes.txt in the staged list",
        &exists(&row("notes.txt", "staged")),
    )
    .await?;
    wait_for(
        "one hunk left unstaged",
        &count("[data-testid=hunk-action]", 2),
    )
    .await?;
    report("staging one hunk stages only that hunk");

    click(&format!(
        "{} [data-testid=toggle-stage]",
        row("new.txt", "unstaged")
    ))
    .await?;
    wait_until("new.txt staged", || staged(&repo).contains("new.txt")).await?;
    report("the Stage button stages a new file");

    click(&format!(
        "{} [data-testid=discard-file]",
        row("keep.txt", "unstaged")
    ))
    .await?;
    wait_for("the confirmation dialog", &exists("[data-testid=confirm]")).await?;
    if std::fs::read_to_string(repo.join("keep.txt"))
        .ok()
        .as_deref()
        != Some("keep\nedited\n")
    {
        return Err("the file changed before the discard was confirmed".to_string());
    }
    click("[data-testid=confirm-cancel]").await?;
    wait_for(
        "the dialog to close",
        &format!("!{}", exists("[data-testid=confirm]")),
    )
    .await?;
    click(&format!(
        "{} [data-testid=discard-file]",
        row("keep.txt", "unstaged")
    ))
    .await?;
    wait_for(
        "the confirmation dialog again",
        &exists("[data-testid=confirm]"),
    )
    .await?;
    click("[data-testid=confirm-yes]").await?;
    wait_until("keep.txt restored", || {
        std::fs::read_to_string(repo.join("keep.txt"))
            .ok()
            .as_deref()
            == Some("keep\n")
    })
    .await?;
    wait_for(
        "keep.txt gone from the list",
        &format!("!{}", exists(&row("keep.txt", "unstaged"))),
    )
    .await?;
    report("discard asks first, Cancel keeps the file, confirming restores it");

    fill("[data-testid=commit-message]", "E2E commit").await?;
    wait_for(
        "the commit button to enable",
        "!document.querySelector('[data-testid=commit]').disabled",
    )
    .await?;
    click("[data-testid=commit]").await?;
    wait_until("the commit", || {
        git(&repo, &["log", "-1", "--format=%s"]) == "E2E commit"
    })
    .await?;
    wait_for(
        "the commit notice",
        "document.querySelector('[data-testid=notice]').textContent.includes('Committed')",
    )
    .await?;
    wait_for(
        "an empty message box",
        "document.querySelector('[data-testid=commit-message]').value === ''",
    )
    .await?;
    if git(&repo, &["show", "--stat", "--format=", "HEAD"]).contains("keep.txt") {
        return Err("the commit includes a file that was not staged".to_string());
    }
    report("commit records exactly the staged changes and clears the message");

    wait_for(
        "the remaining hunk shown",
        &count("[data-testid=hunk-action]", 2),
    )
    .await?;
    press("#diff-scroll", "ArrowDown").await?;
    press("#diff-scroll", "s").await?;
    wait_until("the hunk staged from the keyboard", || {
        staged(&repo) == "1\t1\tnotes.txt"
    })
    .await?;
    report("the s key stages the hunk under the cursor");

    click("[data-testid=unstage-all]").await?;
    wait_until("nothing staged", || staged(&repo).is_empty()).await?;
    wait_for(
        "notes.txt selected again",
        &exists(&row("notes.txt", "unstaged")),
    )
    .await?;
    press("[data-testid=file-lists]", "Enter").await?;
    wait_until("notes.txt staged with Enter", || {
        staged(&repo) == "1\t1\tnotes.txt"
    })
    .await?;
    report("Unstage all empties the index; Enter stages the selected file");

    click("[data-testid=branch-button]").await?;
    wait_for("the branch menu", &exists("[data-testid=branch-menu]")).await?;
    wait_for(
        "the current branch listed",
        &exists("[data-testid=branch-row][data-branch=main]"),
    )
    .await?;
    fill("[data-testid=branch-filter]", "feature/e2e").await?;
    wait_for("the create row", &exists("[data-testid=branch-create]")).await?;
    press("[data-testid=branch-filter]", "Enter").await?;
    wait_until("the new branch checked out", || {
        git(&repo, &["branch", "--show-current"]) == "feature/e2e"
    })
    .await?;
    wait_for(
        "the menu to close",
        &format!("!{}", exists("[data-testid=branch-menu]")),
    )
    .await?;
    wait_for("the toolbar to show the branch", "document.querySelector('[data-testid=branch-button] .tool-value').textContent === 'feature/e2e'").await?;
    report("the branch menu creates and switches to a new branch");

    click("[data-testid=tab-history]").await?;
    wait_for("two commits", &count("[data-testid=commit-row]", 2)).await?;
    wait_for(
        "the newest commit's details",
        "document.querySelector('.commit-head h2')?.textContent === 'E2E commit'",
    )
    .await?;
    click("[data-testid=commit-row]:nth-child(2)").await?;
    wait_for(
        "the first commit's details",
        "document.querySelector('.commit-head h2')?.textContent === 'first'",
    )
    .await?;
    wait_for(
        "the first commit's diff",
        &exists(".diff-window .row.added"),
    )
    .await?;
    report("history lists commits and shows the selected commit's diff");

    let remote = repo
        .parent()
        .map(|dir| dir.join("origin.git"))
        .unwrap_or_default();
    click("[data-testid=push]").await?;
    wait_for(
        "the push notice",
        "document.querySelector('[data-testid=notice]').textContent.includes('Pushed')",
    )
    .await?;
    let local = git(&repo, &["rev-parse", "HEAD"]);
    if git(&remote, &["rev-parse", "feature/e2e"]) != local {
        return Err("the remote does not have the pushed commit".to_string());
    }
    wait_for(
        "Publish to become Push",
        "document.querySelector('[data-testid=push]').textContent.trim() === 'Push'",
    )
    .await?;
    report("Publish pushes the new branch and sets its upstream");

    // App-wide shortcuts arrive through the window listener.
    let shortcut = |key: &str| {
        format!(
            "window.dispatchEvent(new KeyboardEvent('keydown', {{ key: {key:?}, metaKey: true }})); return true;"
        )
    };
    let selected_tab = |tab: &str| {
        format!(
            "document.querySelector('[data-testid={tab}]').getAttribute('aria-selected') === 'true'"
        )
    };
    js(&shortcut("1")).await?;
    wait_for("Cmd+1 to show Changes", &selected_tab("tab-changes")).await?;
    js(&shortcut("2")).await?;
    wait_for("Cmd+2 to show History", &selected_tab("tab-history")).await?;
    js(&shortcut("1")).await?;
    wait_for("Changes again", &selected_tab("tab-changes")).await?;
    js(&shortcut("b")).await?;
    wait_for(
        "Cmd+B to open the branch menu",
        &exists("[data-testid=branch-menu]"),
    )
    .await?;
    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true;")
        .await?;
    wait_for(
        "Escape to close the menu",
        &format!("!{}", exists("[data-testid=branch-menu]")),
    )
    .await?;
    report("Cmd+1, Cmd+2, Cmd+B and Escape work from anywhere");

    std::fs::write(repo.join("later.txt"), "made outside the app\n").map_err(|e| e.to_string())?;
    js("window.dispatchEvent(new Event('focus')); return true;").await?;
    wait_for(
        "the file made outside the app",
        &exists(&row("later.txt", "unstaged")),
    )
    .await?;
    report("returning to the window picks up changes made elsewhere");

    click("[data-testid=amend]").await?;
    wait_for(
        "the last message filled in",
        "document.querySelector('[data-testid=commit-message]').value === 'E2E commit'",
    )
    .await?;
    fill("[data-testid=commit-message]", "E2E commit, amended").await?;
    click("[data-testid=commit]").await?;
    wait_until("the amended commit", || {
        git(&repo, &["log", "-1", "--format=%s"]) == "E2E commit, amended"
    })
    .await?;
    if git(&repo, &["rev-list", "--count", "HEAD"]) != "2" {
        return Err("amending added a commit instead of rewriting the last one".to_string());
    }
    wait_for(
        "the amend box cleared",
        "!document.querySelector('[data-testid=amend]').checked",
    )
    .await?;
    report("amend rewrites the last commit, starting from its message");

    click("[data-testid=push]").await?;
    wait_for(
        "the rejected push explained",
        "(() => { const t = document.querySelector('[data-testid=notice]').textContent; return t.includes('Problem') && t.includes('rejected'); })()",
    )
    .await?;
    report("a push the remote rejects shows Git's reason");

    click("[data-testid=branch-button]").await?;
    wait_for("the branch menu", &exists("[data-testid=branch-menu]")).await?;
    fill("[data-testid=branch-filter]", "bad name").await?;
    press("[data-testid=branch-filter]", "Enter").await?;
    wait_for("the invalid name explained", "document.querySelector('[data-testid=notice]').textContent.includes('not a valid branch name')").await?;
    if git(&repo, &["branch", "--show-current"]) != "feature/e2e" {
        return Err("an invalid branch name changed the branch".to_string());
    }
    fill("[data-testid=branch-filter]", "").await?;
    click("[data-testid=branch-row][data-branch=main]").await?;
    wait_until("main checked out", || {
        git(&repo, &["branch", "--show-current"]) == "main"
    })
    .await?;
    report("an invalid branch name is refused; clicking a branch switches to it");

    click("[data-testid=branch-button]").await?;
    wait_for("the branch menu", &exists("[data-testid=branch-menu]")).await?;
    click("[data-testid=branch-row][data-branch=\"feature/e2e\"] [data-testid=branch-delete]")
        .await?;
    wait_for(
        "a warning about unmerged commits",
        &exists("[data-testid=confirm]"),
    )
    .await?;
    if !git(&repo, &["branch", "--list", "feature/e2e"]).contains("feature/e2e") {
        return Err("the branch was deleted before the warning was confirmed".to_string());
    }
    click("[data-testid=confirm-yes]").await?;
    wait_until("the branch deleted", || {
        git(&repo, &["branch", "--list", "feature/e2e"]).is_empty()
    })
    .await?;
    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true;")
        .await?;
    report("deleting a branch with unmerged commits warns first");

    click("[data-testid=fetch]").await?;
    wait_for(
        "the fetch notice",
        "document.querySelector('[data-testid=notice]').textContent.includes('Fetched')",
    )
    .await?;
    report("Fetch completes and says so");

    click("[data-testid=rail-home]").await?;
    wait_for("Home", &exists("[data-testid=welcome]")).await?;
    wait_for(
        "Home marked as where you are",
        "document.querySelector('[data-testid=rail-home]').getAttribute('aria-current') === 'page'",
    )
    .await?;
    wait_for(
        "the open repository marked in the list",
        &exists("[data-testid=recent-open]"),
    )
    .await?;
    click("[data-testid=rail-repo]").await?;
    wait_for(
        "the rail to go back to the repository, still open",
        &exists("[data-testid=branch-button]"),
    )
    .await?;
    click("[data-testid=open-account]").await?;
    wait_for(
        "the account menu",
        &count("[data-testid=account-menu-row]", 2),
    )
    .await?;
    wait_for(
        "who is signed in",
        &text_has("[data-testid=account-menu]", "me"),
    )
    .await?;
    wait_for(
        "settings sync shown but not offered yet",
        "document.querySelector('[data-testid=sync-settings]').disabled",
    )
    .await?;
    click("[data-testid=manage-accounts]").await?;
    wait_for(
        "Manage accounts to open Settings at Accounts",
        &text_is("[data-testid=settings-page] > h2", "Accounts"),
    )
    .await?;
    wait_for(
        "and close the menu",
        &format!("!{}", exists("[data-testid=account-menu]")),
    )
    .await?;
    click("[data-testid=rail-repo]").await?;
    report("the rail moves between Home and the repository; the avatar shows the accounts");

    click("[data-testid=repo-button]").await?;
    wait_for("the welcome screen", &exists("[data-testid=welcome]")).await?;
    wait_for(
        "the repository in the recent list",
        &exists("[data-testid=recent-item]"),
    )
    .await?;
    click("[data-testid=recent-item]").await?;
    wait_for(
        "the repository reopened",
        &exists("[data-testid=branch-button]"),
    )
    .await?;
    report("the repository button shows Home; a recent entry reopens it");
    settings_steps(report).await?;
    review_steps(report).await?;
    clone_steps(report).await
}

/// Home's clone panel: search the forges, clone one, land in the copy.
async fn clone_steps(report: &mut impl FnMut(&str)) -> Step {
    click("[data-testid=rail-home]").await?;
    wait_for("Home", &exists("[data-testid=welcome]")).await?;
    fill("[data-testid=clone-search-input]", "app").await?;
    click("[data-testid=clone-search-submit]").await?;
    if let Err(why) = wait_for(
        "repositories from all three forges",
        &count("[data-testid=clone-hit]", 3),
    )
    .await
    {
        let seen = js("return (document.querySelector('.clone') || { innerText: '<no clone section>' }).innerText;").await?;
        return Err(format!("{why}; the clone panel shows: {seen}"));
    }
    wait_for(
        "me/blog filtered out for not matching the search",
        "![...document.querySelectorAll('[data-testid=clone-hit]')].map((el) => el.textContent).join(' ').includes('me/blog')",
    )
    .await?;
    wait_for(
        "GitHub, GitLab and Bitbucket names in the list",
        "[...document.querySelectorAll('[data-testid=clone-hit]')].map((el) => el.textContent).join(' ').includes('me/app')          && [...document.querySelectorAll('[data-testid=clone-hit]')].map((el) => el.textContent).join(' ').includes('group/app')          && [...document.querySelectorAll('[data-testid=clone-hit]')].map((el) => el.textContent).join(' ').includes('team/mobile')",
    )
    .await?;
    report("the clone search finds repositories on every signed-in forge");

    click("[data-testid=clone-button]").await?;
    wait_for(
        "the clone to finish and open",
        &exists("[data-testid=branch-button]"),
    )
    .await?;
    let parent =
        std::env::var("MERGELINE_PICK_FOLDER").map_err(|_| "no clone parent".to_string())?;
    let clone = Path::new(&parent).join("app");
    wait_until("the clone on disk", || clone.join(".git").is_dir()).await?;
    let log = git(&clone, &["log", "--oneline"]);
    if !log.contains("first") {
        return Err(format!("the clone has the source's history, got: {log}"));
    }
    if std::fs::read_to_string(clone.join("notes.txt")).is_err() {
        return Err("the clone checked out the files".to_string());
    }
    let config = std::fs::read_to_string(clone.join(".git/config")).unwrap_or_default();
    if config.contains("mock-token") || config.contains("extraHeader") {
        return Err(format!("the token must never land in the clone: {config}"));
    }
    report("cloning a repository from a forge opens it, with no token left behind");
    Ok(())
}

/// The notifications the app has sent, one per line, as the test hook records them.
fn notified() -> String {
    std::env::var_os("MERGELINE_NOTIFY_LOG")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// The Settings dialog and the theme it switches.
async fn settings_steps(report: &mut impl FnMut(&str)) -> Step {
    let background =
        |rgb: &str| format!("getComputedStyle(document.body).backgroundColor === {rgb:?}");
    let saved = || {
        std::env::var_os("MERGELINE_CONFIG_DIR")
            .and_then(|dir| std::fs::read_to_string(Path::new(&dir).join("settings.json")).ok())
            .unwrap_or_default()
    };
    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true })); return true;").await?;
    wait_for(
        "Settings to open with Cmd+comma",
        &exists("[data-testid=settings]"),
    )
    .await?;
    click("[data-testid=settings-nav-appearance]").await?;
    choose("[data-testid=theme]", "dark").await?;
    wait_for("the dark background", &background("rgb(25, 25, 25)")).await?;
    wait_until("the choice saved", || saved().contains("\"dark\"")).await?;
    choose("[data-testid=theme]", "light").await?;
    wait_for("the light background", &background("rgb(248, 248, 248)")).await?;
    choose("[data-testid=theme]", "").await?;
    wait_for(
        "the forced theme removed",
        "!('theme' in document.documentElement.dataset)",
    )
    .await?;
    wait_until("the system choice saved", || saved().contains("\"system\"")).await?;
    click("[data-testid=settings-nav-keyboard]").await?;
    wait_for(
        "the shortcut list",
        "document.querySelectorAll('[data-testid=settings] .keys tr').length >= 15",
    )
    .await?;
    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true;")
        .await?;
    wait_for(
        "Escape to close Settings",
        &format!("!{}", exists("[data-testid=settings]")),
    )
    .await?;
    report("Settings switches between dark, light and system themes and saves the choice");

    click("[data-testid=open-settings]").await?;
    let account =
        |kind: &str| format!("[data-testid=account-row][data-kind={kind}][data-state=signed-in]");
    click("[data-testid=settings-nav-accounts]").await?;
    wait_for(
        "GitHub shown as signed in",
        &text_has(&account("GitHub"), "Signed in as me"),
    )
    .await?;
    wait_for(
        "GitLab shown as signed in",
        &text_has(&account("GitLab"), "Signed in as me"),
    )
    .await?;
    // Bitbucket has no command-line tool: paste a token instead.
    let bb = "[data-testid=account-row][data-kind=Bitbucket]";
    wait_for(
        "Bitbucket waiting for a pasted token",
        &exists("[data-testid=account-row][data-kind=Bitbucket][data-state=signed-out]"),
    )
    .await?;
    click(&format!("{bb} [data-testid=paste-open]")).await?;
    fill(&format!("{bb} [data-testid=paste-user]"), "me").await?;
    fill(&format!("{bb} [data-testid=paste-token]"), "mock-token").await?;
    click(&format!("{bb} [data-testid=paste-save]")).await?;
    wait_for(
        "Bitbucket signed in",
        &text_has(&account("Bitbucket"), "Signed in as me"),
    )
    .await?;
    let secret = || {
        std::env::var_os("MERGELINE_CONFIG_DIR")
            .and_then(|dir| {
                std::fs::read_to_string(
                    Path::new(&dir)
                        .join("secrets")
                        .join("bitbucket:bitbucket.org"),
                )
                .ok()
            })
            .unwrap_or_default()
    };
    wait_until("the token kept in the credential store", || {
        secret().contains("mock-token")
    })
    .await?;
    report("a pasted API token signs Bitbucket in and is kept in the credential store");
    let hosts_file = || {
        std::env::var_os("MERGELINE_CONFIG_DIR")
            .and_then(|dir| std::fs::read_to_string(Path::new(&dir).join("hosts.json")).ok())
            .unwrap_or_default()
    };
    fill("[data-testid=host-name]", "not a host").await?;
    click("[data-testid=host-add]").await?;
    wait_for(
        "a bad address refused",
        &text_has(
            "[data-testid=host-problem]",
            "does not look like a host name",
        ),
    )
    .await?;
    fill(
        "[data-testid=host-name]",
        "https://GitLab.Example.test/group/",
    )
    .await?;
    click("[data-testid=host-add]").await?;
    let added = "[data-testid=account-row][data-host=\"gitlab.example.test\"]";
    wait_for("the server listed by its bare name", &exists(added)).await?;
    wait_until("and saved", || hosts_file().contains("gitlab.example.test")).await?;
    wait_for(
        "the app signed in to it",
        &text_has(added, "Signed in as me"),
    )
    .await?;
    fill("[data-testid=host-name]", "gitlab.example.test").await?;
    click("[data-testid=host-add]").await?;
    wait_for(
        "the same server refused a second time",
        &text_has("[data-testid=host-problem]", "already in the list"),
    )
    .await?;
    click(&format!("{added} [data-testid=remove-host]")).await?;
    wait_for("the server removed", &count("[data-testid=account-row]", 3)).await?;
    wait_until("and gone from disk", || {
        !hosts_file().contains("gitlab.example.test")
    })
    .await?;
    click("[data-testid=rail-repo]").await?;
    report("Settings shows each account, and a company server can be added and removed");

    wait_for(
        "the newer version noticed at launch",
        &exists("[data-testid=update-tag]"),
    )
    .await?;
    click("[data-testid=open-settings]").await?;
    click("[data-testid=settings-nav-updates]").await?;
    wait_for(
        "the newer version named",
        &text_has(
            "[data-testid=update-status]",
            "Version 99.0.0 is available. You have ",
        ),
    )
    .await?;
    wait_for(
        "its release notes",
        &text_is(
            "[data-testid=release-notes]",
            "- A newer version, for the test.",
        ),
    )
    .await?;
    wait_for(
        "a download button for the disk image",
        &text_is("[data-testid=download-update]", "Download version 99.0.0"),
    )
    .await?;
    click("[data-testid=check-update]").await?;
    wait_for(
        "a second check to agree",
        &text_has("[data-testid=update-status]", "Version 99.0.0 is available"),
    )
    .await?;
    click("[data-testid=auto-update]").await?;
    wait_until("the automatic check turned off and saved", || {
        saved().contains("\"check_updates\": false")
    })
    .await?;
    click("[data-testid=auto-update]").await?;
    wait_until("and turned back on", || {
        saved().contains("\"check_updates\": true")
    })
    .await?;
    click("[data-testid=rail-repo]").await?;
    report("Settings finds a newer release, shows its notes and offers the download");

    click("[data-testid=open-settings]").await?;
    wait_for(
        "all eleven sections in the left panel",
        &count("[role=tab][data-testid^=settings-nav-]", 11),
    )
    .await?;
    press("[data-testid=settings-nav-updates]", "ArrowDown").await?;
    wait_for(
        "the arrow key to move to About",
        &text_is("[data-testid=settings-page] > h2", "About"),
    )
    .await?;
    click("[data-testid=settings-nav-keyboard]").await?;
    fill("[data-testid=keys-filter]", "hunk").await?;
    wait_for(
        "the list narrowed to hunk shortcuts",
        &count("[data-testid=settings] .keys tr", 2),
    )
    .await?;
    click("[data-testid=settings-nav-general]").await?;
    choose("[data-testid=launch]", "welcome").await?;
    wait_until("the launch choice saved", || {
        saved().contains("\"launch\": \"welcome\"")
    })
    .await?;
    choose("[data-testid=launch]", "last").await?;
    click("[data-testid=settings-nav-appearance]").await?;
    choose("[data-testid=text-size]", "15").await?;
    wait_for(
        "larger interface text",
        "getComputedStyle(document.body).fontSize === '15px'",
    )
    .await?;
    choose("[data-testid=text-size]", "13").await?;
    click("[data-testid=compact]").await?;
    wait_for(
        "compact rows",
        "document.documentElement.dataset.density === 'compact'",
    )
    .await?;
    click("[data-testid=compact]").await?;
    wait_for(
        "comfortable rows again",
        "document.documentElement.dataset.density === 'comfortable'",
    )
    .await?;
    click("[data-testid=settings-nav-syntax]").await?;
    choose("[data-testid=tab-width]", "8").await?;
    wait_for(
        "wider tabs",
        "document.documentElement.style.getPropertyValue('--tab') === '8'",
    )
    .await?;
    wait_until("the tab width saved", || {
        saved().contains("\"tab_width\": 8")
    })
    .await?;
    choose("[data-testid=tab-width]", "4").await?;
    click("[data-testid=highlight]").await?;
    wait_until("highlighting turned off and saved", || {
        saved().contains("\"highlight\": false")
    })
    .await?;
    click("[data-testid=highlight]").await?;
    wait_until("and on again", || saved().contains("\"highlight\": true")).await?;

    let git_config = || {
        std::env::var_os("GIT_CONFIG_GLOBAL")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default()
    };
    click("[data-testid=settings-nav-git]").await?;
    wait_for(
        "the installed Git named",
        &text_has("[data-testid=git-version]", "Git 2"),
    )
    .await?;
    let typed =
        "el.value = 'Ada Lovelace'; el.dispatchEvent(new Event('change', { bubbles: true }))";
    on_element("[data-testid=git-name]", typed).await?;
    wait_until("the name written to Git's configuration", || {
        git_config().contains("name = Ada Lovelace")
    })
    .await?;
    choose("[data-testid=git-pull]", "rebase").await?;
    wait_until("the pull choice written", || {
        git_config().contains("rebase = true")
    })
    .await?;
    wait_for(
        "the page to show what Git now holds",
        "document.querySelector('[data-testid=git-pull]').value === 'rebase'",
    )
    .await?;
    choose("[data-testid=git-pull]", "").await?;
    wait_until("and cleared again", || {
        !git_config().contains("rebase = true")
    })
    .await?;
    click("[data-testid=settings-nav-editor]").await?;
    choose("[data-testid=editor-choice]", "3").await?;
    wait_until("the editor choice saved", || {
        saved().contains("\"editor\": 3")
    })
    .await?;
    click("[data-testid=settings-nav-terminal]").await?;
    choose("[data-testid=terminal-choice]", "2").await?;
    wait_until("the terminal choice saved", || {
        saved().contains("\"terminal\": 2")
    })
    .await?;
    click("[data-testid=settings-nav-notifications]").await?;
    choose("[data-testid=notify-minutes]", "15").await?;
    wait_until("the interval saved", || {
        saved().contains("\"notify_minutes\": 15")
    })
    .await?;
    click("[data-testid=notify-test]").await?;
    wait_until("the test notification sent", || {
        notified().contains("Notifications are working.")
    })
    .await?;
    click("[data-testid=rail-repo]").await?;
    wait_for(
        "Back to leave Settings",
        &format!("!{}", exists("[data-testid=settings]")),
    )
    .await?;
    report(
        "Settings is a page with a left panel of eleven sections, moved through by click or arrow keys",
    );

    let opened = || {
        std::env::var_os("MERGELINE_OPEN_LOG")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default()
    };
    click("[data-testid=open-editor]").await?;
    wait_until("the repository sent to the chosen editor", || {
        opened()
            .lines()
            .any(|l| l.starts_with("Zed\t") && l.ends_with("/repo"))
    })
    .await?;
    click("[data-testid=open-terminal]").await?;
    wait_until("the repository sent to the chosen terminal", || {
        opened()
            .lines()
            .any(|l| l.starts_with("iTerm\t") && l.ends_with("/repo"))
    })
    .await?;
    click("[data-testid=change-row]").await?;
    click("[data-testid=open-file]").await?;
    wait_until("the selected file sent to the editor", || {
        opened()
            .lines()
            .any(|l| l.starts_with("Zed\t") && l.contains("/repo/"))
    })
    .await?;
    report("Editor and Terminal open the repository, and a file opens in the chosen editor");

    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: '/', metaKey: true })); return true;").await?;
    wait_for(
        "Help to open with Cmd+slash",
        &exists("[data-testid=guide]"),
    )
    .await?;
    wait_for(
        "its sections in the left panel",
        "document.querySelectorAll('[data-testid^=guide-nav-]').length >= 10",
    )
    .await?;
    wait_for(
        "the first section shown",
        &text_is("[data-testid=guide-page] > h2", "Getting started"),
    )
    .await?;
    click("[data-testid=guide-nav-1]").await?;
    wait_for(
        "the account setup steps",
        &text_has("[data-testid=guide-page]", "Install gh with Homebrew"),
    )
    .await?;
    press("[data-testid=guide-nav-1]", "ArrowDown").await?;
    wait_for(
        "the arrow key to move to the next section",
        &text_is(
            "[data-testid=guide-page] > h2",
            "Changes: staging and committing",
        ),
    )
    .await?;
    fill("[data-testid=guide-search]", "homebrew").await?;
    wait_for(
        "the search to keep only the section that mentions it",
        &count("[data-testid^=guide-nav-]", 1),
    )
    .await?;
    wait_for(
        "and show it",
        &text_is(
            "[data-testid=guide-page] > h2",
            "Connecting GitHub, GitLab and Bitbucket",
        ),
    )
    .await?;
    fill("[data-testid=guide-search]", "").await?;
    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true;")
        .await?;
    wait_for(
        "Escape to leave Help",
        &format!("!{}", exists("[data-testid=guide]")),
    )
    .await?;
    click("[data-testid=open-guide]").await?;
    wait_for("the Help button to open it", &exists("[data-testid=guide]")).await?;
    click("[data-testid=rail-repo]").await?;
    wait_for(
        "Back to leave Help",
        &format!("!{}", exists("[data-testid=guide]")),
    )
    .await?;
    report("Help is a page with a left panel, arrow keys and a search");

    click("[data-testid=open-settings]").await?;
    fill("[data-testid=settings-search]", "rebase").await?;
    wait_for(
        "one setting found",
        &count("[data-testid=settings-result]", 1),
    )
    .await?;
    wait_for(
        "it names the setting and its section",
        &text_has("[data-testid=settings-result]", "How Pull combines changes"),
    )
    .await?;
    wait_for(
        "the panel lists only the section that holds it",
        &count("[role=tab][data-testid^=settings-nav-]", 1),
    )
    .await?;
    click("[data-testid=settings-result]").await?;
    wait_for(
        "the result opens its section",
        &text_is("[data-testid=settings-page] > h2", "Git"),
    )
    .await?;
    wait_for(
        "the search cleared and all sections back",
        &count("[role=tab][data-testid^=settings-nav-]", 11),
    )
    .await?;
    fill("[data-testid=settings-search]", "dark").await?;
    press("[data-testid=settings-search]", "Enter").await?;
    wait_for(
        "Enter opens the first result",
        &text_is("[data-testid=settings-page] > h2", "Appearance"),
    )
    .await?;
    fill("[data-testid=settings-search]", "zzzz").await?;
    wait_for(
        "nothing found says so",
        &text_has("[data-testid=settings-results]", "No setting matches"),
    )
    .await?;
    fill("[data-testid=settings-search]", "").await?;
    click("[data-testid=rail-repo]").await?;
    report("Settings can be searched; a result opens its section");
    Ok(())
}

/// Picks an option of a `<select>` the way a user's change event would.
async fn choose(selector: &str, value: &str) -> Step {
    let action =
        format!("el.value = {value:?}; el.dispatchEvent(new Event('change', {{ bubbles: true }}))");
    on_element(selector, &action).await
}

fn text_is(selector: &str, expected: &str) -> String {
    format!("document.querySelector({selector:?})?.textContent.trim() === {expected:?}")
}

fn text_has(selector: &str, part: &str) -> String {
    format!("(document.querySelector({selector:?})?.textContent ?? '').includes({part:?})")
}

/// The review screen, against the stand-in forge that `scripts/e2e.sh` starts.
async fn review_steps(report: &mut impl FnMut(&str)) -> Step {
    let request = |label: &str| format!("[data-testid=request-row][data-id={label:?}]");
    let rows = "[data-testid=request-row]";
    let panel_threads = "[data-testid=line-panel] [data-testid=thread]";

    click("[data-testid=open-reviews]").await?;
    if let Err(why) = wait_for("five open requests from three forges", &count(rows, 5)).await {
        let seen = js("return document.querySelector('.app').innerText.slice(0, 600);").await?;
        return Err(format!("{why}; the screen shows: {seen}"));
    }
    wait_for(
        "all three accounts signed in",
        &count("[data-testid=account]", 3),
    )
    .await?;
    wait_for(
        "the GitLab approval shown in the list",
        &text_is(
            &format!("{} [data-testid=reviewed-tag]", request("group/app!2")),
            "Approved",
        ),
    )
    .await?;
    wait_for(
        "the approval drawn in the approved colour, not the accent",
        "(() => { const tag = document.querySelector('[data-testid=reviewed-tag]'); \
         const want = getComputedStyle(document.documentElement).getPropertyValue('--approved').trim(); \
         const probe = document.createElement('span'); probe.style.color = want; document.body.append(probe); \
         const same = getComputedStyle(tag).color === getComputedStyle(probe).color; probe.remove(); return same; })()",
    )
    .await?;
    report("the inbox lists open requests from GitHub, GitLab and Bitbucket");

    choose("[data-testid=filter-review]", "waiting").await?;
    wait_for("four requests not reviewed", &count(rows, 4)).await?;
    choose("[data-testid=filter-author]", "others").await?;
    wait_for("the two requests waiting on me", &count(rows, 2)).await?;
    wait_for("it to be the pull request", &exists(&request("acme/app#7"))).await?;
    choose("[data-testid=filter-review]", "reviewed").await?;
    wait_for("the one I approved", &exists(&request("group/app!2"))).await?;
    choose("[data-testid=filter-author]", "mine").await?;
    wait_for("nothing of mine that I reviewed", &count(rows, 0)).await?;
    choose("[data-testid=filter-review]", "any").await?;
    wait_for("my two requests", &count(rows, 2)).await?;
    choose("[data-testid=filter-author]", "any").await?;
    wait_for("all five again", &count(rows, 5)).await?;
    report("the review-state and author filters narrow the list and combine");

    click(&request("acme/app#7")).await?;
    wait_for(
        "the pull request's title",
        &text_is("[data-testid=request-title]", "Add search"),
    )
    .await?;
    wait_for(
        "its checks",
        &text_is("[data-testid=checks]", "Checks: 1 passed, 1 failed"),
    )
    .await?;
    wait_for(
        "its two threads",
        &count("[data-testid=conversation] [data-testid=thread]", 2),
    )
    .await?;
    wait_for(
        "the description's Markdown rendered",
        &text_is("[data-testid=prose] strong", "search"),
    )
    .await?;
    wait_for("a web link kept", "document.querySelector('[data-testid=prose] a')?.getAttribute('href') === 'https://example.test/docs'").await?;
    wait_for(
        "only that one link",
        &count(
            "[data-testid=conversation] .card:first-child [data-testid=prose] a",
            1,
        ),
    )
    .await?;
    wait_for("raw HTML shown as text, not as an element", "!document.querySelector('[data-testid=prose] img') && document.querySelector('[data-testid=prose]').textContent.includes('<img src=x')").await?;
    if js("return document.title;").await? == Value::String("pwned".to_string()) {
        return Err("HTML from a description ran in the page".to_string());
    }
    report("opening a pull request shows its details, checks and conversation");

    wait_for(
        "an Approve button",
        &text_is("[data-testid=approve]", "Approve"),
    )
    .await?;
    click("[data-testid=approve]").await?;
    wait_for(
        "the approval to show",
        &text_is("[data-testid=approve]", "Revoke my approval"),
    )
    .await?;
    wait_for(
        "my name among the approvers",
        &text_is("[data-testid=approvers]", "Approved by me"),
    )
    .await?;
    wait_for(
        "the list to mark it reviewed",
        &exists(&format!(
            "{} [data-testid=reviewed-tag]",
            request("acme/app#7")
        )),
    )
    .await?;
    click("[data-testid=approve]").await?;
    wait_for(
        "the approval revoked",
        &text_is("[data-testid=approve]", "Approve"),
    )
    .await?;
    wait_for(
        "no approvers",
        &text_is("[data-testid=approvers]", "No approvals yet"),
    )
    .await?;
    report("approve and revoke on GitHub update the request and the list");

    fill("[data-testid=comment-box]", "Looks good to me.").await?;
    click("[data-testid=comment-send]").await?;
    wait_for(
        "the new comment in the conversation",
        &count("[data-testid=conversation] [data-testid=thread]", 3),
    )
    .await?;
    wait_for(
        "the comment box cleared",
        "document.querySelector('[data-testid=comment-box]').value === ''",
    )
    .await?;
    wait_for(
        "the comment's text",
        &text_has("[data-testid=conversation]", "Looks good to me."),
    )
    .await?;
    report("a comment on the request is posted and appears");

    fill("[data-testid=comment-box]", "refuse this").await?;
    click("[data-testid=comment-send]").await?;
    wait_for(
        "the refusal explained in plain words",
        &text_is(
            "[data-testid=review-notice] .notice",
            "Problem: The comment was not added. Body is too long.",
        ),
    )
    .await?;
    wait_for(
        "the text kept for another try",
        "document.querySelector('[data-testid=comment-box]').value === 'refuse this'",
    )
    .await?;
    fill("[data-testid=comment-box]", "").await?;
    report("a refused comment says what failed and why, and keeps the text");

    fill("[data-testid=comment-box]", "Please rename this first.").await?;
    click("[data-testid=comment-changes]").await?;
    wait_for(
        "the review sent",
        &text_has("[data-testid=review-notice]", "Changes requested."),
    )
    .await?;
    wait_for(
        "the request to say who asked for changes",
        &text_is("[data-testid=changes-requested]", "Changes requested by me"),
    )
    .await?;
    wait_for(
        "the review's text in the conversation",
        &text_has("[data-testid=conversation]", "Please rename this first."),
    )
    .await?;
    report("a review asking for changes is sent from the comment box on GitHub");

    click("[data-testid=pane-files]").await?;
    wait_for("the request's diff", &exists(".diff-window .row.added")).await?;
    wait_for(
        "a mark on the commented line",
        &text_is(".diff-window .row.added [data-testid=thread-mark]", "1"),
    )
    .await?;
    click(".diff-window .row.added").await?;
    wait_for(
        "the line named in the panel",
        &text_is("[data-testid=line-place]", "src/a.rs:2"),
    )
    .await?;
    wait_for("the line's thread in the panel", &count(panel_threads, 1)).await?;
    fill("[data-testid=reply-box]", "Renamed.").await?;
    click("[data-testid=reply-send]").await?;
    wait_for(
        "the reply in the thread",
        &text_has(panel_threads, "Renamed."),
    )
    .await?;
    wait_for(
        "the mark to count the reply",
        &text_is(".diff-window .row.added [data-testid=thread-mark]", "2"),
    )
    .await?;
    fill("[data-testid=line-comment-box]", "One more thought.").await?;
    click("[data-testid=line-comment-send]").await?;
    wait_for("a second thread on the line", &count(panel_threads, 2)).await?;
    wait_for(
        "the mark to count it",
        &text_is(".diff-window .row.added [data-testid=thread-mark]", "3"),
    )
    .await?;
    let toggle = "[data-testid=line-panel] [data-testid=resolve-thread]";
    wait_for(
        "a resolve button on the thread GitHub can resolve",
        &text_is(toggle, "Resolve thread"),
    )
    .await?;
    wait_for("and none on the thread it did not list", &count(toggle, 1)).await?;
    click(toggle).await?;
    wait_for(
        "the thread marked resolved",
        &exists("[data-testid=line-panel] [data-testid=resolved-tag]"),
    )
    .await?;
    wait_for(
        "the button now reopens it",
        &text_is(toggle, "Reopen thread"),
    )
    .await?;
    click(toggle).await?;
    wait_for("the thread reopened", &text_is(toggle, "Resolve thread")).await?;
    report("line comments show on their line; replying, commenting and resolving a thread work");

    let viewed_file = || {
        std::env::var_os("MERGELINE_CONFIG_DIR")
            .and_then(|dir| std::fs::read_to_string(Path::new(&dir).join("viewed.json")).ok())
            .unwrap_or_default()
    };
    let viewed_count = |text: &str| text_is("[data-testid=viewed-count]", text);
    wait_for("nothing viewed yet", &viewed_count("0 / 1 files viewed")).await?;
    click("[data-testid=viewed-box]").await?;
    wait_for(
        "the file counted as viewed",
        &viewed_count("1 / 1 files viewed"),
    )
    .await?;
    wait_for(
        "the mark on the file's header",
        &exists(".diff-window [data-testid=viewed-tag]"),
    )
    .await?;
    wait_until("the mark saved", || viewed_file().contains("src/a.rs")).await?;
    press("#diff-scroll", "v").await?;
    wait_for("v to clear the mark", &viewed_count("0 / 1 files viewed")).await?;
    press("#diff-scroll", "v").await?;
    wait_for("v to set it again", &viewed_count("1 / 1 files viewed")).await?;
    report("a file can be marked viewed by its box or the v key, and the mark is saved");

    let earlier = "1".repeat(40);
    wait_for(
        "an earlier point to compare with",
        &count("[data-testid=showing] option", 2),
    )
    .await?;
    choose("[data-testid=showing]", &earlier).await?;
    wait_for(
        "the smaller diff since that commit",
        &text_has(".diff-window .row.removed .code", "search(\"x\")"),
    )
    .await?;
    wait_for(
        "comments set aside while comparing",
        &format!("!{}", exists("[data-testid=line-panel]")),
    )
    .await?;
    wait_for(
        "the reason shown",
        &text_has(
            "[data-testid=viewed-count]",
            "Comparing with an earlier version",
        ),
    )
    .await?;
    choose("[data-testid=showing]", "").await?;
    wait_for(
        "all changes again, with their comments",
        &exists(".diff-window [data-testid=thread-mark]"),
    )
    .await?;
    wait_for("the viewed mark kept", &viewed_count("1 / 1 files viewed")).await?;
    report("the diff can be narrowed to what changed since an earlier commit, and back");

    click(&request("group/app!2")).await?;
    wait_for(
        "the merge request's title",
        &text_is("[data-testid=request-title]", "Fix the log line"),
    )
    .await?;
    wait_for(
        "its standing approval",
        &text_is("[data-testid=approve]", "Revoke my approval"),
    )
    .await?;
    click("[data-testid=approve]").await?;
    wait_for(
        "the approval revoked",
        &text_is("[data-testid=approve]", "Approve"),
    )
    .await?;
    wait_for(
        "the list to drop the mark",
        &format!(
            "!{}",
            exists(&format!(
                "{} [data-testid=reviewed-tag]",
                request("group/app!2")
            ))
        ),
    )
    .await?;
    click("[data-testid=approve]").await?;
    wait_for(
        "approved again",
        &text_is("[data-testid=approve]", "Revoke my approval"),
    )
    .await?;
    report("approve and revoke on GitLab update the request and the list");

    wait_for(
        "the merge request's diff",
        &exists(".diff-window .row.removed"),
    )
    .await?;
    click(".diff-window .row.removed").await?;
    wait_for(
        "the removed line named, on the old side",
        &text_is("[data-testid=line-place]", "main.go:2 (old side)"),
    )
    .await?;
    fill("[data-testid=line-comment-box]", "Why drop this?").await?;
    click("[data-testid=line-comment-send]").await?;
    wait_for("the thread on the removed line", &count(panel_threads, 1)).await?;
    wait_for(
        "its mark",
        &text_is(".diff-window .row.removed [data-testid=thread-mark]", "1"),
    )
    .await?;
    let toggle = "[data-testid=line-panel] [data-testid=resolve-thread]";
    click(toggle).await?;
    wait_for(
        "the merge request's thread marked resolved",
        &exists("[data-testid=line-panel] [data-testid=resolved-tag]"),
    )
    .await?;
    click(toggle).await?;
    wait_for(
        "and reopened",
        &format!(
            "!{}",
            exists("[data-testid=line-panel] [data-testid=resolved-tag]")
        ),
    )
    .await?;
    click("[data-testid=pane-conversation]").await?;
    wait_for(
        "the merge request's comment box",
        &exists("[data-testid=comment-send]"),
    )
    .await?;
    if js("return !!document.querySelector('[data-testid=comment-changes]');").await?
        == Value::Bool(true)
    {
        return Err("Request changes is offered on GitLab, where it is not supported".to_string());
    }
    click("[data-testid=pane-files]").await?;
    wait_for("the diff again", &exists(".diff-window .row.removed")).await?;
    report(
        "a comment on a removed line lands on the old side of a merge request, and its thread resolves",
    );

    let old_head = "d".repeat(40);
    wait_for(
        "the merge request's stored version",
        &text_has("[data-testid=showing]", "Version 1"),
    )
    .await?;
    choose("[data-testid=showing]", &old_head).await?;
    wait_for(
        "what changed since that push",
        &text_has(".diff-window .row.removed .code", "newer log"),
    )
    .await?;
    choose("[data-testid=showing]", "").await?;
    wait_for(
        "the whole merge request again",
        &text_has(".diff-window .row.removed .code", "old log"),
    )
    .await?;
    report("a merge request can be compared with a version GitLab stored at an earlier push");

    click(&request("team/mobile#3")).await?;
    click("[data-testid=pane-conversation]").await?;
    wait_for(
        "the Bitbucket pull request's title",
        &text_is("[data-testid=request-title]", "Dark mode"),
    )
    .await?;
    wait_for(
        "its checks, pending ones running",
        &text_is("[data-testid=checks]", "Checks: 1 passed, 1 running"),
    )
    .await?;
    wait_for(
        "its two threads",
        &count("[data-testid=conversation] [data-testid=thread]", 2),
    )
    .await?;
    click("[data-testid=approve]").await?;
    wait_for(
        "the approval shown",
        &text_is("[data-testid=approve]", "Revoke my approval"),
    )
    .await?;
    click("[data-testid=approve]").await?;
    wait_for(
        "the approval revoked",
        &text_is("[data-testid=approve]", "Approve"),
    )
    .await?;
    report("approve and revoke on Bitbucket update the request");

    fill("[data-testid=comment-box]", "Please fix the palette first.").await?;
    click("[data-testid=comment-changes]").await?;
    wait_for(
        "the review sent",
        &text_has("[data-testid=review-notice]", "Changes requested."),
    )
    .await?;
    wait_for(
        "the request to say who asked",
        &text_is("[data-testid=changes-requested]", "Changes requested by me"),
    )
    .await?;
    wait_for(
        "the review's words in the conversation",
        &text_has(
            "[data-testid=conversation]",
            "Please fix the palette first.",
        ),
    )
    .await?;
    report("a review asking for changes is sent from the comment box on Bitbucket");

    click("[data-testid=pane-files]").await?;
    wait_for(
        "the Bitbucket pull request's diff",
        &exists(".diff-window .row.added"),
    )
    .await?;
    wait_for(
        "a mark on the commented line",
        &text_is(".diff-window .row.added [data-testid=thread-mark]", "1"),
    )
    .await?;
    click(".diff-window .row.added").await?;
    wait_for(
        "the line named in the panel",
        &text_is("[data-testid=line-place]", "src/style.rs:2"),
    )
    .await?;
    fill("[data-testid=reply-box]", "Will do.").await?;
    click("[data-testid=reply-send]").await?;
    wait_for(
        "the reply in the thread",
        &text_has(panel_threads, "Will do."),
    )
    .await?;
    let toggle = "[data-testid=line-panel] [data-testid=resolve-thread]";
    click(toggle).await?;
    wait_for(
        "the thread marked resolved",
        &exists("[data-testid=line-panel] [data-testid=resolved-tag]"),
    )
    .await?;
    click(toggle).await?;
    wait_for("the thread reopened", &text_is(toggle, "Resolve thread")).await?;
    report("line comments on Bitbucket reply and resolve like the other forges");

    let first_push = "d".repeat(12);
    wait_for(
        "an earlier commit to compare with",
        &count("[data-testid=showing] option", 2),
    )
    .await?;
    choose("[data-testid=showing]", &first_push).await?;
    wait_for(
        "what changed since that commit",
        &text_has(".diff-window .row.removed .code", "dark = false"),
    )
    .await?;
    choose("[data-testid=showing]", "").await?;
    wait_for(
        "the whole pull request again",
        &exists(".diff-window .row.added"),
    )
    .await?;
    report("a Bitbucket pull request can be compared with an earlier commit");

    click("[data-testid=rail-repo]").await?;
    wait_for(
        "the repository screen",
        &exists("[data-testid=branch-button]"),
    )
    .await?;
    js("window.dispatchEvent(new KeyboardEvent('keydown', { key: '3', metaKey: true })); return true;").await?;
    wait_for(
        "Cmd+3 to reopen the reviews",
        &exists("[data-testid=inbox]"),
    )
    .await?;
    wait_for(
        "the open request kept",
        &text_is("[data-testid=request-title]", "Dark mode"),
    )
    .await?;
    report("Back returns to the repository; Cmd+3 reopens the reviews where they were");

    let noted = || {
        std::env::var_os("MERGELINE_CONFIG_DIR")
            .and_then(|dir| std::fs::read_to_string(Path::new(&dir).join("notified.json")).ok())
            .unwrap_or_default()
    };
    click("[data-testid=rail-repo]").await?;
    wait_until("the first look to take note of what is waiting", || {
        noted().contains("github.com/acme/app#7")
    })
    .await?;
    if notified().contains("Review requested") {
        return Err("a request that was already waiting was announced".to_string());
    }
    let trigger =
        std::env::var_os("MERGELINE_E2E_TRIGGER").ok_or("MERGELINE_E2E_TRIGGER is not set")?;
    std::fs::write(trigger, "").map_err(|e| e.to_string())?;
    wait_until("a notification for the new request", || {
        notified().contains("Review requested\tacme/app#11 · cy\tNeeds your eyes")
    })
    .await?;
    wait_for(
        "a count on the Reviews button",
        &text_is("[data-testid=review-badge]", "1"),
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    if notified().matches("Needs your eyes").count() != 1 {
        return Err("the same request was announced more than once".to_string());
    }
    click("[data-testid=open-reviews]").await?;
    wait_for(
        "the new request in the inbox",
        &exists(&request("acme/app#11")),
    )
    .await?;
    click("[data-testid=rail-repo]").await?;
    wait_for(
        "the count cleared once Reviews was opened",
        &format!("!{}", exists("[data-testid=review-badge]")),
    )
    .await?;
    report(
        "a new request naming me as reviewer is announced once and counted on the Reviews button",
    );
    Ok(())
}

/// Runs the check against the repository that is open, prints one line per
/// step, and exits with 0 only if every step passed.
pub async fn run(state: AppState) {
    let Some(repo) = state
        .repo
        .peek()
        .as_ref()
        .map(|repo| repo.root().to_path_buf())
    else {
        println!("FAILED - no repository is open");
        std::process::exit(1);
    };
    let mut passed = 0;
    let outcome = steps(repo, &mut |what| {
        passed += 1;
        println!("ok {passed} - {what}");
    })
    .await;
    match outcome {
        Ok(()) => {
            println!("all {passed} steps passed");
            std::process::exit(0);
        }
        Err(why) => {
            println!("FAILED at step {} - {why}", passed + 1);
            std::process::exit(1);
        }
    }
}

/// A read-only look at the Reviews screen with the machine's real sign-ins:
/// opens it, waits for the inbox, and prints the accounts and the requests
/// the page shows. Run with `MERGELINE_PROBE=reviews`. Posts nothing.
pub async fn probe_reviews() {
    let shown = async {
        click("[data-testid=open-reviews]").await?;
        for _ in 0..600 {
            let done = js("return !!document.querySelector('[data-testid=account]') \
                && document.querySelector('[data-testid=review-refresh]').textContent.trim() === 'Refresh';")
            .await?;
            if done == Value::Bool(true) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        js("return { \
            accounts: [...document.querySelectorAll('[data-testid=account]')].map((el) => el.textContent.trim()), \
            requests: [...document.querySelectorAll('[data-testid=request-row]')].map((el) => el.dataset.id + ' | ' + el.querySelector('.request-tags').textContent.trim()), \
            notice: document.querySelector('[data-testid=review-notice]').textContent.trim(), \
        };")
        .await
    }
    .await;
    match shown {
        Ok(value) => println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        ),
        Err(why) => println!("probe failed: {why}"),
    }
    std::process::exit(0);
}

/// Opens Settings and prints each account row's state and the button it
/// offers. Run with `MERGELINE_PROBE=accounts`; changes nothing.
pub async fn probe_accounts() {
    let shown = async {
        click("[data-testid=open-settings]").await?;
        click("[data-testid=settings-nav-accounts]").await?;
        wait_for(
            "every account to be checked",
            "[...document.querySelectorAll('[data-testid=account-row]')].length === 3 \
             && [...document.querySelectorAll('[data-testid=account-row]')].every((row) => row.dataset.state !== 'unknown')",
        )
        .await?;
        js("return [...document.querySelectorAll('[data-testid=account-row]')].map((row) => \
            `${row.dataset.kind}: ${row.dataset.state} | ${row.querySelector('button')?.textContent.trim() ?? 'no button'}`);")
        .await
    }
    .await;
    match shown {
        Ok(Value::Array(rows)) => rows
            .iter()
            .for_each(|row| println!("{}", row.as_str().unwrap_or_default())),
        Ok(other) => println!("{other}"),
        Err(why) => println!("probe failed: {why}"),
    }
    std::process::exit(0);
}
