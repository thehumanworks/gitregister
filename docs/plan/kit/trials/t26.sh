set -u
unset CLAUDECODE CLAUDE_CODE_SESSION_ID CODEX_THREAD_ID CLAUDE_CODE_ENTRYPOINT CLAUDE_CONFIG_DIR CODEX_HOME XDG_CONFIG_HOME
B=$1
S=/private/tmp/claude-501/s/316734722964/scratchpad/t35c
W=$S/w.$$; mkdir -p $W/home/.claude/projects/p; : > $W/home/gitconfig
export HOME=$W/home GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=$W/home/gitconfig GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@example.com GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@example.com
G="python3 -I $S/gen.py"
R=$W/r; git init -q -b main $R; cd $R; R=$(pwd -P); echo one > f; git add f; git commit -q -m first
$B init > $W/init.out; echo "init rc=$?"; grep -c 'added to\|created' $W/init.out
CMD=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["hooks"][sys.argv[2]][0]["hooks"][0]["command"])' $HOME/.claude/settings.json Stop)
START=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["hooks"][sys.argv[2]][0]["hooks"][0]["command"])' $HOME/.claude/settings.json SessionStart)
END=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d["hooks"][sys.argv[2]][0]["hooks"][0]["command"])' $HOME/.claude/settings.json SessionEnd)
ev() { printf '{"session_id":"%s","transcript_path":"%s","cwd":"%s","hook_event_name":"%s"}' "$1" "$2" "$R" "$3" | sh -c "$4"; }
echo "=== 1: a session edits a file and commits it"
ID=11111111-2222-4333-8444-555555555555; T=$HOME/.claude/projects/p/$ID.jsonl
$G $T $ID $R prompt "Add a second line to f and commit it"
ev $ID $T SessionStart "$START"
$G $T $ID $R write $R/f; echo two >> f
$G $T $ID $R bash-open "git commit -am second"
CLAUDECODE=1 CLAUDE_CODE_SESSION_ID=$ID git commit -qam second; echo "commit rc=$?"
C=$(git rev-parse --short HEAD)
$G $T $ID $R bash-close "[main $C] second"
ev $ID $T Stop "$CMD"; sleep 5
echo "--- show HEAD, with no drain by hand"; $B show HEAD; echo "show rc=$?"
echo "--- json"; $B show HEAD --json; echo
echo "--- trailer or note on the commit:"; git log -1 --format=%B | cat
echo "=== 2: a session edits g and ends; a person commits g later"
ID2=22222222-3333-4444-8555-666666666666; T2=$HOME/.claude/projects/p/$ID2.jsonl
$G $T2 $ID2 $R prompt "Create g"
ev $ID2 $T2 SessionStart "$START"
$G $T2 $ID2 $R write $R/g; echo x > g
ev $ID2 $T2 Stop "$CMD"; ev $ID2 $T2 SessionEnd "$END"; sleep 3
git add g; git commit -qm "add g by hand"; echo "commit rc=$?"; sleep 5
$B show HEAD; echo "show rc=$?"
echo "=== 3: a person commits a file that no session touched"
echo y > h; git add h; git commit -qm "h alone"; sleep 4; $B show HEAD; echo "show rc=$?"
echo "=== 4: amend and rebase keep the links (lineage)"
git commit -q --amend -m "h alone, amended"; git rebase -q --force-rebase HEAD~3; echo "rebase rc=$?"; sleep 5
$B show HEAD~2; echo "show rc=$?"; $B show HEAD~1 | head -5
echo "=== sessions, status"
$B sessions; $B status; $B status --json; echo
echo "--- log kinds"; cut -d' ' -f2-3 .git/register/log 2>/dev/null | sort | uniq -c
echo "register refs in the repository: $(git for-each-ref | grep -c register)"; git status --short
echo "--- transcript of session 1 (last lines)"; $B transcript claude-code:$ID | tail -8
echo "=== 5: verify"
$B verify; echo "verify rc=$?"
$B verify --json; echo; echo "verify json rc=$?"
$B verify --full; echo "verify --full rc=$?"
echo "=== 6: repair on a healthy register"
$B repair; echo "repair rc=$?"
echo "=== 7: leftovers: a failed event, a tmp pack, a drains file"
REG=$R/.git/register
/bin/ls $REG $REG/state | tr '\n' ' '; echo
mkdir -p $REG/events/failed; printf 'not an event' > $REG/events/failed/00000000000000000001-x
: > $REG/store.git/objects/pack/tmp_pack_abc123
mkdir -p $REG/state/drains; printf '99999 host 1' > $REG/state/drains/99999
$B status | head -12; echo "status rc=$?"
$B verify; echo "verify rc=$?"
$B repair; echo "repair rc=$?"
$B repair --nothing-running; echo "repair --nothing-running rc=$?"
$B verify; echo "verify rc=$?"
echo "=== 8: damage: a ledger object removed"
OBJ=$(git --git-dir=$REG/store.git rev-parse refs/register/ledger^{tree}); P=$REG/store.git/objects/$(echo $OBJ | cut -c1-2)/$(echo $OBJ | cut -c3-)
if [ -f "$P" ]; then mv "$P" $W/obj.bak; else echo "tree is packed"; fi
$B verify --full; echo "verify --full rc=$?"
$B show HEAD | head -4; echo "show rc=$?"
$B repair; echo "repair rc=$?"
git status --short; echo "refs in code repo: $(git for-each-ref | grep -c register)"
