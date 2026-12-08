# Mergeline

A native Git client written in Rust: local Git work and merge/pull request
review in one window. macOS first; Windows and Linux follow.

Status: early. Milestones 0 to 3 are done: local Git work is usable. The
review inbox for GitHub and GitLab is next. See [docs/PLAN.md](docs/PLAN.md).

## Run it

```sh
cargo run --release -p mergeline-app            # opens the last repository
cargo run --release -p mergeline-app -- ~/code/project
```

## What works today

- Open a repository; recent ones are remembered.
- See staged and unstaged files, with a syntax-highlighted diff of each.
- Stage, unstage and discard by file or by single hunk. Anything that cannot
  be undone asks first.
- Commit, or amend the last commit.
- Switch, create and delete branches.
- Browse history and see what each commit changed.
- Fetch, pull and push, with Git's progress and its own words when it fails.

## Keys

| Where | Key | Does |
|---|---|---|
| Anywhere | ⌘O | Open a repository |
| | ⌘R | Re-read the repository |
| | ⌘1 / ⌘2 | Changes / History |
| | ⌘B | Branch menu |
| File list | ↑ ↓ | Select a file |
| | Enter | Stage or unstage it |
| | Delete | Discard its changes (asks first) |
| Commit message | ⌘↩ | Commit |
| Diff | ↑ ↓, j k, Page Up/Down | Move by line or page |
| | n / p | Next or previous file |
| | s | Stage or unstage the hunk under the cursor |
| | d | Discard that hunk (asks first) |
| Branch menu | ↑ ↓, Enter | Pick a branch; a new name creates one |

## Limits to know about

- Single hunks can be staged only in modified text files. New, deleted and
  binary files are staged whole.
- The app re-reads the repository when its window gets focus and after each
  action. It does not watch files while in the background.
- Conflicted files are listed, but there is no conflict resolution view.
- Git is never given a terminal, so it cannot ask for a password or
  passphrase. Remotes need a credential helper or an SSH agent.
- Built and run on macOS only so far.

## Checks

```sh
cargo test --workspace     # unit tests, and Git tests against temporary repositories
./scripts/e2e.sh           # drives the real window against a throwaway repository
```

## Where it is going (v0.1)

- Open a repository, see what changed, stage by file or hunk, commit.
- Branches, history, fetch, pull and push.
- A review inbox across repositories for GitHub and GitLab, filtered by review
  state and by author.
- Review a merge/pull request in the app: read the diff, comment, approve.

## Stack

- Rust for everything: Git, forge access and the interface.
- Interface: [Dioxus](https://dioxuslabs.com) on desktop. Components are written in
  Rust and rendered as HTML and CSS in the system webview.
- Git: the system `git` binary, driven through a typed command layer.
