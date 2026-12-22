#!/usr/bin/env bash
# Requirement traceability.
#
#   scripts/qa/req-trace.sh                    every REQ-… named in code or tests exists in the spec
#                                              (an ID counts as tested only where a #[test] function names it)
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
# An ID counts as covered only where a test names it: in the comment lines directly above a
# `#[test]` function, or in that function's name (`fn req_link_004_…`). An ID elsewhere in a
# test file (a helper, a module comment, a test body) covers nothing. IDs in other code are
# still checked for existence.
all_used="$( { [ -d crates ] && grep -RhoE "$id_re" crates; [ -d tests ] && grep -RhoE "$id_re" tests; } 2>/dev/null | sort -u)"
used="$(find crates tests -type f -name '*.rs' -print0 2>/dev/null | xargs -0 -r awk '
  FNR == 1 { ids = ""; is_test = 0 }
  /^[[:space:]]*\/\// {
    line = $0
    while (match(line, /REQ-[A-Z]+-[0-9][0-9][0-9]/)) { ids = ids substr(line, RSTART, RLENGTH) "\n"; line = substr(line, RSTART + RLENGTH) }
    next
  }
  /^[[:space:]]*#\[/ { if ($0 ~ /#\[test\]/) is_test = 1; next }
  /^[[:space:]]*(pub[[:space:]]+)?fn[[:space:]]/ {
    if (is_test) {
      printf "%s", ids
      line = $0
      while (match(line, /req_[a-z]+_[0-9][0-9][0-9]/)) {
        id = toupper(substr(line, RSTART, RLENGTH)); gsub(/_/, "-", id); print id
        line = substr(line, RSTART + RLENGTH)
      }
    }
    ids = ""; is_test = 0; next
  }
  { ids = ""; is_test = 0 }' 2>/dev/null | sort -u)"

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
