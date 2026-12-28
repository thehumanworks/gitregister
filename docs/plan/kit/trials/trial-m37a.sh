#!/bin/sh
# Hand trial of rewrites: amend, two amends, rebase of three, squash, aborted rebase.
set -u
T=/Users/tomas/experiments/gitregister/.work/trial-m37a
B=/nix/store/67sfsm8ck2a4hdhb8mn685c9c8p1hn6l-gitregister-0.1.0/bin
G=/nix/store/348mivsp9dx5q2mxc1244ah7gqzd3mkk-git-2.56.1/bin
run() { env -i PATH="$B:$G:/usr/bin:/bin" HOME="$T/home" GIT_EDITOR=true "$@"; }
agent() { env -i PATH="$B:$G:/usr/bin:/bin" HOME="$T/home" GIT_EDITOR=true CLAUDECODE=1 CLAUDE_CODE_SESSION_ID="$1" git -C "$T/shop" commit -q -m "$2"; }
say() { printf '\n== %s\n' "$1"; }
links() { run gitregister -C "$T/shop" drain >/dev/null 2>&1; for c in "$@"; do printf '%s: ' "$c"; run gitregister -C "$T/shop" show "$c" --json 2>&1 | tr -d '\n' | cut -c1-420; echo; done; }
run git init -q -b main "$T/shop"; cd "$T/shop" || exit 1
run git config user.name Trial; run git config user.email trial@example.invalid
echo 0 > base; run git add base; run git commit -q -m base
run gitregister init >/dev/null 2>&1; echo "init rc=$?"
say "1 agent commit, then amend by a person"
echo 1 > a; run git add a; agent 11111111-1111-4111-8111-111111111111 "a by agent"
links HEAD
run git commit -q --amend -m "a, amended"; links HEAD
say "2 two amends in a row"
echo 1b >> a; run git add a; run git commit -q --amend --no-edit; echo 1c >> a; run git add a; run git commit -q --amend --no-edit; links HEAD
say "3 rebase of three (b by agent, c manual link, d plain) onto a new base commit"
run git checkout -q -b work
echo 2 > b; run git add b; agent 22222222-2222-4222-8222-222222222222 "b by agent"
echo 3 > c; run git add c; run git commit -q -m c; run gitregister link HEAD my-agent:run_3 >/dev/null 2>&1
echo 4 > d; run git add d; run git commit -q -m d
run git checkout -q main; echo 9 > z; run git add z; run git commit -q -m z; run git checkout -q work
run git rebase -q main; echo "rebase rc=$?"; links HEAD~2 HEAD~1 HEAD
say "4 squash of the three into one"
run env GIT_SEQUENCE_EDITOR="sed -i.bak -e '2,3s/^pick/squash/'" git rebase -q -i main; echo "squash rc=$?"; run git log --oneline main..HEAD | cut -c1-60; links HEAD
say "5 aborted rebase"
echo 5 > e; run git add e; agent 55555555-5555-4555-8555-555555555555 "e by agent"; before=$(run git rev-parse HEAD)
run git checkout -q main; echo conflict > e; run git add e; run git commit -q -m "e on main"; run git checkout -q work
run git rebase -q main >/dev/null 2>&1; echo "rebase rc=$? (conflict expected)"; run git rebase --abort; after=$(run git rev-parse HEAD); [ "$before" = "$after" ] && echo "HEAD as before"; links HEAD
say "status, verify, doctor"
run gitregister status 2>&1 | cut -c1-160 | head -14; run gitregister verify >/dev/null 2>&1; echo "verify rc=$?"; run gitregister doctor 2>&1 | grep -v -i -E "^ok|pass" | cut -c1-160 | head -8
ps -axo pid,command | grep "$T" | grep -v grep | wc -l
