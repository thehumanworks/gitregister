#!/usr/bin/env bash
# Does `commit-tree -S` in the code repository write a signed commit into another object directory, under a fixed name?
set -u
W=$1; G=${2:-git}
export HOME=$W/home; mkdir -p "$HOME" "$W/code"
unset GIT_DIR GIT_WORK_TREE
cd "$W/code" || exit 9
$G init -q -b main . ; $G init -q --bare "$W/store.git"
ssh-keygen -q -t ed25519 -N "" -C "" -f "$W/key"
echo "someone@example.invalid $(cat "$W/key.pub")" > "$W/allowed"
$G config gpg.format ssh; $G config user.signingkey "$W/key.pub"; $G config gpg.ssh.allowedSignersFile "$W/allowed"
$G config user.name U; $G config user.email u@example.invalid
T=$(GIT_OBJECT_DIRECTORY=$W/store.git/objects $G --git-dir="$W/code/.git" mktree </dev/null)
C=$(printf 'publish\n' | GIT_OBJECT_DIRECTORY=$W/store.git/objects GIT_AUTHOR_NAME=gitregister GIT_AUTHOR_EMAIL=gitregister@localhost GIT_COMMITTER_NAME=gitregister GIT_COMMITTER_EMAIL=gitregister@localhost GIT_AUTHOR_DATE='1700000000 +0000' GIT_COMMITTER_DATE='1700000000 +0000' $G --git-dir="$W/code/.git" commit-tree "-S$W/key.pub" "$T"); echo "commit-tree rc=$? $C"
echo "in store: $($G --git-dir="$W/store.git" cat-file -t "$C" 2>&1); in code: $($G --git-dir="$W/code/.git" cat-file -t "$C" 2>&1 | head -1)"
$G --git-dir="$W/store.git" cat-file commit "$C" | sed -n 1,5p | cut -c1-60
GIT_OBJECT_DIRECTORY=$W/store.git/objects $G --git-dir="$W/code/.git" verify-commit --raw "$C" 2>&1 | cut -c1-120; echo "verify rc=${PIPESTATUS[0]}"
: > "$W/allowed"
GIT_OBJECT_DIRECTORY=$W/store.git/objects $G --git-dir="$W/code/.git" verify-commit --raw "$C" 2>&1 | cut -c1-120; echo "verify (signer not allowed) rc=${PIPESTATUS[0]}"
U=$(printf 'publish\n' | GIT_OBJECT_DIRECTORY=$W/store.git/objects $G --git-dir="$W/code/.git" commit-tree "$T")
GIT_OBJECT_DIRECTORY=$W/store.git/objects $G --git-dir="$W/code/.git" verify-commit --raw "$U" 2>&1 | cut -c1-120; echo "verify (unsigned) rc=${PIPESTATUS[0]}"
/bin/ls "$W/code/.git/objects" | tr '\n' ' '
