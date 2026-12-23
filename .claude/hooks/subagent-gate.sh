#!/usr/bin/env bash
# SubagentStop: an agent that worked a task packet may not finish while the fast
# gate is red, unless it says so explicitly. This stops "done" being reported
# over failing checks, and still lets an honest "I am blocked" through.
input="$(cat)"
command -v jq >/dev/null 2>&1 || exit 0
. "$(dirname "$0")/lib.sh"
agent="$(jq -r '.agent_type // empty' <<<"$input")"
last="$(jq -r '.last_assistant_message // empty' <<<"$input")"

typed=0
case "$agent" in implementer|verifier|acceptance-tester) typed=1 ;; esac
packet=0
printf '%s\n' "$last" | grep -qE '^PACKET:[[:space:]]*[A-Za-z0-9._-]+' && packet=1
[ "$typed" -eq 1 ] || [ "$packet" -eq 1 ] || exit 0

block() { jq -n --arg r "$1" '{decision:"block",reason:$r,hookSpecificOutput:{hookEventName:"SubagentStop"}}'; exit 0; }

if [ "$packet" -eq 0 ]; then
  block "Your final message must be the report described in .claude/skills/gitregister-dev/SKILL.md, starting with the line 'PACKET: <id>'."
fi
printf '%s\n' "$last" | grep -qE '^GATE-BLOCKED:[[:space:]]*[^[:space:]]' && exit 0

# An agent that works in a copy under .work/ names it in its report; the gate runs
# there, on the agent's own tree. Without such a path it runs in the main checkout.
where="$root"
copy="$(printf '%s\n' "$last" | grep -oE "$root/\.work/[A-Za-z0-9._-]+" | head -n 1)"
if [ -n "$copy" ] && [ "${copy##*/}" != "_architect" ] && [ -x "$copy/scripts/gate" ]; then
  where="$copy"
fi
if [ -n "${GATE_HOOK_WHERE_ONLY:-}" ]; then printf '%s\n' "$where"; exit 0; fi
cd "$where" || exit 0
out="$(GATE_TAIL=40 scripts/gate fast 2>&1)"
if [ $? -ne 0 ]; then
  block "scripts/gate fast fails in $where, so the packet is not done. Fix the failures. If you cannot (for example the failure comes from outside your packet), end your report with a line 'GATE-BLOCKED: <the reason>' and describe what you tried. Gate output:
$(printf '%s\n' "$out" | tail -60)"
fi
exit 0
