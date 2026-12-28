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
# A container often runs as root, and root may read and write a file whatever its mode says. The tests that take
# those rights away from a file then fail without a fault in the code. So as root on Linux the script goes on
# without the two capabilities that pass over file modes. Where `setpriv` is missing nothing changes.
if [ "$(id -u)" = 0 ] && [ -r /proc/self/status ] && command -v setpriv >/dev/null 2>&1; then
  _caps="$(sed -n 's/^CapEff:[[:space:]]*//p' /proc/self/status)"
  if [ -n "$_caps" ] && [ $(( 0x$_caps & 6 )) -ne 0 ]; then
    unset _caps
    exec setpriv --bounding-set=-dac_override,-dac_read_search --inh-caps=-dac_override,-dac_read_search "$0" "$@"
  fi
  unset _caps
fi
