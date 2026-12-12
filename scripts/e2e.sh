#!/usr/bin/env bash
# End-to-end check: builds the app, prepares a throwaway repository with a
# local remote, and lets the app drive its own window against it.
# Needs a desktop session: the window has to open.
set -euo pipefail

cd "$(dirname "$0")/.."
# MERGELINE_BIN checks another build, such as the one inside the app bundle.
if [[ -z "${MERGELINE_BIN:-}" ]]; then
  cargo build --release -p mergeline-app
  MERGELINE_BIN="$PWD/target/release/mergeline"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
repo="$work/repo"
# A throwaway file stands in for the user's Git configuration, so the Git
# page of Settings writes there and nowhere else.
touch "$work/gitconfig"
export GIT_CONFIG_GLOBAL="$work/gitconfig" GIT_CONFIG_SYSTEM=/dev/null

git init -q --bare -b main "$work/origin.git"
git init -q -b main "$repo"
cd "$repo"
git config user.name "E2E"
git config user.email "e2e@example.com"
git config commit.gpgsign false
git remote add origin "$work/origin.git"
for n in $(seq 1 20); do echo "line $n"; done > notes.txt
echo "keep" > keep.txt
git add -A
git commit -q -m "first"
git push -q -u origin main

# Two separate hunks in notes.txt, an edit to keep.txt, and a new file.
sed -i.bak -e 's/^line 2$/line two/' -e 's/^line 19$/line nineteen/' notes.txt
rm notes.txt.bak
echo "edited" >> keep.txt
echo "brand new" > new.txt
cd - > /dev/null

# A stand-in for GitHub and GitLab, so the review steps post nothing real.
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
mkdir -p "$work/clone-parent"
MOCK_TRIGGER="$work/trigger" MOCK_CLONE_SOURCE="file://$work/origin.git" python3 scripts/mock_forge.py "$port" &
forge=$!
trap 'kill "$forge" 2>/dev/null; rm -rf "$work"' EXIT
for _ in $(seq 1 50); do
  curl -s -o /dev/null "http://127.0.0.1:$port/" && break
  sleep 0.1
done

MERGELINE_E2E=1 MERGELINE_CONFIG_DIR="$work/config" MERGELINE_NO_KEYRING=1 \
  MERGELINE_GITHUB_API="http://127.0.0.1:$port/gh" GITHUB_TOKEN=mock-token \
  MERGELINE_UPDATE_API="http://127.0.0.1:$port/gh" \
  MERGELINE_OPEN_LOG="$work/opened.log" \
  MERGELINE_NOTIFY_LOG="$work/notified.log" MERGELINE_NOTIFY_SECONDS=1 \
  MERGELINE_E2E_TRIGGER="$work/trigger" \
  MERGELINE_BITBUCKET_API="http://127.0.0.1:$port/bb" \
  MERGELINE_PICK_FOLDER="$work/clone-parent" \
  MERGELINE_GITLAB_API="http://127.0.0.1:$port/gl" GITLAB_TOKEN=mock-token \
  "$MERGELINE_BIN" "$repo"

# A Mac with neither forge tool nor Homebrew, then one with Homebrew only:
# Settings must offer the right next step for each.
bare="$work/bare"
mkdir -p "$bare" "$work/brew-only"
printf '#!/bin/sh\nexit 0\n' > "$work/brew-only/brew"
chmod +x "$work/brew-only/brew"
check_setup() {
  local dirs="$1" expected="$2" shown
  shown="$(env -u GITHUB_TOKEN -u GH_TOKEN -u GITLAB_TOKEN MERGELINE_PROBE=accounts \
    MERGELINE_UPDATE_API="http://127.0.0.1:$port/gh" \
    MERGELINE_TOOL_DIRS="$dirs" MERGELINE_CONFIG_DIR="$work/config-setup" "$MERGELINE_BIN" "$repo")"
  if [[ "$shown" != "$expected" ]]; then
    printf 'FAILED - account setup with tools in %s showed:\n%s\nexpected:\n%s\n' "$dirs" "$shown" "$expected"
    exit 1
  fi
}
check_setup "$bare" $'GitHub: not-installed | How to install gh\nGitLab: not-installed | How to install glab\nBitbucket: signed-out | Paste an API token…'
check_setup "$work/brew-only" $'GitHub: not-installed | Install gh with Homebrew\nGitLab: not-installed | Install glab with Homebrew\nBitbucket: signed-out | Paste an API token…'
echo "ok - Settings offers to install each forge tool, with Homebrew when it is there"

