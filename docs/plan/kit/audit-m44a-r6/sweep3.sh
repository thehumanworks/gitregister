#!/bin/bash
# as sweep2, but the removal is read from the output, and the list is taken from the good copy
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
loose_too; cp -Rp "$D/a" "$D/tmpl"; IDS=$(st rev-list --objects --all | awk '{print $1}' | sort -u); touch "$D/oom"; kept=0; gone=0
for how in cut4 half empty garbage; do for o in $IDS; do
rm -rf "$D/a"; cp -Rp "$D/tmpl" "$D/a"; f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f
python3 -c "import sys;p,h=sys.argv[1:];b=open(p,'rb').read();open(p,'wb').write({'cut4':b[:-4],'half':b[:len(b)//2],'empty':b'','garbage':b'garbage'}[h])" $f $how
out=$(r "$D/a" gitregister repair --nothing-running 2>&1); if echo "$out" | grep -q 'removed.*unindexed'; then gone=$((gone+1)); echo "GONE $how"; elif echo "$out" | grep -q 'the pack stays'; then kept=$((kept+1)); else echo "OTHER $how"; echo "$out" | head -3 | cut -c1-200; fi; done; done
echo "kept $kept gone $gone"
rm -rf "$D/a"; cp -Rp "$D/tmpl" "$D/a"; echo nothing damaged; F=leftovers say repair --nothing-running
