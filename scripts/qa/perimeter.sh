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
exit "$bad"
