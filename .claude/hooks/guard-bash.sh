#!/usr/bin/env bash
# PreToolUse (Bash): keeps subagents away from history, dependencies, the network
# and protected paths. The main session is not restricted here.
input="$(cat)"
command -v jq >/dev/null 2>&1 || exit 0
. "$(dirname "$0")/lib.sh"
agent="$(jq -r '.agent_type // empty' <<<"$input")"
[ -n "$agent" ] || exit 0
cmd="$(jq -r '.tool_input.command // empty' <<<"$input")"
[ -n "$cmd" ] || exit 0
flat="$(printf '%s' "$cmd" | tr '\n' ';')"

in_temp=0
if printf '%s' "$flat" | grep -qE '(mktemp|/tmp/|\$TMPDIR|/var/folders/)'; then in_temp=1; fi

if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])git([[:space:]]+-[^[:space:]]+([[:space:]]+[^-][^[:space:]]*)?)*[[:space:]]+push([[:space:]]|$)' && [ "$in_temp" -eq 0 ]; then
  deny "git push is not allowed for agents in this repository. In tests, push only between temporary repositories (create them with mktemp -d)."
fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])git([[:space:]]+-[^[:space:]]+([[:space:]]+[^-][^[:space:]]*)?)*[[:space:]]+(commit|reset|stash|clean|rebase|merge([[:space:]]|$)|restore|tag|update-ref|filter-branch|gc|checkout[[:space:]]+(--|\.)|branch[[:space:]]+-[dDmM]|config[[:space:]]+--(global|system))' && [ "$in_temp" -eq 0 ]; then
  deny "This git command changes the project's history, refs or working tree, which only the architect does. For experiments use a temporary repository: d=\$(mktemp -d) && git -C \"\$d\" init … (the check allows commands that work in a temporary directory)."
fi
if printf '%s' "$flat" | grep -qE -- '--no-verify'; then deny "--no-verify is not allowed."; fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])cargo[[:space:]]+(add|install|publish|login|update)([[:space:]]|$)'; then
  deny "Dependencies are fixed: the workspace uses no third-party crates (docs/spec/DECISIONS.md D5). Write the code in the workspace."
fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])(brew|pip3?|npm|pnpm|yarn|apt|apt-get|nix-env|mise|rustup)[[:space:]]+(install|add|i|use|toolchain|default|-i[A-Za-z]*)([[:space:]]|$)'; then
  deny "Tools come only from flake.nix. Say what is missing in your report and the architect will add it."
fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])(docker|colima|limactl)[[:space:]]'; then
  deny "Containers are not part of this project. Tools come from the Nix dev shell: nix develop -c <command>."
fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])nix[[:space:]]+(flake[[:space:]]+(update|lock)|profile|registry|store[[:space:]]+(gc|delete)|upgrade-nix|shell|run)([[:space:]]|$)|nix-collect-garbage|nix-channel'; then
  deny "Allowed nix commands for agents: nix develop -c <command>, nix build, nix flake check, nix fmt. A missing tool is added to flake.nix by the architect: name it in your report."
fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])(curl|wget|gh|glab|ssh|scp|nc)[[:space:]]'; then
  deny "Network and forge commands are not available to agents. Forge behaviour is tested with the fake gh/glab in tests/forge. If you need a document, name it in your report."
fi
if printf '%s' "$flat" | grep -qE '(^|[;&|[:space:]])(pkill|killall)[[:space:]]'; then
  deny "Stop only processes that you started, each by its process ID (kill <pid>). pkill and killall match the processes of other agents too: on 2026-12-25 a pattern interrupted another agent's shell."
fi

# Writes to protected paths through the shell, one command segment at a time.
old_ifs="$IFS"; IFS=$'\n'
for seg in $(printf '%s' "$flat" | sed -E 's/(&&|\|\||[;|])/\n/g'); do
  if printf '%s' "$seg" | grep -qE "^[[:space:]]*(sudo[[:space:]]+)?(rm|mv|cp|chmod|chown|truncate|ln|install|tee|touch|mkdir|sed[[:space:]]+-i|perl[[:space:]]+-[a-z]*i|git[[:space:]]+(mv|rm|apply))([[:space:]]|\$)" \
     && printf '%s' "$seg" | grep -qE "(^|[[:space:]\"'=/])${PROTECTED_RE}"; then
    IFS="$old_ifs"; deny "This command would change a protected path (scope and quality files belong to the architect): $(printf '%s' "$seg" | cut -c1-160)"
  fi
  if printf '%s' "$seg" | grep -qE ">>?[[:space:]]*[\"']?(\./)?${PROTECTED_RE}"; then
    IFS="$old_ifs"; deny "This command redirects output into a protected path: $(printf '%s' "$seg" | cut -c1-160)"
  fi
done
IFS="$old_ifs"
exit 0
