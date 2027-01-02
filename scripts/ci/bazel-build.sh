#!/usr/bin/env bash
# A local Bazel action. Nix provides the sandbox, tests and immutable output.
set -euo pipefail
drv=$(awk '$1 == "STABLE_NIX_DRV" { print $2 }' "$1")
: "${drv:?missing Nix derivation in Bazel workspace status}"
exec nix build --print-build-logs --out-link "$PWD/$2" "$drv^out"
