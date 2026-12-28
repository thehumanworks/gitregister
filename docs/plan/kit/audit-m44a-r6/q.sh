#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
hint() { local out; for j in "" --json; do out=$(r "$D/a" gitregister repair --nothing-running $j 2>&1); echo "   repair $j -> $? | ByRegister $(echo "$out" | grep -c 'the register cannot be read whole') | ByOthers $(echo "$out" | grep -c 'neither the ledger nor a session') | missing/update-ref/verify $(echo "$out" | grep -cE 'missing|update-ref|verify') | names $(echo "$out" | grep -cE 'zz-secret|refs/heads|remotes/|refs/tags')"; done
 echo "   the advised for-each-ref:"; r "$D/a" sh -c "git --git-dir='$S' for-each-ref" > "$D/fo" 2> "$D/fe"; echo "      status $?"; sed 's/[0-9a-f]\{40,64\}/<id>/g;s/^/      out /' "$D/fo"; sed 's/[0-9a-f]\{40,64\}/<id>/g;s/^/      err /' "$D/fe"; }
N=$(printf '2%.0s' $(seq 40))
one() { echo "## $1"; fresh; alone q; touch "$D/oom"; }
R=refs/register/remotes/zz-secret/sessions/8d
one "remote's copy, tip only in the pack"; mkdir -p $S/$R; echo $C > $S/$R/8d078adc21dbf6e92ce456a5b031aa26dd042cb372056ab2dcfecfbb7abab201; hint
one "refs/heads/mine, tip only in the pack"; mkdir -p $S/refs/heads; echo $C > $S/refs/heads/mine; hint
one "refs/heads/mine, tip loose, blob only in the pack"; c2=$(printf '100644 blob %s\tf\n' $B | st mktree --missing); c2=$(st commit-tree $c2 -m y </dev/null); mkdir -p $S/refs/heads; echo $c2 > $S/refs/heads/mine; hint
one "refs/heads/mine is garbage"; mkdir -p $S/refs/heads; echo garbage > $S/refs/heads/mine; hint
one "HEAD holds the ID"; echo $C > $S/HEAD; hint
one "a strange name under sessions"; mkdir -p $S/refs/register/sessions/ab; echo $C > $S/refs/register/sessions/ab/x; hint
one "the ledger of a remote and our own session need it"; mkdir -p $S/refs/register/remotes/origin; echo $C > $S/refs/register/remotes/origin/ledger; s=$(st for-each-ref --format='%(refname)' refs/register/sessions | head -1); st pack-refs --all; sed "s#^[0-9a-f]* $s#$C $s#" $S/packed-refs > $D/pr; cp $D/pr $S/packed-refs; hint
