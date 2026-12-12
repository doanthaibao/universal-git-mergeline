# Universal Git Desktop

A native Git client written in Rust: local Git work and merge/pull request
review on GitHub, GitLab and Bitbucket in one window. macOS first; Windows
and Linux follow.

[![ci](https://github.com/doanthaibao/universal-git-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/doanthaibao/universal-git-desktop/actions/workflows/ci.yml)

![Staging changes in the dark theme](docs/screenshots/changes.png)

Status: version 0.4, macOS. See [docs/PLAN.md](docs/PLAN.md) for what comes
next. Licensed under the [MIT License](LICENSE).

## Get the app

Download the `.dmg` from the
[latest release](https://github.com/doanthaibao/universal-git-desktop/releases/latest),
open it, and drag the app to Applications. The app is ad-hoc signed and not
notarised, so the first time you start it, right-click the app and choose
Open.

Or build it yourself:

```sh
scripts/bundle.sh --universal
open "target/bundle/Universal Git Desktop.app"
```

This builds the app and a `.dmg` for Apple silicon and Intel.

To run it without packaging:

```sh
cargo run --release -p mergeline-app            # opens the last repository
cargo run --release -p mergeline-app -- ~/code/project
```

## What works today

![Home in the light theme](docs/screenshots/home.png)

- Get around from the icon rail on the left: Home with your recent
  repositories, the open repository, your reviews, then Help, Settings and
  your account at the bottom.
- Open a repository; recent ones are remembered.
- Clone from a server without leaving Home: search the repositories you own
  or belong to on GitHub, GitLab and Bitbucket, pick one and it is copied
  to your Mac and opened. The sign-in is never written into the clone.
- See staged and unstaged files, with a syntax-highlighted diff of each.
- Stage, unstage and discard by file or by single hunk. Anything that cannot
  be undone asks first.
- Commit, or amend the last commit.
- Switch, create and delete branches.
- Browse history and see what each commit changed.
- Fetch, pull and push, with Git's progress and its own words when it fails.
- Open the repository in your editor or terminal app, chosen in Settings.

![The review inbox in the dark theme](docs/screenshots/reviews.png)

- Reviews: one list of the open pull and merge requests that involve you on
  GitHub, GitLab and Bitbucket, filtered by review state and by author.
- A notification when a new request names you as reviewer; the count shows
  on the rail until you look.
- Open a request to read its description, commits, checks and conversation —
  formatted, not raw Markdown — and its diff, without cloning the
  repository.
- Comment on a request or on a line of its diff, reply in a thread, resolve
  a thread, approve, take an approval back, and (on GitHub and Bitbucket)
  ask for changes.
- Narrow a request's diff to what changed since an earlier point: a stored
  version on GitLab (one per push), an earlier commit on GitHub and
  Bitbucket.
- Mark files of a request as viewed. A file whose diff changes afterwards
  shows as unviewed again. The marks are kept on this Mac only.

![Settings in the light theme](docs/screenshots/settings.png)

- Settings (⌘,) is a full page with a search box: appearance and text size,
  notifications, syntax and tab width, your editor and terminal, accounts,
  updates and more.
- Light and dark themes, following the system or chosen in Settings.
- Checks for a newer version when it starts, shows what changed and
  downloads it. Can be turned off.
- A user guide in the app (Help, or ⌘/) and in
  [docs/GUIDE.md](docs/GUIDE.md).

## Signing in

GitHub and GitLab use the sign-in that each forge's own tool already holds,
so there is nothing to set up in the app:

```sh
gh auth login      # GitHub
glab auth login    # GitLab
```

`GITHUB_TOKEN` and `GITLAB_TOKEN` work too. Bitbucket has no such tool:
paste an API token under Settings > Accounts ("Make a token" opens the token
page; the token needs read access to user data, workspaces and repositories,
and read and write access to pull requests). Pasted tokens are kept in the
Mac's credential store, and pasting works for GitHub and GitLab too.

For a company's own GitLab or a GitHub Enterprise server, add its address
under Settings > Accounts, then press "Sign in…" on its row.

## Keys

| Where | Key | Does |
|---|---|---|
| Anywhere | ⌘O | Open a repository |
| | ⌘R | Re-read the repository, or the review inbox |
| | ⌘1 / ⌘2 | Changes / History |
| | ⌘3 | Reviews |
| | ⌘B | Branch menu |
| | ⇧⌘E / ⇧⌘T | Open in your editor / terminal |
| | ⌘, | Settings |
| | ⌘/ | User guide |
| | Esc | Close a dialog or menu; leave Reviews |
| File list | ↑ ↓ | Select a file |
| | Enter | Stage or unstage it |
| | Delete | Discard its changes (asks first) |
| Commit message | ⌘↩ | Commit |
| Diff | ↑ ↓, j k, Page Up/Down | Move by line or page |
| | n / p | Next or previous file |
| | s | Stage or unstage the hunk under the cursor |
| | d | Discard that hunk (asks first) |
| Branch menu | ↑ ↓, Enter | Pick a branch; a new name creates one |
| History, Reviews | ↑ ↓ | Select a commit or a request |
| Request diff | c | Comment on the line under the cursor |
| | v | Mark the file under the cursor as viewed, or clear the mark |
| Comment box | ⌘↩ | Send |

## Limits to know about

- Single hunks can be staged only in modified text files. New, deleted and
  binary files are staged whole.
- The app re-reads the repository when its window gets focus and after each
  action. It does not watch files while in the background.
- Conflicted files are listed, but there is no conflict resolution view.
- Git is never given a terminal, so it cannot ask for a password or
  passphrase. Remotes need a credential helper or an SSH agent.
- Images in descriptions and comments are not loaded; each is shown as a
  link. Loading one would tell its server who is reading.
- Asking for changes works on GitHub and Bitbucket; GitLab's API has no
  such review. Editing and deleting comments, and merging, are done on the
  forge.
- While a diff is compared with an earlier version, comments and viewed
  marks are set aside; they belong to the request's whole diff. The
  comparison always runs to the request's current head.
- GitHub has no "unapprove": taking an approval back dismisses it, which
  GitHub allows only with write access to the repository.
- Notifications arrive only while the app is running, and macOS lists them
  under Script Editor rather than the app's name.
- The account button's "sync settings" row is a promise, not yet a feature.
- The inbox reads up to 100 requests per GitHub search and 1,000 per GitLab
  list. On Bitbucket, reviewer requests are found by scanning each
  repository in your workspaces, which is slower the more you have.
- Built and run on macOS only so far.

## Checks

```sh
cargo test --workspace     # unit tests, and Git tests against temporary repositories
scripts/check_contrast.py  # both themes' text colours meet WCAG AA on their backgrounds
./scripts/e2e.sh           # drives the real window against a throwaway repository
                           # and a stand-in forge; posts nothing real

# Read-only check against your real accounts:
cargo test -p mergeline-forge --test live -- --ignored --nocapture
```

## Where it is going

- A signed and notarised build, and updates that install themselves.
- Native notifications under the app's own name.
- Windows, then Linux.

[docs/PLAN.md](docs/PLAN.md) has the reasoning and the detail.

## Stack

- Rust for everything: Git, forge access and the interface.
- Interface: [Dioxus](https://dioxuslabs.com) on desktop. Components are written in
  Rust and rendered as HTML and CSS in the system webview.
- Git: the system `git` binary, driven through a typed command layer.
- Icons: [Tabler Icons](https://tabler.io/icons) (MIT); see
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
