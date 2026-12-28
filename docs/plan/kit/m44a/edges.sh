#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/lib.sh"
echo "## a person's ref names nothing"; fresh; mkdir -p $S/refs/heads; echo 2222222222222222222222222222222222222222 > $S/refs/heads/mine; say $D/a repair; say $D/a verify
echo "## a person's ref is garbage"; fresh; mkdir -p $S/refs/heads; echo garbage > $S/refs/heads/mine; say $D/a repair
echo "## two damages: the pack has A whole and A's file is cut, and B has no whole copy (transcript)"; both; a=$(obj $(sess 1) manifest); b=$(obj $(sess 2) transcript); spoil $(f $a) cut4; spoil $(f $b) cut4; inpack $b; echo "A $a B $b" | hide; ls $(f $a) | sed "s#$D#D#"; say $D/a repair; W=3000 say $D/a repair --json
echo "## following the advice"; r $D/a gitregister repair | grep -o 'move "[^"]*"' | sort -u | cut -d'"' -f2 | while read x; do mkdir -p $D/kept; mv $x $D/kept/; done; say $D/a repair
echo "## a transcript cut, no other copy, json"; loose_only; b=$(obj $(sess 2) transcript); spoil $(f $b) cut4; W=4000 say $D/a repair --json; say $D/a doctor
echo "## a ledger blob garbage, no other copy"; loose_only; spoil $(f $(st rev-parse refs/register/ledger:format)) garbage; W=900 say $D/a repair;  W=4000 say $D/a repair --json
echo "## an old commit of the ledger is cut, no other copy"; loose_only; spoil $(f $(st rev-parse refs/register/ledger~1)) half; W=900 say $D/a repair
echo "## the same is gone"; loose_only; rm -f $(f $(st rev-parse refs/register/ledger~1)); W=900 say $D/a repair; say $D/a verify
