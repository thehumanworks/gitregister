#!/usr/bin/env bash
# First-prompt trial (M2-8). t28.sh <binary> <empty scratch dir>
set -u
B=$1; W=$2; HERE=$(cd "$(dirname "$0")" && pwd)
unset CLAUDECODE CLAUDE_CODE_SESSION_ID CLAUDE_CONFIG_DIR CODEX_HOME
export HOME=$W/home; mkdir -p "$HOME" "$W/repo"
cd "$W/repo" || exit 9
git init -q -b main . && git config user.name T && git config user.email t@example.invalid
echo a > a.txt && git add a.txt && git commit -q -m first
S=11111111-2222-4333-8444-555555555555
T=$W/t.jsonl
LONG=$(python3 -I -c 'print("Add a file called b.txt and explain why. " + "word " * 400)')
python3 -I "$HERE/gen.py" "$T" $S "$W/repo" prompt "$LONG"
python3 -I "$HERE/gen.py" "$T" $S "$W/repo" write "$W/repo/b.txt"
echo x > b.txt && git add b.txt && git commit -q -m second
echo "== import"; "$B" import "$T"; echo "rc=$?"
echo "== link"; "$B" link HEAD $S; echo "rc=$?"
echo "== show HEAD"; "$B" show HEAD | cut -c1-200; echo "rc=${PIPESTATUS[0]}"
echo "== show --json (keys of the session)"; "$B" show HEAD --json | python3 -I -c '
import json,sys
d=json.load(sys.stdin)
def walk(x,p=""):
    if isinstance(x,dict):
        for k,v in x.items():
            if "rompt" in k: print(p+k, "=", (json.dumps(v)[:160]))
            walk(v,p+k+".")
    elif isinstance(x,list):
        for v in x[:3]: walk(v,p+"[].")
walk(d)'
echo "== sessions"; "$B" sessions | cut -c1-200; echo "rc=${PIPESTATUS[0]}"
