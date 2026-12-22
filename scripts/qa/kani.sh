#!/usr/bin/env bash
# REQ-VER-003: model-check the kernel properties with Kani. The harnesses are the
# crate verification/proofs; the product crates know nothing about them.
#
#   scripts/qa/kani.sh                    every harness; fails unless each one listed in
#                                         verification/harnesses.txt is verified and no
#                                         harness is missing from that list
#   scripts/qa/kani.sh --harness NAME     one harness, while working on it (any Kani option)
#
# Kani and its Rust toolchain come from the dev shell (nix/kani.nix). Exit 77: not available.
. "$(dirname "$0")/../lib/devshell.sh"
set -u
cd "$(dirname "$0")/../.." || exit 2
[ -f verification/proofs/Cargo.toml ] || { echo "verification/proofs is missing"; exit 1; }
command -v cargo-kani >/dev/null 2>&1 || { echo "cargo-kani is not available (it comes from the Nix dev shell)"; exit 77; }

# A harness that is too large for the solver does not fail: it runs for hours and takes all
# the memory there is. So each harness has a time limit (KANI_HARNESS_TIMEOUT, default 10m).
# A harness that hits it is not verified; make it smaller or split it, never raise the limit
# to get a pass.
run() {
  cargo kani --manifest-path verification/proofs/Cargo.toml --target-dir target/kani-proofs \
    -Z unstable-options --harness-timeout "${KANI_HARNESS_TIMEOUT:-10m}" "$@"
}
if [ "$#" -gt 0 ]; then run "$@"; exit $?; fi

list=verification/harnesses.txt
[ -f "$list" ] || { echo "$list is missing"; exit 1; }
log="$(mktemp)"
trap 'rm -f "$log"' EXIT
run >"$log" 2>&1
rc=$?

# Kani prints "Checking harness <name>..." and later the verdict of that harness.
verified="$(awk '
  /^Checking harness / { name = $3; sub(/\.\.\.$/, "", name) }
  /^VERIFICATION:- SUCCESSFUL/ { if (name != "") print name; name = "" }
  /^VERIFICATION:- FAILED/ { name = "" }' "$log" | sort -u)"
seen="$(sed -nE 's/^Checking harness (.*)\.\.\.$/\1/p' "$log" | sort -u)"
wanted="$(grep -vE '^[[:space:]]*(#|$)' "$list" | awk '{ print $2 }' | sort -u)"

bad=0
missing="$(comm -23 <(printf '%s\n' "$wanted") <(printf '%s\n' "$verified") | grep . || true)"
if [ -n "$missing" ]; then
  echo "Listed in $list and not verified:"; printf '  %s\n' $missing; bad=1
fi
unlisted="$(comm -13 <(printf '%s\n' "$wanted") <(printf '%s\n' "$seen") | grep . || true)"
if [ -n "$unlisted" ]; then
  echo "Harnesses that $list does not list (the architect adds them):"; printf '  %s\n' $unlisted; bad=1
fi
if [ "$rc" -ne 0 ] || [ "$bad" -ne 0 ]; then
  grep -E '^(Checking harness|VERIFICATION|Failed Checks|error|Complete|Verification failed|.*[Tt]imed? ?out)' "$log" | tail -40
  [ "$rc" -ne 0 ] && [ "$bad" -eq 0 ] && tail -20 "$log"
  exit 1
fi
grep -E '^Complete' "$log" | tail -1
echo "verified: $(printf '%s\n' "$verified" | grep -c .) of $(printf '%s\n' "$wanted" | grep -c .) listed harnesses"
