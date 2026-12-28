#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
loose_too; cp -Rp "$D/a" "$D/tmpl"; IDS=$(st rev-list --objects --all | awk '{print $1}' | sort -u); touch "$D/oom"
for how in cut4 empty gone; do for o in $IDS; do for m in "" "--nothing-running"; do
rm -rf "$D/a"; cp -Rp "$D/tmpl" "$D/a"; f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f
case $how in cut4) python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4])" $f;; empty) : > $f;; gone) rm -f $f;; esac
out=$(r "$D/a" gitregister repair $m 2>&1); s=$?
echo "$how [$m] -> $s missing $(echo "$out" | grep -c missing) damaged $(echo "$out" | grep -c damaged) update-ref $(echo "$out" | grep -c update-ref) verify $(echo "$out" | grep -c verify) ours $(echo "$out" | grep -c 'the register cannot be read whole') others $(echo "$out" | grep -c 'neither the ledger') pack $([ -e $X.pack ] && echo there || echo GONE)"; echo "$out" | grep -E "damaged|verify|missing" | sed "s#$D#D#g;s/[0-9a-f]\{40,64\}/<id>/g" >> "$D/lines"; done; done; done | sort | uniq -c
sort "$D/lines" | uniq -c | cut -c1-420
