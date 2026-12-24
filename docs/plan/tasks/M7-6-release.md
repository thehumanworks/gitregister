# M7-6-release: how somebody installs it
Milestone: M7    Agent: architect, with an implementer for the version command    Depends on: M7-2, M7-3

## Goal
A person who is not the owner can install gitregister in one documented step and gets the binary under both names with its man pages. The repository says what version it is and what changed.

## Requirements
- REQ-TOOL-002: `nix build` produces the `gitregister` binary.
- REQ-TOOL-003: the product needs none of the tooling: `cargo build --release` with a stable Rust toolchain and no network is enough.
- REQ-INST-005: the binary works as `gitregister` and as `git register`.

## Design
- Install paths that are documented and tested: `nix profile install <flake>` / `nix run`; `cargo install --path crates/cli --locked` (a test in the gate builds with `--offline` from a clean target directory and with the stable toolchain the flake pins); the flake exposes `packages.default`, `apps.default` and an overlay.
- `gitregister --version` prints the version of `Cargo.toml` and, when the build knows it, the commit (the flake passes it; a plain cargo build prints the version alone; no build script reads Git).
- `CHANGELOG.md`: one entry for 0.1.0, written from the milestones, kept by hand at releases.
- No binary is uploaded anywhere and no tag is pushed by this packet: publishing is the owner's step. The packet ends with the exact commands for it in the report.
- The repository has no licence file. Nobody but the owner can choose one: the report asks, and the README says "no licence yet" until then.

## Files
May create or change: `flake.nix` (architect), `CHANGELOG.md`, `crates/cli/src/version.rs` and its test, `docs/user/getting-started.md` (the install section)

## Acceptance
1. In a temporary directory outside the repository, `cargo install --path <repo>/crates/cli --locked --offline --root <dir>` gives `gitregister` and `git-register`, and `git register --version` works with that directory on `PATH`.
2. `nix build` gives both names and the man pages under `share/man/man1`; `nix flake check` passes.
3. `gitregister --version` from the flake names the commit; from cargo it does not, and neither fails outside a repository.
4. The report lists what the owner has to decide or do to publish: licence, tag, where binaries go.

## Out of scope
Homebrew, package repositories of distributions, signed binaries, an update check.
