#!/usr/bin/env bash
# REQ-NFR-001: the workspace has no third-party crates.
# A package in Cargo.lock that has a `source` line comes from a registry or a git URL.
set -u
cd "$(dirname "$0")/../.." || exit 2
[ -f Cargo.toml ] || exit 0

if ! cargo metadata --format-version 1 --locked --offline >/dev/null 2>/tmp/gitregister-deps.$$; then
  echo "Cargo.lock is missing or out of date (cargo metadata --locked failed):"
  tail -5 /tmp/gitregister-deps.$$; rm -f /tmp/gitregister-deps.$$
  exit 1
fi
rm -f /tmp/gitregister-deps.$$

external="$(awk '
  /^\[\[package\]\]/ { name = "" }
  /^name = /          { gsub(/"/, "", $3); name = $3 }
  /^source = /        { print name }
' Cargo.lock | sort -u)"

if [ -n "$external" ]; then
  echo "Third-party crates are not allowed (docs/spec/DECISIONS.md D5). Found:"
  printf '  %s\n' $external
  echo "Remove the dependency and write the code in the workspace, or ask the architect."
  exit 1
fi
exit 0
