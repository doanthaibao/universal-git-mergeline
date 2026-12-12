//! The application's state and every action that changes it. Components read
//! the signals here and call these methods; none of them runs Git itself.

use std::fmt::Display;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use dioxus::prelude::*;
use mergeline_core::diff::{DiffFile, Hunk};
use mergeline_core::repo::{Branch, Commit, Status, StatusEntry};
use mergeline_forge::updates::{Release, is_newer};
use mergeline_git::{DiffSide, GitResult, Repo};
use mergeline_view::rows::{self, DiffModel, Highlight};

use crate::platform;

/// Commits loaded per page of history.
const HISTORY_PAGE: usize = 200;
/// Diffs longer than this are shown plain first, then highlighted.
const PLAIN_FIRST_LINES: usize = 1500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Changes,
    History,
}

/// The file whose diff is shown on the Changes tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub path: String,
    pub side: DiffSide,
}

/// A diff ready to draw, with the parsed files its hunk actions work from.
#[derive(Clone)]
pub struct LoadedDiff {
    pub files: Arc<Vec<DiffFile>>,
    pub model: Rc<DiffModel>,
}

impl PartialEq for LoadedDiff {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.model, &other.model)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub error: bool,
    pub text: String,
}

/// Something that cannot be undone, waiting for the user's yes or no.
#[derive(Clone, PartialEq)]
pub enum Pending {
    DiscardFile(StatusEntry),
    DiscardHunk(Box<(DiffFile, Hunk)>),
    ForceDeleteBranch(String),
}

#[derive(Clone, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    pub action_label: &'static str,
    pub pending: Pending,
}

/// What is known about a newer version of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    NotChecked,
    Checking,
    UpToDate,
    Available(Release),
    Failed(String),
}

/// What a hunk button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkOp {
    Stage,
    Unstage,
    Discard,
}

impl HunkOp {
    pub fn label(self) -> &'static str {
        match self {
            HunkOp::Stage => "Stage hunk",
            HunkOp::Unstage => "Unstage hunk",
            HunkOp::Discard => "Discard hunk",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteOp {
    Fetch,
    Pull,
    Push,
}

impl RemoteOp {
    fn doing(self) -> &'static str {
        match self {
            RemoteOp::Fetch => "Fetching",
            RemoteOp::Pull => "Pulling",
            RemoteOp::Push => "Pushing",
        }
    }

    fn done(self) -> &'static str {
        match self {
            RemoteOp::Fetch => "Fetched.",
            RemoteOp::Pull => "Pulled.",
            RemoteOp::Push => "Pushed.",
        }
    }
}

/// Runs `work` on a background thread so the interface stays responsive.
pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .expect("background task panicked")
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub repo: Signal<Option<Repo>>,
    pub recent: Signal<Vec<PathBuf>>,
    pub status: Signal<Status>,
    pub tab: Signal<Tab>,
    pub selected: Signal<Option<Selected>>,
    pub diff: Signal<Option<LoadedDiff>>,
    diff_generation: Signal<u64>,
    pub message: Signal<String>,
    pub amend: Signal<bool>,
    pub notice: Signal<Option<Notice>>,
    /// The remote operation in progress and its latest progress line.
    pub busy: Signal<Option<String>>,
    pub confirm: Signal<Option<Confirm>>,
    pub branch_menu: Signal<bool>,
    pub settings_open: Signal<bool>,
    /// The Settings page that is showing.
    pub section: Signal<crate::settings::Section>,
    pub launch: Signal<platform::Launch>,
    pub prefs: Signal<platform::Prefs>,
    pub guide_open: Signal<bool>,
    /// Home is showing although a repository is open.
    pub home_open: Signal<bool>,
    /// The account menu, opened from the avatar, is showing.
    pub account_menu: Signal<bool>,
    /// The guide section that is showing, by position.
    pub guide_section: Signal<usize>,
    pub theme: Signal<platform::Theme>,
    pub check_updates: Signal<bool>,
    pub update: Signal<UpdateStatus>,
    pub branches: Signal<Vec<Branch>>,
    pub commits: Signal<Vec<Commit>>,
    /// Every commit has been loaded; there is no further page.
    pub commits_complete: Signal<bool>,
    pub selected_commit: Signal<Option<String>>,
    pub commit_message: Signal<String>,
    pub commit_diff: Signal<Option<LoadedDiff>>,
    commit_generation: Signal<u64>,
}

