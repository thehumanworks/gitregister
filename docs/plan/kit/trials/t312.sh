#!/bin/sh
# Hand trial of M3-12 (a captured session is news for every commit that waits for it), with rewrites.
# $1 = the built binary, $2 = an empty scratch directory, $3 = the directory of gen.py. Run with env -i.
set -u
B="$1"; W="$2"; GEN="$3/gen.py"
mkdir -p "$W/home/.claude/projects/p"; : > "$W/home/gitconfig"
export HOME="$W/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$W/home/gitconfig" GIT_TERMINAL_PROMPT=0 GIT_EDITOR=true
export GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@example.com GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@example.com
G="python3 -I $GEN"
say() { printf '\n=== %s\n' "$*"; }
shown() { printf '%s: ' "$1"; "$B" show "$1" --json 2>&1 | tr -d '\n' | cut -c1-500; echo " [rc $?]"; }
R="$W/r"; git init -q -b main "$R"; cd "$R" || exit 1; R=$(pwd -P); echo one > f; git add f; git commit -q -m first
git --version
"$B" init > "$W/init.out" 2>&1; echo "init rc=$?"
hook() { python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["hooks"][sys.argv[2]][0]["hooks"][0]["command"])' "$HOME/.claude/settings.json" "$1"; }
STOP=$(hook Stop); START=$(hook SessionStart)
ev() { printf '{"session_id":"%s","transcript_path":"%s","cwd":"%s","hook_event_name":"%s"}' "$1" "$2" "$R" "$3" | sh -c "$4"; }

say "1: a commit whose marker names a session that the register does not know; then somebody imports the transcript"
ID=11111111-2222-4333-8444-555555555555; T="$HOME/.claude/projects/p/$ID.jsonl"
$G "$T" "$ID" "$R" prompt "Add a second line to f and commit it"
$G "$T" "$ID" "$R" write "$R/f"; echo two >> f
$G "$T" "$ID" "$R" bash-open "git commit -am second"
CLAUDECODE=1 CLAUDE_CODE_SESSION_ID=$ID git commit -qam second; echo "commit rc=$?"
C=$(git rev-parse --short HEAD)
$G "$T" "$ID" "$R" bash-close "[main $C] second"
sleep 3; "$B" drain >/dev/null 2>&1; echo "drain rc=$?"
echo "--- before the import (no link expected, the session is not known):"; shown HEAD
"$B" status 2>&1 | grep -i "wait\|pending\|event" | cut -c1-160
"$B" import "$T" 2>&1 | cut -c1-200; echo "import rc=$?"
echo "--- right after the import, no drain by hand:"; shown HEAD
sleep 3; echo "--- three seconds later:"; shown HEAD

say "2: the person amends that commit, then squashes it with a commit of their own"
git commit -q --amend -m "second, amended"; echo "amend rc=$?"; sleep 3; shown HEAD
echo y > h; git add h; git commit -qm "h by hand"
GIT_SEQUENCE_EDITOR="sed -i.bak -e '2s/^pick/squash/'" git rebase -q -i HEAD~2; echo "squash rc=$?"; git log --oneline | cut -c1-60
sleep 3; shown HEAD

say "3: a session with hooks commits; the person amends at once; then two amends in a row"
ID2=22222222-3333-4444-8555-666666666666; T2="$HOME/.claude/projects/p/$ID2.jsonl"
$G "$T2" "$ID2" "$R" prompt "Create g and commit it"
ev "$ID2" "$T2" SessionStart "$START"
$G "$T2" "$ID2" "$R" write "$R/g"; echo x > g; git add g
$G "$T2" "$ID2" "$R" bash-open "git commit -m g"
CLAUDECODE=1 CLAUDE_CODE_SESSION_ID=$ID2 git commit -qm g; echo "commit rc=$?"
git commit -q --amend -m "g, amended at once"; echo "amend rc=$?"
C=$(git rev-parse --short HEAD)
$G "$T2" "$ID2" "$R" bash-close "[main $C] g"
ev "$ID2" "$T2" Stop "$STOP"; sleep 5
echo "--- the amended commit (amend-at-once is the case of packet M3-15):"; shown HEAD
git commit -q --amend -m "g, amended twice"; git commit -q --amend -m "g, amended three times"; sleep 4; shown HEAD

say "4: a marker commit of an unknown session, amended before the session is found, then imported"
ID3=33333333-4444-4555-8666-777777777777; T3="$HOME/.claude/projects/p/$ID3.jsonl"
$G "$T3" "$ID3" "$R" prompt "Create k and commit it"
$G "$T3" "$ID3" "$R" write "$R/k"; echo x > k; git add k
$G "$T3" "$ID3" "$R" bash-open "git commit -m k"
CLAUDECODE=1 CLAUDE_CODE_SESSION_ID=$ID3 git commit -qm k; C=$(git rev-parse --short HEAD)
$G "$T3" "$ID3" "$R" bash-close "[main $C] k"
sleep 2; "$B" drain >/dev/null 2>&1
git commit -q --amend -m "k, amended before the session was known"; sleep 2
"$B" import "$T3" 2>&1 | cut -c1-200; sleep 3; shown HEAD

say "sessions, status, verify, doctor"
"$B" sessions 2>&1 | cut -c1-160; "$B" status 2>&1 | cut -c1-160 | head -16
"$B" verify >/dev/null 2>&1; echo "verify rc=$?"
"$B" doctor 2>&1 | grep -v -i "^ *ok\|^ok" | cut -c1-160 | head -8
echo "--- log kinds"; cut -d' ' -f2-3 .git/register/log 2>/dev/null | sort | uniq -c | head -20
echo "register refs in the repository: $(git for-each-ref | grep -c register)"; git status --short | head -5
sleep 2; echo "processes left: $(ps -axo pid,command | grep "$W" | grep -v grep | grep -v t312.sh | wc -l | tr -d ' ')"
