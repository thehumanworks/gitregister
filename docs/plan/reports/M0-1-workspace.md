# Report: M0-1-workspace

Agent: implementer (Opus 5.6, high effort). Accepted by the architect on 2026-12-22 after reading the diff and re-running `scripts/gate fast`, `nix build` and `nix flake check` (all green).

```
PACKET: M0-1-workspace
STATUS: done
REQS: REQ-STORE-006 (hex part only)
```

The packet was amended while in progress (Rattle dropped, DECISIONS D8): no `.rt` files, no eraser; the kernel is an ordinary crate with the full deny list.

## What changed

- `Cargo.toml`, `Cargo.lock`: a workspace of eight packages, no third-party crates; profiles abort on panic and check overflow in release.
- `crates/kernel/src/{lib,hex}.rs`, `crates/kernel/tests/hex.rs`: `encode`, `decode`, `is_lower_hex`; plain loops over bytes, no indexing, no `allow`.
- `crates/{core,adapters,render,host,serve}`: skeletons with a crate doc comment and the lint policy.
- `crates/cli`: `--version`, `--help`, no arguments, exit 2 with a one-line error for anything else. Output to a closed pipe does not panic.
- `tests/e2e`: a helper that finds the built binary, and one test.

## Evidence

- Gate: `RESULT: PASS`. 12 tests.
- Mutation check by the agent: five one-line breaks (odd length accepted; `checked_add(9)` to `8`; `b'a'..=b'f'` to `b'g'`; empty check removed; exit code 2 to 1), each caught by a named test, then restored.
- Lint check: a temporary `b[n + 1]` in the kernel failed clippy on `indexing_slicing` and `arithmetic_side_effects`.

## Known gaps, as reported

- Tests were written beside the code, not seen failing first; the mutation check is the evidence that they can fail.
- REQ-NFR-001 and REQ-NFR-002 are enforced by scripts, not named by a test.
- REQ-STORE-006 is covered for hex only.
- Non-UTF-8 arguments and a closed output pipe are handled in code but have no test.
- `cargo test -p e2e` alone does not rebuild the binary; `scripts/qa/test.sh full` builds first.

## Architect's notes

- The agent's request for clippy and rustfmt in the flake is done (D9).
- The agent ran `scripts/snap save` once, which writes unreachable Git objects; harmless, and snapshots are no longer the baseline mechanism now that packets are committed.
