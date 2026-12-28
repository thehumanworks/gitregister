#!/bin/bash
# two clones and a bare remote; a purge; a remote that refuses and then accepts
G=$1; BIN=$2; . "$(dirname "$0")/lib.sh"; W=300
q() { r "$@" >/dev/null 2>&1 || echo "FAILED: $*"; }
mkdir $D/first; q $D/first git init; q $D/first git commit --allow-empty -m one; q $D git init --bare remote.git
q $D/first git remote add origin $D/remote.git; q $D/first git push -u origin main; q $D git clone $D/remote.git second
for c in first second; do q $D/$c gitregister init; tr_ 1 $D/$c "zorblax"; q $D/$c gitregister import $D/t1.jsonl; q $D/$c gitregister link HEAD codex:1; done
tr_ 2 $D/first "quagga"; q $D/first gitregister import $D/t2.jsonl; q $D/first gitregister link HEAD codex:2; rm $D/t*.jsonl
word() { for w in first second remote.git; do printf '    word in %-10s ' $w; n=0; S=$D/$w; [ -d $S/.git ] && S=$S/.git/register/store.git
  for o in $(r $S git cat-file --batch-all-objects --batch-check='%(objectname)'); do r $S git cat-file -p $o 2>/dev/null | grep -aq zorblax && n=$((n+1)); done; f=$(grep -rla zorblax $D/$w 2>/dev/null | wc -l); echo "objects $n, plain files $f, refs $(r $S git for-each-ref refs/register/sessions | wc -l)"; done; }
for c in first second; do say $D/$c share origin all; say $D/$c sync; done; word
echo "# the remote refuses"; printf '#!/bin/sh\necho no pushes today >&2\nexit 1\n' > $D/remote.git/hooks/pre-receive; chmod +x $D/remote.git/hooks/pre-receive
say $D/first purge codex:1; word; say $D/first status; say $D/first show HEAD
echo "# the remote accepts"; rm $D/remote.git/hooks/pre-receive
say $D/first purge codex:1; word; say $D/first show HEAD
echo "# the other clone"; say $D/second show HEAD; say $D/second sync; say $D/second show HEAD; word
echo "# again"; say $D/first purge codex:1; say $D/second purge codex:1; tr_ 1 $D/first "zorblax"; say $D/first import $D/t1.jsonl; say $D/first sync
for c in first second; do say $D/$c verify; W=200 say $D/$c doctor | grep -E "store|leftovers|ledger|->"; done
