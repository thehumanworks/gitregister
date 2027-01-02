#!/usr/bin/env bash
# Check what Bazel will hand to the cache step, without any source-tree paths.
set -euo pipefail
cd "$TEST_SRCDIR/$TEST_WORKSPACE"
expected=$(sed -n 's/^STABLE_GITREGISTER_VERSION //p' status)
: "${expected:?missing package version}"
for name in gitregister git-register; do
    actual=$("gitregister/bin/$name" --version)
    if [[ "$actual" != "$expected" ]]; then
        echo "$name: expected '$expected', got '$actual'" >&2
        exit 1
    fi
done
for page in git-register git-register-show; do
    test -s "gitregister/share/man/man1/$page.1" || { echo "Missing manual: $page" >&2; exit 1; }
done
printf 'Verified %s\n' "$expected"
