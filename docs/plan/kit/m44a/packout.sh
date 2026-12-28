#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/lib.sh"
for w in transcript manifest; do echo "## $w damaged only in the indexed pack; pack out, unpack -r, ref out, import"; fresh; ref=$(sess 2); inpack $(obj $ref $w)
mkdir -p $D/kept; rm -f $D/kept/*; mv $X.* $D/kept/; st unpack-objects -r < $D/kept/$(basename $X).pack 2>&1 | hide | tail -4
st update-ref --no-deref -d $ref; for n in 1 7; do say $D/a import $D/t$n.jsonl; done; say $D/a verify; say $D/a repair; say $D/a verify; done
