# Universal Git Desktop: user guide

This is the guide the app shows under Help > User Guide. The keyboard shortcuts are listed in the app under Settings, and in the README.

## Getting started

Universal Git Desktop does two jobs in one window: everyday Git work in a repository on your Mac, and reviewing pull and merge requests on GitHub, GitLab and Bitbucket.

1. Choose File > Open Repository (⌘O) and pick a folder that holds a Git repository. Any folder inside the repository works.
2. The Changes tab lists what you have edited. Select a file to see its changes.
3. To review requests, choose View > Reviews (⌘3). The first time, set up your accounts as described in the next section.

The app remembers the repositories you open and reopens the last one when it starts.

The strip down the left edge takes you everywhere:

- Home lists the repositories you opened recently and opens another.
- Repository shows the one that is open: its changes and history.
- Requests lists your pull and merge requests. A number on it counts new requests for your review.
- At the bottom: Help, Settings (a dot means an update is available), and your accounts.

Home can also bring a repository to your Mac in the first place. Once you are signed in to a forge, the clone panel searches the repositories you own or belong to:

1. On Home, type part of the repository's name in the clone panel and press Search. GitHub, GitLab and Bitbucket answer together.
2. Press Clone beside the repository and choose where it should live. It is copied into a folder with the repository's name inside the one you choose.
3. The app opens the clone when it finishes. Your sign-in travels with the copy only for the cloning itself; nothing of it is written into the repository.

## Connecting GitHub, GitLab and Bitbucket

GitHub and GitLab sign in through each forge's own command-line tool: gh for GitHub, glab for GitLab. Your password and token stay with that tool; the app only asks it for permission to act for you. Bitbucket has no such tool, so its token is pasted into the app and kept in the Mac's credential store.

1. Open Settings (⌘,) and look at Accounts.
2. If a tool is missing, press "Install gh with Homebrew" or "Install glab with Homebrew". Without Homebrew, the button opens the tool's install page instead.
3. Press "Sign in…". A Terminal window opens and the tool asks a few questions, then opens your browser to finish.
4. Back in the app, press "Check accounts". The row should read "Signed in as" followed by your name.

- You only need the forges you use. One of the three is enough.
- For Bitbucket: press "Paste an API token…" on its row, then "Make a token" to open the token page. Choose Bitbucket as the app and give the token read access to user data, workspaces and repositories, and read and write access to pull requests. Paste it with your Bitbucket user name or Atlassian email and press Save.
- For a company's own GitLab or a GitHub Enterprise server, type its address under "Add a server" and press Add, then "Sign in…" on the row that appears.
- To sign out of GitHub or GitLab or switch account, run gh auth logout or glab auth logout in Terminal, then sign in again.

## Changes: staging and committing

The left side lists Staged files (what the next commit will contain) and Changes (edits not staged yet). The right side shows the selected file's diff.

- Stage or unstage a file with its button, or select it and press Enter. "Stage all" and "Unstage all" do the whole list.
- Stage part of a file with "Stage hunk" above a block of changes, or put the cursor in the block and press s.
- Write a message and press "Commit" (⌘↩ in the message box). Tick "Amend the last commit" to change the previous commit instead.
- "Discard" throws a file's or a block's changes away. This cannot be undone, so the app always asks first.

Single blocks can be staged only in files that were modified. A new, deleted or binary file is staged as a whole.

## Branches

Press the branch name in the toolbar (⌘B) to open the branch menu.

- Type to filter, then press Enter or click to switch to a branch.
- Type a name that does not exist yet and press Enter to create a branch from the current commit and switch to it.
- "Delete" removes a local branch. If it holds commits that are on no other branch, the app warns before deleting.

## History

The History tab (⌘2) lists the commits of the current branch, newest first. Select one to see its message and what it changed. "Load older commits" at the bottom fetches the next page.

## Fetch, pull and push

- Fetch downloads what is new on the remote without changing your files.
- Pull brings the remote's commits into your branch. The number beside it counts commits you do not have yet.
- Push sends your commits. The number counts commits the remote does not have. On a branch the remote has never seen, the button reads Publish.

Git cannot ask for a password inside the app. If a remote needs one, set up an SSH key with an agent, or a credential helper, in Terminal first.

