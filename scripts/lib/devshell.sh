# shellcheck shell=bash
# Sourced first by every entry-point script. Re-runs the script inside the
# project's Nix dev shell unless it is already there, so every tool comes from
# flake.lock and none from the host (REQ-TOOL-001).
#
# Without Nix the script continues with the host's tools and says so: the
# product must stay buildable with plain cargo (REQ-TOOL-003).
if [ -z "${GITREGISTER_DEVSHELL:-}" ]; then
  _root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
  if command -v nix >/dev/null 2>&1; then
    exec nix develop "$_root" --command "$0" "$@"
  fi
  echo "note: nix not found; using the host's tools, which may differ from flake.lock" >&2
  unset _root
fi
