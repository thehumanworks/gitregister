#!/usr/bin/env bash
# REQ-VER-003: model-check the kernel properties with Kani. The harnesses are the
# crate verification/proofs; the product crates know nothing about them.
set -u
cd "$(dirname "$0")/../.." || exit 2
[ -f verification/proofs/Cargo.toml ] || { echo "verification/proofs not created yet (packet V-1)"; exit 77; }
command -v cargo-kani >/dev/null 2>&1 || { echo "cargo-kani is not in the dev shell yet (packet V-1)"; exit 77; }
exec cargo kani --manifest-path verification/proofs/Cargo.toml "$@"
