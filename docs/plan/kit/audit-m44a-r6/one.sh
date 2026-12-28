#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
cutat() { local o f; o=$(st rev-parse "$1:$2"); f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f; python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4])" $f; echo "   loose: $(echo $o | st cat-file --batch 2>&1 | head -c 0; echo $o | st cat-file --batch >/dev/null 2>&1; echo "cat-file --batch $?")"; }
for p in "refs/register/ledger format" "refs/register/ledger $(echo sessions)"; do loose_too; set -- $p; path=$2; [ $path = sessions ] && path=$(st ls-tree -r --name-only refs/register/ledger | grep ^sessions | head -1)
echo "## ledger blob cut: ${path:0:12}"; cutat $1 "$path"; W=500 say repair; F='leftovers|packing|remains|captures' say repair; done
echo "## session manifest cut: following the advice"; loose_too; ref=$(st for-each-ref --format='%(refname)' refs/register/sessions | head -1); cutat $ref "$(st ls-tree -r --name-only $ref | grep manifest | head -1)"
F='remains|sessions' say repair; st update-ref --no-deref -d $ref; F='.' say repair; r "$D/a" gitregister sessions | sed 's/[0-9a-f]\{40,64\}/<id>/g' | head; F='.' W=200 say verify
echo "## the same; instead the loose file is taken away"; loose_too; ref=$(st for-each-ref --format='%(refname)' refs/register/sessions | head -1); path=$(st ls-tree -r --name-only $ref | grep manifest | head -1); cutat $ref $path; F='sessions' say repair; o=$(st rev-parse $ref:$path); rm -f $S/objects/${o:0:2}/${o:2}; F='sessions|packing|remains' say repair
