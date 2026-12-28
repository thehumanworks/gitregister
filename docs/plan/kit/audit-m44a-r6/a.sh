#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
F='leftovers|remains|update-ref|packing'
echo "## A own refs"; lone; touch "$D/oom"; say repair; say repair --nothing-running; end; rm "$D/oom"; say repair; F=. W=160 say verify
echo "## B refs/heads/mine"; fresh; alone b; mkdir -p $S/refs/heads; echo $C > $S/refs/heads/mine; touch "$D/oom"; say repair --nothing-running; end; rm "$D/oom"; F='pass|fail' W=160 say verify; say repair; end
echo "## B2 HEAD"; fresh; alone b2; echo $C > $S/HEAD; touch "$D/oom"; say repair --nothing-running; end
echo "## B3 a broken ref of a person beside a pack that nobody needs"; fresh; alone b3; mkdir -p $S/refs/heads; echo garbage > $S/refs/heads/mine; touch "$D/oom"; say repair --nothing-running; end
echo "## C a ref of a remote's copy"; fresh; alone c; f=$S/refs/register/remotes/origin/sessions/8d; mkdir -p $f; echo $C > $f/8d078adc21dbf6e92ce456a5b031aa26dd042cb372056ab2dcfecfbb7abab201; touch "$D/oom"; say repair --nothing-running; end
echo "## D a temporary ref"; fresh; alone d; f=$S/refs/register/tmp/1766430000000000000-2-3; mkdir -p $f; echo $C > $f/8d078adc21dbf6e92ce456a5b031aa26dd042cb372056ab2dcfecfbb7abab201; touch "$D/oom"; say repair --nothing-running; end
echo "## N needed by nobody"; fresh; alone n; touch "$D/oom"; say repair --nothing-running; end
for h in garbage "ref: foo" "ref: refs/heads/none" ""; do echo "## K HEAD is '$h'"; fresh; alone k; printf '%s\n' "$h" > $S/HEAD; touch "$D/oom"; F=. W=220 say repair --nothing-running; end; done