impl AppState {
    /// Creates the signals. Call once, from the root component.
    pub fn new() -> Self {
        Self {
            repo: Signal::new(None),
            recent: Signal::new(platform::load_recent()),
            status: Signal::new(Status::default()),
            tab: Signal::new(Tab::Changes),
            selected: Signal::new(None),
            diff: Signal::new(None),
            diff_generation: Signal::new(0),
            message: Signal::new(String::new()),
            amend: Signal::new(false),
            notice: Signal::new(None),
            busy: Signal::new(None),
            confirm: Signal::new(None),
            branch_menu: Signal::new(false),
            settings_open: Signal::new(false),
            section: Signal::new(crate::settings::Section::General),
            launch: Signal::new(platform::load_settings().launch),
            prefs: Signal::new(platform::load_settings().prefs),
            guide_open: Signal::new(false),
            home_open: Signal::new(false),
            account_menu: Signal::new(false),
            guide_section: Signal::new(0),
            theme: Signal::new(platform::load_settings().theme),
            check_updates: Signal::new(platform::load_settings().check_updates),
            update: Signal::new(UpdateStatus::NotChecked),
            branches: Signal::new(Vec::new()),
            commits: Signal::new(Vec::new()),
            commits_complete: Signal::new(false),
            selected_commit: Signal::new(None),
            commit_message: Signal::new(String::new()),
            commit_diff: Signal::new(None),
            commit_generation: Signal::new(0),
        }
    }

    fn current_repo(&self) -> Option<Repo> {
        self.repo.peek().clone()
    }

    pub(crate) fn fail(&mut self, err: impl Display) {
        self.notice.set(Some(Notice {
            error: true,
            text: err.to_string(),
        }));
    }

    fn say(&mut self, text: impl Into<String>) {
        self.notice.set(Some(Notice {
            error: false,
            text: text.into(),
        }));
    }

    fn save_settings(&self) {
        platform::save_settings(platform::Settings {
            theme: *self.theme.peek(),
            check_updates: *self.check_updates.peek(),
            launch: *self.launch.peek(),
            prefs: *self.prefs.peek(),
        });
    }

    /// Changes how text and code are shown, now and at the next launch.
    pub fn set_prefs(mut self, prefs: platform::Prefs) {
        let before = *self.prefs.peek();
        let prefs = prefs.checked();
        self.prefs.set(prefs);
        platform::set_prefs(prefs);
        self.save_settings();
        document::eval(&prefs.script());
        // These two change what a diff contains, not only how it looks.
        if (before.highlight, before.hide_whitespace) != (prefs.highlight, prefs.hide_whitespace) {
            dioxus::core::spawn_forever(async move {
                self.refresh().await;
                if let Some(oid) = self.selected_commit.peek().clone() {
                    self.select_commit(oid).await;
                }
            });
        }
    }

