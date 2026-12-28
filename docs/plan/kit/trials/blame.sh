#!/bin/sh
# Trial for D54 point 6: what does `git blame --porcelain` write, with and without --no-textconv,
# and does a clean filter run. Usage: blame.sh <git> <scratch dir>
set -u
GIT=$1; S=$2
export HOME="$S/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
unset CLAUDECODE CLAUDE_CODE_SESSION_ID GIT_DIR GIT_WORK_TREE
mkdir -p "$HOME"
"$GIT" --version
mk() {
  r=$1; rm -rf "$r"; "$GIT" init -q "$r"; cd "$r" || exit 3
  "$GIT" config user.name t; "$GIT" config user.email t@example.invalid
  printf '*.txt diff=x filter=y\n' > .gitattributes
  printf 'one\ntwo\n' > f.txt
  "$GIT" add -A; "$GIT" commit -q -m first
  "$GIT" config diff.x.textconv cat
  "$GIT" config diff.x.cachetextconv true
  "$GIT" config filter.y.clean "sh -c 'echo ran >> \"$S/clean.log\"; cat'"
  rm -f "$S/clean.log"
}
state() { "$GIT" for-each-ref | wc -l | tr -d ' '; "$GIT" count-objects | cut -d' ' -f1; /usr/bin/stat -f %m .git/index 2>/dev/null || stat -c %Y .git/index; }
for flags in "" "--no-textconv"; do
  for rev in "" "HEAD"; do
    mk "$S/repo"
    before=$(state | tr '\n' ' ')
    # shellcheck disable=SC2086
    "$GIT" blame --porcelain $flags $rev -- f.txt > "$S/out.txt" 2> "$S/err.txt"; rc=$?
    after=$(state | tr '\n' ' ')
    clean=0; [ -f "$S/clean.log" ] && clean=$(wc -l < "$S/clean.log" | tr -d ' ')
    notes=$("$GIT" for-each-ref refs/notes | wc -l | tr -d ' ')
    echo "flags='$flags' rev='$rev' rc=$rc refs/objects/index before: $before after: $after notes refs: $notes clean filter runs: $clean out lines: $(wc -l < "$S/out.txt" | tr -d ' ') err: $(head -c 120 "$S/err.txt")"
    cd "$S" || exit 3
  done
done
