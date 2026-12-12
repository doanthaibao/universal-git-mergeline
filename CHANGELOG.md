# Changelog

What changed in each version of Universal Git Desktop. The section for a
version is also its release notes, and what the app shows when it offers the
update.

## 0.6.0

- Home can clone: search the repositories you own or belong to on GitHub,
  GitLab and Bitbucket, pick one, and it is copied to your Mac and opened.
  The sign-in used for cloning is passed to Git for the copy itself and is
  never written into the repository's configuration.

## 0.5.1

- Sign-in with a pasted token did not work at all: the credential library
  was built without its macOS backend, so it kept tokens in memory only
  and the keychain stayed empty. Tokens now reach the real keychain, and a
  probe test exercises the real store so this cannot regress silently.
- When a pasted token does not sign in, the row says why (a wrong token,
  missing scopes, a network problem) instead of only "Not signed in."
- Accounts: the Bitbucket row no longer shows its host as if it were a
  server you added, nor offers to remove it; the paste-token form wraps
  below its row instead of squeezing into it, and where pasting is the only
  way in its button looks like one.

## 0.5.0

- Bitbucket Cloud joins GitHub and GitLab: the inbox lists its pull
  requests, and opening one shows its conversation, checks and diff.
  Commenting, replying, resolving threads, approving, asking for changes
  and comparing with an earlier commit all work.
- Sign in by pasting an API token, kept in the Mac's credential store.
  Bitbucket needs this (it has no command-line tool); for GitHub and GitLab
  it is an alternative to gh and glab.

## 0.4.1

- Renamed to Universal Git Desktop, from Universal Git Mergeline. Settings,
  recent repositories and viewed marks carry over from either earlier
  folder.

## 0.4.0

- New app icon: a branch merging into a line, in the interface's blue on
  graphite, replacing the warm one. It is drawn by `scripts/icon.py`.
- The two filters in Reviews moved into the request list's own header, side
  by side, so the top bar is a single tidy row.
- New layout: a strip of icons down the left edge replaces the buttons in the
  toolbar. Home lists recent repositories; then the open repository, and
  your pull and merge requests; Help, Settings and your accounts sit at the
  bottom. Toolbar buttons have icons.
- The account button shows who is signed in on each forge. Syncing settings
  across devices is shown there but not available yet.
- New look: neutral greys with a blue accent in place of the cream and
  terracotta, the system typeface for headings, smaller headings and tighter
  controls. The dark theme is a true neutral dark, and the title bar follows
  the theme.
- Company servers: add a self-managed GitLab or a GitHub Enterprise server
  under Settings > Accounts. Its requests join the inbox and notifications.
- Threads on a line can be resolved and reopened, on GitHub and GitLab.
- On GitHub, "Request changes" sends what you typed as a review that asks
  for changes, and the request shows who asked.
- Descriptions and comments are shown as formatted text: headings, lists,
  tables, code and links. Links open in your browser. Images are not loaded;
  each is a link to the image.

## 0.3.0

- Settings is now a full page with a left panel of sections: General,
  Appearance, Notifications, Keyboard, Accounts, Git, Syntax, External
  editor, Terminal, Updates and About.
- Notifications: while the app runs, it looks for pull and merge requests
  that newly name you as reviewer, shows a macOS notification and puts a
  count on the Reviews button. Settings > Notifications turns it off, sets
  how often to look, and sends a test notification.
- Settings can be searched: type a setting's name, or a word about it, and
  click a result to go to its section.
- Help is now a page like Settings: the guide's sections on the left, with a
  search box.
- General: choose what the app shows when it starts, and forget the recent
  repositories.
- Appearance: size of the interface text, size of code in diffs, and
  compact rows in lists.
- Syntax: turn colouring of code off, choose how wide a tab is, and leave
  lines that differ only in spacing out of local diffs and History.
- Git: shows the Git that was found, and edits your name, email, default
  branch name and how Pull combines changes, in Git's own configuration.
- External editor: choose the editor, then open the repository (Editor in
  the toolbar, ⇧⌘E) or the selected file ("Open in editor") in it.
- Terminal: choose the terminal app; Terminal in the toolbar (⇧⌘T) opens it
  in the repository's folder.
- Keyboard: the shortcut list can be searched.
- About: links to the guide and the project, and "Show in Finder" for the
  folder that holds the settings.

## 0.2.0

- Updates: the app checks for a newer version when it starts and in
  Settings, shows what changed, and downloads the new disk image.
- Account setup: Settings shows, for GitHub and GitLab, the next step towards
  signing in. It can install the forge's tool with Homebrew and opens a
  Terminal window to sign in.
- A user guide, under Help or with ⌘/.
- A full menu bar: App, File, Edit, View, Repository, Window and Help.
- Approval is shown in blue.
- Errors from GitHub and GitLab say what failed and why, in plain words.
  Approve is no longer offered on your own GitHub pull request.

## 0.1.0

The first version, for macOS.

- Local Git: changed files with highlighted diffs; stage, unstage and discard
  by file or by block; commit and amend; branches; history; fetch, pull and
  push.
- Reviews: one list of the open pull and merge requests that involve you on
  GitHub and GitLab, with filters; read a request's description, commits,
  checks, conversation and diff; comment, reply, approve and revoke.
- Compare a request with an earlier version, and mark files as viewed.
- Light and dark themes, and keyboard shortcuts throughout.
