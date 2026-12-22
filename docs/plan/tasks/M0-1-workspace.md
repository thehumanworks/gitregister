# M0-1-workspace: workspace, lint policy, first kernel module

Milestone: M0    Agent: implementer    Depends on: none

Amended on 2026-12-22 while in progress: the owner dropped Rattle (DECISIONS D8), so the `.rt` kernel and the contract eraser were removed from this packet. The text below is the packet as amended.

## Goal

After this packet the repository is a cargo workspace with one crate per architecture component, the lint and purity policy is in force, `scripts/gate fast` is green, and the kernel's first module (hex) exists.

## Requirements

- REQ-NFR-001: no third-party crates. Remove `serde_json`; `Cargo.lock` lists only workspace packages.
- REQ-NFR-002: `#![forbid(unsafe_code)]` in every crate rustc builds.
- REQ-STORE-006 (hex part only): identifiers are lowercase hexadecimal; decoding accepts exactly lowercase hex of even length (kernel property K1 in ARCHITECTURE §8.3; here it is tested, the model check comes with the verification layer).

## Design

Read ARCHITECTURE §2 and §8.1 and the `verifiable-rust` skill first.

**Workspace** (fixed):

| Directory | Package | Kind | Depends on |
|---|---|---|---|
| `crates/kernel` | `register-kernel` | lib | none |
| `crates/core` | `register-core` | lib | kernel |
| `crates/adapters` | `register-adapters` | lib | core, kernel |
| `crates/render` | `register-render` | lib | core, kernel |
| `crates/host` | `register-host` | lib | core, kernel |
| `crates/serve` | `register-serve` | lib | render, core, kernel |
| `crates/cli` | `gitregister` | bin `gitregister` | all of the above |
| `tests/e2e` | `e2e` | lib with integration tests, `publish = false` | none (runs the built binary) |

(The directory name `core` is fine; a package or library named `core` is not, because it shadows Rust's.) Root `Cargo.toml`: `resolver = "3"`, edition 2024, shared `[workspace.package]` version `0.1.0`; `[profile.dev] panic = "abort"`; `[profile.release] panic = "abort"`, `overflow-checks = true`, `lto = true`, `codegen-units = 1`, `strip = true`. Delete the root `src/` and the root `[package]`. Keep `flake.nix`, `.envrc`, `.gitignore` untouched.

**Lint policy** (fixed): every crate root has `#![forbid(unsafe_code)]`. The roots of `kernel`, `core`, `adapters` and `render` also deny `clippy::unwrap_used`, `clippy::expect_used`, `clippy::panic`, `clippy::unreachable`, `clippy::indexing_slicing` and `clippy::arithmetic_side_effects` outside tests (`#![cfg_attr(not(test), deny(...))]`). `host`, `serve`, `cli` deny `clippy::unwrap_used` and `clippy::expect_used` outside tests. Skeleton crates contain a crate doc comment that says what the crate will hold (from ARCHITECTURE §2) and nothing else: no placeholder functions.

**Hex module** (signatures fixed, bodies yours):

```rust
/// Lowercase hexadecimal text of `bytes`.
pub fn encode(bytes: &[u8]) -> String
/// The bytes that `text` encodes, or `None` unless `text` is lowercase hex of even length.
pub fn decode(text: &str) -> Option<Vec<u8>>
/// True when `text` is non-empty lowercase hex of exactly `len` characters.
pub fn is_lower_hex(text: &str, len: usize) -> bool
```

Write them so that a model check is easy later: plain loops over bytes, no indexing, no arithmetic that could overflow.

**CLI**: `gitregister --version` prints `gitregister 0.1.0`; `gitregister` with no arguments or `--help` prints a usage text that lists no commands yet and exits 0; unknown arguments exit 2 with a one-line error on stderr. `const VERSION: &str` in the cli crate (not `env!`). No other behaviour.

## Files

May create or change: `Cargo.toml`, `Cargo.lock`, `crates/**`, `tests/e2e/**`; delete `src/`.
Must not change: `flake.nix`, `flake.lock`, `.envrc`, `.gitignore`, anything under `docs/spec`, `docs/plan/tasks`, `scripts`, `.claude`, `verification`.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. `cargo metadata --locked --offline` succeeds and `Cargo.lock` has no package with a `source`.
3. `cargo run -q -p gitregister -- --version` prints exactly `gitregister 0.1.0`.
4. Hex tests (tagged `REQ-STORE-006`): known vectors; round-trip for all 256 byte values and for lengths 0, 1, 2, 31, 32, 33; `decode` rejects odd length, uppercase, non-hex, non-ASCII (for example `"é0"`), and accepts the empty string as the empty vector; `is_lower_hex` at lengths 40 and 64.
5. One end-to-end test in `tests/e2e` runs the built binary with `--version` (tagged `REQ-NFR-001` is not appropriate; leave it untagged and say so in the report).

## Out of scope

Any command besides `--version`/`--help`. SHA-256, the codec and the rest of the kernel (M1). The verification layer. A README.
