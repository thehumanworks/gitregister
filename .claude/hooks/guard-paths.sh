#!/usr/bin/env bash
# PreToolUse (Edit|Write|NotebookEdit): subagents may not edit protected paths
# or write outside the project.
input="$(cat)"
command -v jq >/dev/null 2>&1 || exit 0
. "$(dirname "$0")/lib.sh"
agent="$(jq -r '.agent_type // empty' <<<"$input")"
[ -n "$agent" ] || exit 0
file="$(jq -r '.tool_input.file_path // .tool_input.notebook_path // empty' <<<"$input")"
[ -n "$file" ] || exit 0
case "$file" in
  "$root"/*) rel="${file#"$root"/}" ;;
  /tmp/*|/private/tmp/*|/var/folders/*|/private/var/folders/*) exit 0 ;;
  /*) deny "Write only inside the project ($root) or a temporary directory. '$file' is outside both." ;;
  *) rel="$file" ;;
esac
case "$rel" in *..*) deny "Paths with '..' are not accepted: $rel" ;; esac
if is_protected "$rel"; then
  deny "'$rel' is protected: it defines scope or quality rules and only the architect changes it. If you believe it is wrong, leave it as it is and explain in your report under 'Needs a decision'. Do not work around this through the shell."
fi
exit 0