## Reviews: the inbox

Reviews (⌘3) lists the open pull and merge requests that involve you: ones you wrote, are assigned to, were asked to review, or have reviewed.

- Review state narrows the list to requests you have reviewed or approved, or to those you have not.
- Author narrows it to requests created by you, or by others.
- Together, "Not reviewed by me yet" and "Created by others" show what is waiting for you.
- A blue Approved mark (GitLab) or Reviewed mark (GitHub) shows the requests you have already dealt with.

## Reviewing a request

Select a request to open it. Nothing is downloaded to your Mac: the diff comes from the forge.

- Conversation shows the description, commits, checks and comments, with a box to add a comment.
- Files shows the diff. Click a line or move to it with the arrow keys; the panel below shows that line's comments and a box to add one. Press c to jump to the box.
- "Approve" approves the request; the button then reads "Revoke my approval". GitHub does not let you approve your own pull request.
- On GitHub, "Request changes" beside Send turns what you typed into a review that asks for changes. It is not offered on your own pull request, or on GitLab.
- "Resolve thread" on a line comment marks it settled; "Reopen thread" undoes that.
- Descriptions and comments are shown formatted. Links open in your browser. Images are not loaded; each appears as a link to the image.
- "Open on GitHub" or "Open on GitLab" shows the request in your browser for anything the app does not do, such as merging.

Approvals and comments are sent to the forge straight away and are visible to everyone who can see the request.

## Comparing with an earlier version

After a request is updated, you usually want to see only what is new. In Files, the Showing menu narrows the diff to what changed since an earlier point: a stored version on GitLab (one per push), or an earlier commit on GitHub.

While comparing, comments and viewed marks are hidden, because they belong to the whole diff. Choose "All changes" to get them back.

## Marking files as viewed

In a request's Files, tick the box beside a file, or press v with the cursor in that file, once you have read it. The count at the top shows how far you are.

If the file changes later, its mark clears by itself, so you know to look again. Marks are kept on this Mac only.

## Notifications

While the app is running it looks, every few minutes, for pull and merge requests that newly name you as reviewer. When it finds one it shows a macOS notification and puts a count on the Reviews button.

- The first look only takes note of the requests already waiting for you; you are told about the ones that arrive after it.
- Requests you wrote yourself are never announced.
- Settings > Notifications turns this off, sets how often to look, and sends a test notification.
- macOS lists these notifications under Script Editor. If none appear, allow notifications for Script Editor in System Settings > Notifications.

## Settings

Settings (⌘,) is a page with its sections listed on the left. Every setting takes effect as soon as you change it; there is nothing to save.

- Type in the search box above the list to find a setting by name, then click a result to go to its section. Enter goes to the first result.
- Appearance holds the theme, text sizes and compact rows. Syntax holds colouring, tab width and hiding whitespace-only changes.
- Git edits your name, email and a few defaults in Git's own configuration, so Git on the command line sees the same values.
- External editor and Terminal choose the apps behind Editor (⇧⌘E) and Terminal (⇧⌘T) in the toolbar. "Open in editor" above a file's diff opens that file.

## Updating the app

When the app starts it asks GitHub whether a newer version has been released. If one has, an Update mark appears on the Settings button.

1. Open Settings (⌘,) and look at Updates. It names the new version and shows what changed.
2. Press "Download". Your browser downloads a disk image.
3. Open the disk image and drag the app to Applications, replacing the old one.
4. Quit the app and start it again.

"Check for updates" looks again at any time, and you can turn off the check at start. The check sends nothing about you or your repositories: it only reads the public list of releases.

## If something goes wrong

- "Not signed in" in Reviews: open Settings (⌘,) and follow the Accounts steps.
- A request you expected is not listed: the inbox shows only requests you wrote, are assigned to, review or approved. If it lives on a company server, add that server in Settings > Accounts. Check the two filters as well.
- A message starting with "Problem:" quotes the reason the forge or Git gave. The same action in a browser or Terminal usually fails the same way.
- The app looks at your repository again when its window comes to the front. Press ⌘R to make it look now.
- On first launch, macOS may refuse to open the app. Right-click it, choose Open, then Open again.
