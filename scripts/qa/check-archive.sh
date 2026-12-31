#!/usr/bin/env bash
# REQ-INST-005: exercise only what a user extracts, outside the source checkout.
set -euo pipefail
archive=${1:?usage: check-archive.sh ARCHIVE EXPECTED-VERSION}
expected=${2:?supply the full expected version string}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "$archive" -C "$work"
prefix="$work/gitregister"
bash "$(dirname "$0")/check-install.sh" "$prefix" "$expected"

export PATH="$prefix/bin:$PATH" HOME="$work/home" GIT_CONFIG_NOSYSTEM=1
export GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0
unset GIT_CONFIG_GLOBAL GIT_DIR GIT_COMMON_DIR GIT_WORK_TREE
mkdir "$HOME"
cd "$work"
git init -q -b main example
cd example
git -c user.name=Example -c user.email=example@example.invalid commit -qm Start --allow-empty
git register init --no-agents --json | jq -e '.store.result == "created"' >/dev/null
gitregister sessions --json | jq -e '.sessions == []' >/dev/null
test -z "$(git status --porcelain)"
echo "Both commands work from the extracted archive."
