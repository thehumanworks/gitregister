#!/usr/bin/env bash
# REQ-VER-005: every crate is listed in verification/perimeter.toml with its level,
# pure crates carry the no-panic lint policy, and no level is lower than at HEAD.
set -u
cd "$(dirname "$0")/../.." || exit 2
file=verification/perimeter.toml
[ -f "$file" ] || { echo "$file is missing"; exit 1; }
[ -d crates ] || exit 0

bad=0
level_in() { sed -nE "s/^$2[[:space:]]*=[[:space:]]*\"([a-z+]+)\".*/\1/p" <<<"$1" | head -1; }
rank() { case "$1" in shell) echo 1 ;; pure) echo 2 ;; pure+checked) echo 3 ;; *) echo 0 ;; esac; }
now="$(cat "$file")"
before="$(git show "HEAD:$file" 2>/dev/null || true)"

for dir in crates/*/; do
  name="$(basename "$dir")"
  [ -f "$dir/Cargo.toml" ] || continue
  level="$(level_in "$now" "$name")"
  if [ "$(rank "$level")" -eq 0 ]; then
    echo "crate '$name' has no valid level in $file (shell, pure, pure+checked). Ask the architect."; bad=1; continue
  fi
  old="$(level_in "$before" "$name")"
  if [ -n "$old" ] && [ "$(rank "$level")" -lt "$(rank "$old")" ] && [ "${PERIMETER_CHANGE_OK:-0}" != 1 ]; then
    echo "crate '$name' went from $old to $level. The perimeter never shrinks without a decision (REQ-VER-005)."; bad=1
  fi
  if [ "$(rank "$level")" -ge 2 ]; then
    root="$dir/src/lib.rs"
    for lint in unwrap_used expect_used panic unreachable indexing_slicing arithmetic_side_effects; do
      grep -q "clippy::$lint" "$root" 2>/dev/null || { echo "$root must deny clippy::$lint outside tests (REQ-VER-001)"; bad=1; }
    done
  fi
done

# The proof harnesses are part of the perimeter: none disappears and no bound goes down.
# A bound is `#[kani::unwind(N)]` on a harness or a `const NAME: usize = N;` in the crate.
proofs=verification/proofs/src
bounds() { # prints "<file>:<name> <number>" for each harness and each bound constant
  awk -v file="$1" '
    /#\[kani::proof/ { proof = 1 }
    /#\[kani::unwind\(/ { n = $0; sub(/.*unwind\(/, "", n); sub(/\).*/, "", n); unwind = n }
    /^[[:space:]]*(pub[[:space:]]+)?const[[:space:]]+[A-Z0-9_]+:[[:space:]]*usize[[:space:]]*=/ {
      name = $0; sub(/.*const[[:space:]]+/, "", name); sub(/:.*/, "", name)
      n = $0; sub(/.*=[[:space:]]*/, "", n); sub(/;.*/, "", n); gsub(/_/, "", n)
      print file ":" name, n
    }
    /^[[:space:]]*(pub[[:space:]]+)?fn[[:space:]]/ {
      if (proof) { name = $0; sub(/.*fn[[:space:]]+/, "", name); sub(/[^A-Za-z0-9_].*/, "", name); print file ":" name, (unwind == "" ? 0 : unwind) }
      proof = 0; unwind = ""
    }'
}
if git rev-parse -q --verify HEAD >/dev/null 2>&1; then
  old_bounds="$(git ls-tree -r --name-only HEAD -- "$proofs" 2>/dev/null | grep '\.rs$' | while read -r f; do git show "HEAD:$f" | bounds "$f"; done)"
  new_bounds="$( [ -d "$proofs" ] && find "$proofs" -name '*.rs' | sort | while read -r f; do bounds "$f" <"$f"; done)"
  while read -r key was; do
    [ -n "$key" ] || continue
    is="$(awk -v k="$key" '$1 == k { print $2; exit }' <<<"$new_bounds")"
    [ "${PERIMETER_CHANGE_OK:-0}" = 1 ] && continue
    if [ -z "$is" ]; then
      echo "proof harness or bound '$key' is gone. Harnesses are moved or removed only by a decision of the architect (REQ-VER-005)."; bad=1
    elif [[ "$was" =~ ^[0-9]+$ && "$is" =~ ^[0-9]+$ ]] && [ "$is" -lt "$was" ]; then
      echo "bound '$key' went from $was to $is. A bound never goes down to get a pass (REQ-VER-005)."; bad=1
    fi
  done <<<"$old_bounds"
fi
exit "$bad"