    /// Opens the repository, or one file of it, in the chosen editor.
    pub fn open_in_editor(mut self, file: Option<String>) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        let Some(app) = platform::chosen_app(platform::EDITORS, self.prefs.peek().editor) else {
            return self.fail(
                "No editor was found. Install one, or choose it in Settings > External editor.",
            );
        };
        let path = match file {
            Some(file) => repo.root().join(file),
            None => repo.root().to_path_buf(),
        };
        if let Err(why) = platform::open_in_app(app, &path) {
            self.fail(why);
        }
    }

    /// Opens the repository's folder in the chosen terminal app.
    pub fn open_in_terminal(mut self) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        let Some(app) = platform::chosen_app(platform::TERMINALS, self.prefs.peek().terminal)
        else {
            return self.fail("No terminal app was found.");
        };
        if let Err(why) = platform::open_in_app(app, repo.root()) {
            self.fail(why);
        }
    }

    /// Opens Settings at one of its pages.
    pub fn open_settings(mut self, section: crate::settings::Section) {
        self.section.set(section);
        self.guide_open.set(false);
        self.settings_open.set(true);
    }

    /// Chooses what the app shows when it starts.
    pub fn set_launch(mut self, launch: platform::Launch) {
        self.launch.set(launch);
        self.save_settings();
    }

    /// Forgets the recent repositories.
    pub fn clear_recent(mut self) {
        platform::clear_recent();
        self.recent.set(Vec::new());
    }

    /// Turns the check for updates at launch on or off.
    pub fn set_check_updates(mut self, on: bool) {
        self.check_updates.set(on);
        self.save_settings();
    }

    /// Asks GitHub whether a newer version has been released.
    pub async fn check_for_update(mut self) {
        if *self.update.peek() == UpdateStatus::Checking {
            return;
        }
        self.update.set(UpdateStatus::Checking);
        let found = blocking(mergeline_forge::updates::latest_release).await;
        self.update.set(match found {
            Ok(release) if is_newer(&release.version, env!("CARGO_PKG_VERSION")) => {
                UpdateStatus::Available(release)
            }
            Ok(_) => UpdateStatus::UpToDate,
            Err(why) => UpdateStatus::Failed(why),
        });
    }

    /// Changes the theme now and remembers it for the next launch.
    pub fn set_theme(mut self, theme: platform::Theme) {
        self.theme.set(theme);
        self.save_settings();
        let script = match theme.attribute() {
            "" => "delete document.documentElement.dataset.theme;".to_string(),
            name => format!("document.documentElement.dataset.theme = '{name}';"),
        };
        document::eval(&script);
        dioxus::desktop::window().set_theme(theme.window());
    }

    // ---- Opening and refreshing -------------------------------------------

    /// Shows the folder picker and opens what the user chooses.
    pub async fn choose_and_open(self) {
        if let Some(path) = platform::pick_folder().await {
            self.open(path).await;
        }
    }

    /// Opens the repository that contains `path`.
    pub async fn open(mut self, path: PathBuf) {
        match blocking(move || Repo::open(&path)).await {
            Ok(repo) => {
                let recent = self.recent.peek().clone();
                self.recent
                    .set(platform::remember(recent, repo.root().to_path_buf()));
                self.reset_repo_state();
                self.home_open.set(false);
                self.repo.set(Some(repo));
                self.refresh().await;
            }
            Err(err) => self.fail(err),
        }
    }

    /// Returns to the welcome screen.
    pub fn close(mut self) {
        self.reset_repo_state();
        self.repo.set(None);
    }

    fn reset_repo_state(&mut self) {
        self.status.set(Status::default());
        self.tab.set(Tab::Changes);
        self.selected.set(None);
        self.diff.set(None);
        self.message.set(String::new());
        self.amend.set(false);
        self.notice.set(None);
        self.confirm.set(None);
        self.branch_menu.set(false);
        self.branches.set(Vec::new());
        self.commits.set(Vec::new());
        self.commits_complete.set(false);
        self.selected_commit.set(None);
        self.commit_message.set(String::new());
        self.commit_diff.set(None);
    }

    /// Re-reads the status and whatever the visible tab shows.
    pub async fn refresh(mut self) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        match blocking(move || repo.status()).await {
            Ok(status) => {
                let selected = next_selection(&self.status.peek(), &status, &self.selected.peek());
                if *self.selected.peek() != selected {
                    self.selected.set(selected);
                }
                self.status.set(status);
                self.load_diff().await;
            }
            Err(err) => self.fail(err),
        }
        if *self.tab.peek() == Tab::History {
            self.load_commits(true).await;
        }
    }

    // ---- The Changes tab ---------------------------------------------------

    pub async fn select(mut self, selected: Selected) {
        if self.selected.peek().as_ref() != Some(&selected) {
            self.selected.set(Some(selected));
            self.diff.set(None);
        }
        self.load_diff().await;
    }

    async fn load_diff(mut self) {
        let generation = bump(&mut self.diff_generation);
        let selected = self.selected.peek().clone();
        let entry = selected.as_ref().and_then(|sel| {
            let status = self.status.peek();
            status.entries.iter().find(|e| e.path == sel.path).cloned()
        });
        let (Some(repo), Some(selected), Some(entry)) = (self.current_repo(), selected, entry)
        else {
            self.diff.set(None);
            return;
        };
        let quiet = platform::prefs().hide_whitespace;
        match blocking(move || repo.diff_entry_with(&entry, selected.side, quiet)).await {
            Ok(files) => present(self.diff, self.diff_generation, generation, files).await,
            Err(err) if generation == *self.diff_generation.peek() => {
                self.diff.set(None);
                self.fail(err);
            }
            Err(_) => {}
        }
    }

    /// Runs a Git operation that changes the repository, then refreshes.
    async fn change(
        mut self,
        operation: impl FnOnce(&Repo) -> GitResult<()> + Send + 'static,
    ) -> bool {
        let Some(repo) = self.current_repo() else {
            return false;
        };
        let result = blocking(move || operation(&repo)).await;
        let ok = result.is_ok();
        match result {
            Ok(()) => self.notice.set(None),
            Err(err) => self.fail(err),
        }
        self.refresh().await;
        ok
    }

    pub async fn stage(self, entry: StatusEntry) {
        self.change(move |repo| repo.stage(&entry)).await;
    }

    pub async fn unstage(self, entry: StatusEntry) {
        self.change(move |repo| repo.unstage(&entry)).await;
    }

    pub async fn stage_all(self) {
        self.change(|repo| repo.stage_all()).await;
    }

    pub async fn unstage_all(self) {
        self.change(|repo| repo.unstage_all()).await;
    }

    /// Asks before discarding a file's unstaged changes.
    pub fn ask_discard(mut self, entry: StatusEntry) {
        let (title, body) = if entry.untracked {
            (
                format!("Delete {}?", entry.path),
                "Git does not track this file, so deleting it cannot be undone.".to_string(),
            )
        } else {
            (
                format!("Discard changes to {}?", entry.path),
                "The file goes back to its staged or last committed content. This cannot be undone."
                    .to_string(),
            )
        };
        let action_label = if entry.untracked {
            "Delete file"
        } else {
            "Discard changes"
        };
        self.confirm.set(Some(Confirm {
            title,
            body,
            action_label,
            pending: Pending::DiscardFile(entry),
        }));
    }

    /// Applies a hunk button. Discarding asks first.
    pub async fn hunk(mut self, op: HunkOp, file: usize, hunk: usize) {
        let target = self.diff.peek().as_ref().and_then(|diff| {
            let file = diff.files.get(file)?;
            Some((file.clone(), file.hunks.get(hunk)?.clone()))
        });
        let Some((file, hunk)) = target else { return };
        match op {
            HunkOp::Stage => self.change(move |repo| repo.stage_hunk(&file, &hunk)).await,
            HunkOp::Unstage => {
                self.change(move |repo| repo.unstage_hunk(&file, &hunk))
                    .await
            }
            HunkOp::Discard => {
                self.confirm.set(Some(Confirm {
                    title: format!("Discard this hunk of {}?", file.display_path()),
                    body: "These lines go back to their staged or last committed content. \
                           This cannot be undone."
                        .to_string(),
                    action_label: "Discard hunk",
                    pending: Pending::DiscardHunk(Box::new((file, hunk))),
                }));
                false
            }
        };
    }

    /// Turns amending on or off. Turning it on with an empty message box
    /// fills in the last commit's message to edit.
    pub async fn set_amend(mut self, amend: bool) {
        self.amend.set(amend);
        if amend
            && self.message.peek().trim().is_empty()
            && let Some(repo) = self.current_repo()
            && let Ok(message) = blocking(move || repo.last_commit_message()).await
        {
            self.message.set(message);
        }
    }

    pub async fn commit(mut self) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        let message = self.message.peek().clone();
        let amend = *self.amend.peek();
        match blocking(move || repo.commit(&message, amend)).await {
            Ok(oid) => {
                self.message.set(String::new());
                self.amend.set(false);
                let verb = if amend { "Amended" } else { "Committed" };
                self.say(format!("{verb} {}.", &oid[..oid.len().min(7)]));
            }
            Err(err) => self.fail(err),
        }
        self.refresh().await;
    }

    // ---- Confirmations -----------------------------------------------------

    pub fn cancel_confirm(mut self) {
        self.confirm.set(None);
    }

    /// Carries out the action the user just confirmed.
    pub async fn confirm_yes(mut self) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        match confirm.pending {
            Pending::DiscardFile(entry) => {
                self.change(move |repo| repo.discard(&entry)).await;
            }
            Pending::DiscardHunk(target) => {
                let (file, hunk) = *target;
                self.change(move |repo| repo.discard_hunk(&file, &hunk))
                    .await;
            }
            Pending::ForceDeleteBranch(name) => {
                if self
                    .change(move |repo| repo.delete_branch(&name, true))
                    .await
                {
                    self.load_branches().await;
                }
            }
        }
    }

    // ---- Branches ----------------------------------------------------------

    pub async fn open_branch_menu(mut self) {
        self.branch_menu.set(true);
        self.load_branches().await;
    }

    pub async fn load_branches(mut self) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        match blocking(move || repo.branches()).await {
            Ok(branches) => self.branches.set(branches),
            Err(err) => self.fail(err),
        }
    }

    pub async fn create_branch(mut self, name: String) {
        let label = name.clone();
        if self.change(move |repo| repo.create_branch(&name)).await {
            self.branch_menu.set(false);
            self.say(format!("Created and switched to {label}."));
        }
    }

    pub async fn switch_branch(mut self, branch: Branch) {
        let label = branch.name.clone();
        if self.change(move |repo| repo.switch_branch(&branch)).await {
            self.branch_menu.set(false);
            self.say(format!("Switched to {label}."));
        }
    }

    /// Deletes a local branch. If Git refuses because the branch holds
    /// unmerged commits, asks whether to delete it anyway.
    pub async fn delete_branch(mut self, name: String) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        let target = name.clone();
        match blocking(move || repo.delete_branch(&target, false)).await {
            Ok(()) => self.say(format!("Deleted {name}.")),
            Err(err) if err.to_string().contains("not fully merged") => {
                self.confirm.set(Some(Confirm {
                    title: format!("Delete {name} and its unmerged commits?"),
                    body: "This branch has commits that are on no other branch. \
                           Deleting it makes them hard to recover."
                        .to_string(),
                    action_label: "Delete branch",
                    pending: Pending::ForceDeleteBranch(name),
                }));
            }
            Err(err) => self.fail(err),
        }
        self.load_branches().await;
    }

    // ---- History -----------------------------------------------------------

    pub async fn show_tab(mut self, tab: Tab) {
        self.tab.set(tab);
        if tab == Tab::History {
            self.load_commits(true).await;
        }
    }

    /// Loads history from the top (`from_start`) or appends the next page.
    pub async fn load_commits(mut self, from_start: bool) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        let skip = if from_start {
            0
        } else {
            self.commits.peek().len()
        };
        match blocking(move || repo.log(HISTORY_PAGE, skip)).await {
            Ok(page) => {
                self.commits_complete.set(page.len() < HISTORY_PAGE);
                if from_start {
                    self.commits.set(page);
                } else {
                    self.commits.write().extend(page);
                }
            }
            Err(err) => return self.fail(err),
        }
        let selected = self.selected_commit.peek().clone();
        let still_there = selected
            .as_ref()
            .is_some_and(|oid| self.commits.peek().iter().any(|c| c.oid == *oid));
        if !still_there {
            let first = self.commits.peek().first().map(|c| c.oid.clone());
            match first {
                Some(oid) => self.select_commit(oid).await,
                None => {
                    self.selected_commit.set(None);
                    self.commit_diff.set(None);
                }
            }
        }
    }

    pub async fn select_commit(mut self, oid: String) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        let generation = bump(&mut self.commit_generation);
        self.selected_commit.set(Some(oid.clone()));
        self.commit_diff.set(None);
        let loaded = blocking(move || {
            let message = repo.commit_message(&oid)?;
            Ok::<_, mergeline_git::GitError>((
                message,
                repo.commit_diff_with(&oid, platform::prefs().hide_whitespace)?,
            ))
        })
        .await;
        if generation != *self.commit_generation.peek() {
            return;
        }
        match loaded {
            Ok((message, files)) => {
                self.commit_message.set(message);
                present(self.commit_diff, self.commit_generation, generation, files).await;
            }
            Err(err) => self.fail(err),
        }
    }

    // ---- Remotes -----------------------------------------------------------

    /// Fetches, pulls or pushes, showing Git's progress while it runs.
    pub async fn remote(mut self, op: RemoteOp) {
        let Some(repo) = self.current_repo() else {
            return;
        };
        if self.busy.peek().is_some() {
            return;
        }
        self.notice.set(None);
        self.busy.set(Some(format!("{}…", op.doing())));
        let (sender, mut progress) = tokio::sync::mpsc::unbounded_channel::<String>();
        let task = tokio::task::spawn_blocking(move || {
            let report = |line: &str| {
                let _ = sender.send(line.to_string());
            };
            match op {
                RemoteOp::Fetch => repo.fetch(report),
                RemoteOp::Pull => repo.pull(report),
                RemoteOp::Push => repo.push(report),
            }
        });
        // The channel closes when the operation ends and drops its sender.
        while let Some(line) = progress.recv().await {
            self.busy.set(Some(format!("{}: {line}", op.doing())));
        }
        let result = task.await;
        self.busy.set(None);
        match result {
            Ok(Ok(_)) => self.say(op.done()),
            Ok(Err(err)) => self.fail(err),
            Err(_) => self.fail("The operation stopped unexpectedly."),
        }
        self.refresh().await;
        if *self.branch_menu.peek() {
            self.load_branches().await;
        }
    }
}

