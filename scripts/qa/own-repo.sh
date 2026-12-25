#!/usr/bin/env bash
# No test may leave a register or a gitregister hook in a repository that holds this tree: neither in the tree's own
# repository nor in one further up (a clone under .work/ lies inside the project's repository). On 2026-12-23 a test
# run whose TMPDIR lay inside the project made both in the project's own .git, and nobody saw it for two days.
# Prints what it found and ends with 1; prints nothing and ends with 0 when all is clean or there is no repository
# (a Nix build).
set -u
found=0
dir="$(pwd -P)"
while [ -n "$dir" ] && [ "$dir" != / ]; do
  if [ -d "$dir/.git" ]; then
    git_dir="$dir/.git"
    if [ -e "$git_dir/register" ]; then
      echo "a register in a repository that holds this tree: $git_dir/register"
      found=1
    fi
    for hook in "$git_dir"/hooks/*; do
      [ -f "$hook" ] || continue
      case "$hook" in *.sample) continue ;; esac
      if grep -q gitregister "$hook" 2>/dev/null; then
        echo "a gitregister hook in a repository that holds this tree: $hook"
        found=1
      fi
    done
  fi
  dir="$(dirname "$dir")"
done
if [ "$found" -ne 0 ]; then
  echo "A test wrote outside its own directory (was TMPDIR inside the repository?). Do not delete it: say so in your report."
  exit 1
fi
exit 0
