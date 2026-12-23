#!/usr/bin/env bash
# REQ-VER-004: every mutant of the kernel, the core and the adapters is caught by a test, or is
# listed as equivalent in verification/mutants-accepted.txt (one `file:line: text`
# per line, as cargo-mutants prints it, with a reason after ` # `).
set -u
cd "$(dirname "$0")/../.." || exit 2
command -v cargo-mutants >/dev/null 2>&1 || { echo "cargo-mutants is not available"; exit 77; }
out="${MUTANTS_OUT:-target/mutants}"
mkdir -p "$out"
cargo mutants --package register-kernel --package register-core --package register-adapters --package register-render --no-shuffle --output "$out" "$@" >"$out/run.log" 2>&1
rc=$?
missed="$out/mutants.out/missed.txt"
# cargo-mutants: 0 all caught, 2 some missed, 3 some timed out. Anything else (4: the tests fail without any
# mutant) is a run that tested nothing, whatever files it left.
case "$rc" in 0|2|3) ;; *) tail -20 "$out/run.log"; echo "cargo mutants did not finish a run (exit $rc)"; exit 1 ;; esac
[ -f "$missed" ] || { tail -20 "$out/run.log"; echo "cargo mutants left no result"; exit 1; }
accepted=verification/mutants-accepted.txt
left="$(grep -vFf <(sed -e 's/ # .*//' -e '/^#/d' -e '/^$/d' "$accepted" 2>/dev/null || true; echo __none__) "$missed" || true)"
if [ -n "$left" ]; then
  echo "mutants that no test caught (write a test, or have the architect accept an equivalent one):"
  echo "$left"
  exit 1
fi
tail -3 "$out/run.log"
exit 0
