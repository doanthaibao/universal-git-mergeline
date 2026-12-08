# Mergeline

A native Git client written in Rust: local Git work and merge/pull request
review in one window. macOS first; Windows and Linux follow.

Status: planning. No application code yet. See [docs/PLAN.md](docs/PLAN.md).

## What it will do first (v0.1)

- Open a repository, see what changed, stage by file or hunk, commit.
- Branches, history, fetch, pull and push.
- A review inbox across repositories for GitHub and GitLab, filtered by review
  state and by author.
- Review a merge/pull request in the app: read the diff, comment, approve.

## Stack

- Rust for everything: Git, forge access and the interface.
- Interface: [GPUI](https://gpui.rs) with [GPUI Kit](https://gpui-kit.com).
- Git: the system `git` binary, driven through a typed command layer.
