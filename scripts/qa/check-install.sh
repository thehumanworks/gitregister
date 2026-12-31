#!/usr/bin/env bash
# REQ-INST-005: a clean HOME, no repository, only the installed names and pages.
# Run by both the Nix package and the offline Cargo installation test.
set -eu
prefix="${1:?install directory}"
expected="${2:?expected version}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"
export HOME="$work" PATH="$prefix/bin:$PATH" MANPATH="$prefix/share/man"
export MANPAGER=cat MANWIDTH=110 TERM=dumb GIT_CONFIG_NOSYSTEM=1
export GIT_CEILING_DIRECTORIES="${work%/*}"
unset GIT_CONFIG_GLOBAL GIT_DIR GIT_COMMON_DIR GIT_WORK_TREE
test -x "$prefix/bin/gitregister"
test -x "$prefix/bin/git-register"
test "$(gitregister --version)" = "$expected"
test "$(git register --version)" = "$expected"
test -s "$MANPATH/man1/git-register.1"
test -s "$MANPATH/man1/git-register-show.1"
git help register >overview.txt
git register --help >alias.txt
git register show --help >show.txt
grep -Fiq 'git-register(1)' overview.txt
grep -Fiq 'git-register(1)' alias.txt
grep -Fiq 'git-register-show(1)' show.txt
printf 'Installed %s with both names and manual pages.\n' "$expected"
