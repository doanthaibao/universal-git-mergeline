//! State and actions for the review inbox and the request that is open.

use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;
use mergeline_core::diff::LineKind;
use mergeline_core::review::{
    Anchor, ForgeKind, LineTarget, Request, RequestDetail, RequestId, Side, Thread, Version,
};
use mergeline_forge::{Account, Forge, ForgeResult, clean_host, connect, default_accounts};
use mergeline_view::rows::Row;
use mergeline_view::viewed::fingerprint;

use crate::platform::{self, Notified, ViewedStore};

use crate::state::{LoadedDiff, Notice, blocking, bump, present};

/// The key a request's viewed marks are stored under.
fn store_key(id: &RequestId) -> String {
    format!("{}/{}", id.host, id.label())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewFilter {
    Any,
    Reviewed,
    NotReviewed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorFilter {
    Any,
    Mine,
    Others,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Conversation,
    Files,
}

/// How one forge host answered the last inbox refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountStatus {
    pub account: Account,
    /// The signed-in user and how many requests came back, or what went wrong.
    pub outcome: Result<(String, usize), String>,
}

/// The requests that pass both filters, most recently updated first.
pub fn filtered(requests: &[Request], review: ReviewFilter, author: AuthorFilter) -> Vec<Request> {
    let mut shown: Vec<Request> = requests
        .iter()
        .filter(|r| match review {
            ReviewFilter::Any => true,
            ReviewFilter::Reviewed => r.reviewed_by_me,
            ReviewFilter::NotReviewed => !r.reviewed_by_me,
        })
        .filter(|r| match author {
            AuthorFilter::Any => true,
            AuthorFilter::Mine => r.created_by_me,
            AuthorFilter::Others => !r.created_by_me,
        })
        .cloned()
        .collect();
    shown.sort_by_key(|r| std::cmp::Reverse(r.updated));
    shown
}

/// The word for "the signed-in user has reviewed this" on each forge: GitLab
/// records approvals, GitHub records reviews of any kind.
pub fn reviewed_word(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::GitHub => "Reviewed",
        ForgeKind::GitLab | ForgeKind::Bitbucket => "Approved",
    }
}

/// The diff line at `row`, as a place to comment. `None` for a file or hunk
/// header.
pub fn line_target(diff: &LoadedDiff, row: usize) -> Option<LineTarget> {
    let Row::Line { old_no, new_no, .. } = diff.model.rows.get(row)? else {
        return None;
    };
    // The hunk header above the line says which file it belongs to.
    let file = diff.model.rows[..row]
        .iter()
        .rev()
        .find_map(|above| match above {
            Row::Hunk { file, .. } => Some(*file),
            _ => None,
        })?;
    let file = diff.files.get(file)?;
    Some(LineTarget {
        old_path: file.old_path.clone(),
        new_path: file.new_path.clone(),
        old_line: *old_no,
        new_line: *new_no,
    })
}

/// For each diff row that threads are attached to, the indexes of those
/// threads in `threads`.
pub fn thread_rows(diff: &LoadedDiff, threads: &[Thread]) -> HashMap<usize, Vec<usize>> {
    let mut by_anchor: HashMap<(&str, Side, u32), Vec<usize>> = HashMap::new();
    for (index, thread) in threads.iter().enumerate() {
        if let Some(Anchor { path, line, side }) = &thread.anchor {
            by_anchor
                .entry((path.as_str(), *side, *line))
                .or_default()
                .push(index);
        }
    }
    let mut rows: HashMap<usize, Vec<usize>> = HashMap::new();
    if by_anchor.is_empty() {
        return rows;
    }
    let mut file = None;
    for (row, entry) in diff.model.rows.iter().enumerate() {
        match entry {
            Row::Hunk { file: index, .. } => file = diff.files.get(*index),
            Row::Line {
                kind,
                old_no,
                new_no,
                ..
            } => {
                let Some(file) = file else { continue };
                // An unchanged line answers to both of its numbers.
                let new_side = (*kind != LineKind::Removed)
                    .then_some(())
                    .and(*new_no)
                    .and_then(|line| by_anchor.get(&(file.new_path.as_str(), Side::New, line)));
                let old_side = (*kind != LineKind::Added)
                    .then_some(())
                    .and(*old_no)
                    .and_then(|line| by_anchor.get(&(file.old_path.as_str(), Side::Old, line)));
                for found in [new_side, old_side].into_iter().flatten() {
                    rows.entry(row).or_default().extend(found);
                }
            }
            Row::File { .. } => {}
        }
    }
    rows
}

