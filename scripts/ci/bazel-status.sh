#!/usr/bin/env bash
# Bazel's stable status changes exactly when the native Nix recipe changes,
# including for a new commit with identical Rust sources (GITREGISTER_REV).
set -euo pipefail
exec nix eval --no-update-lock-file --raw .#default --apply '
  p: let rev = p.GITREGISTER_REV; in
    "STABLE_NIX_DRV " + p.drvPath + "\n" +
    "STABLE_GITREGISTER_VERSION gitregister " + p.version +
    (if rev == "" then "" else " (" + rev + ")") + "\n"
'
