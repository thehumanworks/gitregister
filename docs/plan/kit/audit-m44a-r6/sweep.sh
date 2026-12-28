#!/bin/bash
# every single object damaged in turn, beside the good pack without its index. usage: sweep.sh git binary
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
loose_too; cp -Rp "$D/a" "$D/tmpl"
NAMES=$(st rev-list --objects --all | sort -u | awk '{print $1":"$2}')
for how in cut4 half; do for n in $NAMES; do o=${n%%:*}; name=${n#*:}
rm -rf "$D/a"; cp -Rp "$D/tmpl" "$D/a"; f=$S/objects/${o:0:2}/${o:2}; t=$(st cat-file -t $o); chmod u+w $f
python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4] if sys.argv[2]=='cut4' else b[:len(b)//2])" $f $how
out=$(r "$D/a" gitregister repair 2>&1); s=$?; out2=$(r "$D/a" gitregister repair --nothing-running 2>&1); s2=$?; r "$D/a" gitregister verify >/dev/null 2>&1; v=$?
m=$(echo "$out" | grep -c "update-ref"); l=$(echo "$out" | grep -c "copy of the register"); i=$(echo "$out" | grep -c "made the index of 1"); g=$(echo "$out" | grep -c "git gc. failed")
echo "$how $t $(echo "$name" | sed 's/[0-9a-f]\{40,64\}/<id>/g') | index made $i repair $s person $s2 verify $v | advises update-ref $m, copy of ledger $l, gc failed $g"; done; done
