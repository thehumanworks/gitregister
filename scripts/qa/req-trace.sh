#!/usr/bin/env bash
# Requirement traceability.
#
#   scripts/qa/req-trace.sh                    every REQ-… named in code or tests exists in the spec
#                                              (an ID counts as tested only inside test code)
#   scripts/qa/req-trace.sh --required FILE    also: every ID listed in FILE is named by at least one test
#   scripts/qa/req-trace.sh --report           print the coverage table and exit 0
#
# A reference to a requirement that is not in docs/spec/PRODUCT.md usually means
# invented scope. Report it; do not add the requirement yourself.
set -u
cd "$(dirname "$0")/../.." || exit 2
spec=docs/spec/PRODUCT.md
id_re='REQ-[A-Z]+-[0-9]{3}'

spec_ids="$(grep -oE "\*\*$id_re\*\*" "$spec" | grep -oE "$id_re" | sort -u)"
# An ID counts as covered only where it is named by a test: in a tests/ directory, or in a
# src file after its `#[cfg(test)]` line. IDs in other code are still checked for existence.
all_used="$( { [ -d crates ] && grep -RhoE "$id_re" crates; [ -d tests ] && grep -RhoE "$id_re" tests; } 2>/dev/null | sort -u)"
used="$( {
  find crates tests -type f -name '*.rs' -path '*/tests/*' -print0 2>/dev/null | xargs -0 -r grep -hoE "$id_re"
  find crates -type f -name '*.rs' -path '*/src/*' -print0 2>/dev/null | xargs -0 -r awk '
    FNR == 1 { in_tests = 0 }
    /#\[cfg\(test\)\]/ { in_tests = 1 }
    in_tests { while (match($0, /REQ-[A-Z]+-[0-9][0-9][0-9]/)) { print substr($0, RSTART, RLENGTH); $0 = substr($0, RSTART + RLENGTH) } }'
} 2>/dev/null | sort -u)"

bad=0
unknown="$(comm -13 <(printf '%s\n' "$spec_ids") <(printf '%s\n' "$all_used") | grep . || true)"
if [ -n "$unknown" ]; then
  echo "These requirement IDs are used in code or tests but are not in $spec:"
  printf '  %s\n' $unknown
  bad=1
fi

total="$(printf '%s\n' "$spec_ids" | grep -c . || true)"
covered="$(comm -12 <(printf '%s\n' "$spec_ids") <(printf '%s\n' "$used") | grep -c . || true)"

case "${1:-}" in
  --report)
    echo "covered $covered of $total requirements"
    comm -23 <(printf '%s\n' "$spec_ids") <(printf '%s\n' "$used") | sed 's/^/  untested: /'
    exit 0 ;;
  --required)
    list="${2:?file}"
    [ -f "$list" ] || { echo "$list is missing"; exit 1; }
    required="$(grep -oE "$id_re" "$list" | sort -u)"
    missing="$(comm -23 <(printf '%s\n' "$required") <(printf '%s\n' "$used") | grep . || true)"
    if [ -n "$missing" ]; then
      echo "These requirements are due (listed in $list) and no test names them:"
      printf '  %s\n' $missing
      bad=1
    fi ;;
esac
exit "$bad"
