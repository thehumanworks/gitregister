#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
for kind in "empty blob" "garbage blob" "cut blob" "empty tree" "cut tree" "empty commit"; do for oom in no yes; do
loose_too; spoil $kind; echo "## E $kind, memory short: $oom"; [ $oom = yes ] && touch "$D/oom"
say repair; end; F='leftovers|remains' say repair --nothing-running; end; rm -f "$D/oom"; F='fail|pass|problem|missing' W=200 say verify
done; done
