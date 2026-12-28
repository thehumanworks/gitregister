#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/lib.sh"
for c in 2222222222222222222222222222222222222222 garbage; do echo "## a person's ref is $c, and there is something to pack"; loose_only; mkdir -p $S/refs/heads; echo $c > $S/refs/heads/mine; say $D/a repair; say $D/a repair --nothing-running; done
for w in transcript manifest; do echo "## the $w is only in the pack, and damaged there"; fresh; ref=$(sess 2); inpack $(obj $ref $w); echo x | st hash-object -w --stdin >/dev/null; say $D/a repair; say $D/a verify
 echo "## what that advises for a lost object: the ref goes, and the import"; st update-ref --no-deref -d $ref; for n in 1 7; do say $D/a import $D/t$n.jsonl; done; say $D/a verify; say $D/a repair; done