/// Decides which requests to announce, and records what was seen.
///
/// `answers` holds, for each host that answered, the requests now asking for
/// the user's review. A request is new if it was not waiting at the last
/// look. A host's first look announces nothing, and neither does a request
/// the user wrote. A host that did not answer keeps what it had.
pub fn announce(store: &mut Notified, answers: &[(String, Vec<Request>)]) -> Vec<Request> {
    let mut new = Vec::new();
    for (host, requests) in answers {
        let first_look = store.hosts.insert(host.clone());
        if !first_look {
            new.extend(
                requests
                    .iter()
                    .filter(|r| !r.created_by_me && !store.seen.contains(&store_key(&r.id)))
                    .cloned(),
            );
        }
        // Replace this host's entries, so a request that leaves and later
        // comes back is announced again.
        let prefix = format!("{host}/");
        store.seen.retain(|key| !key.starts_with(&prefix));
        store.seen.extend(requests.iter().map(|r| store_key(&r.id)));
    }
    new
}

/// The hosts saved on disk, leaving out any entry that is not understood.
fn saved_hosts() -> Vec<Account> {
    platform::load_hosts()
        .into_iter()
        .filter_map(|saved| {
            let kind = match saved.kind.as_str() {
                "github" => ForgeKind::GitHub,
                "gitlab" => ForgeKind::GitLab,
                "bitbucket" => ForgeKind::Bitbucket,
                _ => return None,
            };
            Some(Account {
                kind,
                host: clean_host(&saved.host)?,
            })
        })
        .collect()
}

type Clients = HashMap<Account, Arc<dyn Forge>>;

#[derive(Clone, Copy)]
pub struct ReviewState {
    /// The review screen is showing.
    pub open: Signal<bool>,
    clients: Signal<Clients>,
    pub accounts: Signal<Vec<AccountStatus>>,
    pub requests: Signal<Vec<Request>>,
    pub loading: Signal<bool>,
    pub review_filter: Signal<ReviewFilter>,
    pub author_filter: Signal<AuthorFilter>,
    pub selected: Signal<Option<RequestId>>,
    pub detail: Signal<Option<RequestDetail>>,
    pub threads: Signal<Vec<Thread>>,
    pub diff: Signal<Option<LoadedDiff>>,
    generation: Signal<u64>,
    /// Earlier states of the open request that it can be compared with.
    pub versions: Signal<Vec<Version>>,
    /// The earlier state the diff is compared against; `None` shows all changes.
    pub since: Signal<Option<Version>>,
    /// Viewed marks for every request, as saved on disk.
    viewed: Signal<ViewedStore>,
    pub pane: Signal<Pane>,
    /// The diff row the cursor is on, in the Files pane.
    pub cursor_row: Signal<usize>,
    /// Hosts the user added, besides github.com and gitlab.com.
    pub hosts: Signal<Vec<Account>>,
    /// Requests that newly ask for the user's review, not looked at yet.
    pub fresh: Signal<Vec<Request>>,
    /// An approval or a comment is on its way to the forge.
    pub sending: Signal<bool>,
    pub notice: Signal<Option<Notice>>,
}