pub(crate) fn bump(generation: &mut Signal<u64>) -> u64 {
    let next = *generation.peek() + 1;
    generation.set(next);
    next
}

/// Builds the rows for `files` and stores them in `target`, unless a newer
/// load has started since. A long diff appears plain first.
pub(crate) async fn present(
    mut target: Signal<Option<LoadedDiff>>,
    current: Signal<u64>,
    generation: u64,
    files: Vec<DiffFile>,
) {
    let files = Arc::new(files);
    let lines: usize = files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| hunk.lines.len())
        .sum();
    let passes: &[Highlight] = if !platform::prefs().highlight {
        &[Highlight::Skip]
    } else if lines > PLAIN_FIRST_LINES {
        &[Highlight::Skip, Highlight::Apply]
    } else {
        &[Highlight::Apply]
    };
    for &highlight in passes {
        let input = files.clone();
        let model = blocking(move || rows::build(&input, highlight)).await;
        if generation != *current.peek() {
            return;
        }
        target.set(Some(LoadedDiff {
            files: files.clone(),
            model: Rc::new(model),
        }));
    }
}

/// The file to show after the status changed from `old` to `new`.
///
/// The current file stays selected while it still has a change on its side.
/// When it has none (it was just staged, say), the file that took its place
/// in the same list is selected, so staging down a list needs no reselecting.
fn next_selection(old: &Status, new: &Status, current: &Option<Selected>) -> Option<Selected> {
    let side_list = |status: &Status, side: DiffSide| -> Vec<String> {
        match side {
            DiffSide::Staged => status.staged().map(|e| e.path.clone()).collect(),
            DiffSide::Unstaged => status.unstaged().map(|e| e.path.clone()).collect(),
        }
    };
    let first_of = |side: DiffSide| {
        side_list(new, side)
            .into_iter()
            .next()
            .map(|path| Selected { path, side })
    };
    let Some(current) = current else {
        return first_of(DiffSide::Unstaged).or_else(|| first_of(DiffSide::Staged));
    };
    let now = side_list(new, current.side);
    if now.contains(&current.path) {
        return Some(current.clone());
    }
    let position = side_list(old, current.side)
        .iter()
        .position(|path| *path == current.path)
        .unwrap_or(0);
    if let Some(path) = now.get(position.min(now.len().saturating_sub(1))) {
        return Some(Selected {
            path: path.clone(),
            side: current.side,
        });
    }
    let other = match current.side {
        DiffSide::Staged => DiffSide::Unstaged,
        DiffSide::Unstaged => DiffSide::Staged,
    };
    first_of(other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergeline_core::repo::Change;

    fn entry(path: &str, staged: bool, unstaged: bool) -> StatusEntry {
        StatusEntry {
            path: path.to_string(),
            orig_path: None,
            index: staged.then_some(Change::Modified),
            worktree: unstaged.then_some(Change::Modified),
            untracked: false,
            conflicted: false,
        }
    }

    fn status(entries: Vec<StatusEntry>) -> Status {
        Status {
            entries,
            ..Status::default()
        }
    }

    fn sel(path: &str, side: DiffSide) -> Option<Selected> {
        Some(Selected {
            path: path.to_string(),
            side,
        })
    }

    #[test]
    fn nothing_selected_picks_the_first_unstaged_then_staged_file() {
        let empty = Status::default();
        let both = status(vec![entry("a", true, false), entry("b", false, true)]);
        assert_eq!(
            next_selection(&empty, &both, &None),
            sel("b", DiffSide::Unstaged)
        );
        let staged_only = status(vec![entry("a", true, false)]);
        assert_eq!(
            next_selection(&empty, &staged_only, &None),
            sel("a", DiffSide::Staged)
        );
        assert_eq!(next_selection(&empty, &empty, &None), None);
    }

    #[test]
    fn a_file_that_still_has_its_change_stays_selected() {
        let before = status(vec![entry("a", false, true), entry("b", false, true)]);
        let current = sel("b", DiffSide::Unstaged);
        assert_eq!(next_selection(&before, &before, &current), current);
    }

    #[test]
    fn staging_a_file_selects_the_one_that_took_its_place() {
        let before = status(vec![
            entry("a", false, true),
            entry("b", false, true),
            entry("c", false, true),
        ]);
        let after = status(vec![
            entry("a", false, true),
            entry("b", true, false),
            entry("c", false, true),
        ]);
        let got = next_selection(&before, &after, &sel("b", DiffSide::Unstaged));
        assert_eq!(got, sel("c", DiffSide::Unstaged));

        // Staging the last file selects the new last one.
        let after = status(vec![
            entry("a", false, true),
            entry("b", false, true),
            entry("c", true, false),
        ]);
        let got = next_selection(&before, &after, &sel("c", DiffSide::Unstaged));
        assert_eq!(got, sel("b", DiffSide::Unstaged));
    }

    #[test]
    fn an_emptied_list_falls_back_to_the_other_side() {
        let before = status(vec![entry("a", false, true)]);
        let after = status(vec![entry("a", true, false)]);
        let got = next_selection(&before, &after, &sel("a", DiffSide::Unstaged));
        assert_eq!(got, sel("a", DiffSide::Staged));
        let clean = Status::default();
        assert_eq!(
            next_selection(&after, &clean, &sel("a", DiffSide::Staged)),
            None
        );
    }
}
