#!/usr/bin/env bash
# REQ-TOOL-003: install outside the source tree with a fresh target and no network.
. "$(dirname "$0")/../lib/devshell.sh"
set -eu
cd "$(dirname "$0")/../.."
src="$PWD"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export CARGO_HOME="$work/cargo" CARGO_TARGET_DIR="$work/target"
unset GITREGISTER_REV
version="$(cargo metadata --no-deps --format-version 1 --locked --offline |
  jq -er '.packages[] | select(.name == "gitregister") | .version')"
cd "$work"
cargo install --path "$src/crates/cli" --locked --offline --root "$work/prefix"
"$work/prefix/bin/gitregister-man" "$work/prefix/share/man/man1"
bash "$src/scripts/qa/check-install.sh" "$work/prefix" "gitregister $version"
