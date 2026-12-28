#!/bin/bash
# every single object damaged in turn, and Git makes no index: does the pack stay on a person's word?
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
loose_too; cp -Rp "$D/a" "$D/tmpl"; touch "$D/oom"; kept=0; gone=0
for how in cut4 empty; do for o in $(st rev-list --objects --all | awk '{print $1}' | sort -u); do
rm -rf "$D/a"; cp -Rp "$D/tmpl" "$D/a"; f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f
python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4] if sys.argv[2]=='cut4' else b'')" $f $how
r "$D/a" gitregister repair --nothing-running >/dev/null 2>&1; if [ -e $X.pack ]; then kept=$((kept+1)); else gone=$((gone+1)); echo "GONE $how $o"; fi; done; done
echo "kept $kept gone $gone"
rm -rf "$D/a"; cp -Rp "$D/tmpl" "$D/a"; r "$D/a" gitregister repair --nothing-running >/dev/null 2>&1; echo "nothing damaged:"; end
