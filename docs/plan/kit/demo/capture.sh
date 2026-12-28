#!/bin/sh
# Runs the walk-through in a demo world and keeps what each command prints. $1 world, $2 directory for the output.
set -u
W="$1"; O="$2"; mkdir -p "$O"
export HOME="$W/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$W/home/gitconfig" GIT_TERMINAL_PROMPT=0 GIT_EDITOR=true
export GIT_AUTHOR_NAME="Sam Demo" GIT_AUTHOR_EMAIL=sam@example.com GIT_COMMITTER_NAME="Sam Demo" GIT_COMMITTER_EMAIL=sam@example.com
A=claude-code:3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b; B=claude-code:8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d
n=0
run() { n=$((n+1)); f=$(printf '%s/%02d.txt' "$O" "$n"); { echo "\$ $*"; "$@" 2>&1; echo "[status $?]"; } > "$f"; }
cd "$W/tinycache" || exit 1
run git log --oneline
run gitregister log
run gitregister show HEAD~1
run gitregister sessions
run gitregister blame cache.py
run gitregister transcript "$B"
run gitregister sync origin
run gitregister share origin all
run gitregister private "$A"
run gitregister sync origin --dry-run
run git push -q origin main
run gitregister sync origin
run git ls-remote origin
git clone -q "$W/remote.git" "$W/teammate"; cd "$W/teammate" || exit 1
run gitregister init --no-agents
run gitregister sync origin
run gitregister show HEAD~1
run gitregister transcript "$B"
cd "$W/tinycache" || exit 1
run gitregister verify
run gitregister status
gitregister transcript "$B" --format html > "$O/transcript.html" 2> "$O/transcript.err"; echo "html rc=$?"
gitregister show HEAD~1 --json > "$O/show.json" 2>/dev/null
