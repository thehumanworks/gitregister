# shellcheck shell=bash
# Shared by the hooks. Sourced, not run.
# Hooks are guardrails for cooperating agents, not a security boundary.
root="${CLAUDE_PROJECT_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"

# Paths that define scope and quality. Subagents may not change them; the architect
# (the main session, which has no agent_type) may.
is_protected() {
  case "$1" in
    docs/spec/*|docs/research/*|docs/plan/ROADMAP.md|docs/plan/STATUS.md|docs/plan/required.txt|docs/plan/tasks/*) return 0 ;;
    .claude/*|scripts/*|Makefile|AGENTS.md|CLAUDE.md) return 0 ;;
    verification/perimeter.toml|verification/mutants-accepted.txt|verification/harnesses.txt|verification/models.txt) return 0 ;;
    flake.nix|flake.lock|nix/*|.envrc|.gitignore) return 0 ;;
  esac
  return 1
}
PROTECTED_RE='(docs/spec/|docs/research/|docs/plan/(ROADMAP|STATUS|required|tasks)|\.claude/|scripts/|Makefile|AGENTS\.md|CLAUDE\.md|verification/(perimeter|mutants-accepted|harnesses|models\.txt)|flake\.(nix|lock)|nix/)'

deny() { # PreToolUse refusal with a reason the agent can act on
  jq -n --arg r "$1" '{hookSpecificOutput:{hookEventName:"PreToolUse",permissionDecision:"deny",permissionDecisionReason:$r}}'
  exit 0
}