impl ReviewState {
    /// Creates the signals. Call once, from the root component.
    pub fn new() -> Self {
        Self {
            open: Signal::new(false),
            clients: Signal::new(HashMap::new()),
            accounts: Signal::new(Vec::new()),
            requests: Signal::new(Vec::new()),
            loading: Signal::new(false),
            review_filter: Signal::new(ReviewFilter::Any),
            author_filter: Signal::new(AuthorFilter::Any),
            selected: Signal::new(None),
            detail: Signal::new(None),
            threads: Signal::new(Vec::new()),
            diff: Signal::new(None),
            generation: Signal::new(0),
            versions: Signal::new(Vec::new()),
            since: Signal::new(None),
            viewed: Signal::new(platform::load_viewed()),
            pane: Signal::new(Pane::Conversation),
            cursor_row: Signal::new(0),
            hosts: Signal::new(saved_hosts()),
            fresh: Signal::new(Vec::new()),
            sending: Signal::new(false),
            notice: Signal::new(None),
        }
    }

    fn fail(&mut self, err: impl std::fmt::Display) {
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

    /// Every forge host the app looks at: the two public ones, then any the
    /// user added.
    pub fn all_accounts(&self) -> Vec<Account> {
        let mut accounts = default_accounts();
        accounts.extend(self.hosts.read().iter().cloned());
        // Bitbucket joins only once a sign-in exists for it, so users who
        // have never touched it never see it.
        let bitbucket = Account {
            kind: ForgeKind::Bitbucket,
            host: mergeline_forge::BITBUCKET_HOST.to_string(),
        };
        if !accounts.contains(&bitbucket) && mergeline_forge::token::available(&bitbucket) {
            accounts.push(bitbucket);
        }
        accounts
    }

    /// Adds a host, such as a company's GitLab. `typed` may be a full address.
    pub fn add_host(mut self, kind: ForgeKind, typed: &str) -> Result<(), String> {
        let host = clean_host(typed)
            .ok_or("That does not look like a host name. Use something like gitlab.example.com.")?;
        let account = Account { kind, host };
        if self.all_accounts().contains(&account) {
            return Err(format!("{} is already in the list.", account.host));
        }
        self.hosts.write().push(account);
        self.save_hosts();
        Ok(())
    }

    /// Removes a host the user added, and forgets its requests.
    pub fn remove_host(mut self, account: &Account) {
        self.hosts.write().retain(|other| other != account);
        self.save_hosts();
        self.clients.write().remove(account);
        self.accounts
            .write()
            .retain(|status| status.account != *account);
        self.requests
            .write()
            .retain(|request| request.id.host != account.host);
    }

    fn save_hosts(&self) {
        let saved: Vec<platform::SavedHost> = self
            .hosts
            .peek()
            .iter()
            .map(|account| platform::SavedHost {
                kind: match account.kind {
                    ForgeKind::GitHub => "github".to_string(),
                    ForgeKind::GitLab => "gitlab".to_string(),
                    ForgeKind::Bitbucket => "bitbucket".to_string(),
                },
                host: account.host.clone(),
            })
            .collect();
        platform::save_hosts(&saved);
    }

    /// Shows the review screen, loading the inbox the first time.
    ///
    /// The load runs from the app's root: the button that calls this is on a
    /// screen that goes away, and a task dies with the component that began it.
    pub fn show(mut self) {
        self.open.set(true);
        self.fresh.set(Vec::new());
        if self.accounts.peek().is_empty() {
            dioxus::core::spawn_forever(self.refresh());
        }
    }

    pub fn hide(mut self) {
        self.open.set(false);
    }

    /// Asks every forge for its open requests.
    pub async fn refresh(mut self) {
        if *self.loading.peek() {
            return;
        }
        self.loading.set(true);
        self.notice.set(None);
        let known = self.clients.peek().clone();
        // Each forge is asked on its own thread, so a slow one delays nobody.
        let tasks: Vec<_> = self
            .all_accounts()
            .into_iter()
            .map(|account| {
                let client = known.get(&account).cloned();
                tokio::task::spawn_blocking(move || {
                    let loaded = (|| -> ForgeResult<_> {
                        let client = match client {
                            Some(client) => client,
                            None => Arc::from(connect(&account)?),
                        };
                        let viewer = client.viewer()?;
                        let requests = client.inbox()?;
                        Ok((client, viewer, requests))
                    })();
                    (account, loaded)
                })
            })
            .collect();
        let mut statuses = Vec::new();
        let mut requests = Vec::new();
        for task in tasks {
            let Ok((account, loaded)) = task.await else {
                continue;
            };
            let outcome = match loaded {
                Ok((client, viewer, found)) => {
                    self.clients.write().insert(account.clone(), client);
                    let count = found.len();
                    requests.extend(found);
                    Ok((viewer, count))
                }
                Err(err) => Err(err.to_string()),
            };
            statuses.push(AccountStatus { account, outcome });
        }
        self.accounts.set(statuses);
        self.requests.set(requests);
        self.loading.set(false);

        let selected = self.selected.peek().clone();
        let still_listed = selected
            .as_ref()
            .is_some_and(|id| self.requests.peek().iter().any(|r| r.id == *id));
        if selected.is_some() && !still_listed {
            self.selected.set(None);
            self.detail.set(None);
            self.threads.set(Vec::new());
            self.diff.set(None);
            self.versions.set(Vec::new());
            self.since.set(None);
        }
    }

    /// Looks for requests that newly ask for the user's review, and announces
    /// them. Runs in the background, so a forge that cannot be reached is
    /// passed over without a message.
    pub async fn poll_review_requests(mut self) {
        let known = self.clients.peek().clone();
        let tasks: Vec<_> = self
            .all_accounts()
            .into_iter()
            .map(|account| {
                let client = known.get(&account).cloned();
                tokio::task::spawn_blocking(move || {
                    let loaded = (|| -> ForgeResult<_> {
                        let client = match client {
                            Some(client) => client,
                            None => Arc::from(connect(&account)?),
                        };
                        let requests = client.review_requests()?;
                        Ok((client, requests))
                    })();
                    (account, loaded)
                })
            })
            .collect();
        let mut answers = Vec::new();
        for task in tasks {
            if let Ok((account, Ok((client, requests)))) = task.await {
                self.clients.write().insert(account.clone(), client);
                answers.push((account.host, requests));
            }
        }
        let mut store = platform::load_notified();
        let before = store.clone();
        let new = announce(&mut store, &answers);
        if store != before {
            platform::save_notified(&store);
        }
        if new.is_empty() {
            return;
        }
        for request in &new {
            platform::notify(
                "Review requested",
                &format!("{} · {}", request.id.label(), request.author),
                &request.title,
            );
        }
        let reviewing = *self.open.peek();
        if !reviewing {
            self.fresh.write().extend(new.iter().cloned());
        }
        // Keep a list that is already loaded up to date.
        if !self.accounts.peek().is_empty() {
            self.refresh().await;
        }
        if reviewing {
            let titles: Vec<&str> = new.iter().map(|request| request.title.as_str()).collect();
            self.say(format!("New review request: {}", titles.join("; ")));
        }
    }

    /// A signed-in client for `account`, building and caching it the first
    /// time. `None` when there is no sign-in for the account.
    pub fn client(&mut self, account: &Account) -> Option<Arc<dyn Forge>> {
        if let Some(client) = self.clients.peek().get(account) {
            return Some(client.clone());
        }
        let client: Arc<dyn Forge> = Arc::from(connect(account).ok()?);
        self.clients.write().insert(account.clone(), client.clone());
        Some(client)
    }

    fn client_for(&self, id: &RequestId) -> Option<Arc<dyn Forge>> {
        let account = Account {
            kind: id.kind,
            host: id.host.clone(),
        };
        self.clients.peek().get(&account).cloned()
    }

    /// Opens a request: its details, conversation and diff.
    pub async fn select(mut self, id: RequestId) {
        let Some(client) = self.client_for(&id) else {
            return;
        };
        let generation = bump(&mut self.generation);
        self.selected.set(Some(id.clone()));
        self.detail.set(None);
        self.threads.set(Vec::new());
        self.diff.set(None);
        self.versions.set(Vec::new());
        self.since.set(None);
        self.cursor_row.set(0);
        self.notice.set(None);

        let (for_detail, for_threads, for_versions) =
            (client.clone(), client.clone(), client.clone());
        let (detail_id, threads_id, versions_id, diff_id) =
            (id.clone(), id.clone(), id.clone(), id);
        let versions = tokio::task::spawn_blocking(move || for_versions.versions(&versions_id));
        let detail = tokio::task::spawn_blocking(move || for_detail.detail(&detail_id));
        let threads = tokio::task::spawn_blocking(move || for_threads.threads(&threads_id));
        let diff = tokio::task::spawn_blocking(move || client.diff(&diff_id));

        let current = |state: &Self| generation == *state.generation.peek();
        match detail.await {
            Ok(Ok(detail)) if current(&self) => self.detail.set(Some(detail)),
            Ok(Err(err)) if current(&self) => self.fail(err),
            _ => {}
        }
        match threads.await {
            Ok(Ok(threads)) if current(&self) => self.threads.set(threads),
            Ok(Err(err)) if current(&self) => self.fail(err),
            _ => {}
        }
        match diff.await {
            Ok(Ok(files)) if current(&self) => {
                present(self.diff, self.generation, generation, files).await;
            }
            Ok(Err(err)) if current(&self) => self.fail(err),
            _ => {}
        }
        // Comparing versions is an extra: without the list the request still
        // opens, so a failure here is not reported.
        if let Ok(Ok(versions)) = versions.await
            && current(&self)
        {
            self.versions.set(versions);
        }
    }

    /// Shows what changed since an earlier state (`sha` of one of
    /// [`Self::versions`]), or all of the request's changes for `None`.
    pub async fn compare_since(mut self, sha: Option<String>) {
        let since = sha.and_then(|sha| self.versions.peek().iter().find(|v| v.sha == sha).cloned());
        let detail = self.detail.peek().clone();
        let (Some(detail), Some(client)) = (
            detail.clone(),
            detail.and_then(|d| self.client_for(&d.request.id)),
        ) else {
            return;
        };
        let generation = bump(&mut self.generation);
        self.since.set(since.clone());
        self.diff.set(None);
        self.cursor_row.set(0);
        let id = detail.request.id.clone();
        let loaded = blocking(move || match since {
            Some(version) => client.diff_since(&id, &version.sha, &detail.head_sha),
            None => client.diff(&id),
        })
        .await;
        if generation != *self.generation.peek() {
            return;
        }
        match loaded {
            Ok(files) => present(self.diff, self.generation, generation, files).await,
            Err(err) => self.fail(err),
        }
    }

    /// The paths of the open request's files that are marked viewed and have
    /// not changed since. Empty while comparing with an earlier version: the
    /// marks belong to the request's whole diff.
    pub fn viewed_paths(&self) -> std::collections::HashSet<String> {
        let (Some(id), Some(diff)) = (self.selected.read().clone(), self.diff.read().clone())
        else {
            return Default::default();
        };
        if self.since.read().is_some() {
            return Default::default();
        }
        let store = self.viewed.read();
        let Some(marks) = store.get(&store_key(&id)) else {
            return Default::default();
        };
        diff.files
            .iter()
            .filter(|file| marks.get(file.display_path()) == Some(&fingerprint(file)))
            .map(|file| file.display_path().to_string())
            .collect()
    }

    /// Marks the file at `index` of the open diff as viewed, or clears the mark.
    pub fn toggle_viewed(mut self, index: usize) {
        let (Some(id), Some(diff)) = (self.selected.peek().clone(), self.diff.peek().clone())
        else {
            return;
        };
        if self.since.peek().is_some() {
            return;
        }
        let Some(file) = diff.files.get(index) else {
            return;
        };
        let path = file.display_path().to_string();
        let print = fingerprint(file);
        let mut store = self.viewed.write();
        let marks = store.entry(store_key(&id)).or_default();
        if marks.get(&path) == Some(&print) {
            marks.remove(&path);
        } else {
            marks.insert(path, print);
        }
        platform::save_viewed(&store);
    }

    /// Re-reads the open request's details and conversation after a change,
    /// and carries its marks back into the inbox list.
    async fn reload_open(mut self) {
        let Some(id) = self.selected.peek().clone() else {
            return;
        };
        let Some(client) = self.client_for(&id) else {
            return;
        };
        let generation = *self.generation.peek();
        let loaded = blocking(move || {
            Ok::<_, mergeline_forge::ForgeError>((client.detail(&id)?, client.threads(&id)?))
        })
        .await;
        if generation != *self.generation.peek() {
            return;
        }
        match loaded {
            Ok((detail, threads)) => {
                if let Some(listed) = self
                    .requests
                    .write()
                    .iter_mut()
                    .find(|r| r.id == detail.request.id)
                {
                    *listed = detail.request.clone();
                }
                self.detail.set(Some(detail));
                self.threads.set(threads);
            }
            Err(err) => self.fail(err),
        }
    }

    /// Sends one change to the forge, then re-reads the open request.
    /// Returns whether the forge accepted it.
    async fn send(
        mut self,
        done: &str,
        failed: &str,
        action: impl FnOnce(&dyn Forge) -> ForgeResult<()> + Send + 'static,
    ) -> bool {
        let client = self
            .selected
            .peek()
            .as_ref()
            .and_then(|id| self.client_for(id));
        let Some(client) = client else { return false };
        if *self.sending.peek() {
            return false;
        }
        self.sending.set(true);
        let result = blocking(move || action(client.as_ref())).await;
        self.sending.set(false);
        match result {
            Ok(()) => {
                self.say(done);
                self.reload_open().await;
                true
            }
            Err(err) => {
                self.fail(format!("{failed}. {err}"));
                false
            }
        }
    }

    /// Approves the open request, or takes the approval back.
    pub async fn toggle_approval(self) {
        let Some(detail) = self.detail.peek().clone() else {
            return;
        };
        let id = detail.request.id.clone();
        if detail.approved_by_me {
            self.send(
                "Approval revoked.",
                "Your approval was not taken back",
                move |forge| forge.revoke_approval(&id),
            )
            .await;
        } else {
            self.send("Approved.", "The request was not approved", move |forge| {
                forge.approve(&id)
            })
            .await;
        }
    }

    /// Posts a comment on the request as a whole. Returns whether it was sent.
    pub async fn comment(self, body: String) -> bool {
        let Some(id) = self.selected.peek().clone() else {
            return false;
        };
        self.send(
            "Comment added.",
            "The comment was not added",
            move |forge| forge.comment(&id, &body),
        )
        .await
    }

    /// Posts a comment on the diff line under the cursor.
    pub async fn comment_on_line(self, body: String) -> bool {
        let detail = self.detail.peek().clone();
        let target = self
            .diff
            .peek()
            .as_ref()
            .and_then(|diff| line_target(diff, *self.cursor_row.peek()));
        let (Some(detail), Some(target)) = (detail, target) else {
            return false;
        };
        self.send(
            "Comment added.",
            "The comment was not added",
            move |forge| forge.comment_on_line(&detail, &target, &body),
        )
        .await
    }

    /// Marks a thread settled, or reopens it.
    pub async fn set_resolved(self, thread: Thread, resolved: bool) {
        let Some(id) = self.selected.peek().clone() else {
            return;
        };
        let done = if resolved {
            "Thread resolved."
        } else {
            "Thread reopened."
        };
        self.send(done, "The thread was not changed", move |forge| {
            forge.set_resolved(&id, &thread, resolved)
        })
        .await;
    }

    /// Sends a review that asks for changes. Returns whether it was sent.
    pub async fn request_changes(self, body: String) -> bool {
        let Some(id) = self.selected.peek().clone() else {
            return false;
        };
        self.send(
            "Changes requested.",
            "The review was not sent",
            move |forge| forge.request_changes(&id, &body),
        )
        .await
    }

    pub async fn reply(self, thread: Thread, body: String) -> bool {
        let Some(id) = self.selected.peek().clone() else {
            return false;
        };
        self.send("Reply added.", "The reply was not added", move |forge| {
            forge.reply(&id, &thread, &body)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use mergeline_view::rows::{self, Highlight};

    fn request(number: u64, mine: bool, reviewed: bool, updated: i64) -> Request {
        Request {
            id: RequestId {
                kind: ForgeKind::GitHub,
                host: "github.com".into(),
                repo: "acme/app".into(),
                number,
            },
            title: String::new(),
            author: String::new(),
            draft: false,
            updated,
            url: String::new(),
            created_by_me: mine,
            reviewed_by_me: reviewed,
        }
    }

    #[test]
    fn only_requests_that_were_not_waiting_before_are_announced() {
        let on = |host: &str, number, mine| {
            let mut r = request(number, mine, false, 0);
            r.id.host = host.to_string();
            r
        };
        let numbers =
            |found: Vec<Request>| -> Vec<u64> { found.iter().map(|r| r.id.number).collect() };
        let mut store = Notified::default();
        let gh = |requests: Vec<Request>| vec![("github.com".to_string(), requests)];

        // The first look takes note and announces nothing.
        assert!(announce(&mut store, &gh(vec![on("github.com", 1, false)])).is_empty());
        // Nothing changed: nothing announced.
        assert!(announce(&mut store, &gh(vec![on("github.com", 1, false)])).is_empty());
        // A new one is announced once; my own request is not.
        let both = vec![
            on("github.com", 1, false),
            on("github.com", 2, false),
            on("github.com", 3, true),
        ];
        assert_eq!(numbers(announce(&mut store, &gh(both.clone()))), [2]);
        assert!(announce(&mut store, &gh(both)).is_empty());
        // A host that did not answer keeps what it had.
        assert!(announce(&mut store, &[]).is_empty());
        assert!(store.seen.contains("github.com/acme/app#2"));
        // A request that left and came back is announced again.
        assert!(announce(&mut store, &gh(vec![on("github.com", 1, false)])).is_empty());
        let back = vec![on("github.com", 1, false), on("github.com", 2, false)];
        assert_eq!(numbers(announce(&mut store, &gh(back))), [2]);
        // Another host's first look is silent, and does not disturb the first.
        let gitlab = vec![("gitlab.com".to_string(), vec![on("gitlab.com", 9, false)])];
        assert!(announce(&mut store, &gitlab).is_empty());
        assert!(
            store.seen.contains("github.com/acme/app#2")
                && store.seen.contains("gitlab.com/acme/app#9")
        );
    }

    #[test]
    fn filters_combine_and_newest_comes_first() {
        let requests = [
            request(1, true, false, 10),
            request(2, false, false, 30),
            request(3, false, true, 20),
            request(4, true, true, 40),
        ];
        let numbers = |review, author| -> Vec<u64> {
            filtered(&requests, review, author)
                .iter()
                .map(|r| r.id.number)
                .collect()
        };
        assert_eq!(numbers(ReviewFilter::Any, AuthorFilter::Any), [4, 2, 3, 1]);
        assert_eq!(numbers(ReviewFilter::Reviewed, AuthorFilter::Any), [4, 3]);
        assert_eq!(
            numbers(ReviewFilter::NotReviewed, AuthorFilter::Any),
            [2, 1]
        );
        assert_eq!(numbers(ReviewFilter::Any, AuthorFilter::Mine), [4, 1]);
        assert_eq!(
            numbers(ReviewFilter::NotReviewed, AuthorFilter::Others),
            [2],
            "what is waiting on me"
        );
    }

    fn loaded() -> LoadedDiff {
        let files = mergeline_git::diff::parse(
            "\
diff --git a/old.rs b/new.rs
similarity index 80%
rename from old.rs
rename to new.rs
--- a/old.rs
+++ b/new.rs
@@ -5,3 +5,3 @@
 keep
-gone
+fresh
 tail
",
        );
        let model = rows::build(&files, Highlight::Skip);
        LoadedDiff {
            files: Arc::new(files),
            model: Rc::new(model),
        }
    }

    #[test]
    fn a_row_maps_to_the_line_and_file_it_shows() {
        let diff = loaded();
        // Rows: 0 file, 1 hunk, 2 keep, 3 gone, 4 fresh, 5 tail.
        assert_eq!(line_target(&diff, 0), None);
        assert_eq!(line_target(&diff, 1), None);
        let keep = line_target(&diff, 2).unwrap();
        assert_eq!((keep.old_line, keep.new_line), (Some(5), Some(5)));
        assert_eq!(
            (keep.old_path.as_str(), keep.new_path.as_str()),
            ("old.rs", "new.rs")
        );
        assert_eq!(
            line_target(&diff, 3).unwrap().anchor().unwrap().side,
            Side::Old
        );
        let fresh = line_target(&diff, 4).unwrap();
        assert_eq!((fresh.old_line, fresh.new_line), (None, Some(6)));
        assert_eq!(line_target(&diff, 99), None);
    }

    #[test]
    fn threads_land_on_the_row_of_their_side_and_line() {
        let diff = loaded();
        let thread = |path: &str, line, side| Thread {
            id: String::new(),
            anchor: Some(Anchor {
                path: path.into(),
                line,
                side,
            }),
            comments: Vec::new(),
            can_reply: true,
            resolution: None,
        };
        let threads = [
            thread("new.rs", 6, Side::New),
            thread("old.rs", 6, Side::Old),
            thread("new.rs", 5, Side::New),
            thread("old.rs", 5, Side::Old),
            thread("new.rs", 99, Side::New),
            Thread {
                anchor: None,
                ..thread("x", 1, Side::New)
            },
        ];
        let rows = thread_rows(&diff, &threads);
        assert_eq!(rows.get(&4), Some(&vec![0]), "the added line");
        assert_eq!(
            rows.get(&3),
            Some(&vec![1]),
            "the removed line, by its old number"
        );
        assert_eq!(
            rows.get(&2),
            Some(&vec![2, 3]),
            "an unchanged line answers to both sides"
        );
        assert_eq!(rows.len(), 3, "a line outside the diff has no row");
    }
}

/// The index in `diff.files` of the file that `row` belongs to.
pub fn file_at(diff: &LoadedDiff, row: usize) -> Option<usize> {
    let position = diff.model.file_rows.partition_point(|start| *start <= row);
    position.checked_sub(1)
}

#[cfg(test)]
mod file_tests {
    use super::*;
    use mergeline_view::rows::{self, Highlight};
    use std::rc::Rc;

    #[test]
    fn a_row_belongs_to_the_file_whose_header_is_at_or_above_it() {
        let files = mergeline_git::diff::parse(
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n\
             diff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-x\n+y\n",
        );
        let model = rows::build(&files, Highlight::Skip);
        let diff = LoadedDiff {
            files: Arc::new(files),
            model: Rc::new(model),
        };
        // Rows: 0 file a, 1 hunk, 2-3 lines, 4 file b, 5 hunk, 6-7 lines.
        assert_eq!(file_at(&diff, 0), Some(0));
        assert_eq!(file_at(&diff, 3), Some(0));
        assert_eq!(file_at(&diff, 4), Some(1));
        assert_eq!(file_at(&diff, 7), Some(1));
    }
}
