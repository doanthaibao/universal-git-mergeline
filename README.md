# Mergeline

A native Git client written in Rust: local Git work and merge/pull request
review in one window. macOS first; Windows and Linux follow.

Status: early. Milestone 0 is done: a window that renders a large,
syntax-highlighted diff. See [docs/PLAN.md](docs/PLAN.md).

## Run it

```sh
cargo run --release -p mergeline-app
```

It opens a generated 12,000-line diff. To view a real one:

```sh
git diff > /tmp/change.diff
MERGELINE_DIFF_FILE=/tmp/change.diff cargo run --release -p mergeline-app
```

Keys in the diff: arrows or `j`/`k` move by line, Page Up/Down by page,
`n`/`p` to the next or previous file.

## What it will do first (v0.1)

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
