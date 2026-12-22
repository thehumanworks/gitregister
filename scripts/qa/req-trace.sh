#!/usr/bin/env bash
# Requirement traceability.
#
#   scripts/qa/req-trace.sh                    every REQ-… named in code or tests exists in the spec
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
used="$( { [ -d crates ] && grep -RhoE "$id_re" crates; [ -d tests ] && grep -RhoE "$id_re" tests; } 2>/dev/null | sort -u)"

bad=0
unknown="$(comm -13 <(printf '%s\n' "$spec_ids") <(printf '%s\n' "$used") | grep . || true)"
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
