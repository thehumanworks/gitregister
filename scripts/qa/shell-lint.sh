#!/usr/bin/env bash
# The project's own scripts and hooks pass shellcheck.
set -u
cd "$(dirname "$0")/../.." || exit 2
files="$(find scripts .claude/hooks -type f \( -name '*.sh' -o -perm -u+x \) 2>/dev/null | sort)"
[ -n "$files" ] || exit 0
# shellcheck disable=SC2086
exec shellcheck -x -S warning -e SC1091,SC2154,SC2034 $files
