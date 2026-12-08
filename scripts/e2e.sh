#!/usr/bin/env bash
# End-to-end check: builds the app, prepares a throwaway repository with a
# local remote, and lets the app drive its own window against it.
# Needs a desktop session: the window has to open.
set -euo pipefail

cd "$(dirname "$0")/.."
cargo build --release -p mergeline-app

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
repo="$work/repo"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null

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

MERGELINE_E2E=1 MERGELINE_CONFIG_DIR="$work/config" ./target/release/mergeline "$repo"
