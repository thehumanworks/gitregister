#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/lib.sh"; W=700
echo "## 1. an empty loose file beside a whole pack"; fresh; o=$(obj $(sess 1) transcript); mkdir -p $(dirname $(f $o)); : > $(f $o)
W=330 say $D/a doctor | grep -E "\->|leftovers|fix"; say $D/a repair; say $D/a verify; echo "   the file: $([ -e $(f $o) ] && echo there || echo gone)"; say $D/a repair
echo "## 2. every copy in the pack is damaged, under a .keep, and every single copy is whole"; both; echo reason > $X.keep; cp $X.idx $D/idx
allinpack; echo "   git fsck ends with $(st fsck >/dev/null 2>&1; echo $?)"
say $D/a repair; say $D/a verify; ls $P | hide | sed 's/^/    /'; say $D/a repair
echo "## 3. a purge beside a cut file that the other session needs, of which there is no other copy"; loose_only; o=$(obj $(sess 1) transcript); s=codex:7; r $D/a gitregister transcript codex:7 2>/dev/null | grep -q "text of 7" ; st cat-file -p $o | grep -aq "text of 7" && s=codex:1
cp $(f $o) $D/whole; spoil $(f $o) cut4; say $D/a purge $s; say $D/a status; say $D/a repair; rm -f $(f $o); cp $D/whole $(f $o); say $D/a purge $s; say $D/a verify
echo "## 4. the same, and the file is no object at all"; loose_only; o=$(obj $(sess 1) transcript); s=codex:7; st cat-file -p $o | grep -aq "text of 7" && s=codex:1
spoil $(f $o) garbage; say $D/a purge $s
