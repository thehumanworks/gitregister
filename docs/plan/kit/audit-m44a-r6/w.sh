#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
# cuts or empties one object that $1 lists as path: spoilat kind ref path
spoilat() { local o f; o=$(st rev-parse "$2:$3"); f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f; case $1 in empty) : > $f;; cut) python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4])" $f;; esac; }
lfile() { st ls-tree -r --name-only refs/register/ledger | grep "$1" | head -1; }
sref() { st for-each-ref --format='%(refname)' refs/register/sessions | head -1; }
sfile() { st ls-tree -r --name-only $(sref) | grep -v transcript | head -1; }
F='leftovers|remains|captures|sessions|packing|update-ref'
for kind in cut empty; do
echo "## cut ledger blob: $kind"; loose_too; spoilat $kind refs/register/ledger "$(lfile links)"; say repair; end; say repair; F='pass|fail' W=170 say verify
echo "## session's manifest blob: $kind"; loose_too; f=$(sfile); echo "   file $f" | sed 's/[0-9a-f]\{40,64\}/<id>/g'; spoilat $kind $(sref) "$f"; say repair; end; say repair; F='pass|fail|missing' W=300 say verify; done
for file in gc.pid gc.pid.lock; do
echo "## W the only pack waits for $file"; lone; printf '1 another-machine' > "$S/$file"; W=700 F=. say repair; W=3000 F=. say repair --json; W=600 F=leftovers say doctor
F=. W=260 say verify
echo "## W2 waits for $file, everything is loose too, one session blob is empty"; loose_too; spoil empty blob; printf '1 another-machine' > "$S/$file"; W=500 say repair
echo "## W3 the same, a manifest cut"; loose_too; spoilat cut $(sref) "$(sfile)"; printf '1 another-machine' > "$S/$file"; W=500 say repair
echo "## W4 the same, a ledger blob empty"; loose_too; spoilat empty refs/register/ledger "$(lfile links)"; printf '1 another-machine' > "$S/$file"; W=500 say repair
echo "## W5 the same, a tree cut"; loose_too; spoil cut tree; printf '1 another-machine' > "$S/$file"; W=500 say repair
rm -f "$S/$file"; done
echo "## J the user's environment"; loose_too; spoil empty blob
W=200 F='leftovers' ; out=$(cd "$D/a"; env -i PATH="$D/bin:/usr/bin:/bin" HOME="$D/home" GIT_OBJECT_DIRECTORY="$S/objects" GIT_ALTERNATE_OBJECT_DIRECTORIES="$S/objects" GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=pack.indexVersion GIT_CONFIG_VALUE_0=1 GIT_TRACE=1 GIT_DEFAULT_HASH=sha256 gitregister repair 2>&1); echo "   -> $?"; echo "$out" | sed "s#$D#D#g" | cut -c1-200 | head -3; end; sed "s#$D#D#g;s/[0-9a-f]\{40,64\}/<id>/g" "$D/calls"
echo "## J2 Git alone with these variables"; loose_too; spoil empty blob
for v in A=1 GIT_OBJECT_DIRECTORY=$S/objects GIT_ALTERNATE_OBJECT_DIRECTORIES=$S/objects GIT_DIR=$S GIT_COMMON_DIR=$S; do ( cd $S; env -i PATH=/usr/bin:/bin HOME="$D/home" $v "$G" --git-dir=/dev/null index-pack --object-format=sha1 --no-rev-index -o "$D/x.idx" $X.pack >/dev/null 2>&1; echo "   ${v%%=*}: $?" ); rm -f "$D/x.idx"; done
