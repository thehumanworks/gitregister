#!/usr/bin/env bash
# Source rules that a compiler does not enforce. Each rule prints the offending
# lines and the reason. With a file argument, only that file is checked (used by
# the post-edit hook); with none, the whole tree.
set -u
cd "$(dirname "$0")/../.." || exit 2

target="${1:-}"
bad=0

# The crates that must stay pure (REQ-VER-002).
PURE='crates/(kernel|core|adapters|render)/'

list() { # extended regex of file names
  if [ -n "$target" ]; then
    printf '%s\n' "$target" | grep -E "$1" || true
  else
    [ -d crates ] || [ -d tests ] || return 0
    find crates tests verification -type f 2>/dev/null | grep -E "$1" || true
  fi
}

is_test_file() { case "$1" in */tests/*|*/tests.rs|*_tests.rs|tests/*) return 0 ;; *) return 1 ;; esac; }

report() { # rule, reason, matches
  [ -n "$3" ] || return 0
  bad=1
  printf '\n[%s] %s\n%s\n' "$1" "$2" "$3"
}

code_grep() { # pattern, files...  (skips comment-only lines)
  local pattern="$1"; shift
  [ "$#" -gt 0 ] || return 0
  grep -nE "$pattern" "$@" /dev/null 2>/dev/null | grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|\*|/\*)' || true
}

rust_files="$(list '\.rs$')"

# shellcheck disable=SC2086
{
m="$(code_grep '(^|[^A-Za-z0-9_])unsafe([^A-Za-z0-9_]|$)' $rust_files | grep -v 'forbid(unsafe_code)' || true)"
report R1 "unsafe code is not allowed (REQ-NFR-002)." "$m"

m="$(code_grep '(todo!|unimplemented!|dbg!)[[:space:]]*\(' $rust_files)"
report R2 "todo!/unimplemented!/dbg! may not be left in the tree. Finish the code or report the packet as blocked." "$m"

m="$(code_grep '#\[ignore' $rust_files)"
report R3 "ignored tests are not allowed. Fix the test or delete it and say why in the report." "$m"

m="$(code_grep '#!?\[allow\(' $rust_files | grep -v '// allow:' || true)"
report R4 "a lint may be allowed only with a reason on the same line:  #[allow(lint)] // allow: <reason>" "$m"

}

pure_src=""
for f in $rust_files; do
  if printf '%s\n' "$f" | grep -qE "^${PURE}src/" && ! is_test_file "$f"; then pure_src="$pure_src $f"; fi
done
# shellcheck disable=SC2086
{
m="$(code_grep 'std::(process|net|fs|env|thread)|SystemTime|Instant::now|std::io::(stdin|stdout|stderr)|(^|[^A-Za-z0-9_])e?print(ln)?!' $pure_src)"
report R6 "kernel, core, adapters and render are pure: no process, network, filesystem, environment, clock, threads or printing (REQ-VER-002). Take the value as a parameter and let crates/host supply it." "$m"

outside_redact=""
for f in $rust_files; do case "$f" in crates/kernel/src/redact*) ;; *) is_test_file "$f" || outside_redact="$outside_redact $f" ;; esac; done
m="$(code_grep 'Redacted[[:space:]]*\{[[:space:]]*(bytes|count)' $outside_redact)"
report R7 "a Redacted value may only be built by kernel::redact (ARCHITECTURE section 6, REQ-REDACT-001)." "$m"
}

if [ -z "$target" ] && [ -d crates ]; then
  for root in crates/*/src/lib.rs crates/*/src/main.rs tests/*/src/lib.rs verification/*/src/lib.rs; do
    [ -f "$root" ] || continue
    if ! grep -q '#!\[forbid(unsafe_code)\]' "$root"; then
      bad=1; printf '\n[R8] %s must start with #![forbid(unsafe_code)] (REQ-NFR-002)\n' "$root"
    fi
  done
fi

exit "$bad"
