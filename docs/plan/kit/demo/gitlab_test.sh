#!/bin/sh
# The sharing test against a real GitLab project. $1 world, $2 https URL of the scratch project, $3 log file.
# Made-up demo data only. Credentials come from glab's helper; nothing here reads or prints a token.
set -u
W="$1"; URL="$2"; L="$3"; : > "$L"
export HOME="$W/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$W/home/gitconfig" GIT_TERMINAL_PROMPT=0 GIT_EDITOR=true
export GIT_AUTHOR_NAME="Sam Demo" GIT_AUTHOR_EMAIL=sam@example.com GIT_COMMITTER_NAME="Sam Demo" GIT_COMMITTER_EMAIL=sam@example.com
A=claude-code:3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b; B=claude-code:8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d
run() { { echo "\$ $*"; "$@" 2>&1; echo "[status $?]"; echo; } >> "$L"; }
cd "$W/tinycache" || exit 1
run git remote add gitlab "$URL"
run git push -q gitlab main
run gitregister share gitlab all
run gitregister private "$A"
run gitregister sync gitlab --dry-run
run gitregister sync gitlab
run git ls-remote gitlab
run gitregister status
run gitregister sync gitlab
rm -rf "$W/teammate-gl"
run git clone -q "$URL" "$W/teammate-gl"
cd "$W/teammate-gl" || exit 1
run gitregister init --no-agents
run gitregister sync origin
run gitregister log
run gitregister show HEAD~1
run gitregister sessions
run gitregister transcript "$B"
run gitregister transcript "$A"
run gitregister verify
