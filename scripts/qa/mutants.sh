#!/usr/bin/env bash
# REQ-VER-004: every viable mutant of the kernel, core, adapters and render is caught by a test or
# listed as equivalent in verification/mutants-accepted.txt (one `file:line: text`
# per line, as cargo-mutants prints it, with a reason after ` # `).
set -u
cd "$(dirname "$0")/../.." || exit 2
command -v cargo-mutants >/dev/null 2>&1 || { echo "cargo-mutants is not available"; exit 77; }
out="${MUTANTS_OUT:-target/mutants}"
mkdir -p "$out"
cargo mutants --package register-kernel --package register-core --package register-adapters --package register-render --no-shuffle --output "$out" "$@" >"$out/run.log" 2>&1
rc=$?
result="$out/mutants.out"
missed="$result/missed.txt"
# Only 0 (all caught) and 2 (some missed) can give a complete answer.
# A timeout (3) can leave an empty missed.txt. So can a failed baseline (4).
case "$rc" in 0|2) ;; *) tail -20 "$out/run.log"; echo "cargo mutants did not finish a run (exit $rc)"; exit 1 ;; esac
if ! jq -e --argjson rc "$rc" --rawfile lines "$missed" '
  .end_time != null and .total_mutants > 0 and .timeout == 0 and
  .total_mutants == (.caught + .unviable + .missed) and
  .missed == ($lines | split("\n") | map(select(length > 0)) | length) and
  ((.missed > 0) == ($rc == 2))
' "$result/outcomes.json" >/dev/null; then
  tail -20 "$out/run.log"
  echo "cargo mutants left an incomplete or inconsistent result"
  exit 1
fi
accepted=verification/mutants-accepted.txt
# Compare the entire name, including the replacement. Only entries with a reason count.
left="$(awk '
  FILENAME == ARGV[1] {
    if (match($0, / # [[:space:]]*[^[:space:]]/)) known[substr($0, 1, RSTART-1)] = 1
    next
  }
  !($0 in known) { print }
' "$accepted" "$missed")" || exit 1
if [ -n "$left" ]; then
  echo "mutants that no test caught (write a test, or have the architect accept an equivalent one):"
  echo "$left"
  exit 1
fi
tail -3 "$out/run.log"
exit 0
