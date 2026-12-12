//! Runs `git` and turns its output into Mergeline's domain types.

mod clone;
mod command;
pub mod config;
pub mod diff;
mod history;
mod remote;
mod repo;
mod stage;
mod status;

pub use clone::clone_repository;
pub use command::{GitError, GitResult};
pub use repo::{DiffSide, Repo};
pub use stage::supports_hunk_actions;
