#!/usr/bin/env bash
# PostToolUse (Edit|Write): format the file and apply the source rules to it at
# once, so a violation is fixed while the change is still in mind.
input="$(cat)"
command -v jq >/dev/null 2>&1 || exit 0
. "$(dirname "$0")/lib.sh"
file="$(jq -r '.tool_input.file_path // empty' <<<"$input")"
case "$file" in "$root"/*) rel="${file#"$root"/}" ;; *) exit 0 ;; esac
[ -f "$file" ] || exit 0
cd "$root" || exit 0

fmt() { if [ -n "${GITREGISTER_DEVSHELL:-}" ] || ! command -v nix >/dev/null 2>&1; then rustfmt --edition 2024 "$1"; else nix develop "$root" --command rustfmt --edition 2024 "$1"; fi; }
case "$rel" in
  crates/*.rs|tests/*.rs|verification/*.rs) fmt "$file" >/dev/null 2>&1 ;;
  *) exit 0 ;;
esac

out="$(scripts/qa/forbidden.sh "$rel" 2>&1)"
if [ $? -ne 0 ]; then
  jq -n --arg r "Source rule violated in $rel. Fix it now.$out" '{decision:"block",reason:$r}'
  exit 0
fi
exit 0
