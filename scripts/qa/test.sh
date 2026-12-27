#!/usr/bin/env bash
# Runs the test suites. `fast` leaves out the end-to-end package, which drives real git.
set -u
cd "$(dirname "$0")/../.." || exit 2
mode="${1:-fast}"
if [ "$mode" = fast ]; then
  if cargo metadata --format-version 1 --no-deps --locked --offline 2>/dev/null | grep -q '"name":"e2e"'; then
    exec cargo test --workspace --locked --exclude e2e
  fi
  exec cargo test --workspace --locked
fi
cargo build --workspace --locked || exit 1
# Tests with a long sweep (the purge's steps under every kill) sample it unless this is set (DECISIONS D90).
export GITREGISTER_TESTS=whole
exec cargo test --workspace --locked
