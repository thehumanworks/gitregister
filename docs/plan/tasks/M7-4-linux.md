# M7-4-linux: the gate on Linux
Milestone: M7    Agent: architect runs it; an implementer fixes what it finds    Depends on: M4 and M5 closed

## Goal
Everything that passes on macOS is shown to pass on Linux, x86-64 or arm64: the sandboxed gate, the end-to-end tests with both Gits, the Kani harnesses (Kani is supported on Linux first), and one hand trial with the built binary. What fails becomes a finding with a test.

## Requirements
- REQ-NFR-003: macOS and Linux, x86-64 and arm64. Nothing may assume a Unix path separator in stored data.
- REQ-TOOL-002: `nix build` produces the binary and `nix flake check` runs the fast gate in the sandbox.

## Design
- The flake already has `checks.<system>.gate` and the package for `aarch64-linux` and `x86_64-linux`; they have never been built. This machine has no Linux builder today (2026-12-24: `external-builders` is empty, `/etc/nix/machines` has no entry, Determinate Nix is logged out, which its native Linux builder needs).
- Ways to get one, in the order to try: (1) the owner logs in to FlakeHub, which switches on Determinate's native Linux builder (the owner's action, asked once, not blocking); (2) a Linux virtual machine on this computer with Nix in it and the repository copied in (nothing leaves the machine); (3) a machine of the owner's that runs Linux. A hosted service is not used without the owner's word: it would receive the source.
- On Linux run: `nix flake check -L`, `nix build`, `nix develop -c cargo test -p e2e` (both Gits), `scripts/gate full` (Kani and mutation testing included), and the hand trial of `docs/user/getting-started.md`.
- Things known to differ and to look at first: file locking (`flock` against the macOS behaviour D41 was written for), `core.fsync` and what a rename guarantees on ext4, the process listing the tests use to see that no Git is left, the 20 ms of the hooks, `/proc` in place of the macOS ways the host finds its own program, case-sensitive paths.

## Files
May create or change: by the implementer, whatever a finding needs, inside the crate it is in. By the architect: `docs/user/compatibility.md` rows, `docs/plan/reports/M7-4-linux.md`.

## Acceptance
1. The four commands above pass on Linux, or each failure has a finding with a failing test and a fix or a written decision.
2. The compatibility table says for Linux exactly what was run, with the kernel, the file system and the architecture.
3. The architecture that was not run (x86-64 or arm64) is called not tested.

## Out of scope
Windows. A CI runner on Linux (the README job is the only CI job and needs the owner's variable).

Added on 2026-12-25 (report of M2-5c round 4): measure on Linux what was measured on macOS, the lock asked for right after `spawn` returned (macOS: 0 of 12,000 busy when the program is named by a path, 5 of 12,000 with a bare name, 1.2 ms at most). Every command asks again after 50 ms, so a moment costs that; `doctor` asks once and would say that the lock is held right now. If Linux shows the moment for programs named by a path, `doctor` asks a second time before it says so.
