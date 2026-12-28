#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
has() { for o in $C $B; do st cat-file -e $o 2>/dev/null && printf 'there ' || printf 'GONE '; done; echo; }
F='leftovers|remains'
for ref in refs/register/sessions/cd refs/register/ledger/x refs/register/tmp/newer-version; do
echo "## $ref beside a refused pack that only it needs"; fresh; [ $ref = refs/register/ledger/x ] && { echo "   (the ledger is there, so Git refuses this one)"; continue; }; alone q; mkdir -p $S/${ref%/*}; echo $C > $S/$ref; touch "$D/oom"; W=260 say repair; W=330 say repair --nothing-running; end; W=330 say repair --nothing-running; end; rm "$D/oom"; say repair; echo "   commit, blob: $(has)"
echo "## $ref, the pack has its index"; fresh; alone q; st index-pack $X.pack >/dev/null; mkdir -p $S/${ref%/*}; echo $C > $S/$ref; say repair --nothing-running; say repair --nothing-running; echo "   commit, blob: $(has)"
done
echo "## moved out and back"; lone; touch "$D/oom"; say repair --nothing-running; mv $X.pack $D/kept; F=. W=330 say repair; F='pass|fail' say verify; mv $D/kept $X.pack; rm $D/oom; F=. say repair; F='pass|fail' W=80 say verify
echo "## others: moved out"; fresh; alone q; mkdir -p $S/refs/heads; echo $C > $S/refs/heads/mine; touch "$D/oom"; mv $X.pack $D/kept; F=. W=330 say repair;  rm $D/oom; mv $D/kept $X.pack; say repair; echo "   commit, blob: $(has)"
