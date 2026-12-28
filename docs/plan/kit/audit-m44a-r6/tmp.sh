#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
loose_too; spoil empty blob; touch $P/tmp_idx_pack-x-1-2; say repair; end; ls -l $P | awk 'NR>1{print "   "$1, substr($9,1,8), $9 ~ /idx$/ ? "idx":""}'
echo "## two repairs at once"; loose_too; spoil empty blob; r "$D/a" gitregister repair >"$D/o1" 2>&1 & r "$D/a" gitregister repair >"$D/o2" 2>&1; wait; grep -h leftovers "$D/o1" "$D/o2"; end
