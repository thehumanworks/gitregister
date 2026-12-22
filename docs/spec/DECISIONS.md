# Decisions

One entry per decision that changes scope, architecture, the verification
perimeter or a contract. Only the architect adds entries. Newest last.

## D1. Store everything in Git refs (2026-12-22)

**Decision.** Shared data lives under `refs/register/` in the repository. No server.
**Why.** The request is one tool for GitHub, GitLab and local Git. The Git protocol is the only thing all three share. It also removes GitRegister's operational cost (server, Postgres, object store, token exchange) and gives offline use.
**Rejected.** A server like GitRegister's (GitLab-only auth, hosting burden). Git notes (`refs/notes/*`, as git-ai uses): one ref for everything, write contention, and forges drop notes on server-side squash and rebase. One orphan branch holding transcripts (as Entire's default): transcripts cannot be withheld or deleted without rewriting history.

## D2. Ledger and transcripts are separate refs (2026-12-22)

**Decision.** One small ledger ref; one ref per session for content.
**Why.** GitRegister separates a `links` permission from transcript reads; refs give the same separation with Git's own access control, allow a different remote for transcripts, on-demand fetch, and real deletion of one session.

## D3. Content-addressed, grow-only ledger with a deterministic merge (2026-12-22)

**Decision.** Ledger records are immutable files at content-derived paths; merge is path union with a byte-order tie-break.
**Why.** Concurrent writers are the normal case (every developer and CI job). A join-semilattice makes merges automatic, and the laws are small enough to prove.

## D4. Rattle through dual build (2026-12-22) — superseded by D8

**Decision.** Write the core in the Rust dialect that both rustc and Rattle accept; cargo ships, Rattle proves. Kernel contracts in `.rt` files, erased to `.rs` for cargo.
**Why.** Rattle targets only x86-64 Linux, has no package manager, and its standard library cannot start a process, so a Rattle-only product would not run where developers work and could not call `git`. Rattle documents `.rs` files as a first-class dialect ("sugar for ordinary Rattle"), which lets the same files be both the product and the proven artifact.
**Open.** Confirmed by reading the documentation only. M0 confirms it on the toolchain (ARCHITECTURE §8.2).

## D5. No third-party crates (2026-12-22)

**Decision.** `std` only; the existing `serde_json` dependency is removed.
**Why.** (Revised with D8.) Every dependency would have to be trusted by a tool that reads private transcripts and runs inside Git hooks, and would sit outside what the model checker can cover cheaply. What we need (JSON, SHA-256, argument parsing, a small HTTP server) is small. It also keeps the supply chain empty for a tool that handles secrets.
**Cost.** We write a JSON reader, SHA-256, argument parsing and an HTTP/1.1 server. Each is small and is exactly the code we want proven.

## D6. Forge APIs through `gh`, `glab` or `curl` (2026-12-22)

**Decision.** No HTTP client or TLS in the binary; forge features call the user's installed tools.
**Why.** D5, and those tools already hold the user's credentials, so we never store a token.

## D7. Bootstrap Rattle from source in a local VM (2026-12-22) — superseded by D8

**Decision.** The Rattle compiler is built from the pinned commit in a colima VM (profile `rattle`, x86-64 through Rosetta). A third-party prebuilt compiler exists (the Rattle-Anything project) and is not used.
**Why.** The compiler is what checks our proofs; a binary from an unknown publisher would undercut the guarantee. Local keeps the verification loop free and offline.

## D8. Plain Rust; formal verification as a separate layer (2026-12-22)

**Decision.** The product is ordinary Rust built by cargo. Rattle is dropped (D4 and D7 are superseded; the partly built compiler VM is stopped and unused). Verification is added separately: a crate `verification/proofs` holds Kani model-checking harnesses over the public functions of the pure crates. Product crates carry no verification annotations and do not depend on any verification tool. Mutation testing (cargo-mutants) measures whether the tests can tell right from wrong.
**Why.** The project owner's direction. Rattle is a week-old research preview for x86-64 Linux only, with a multi-hour bootstrap and no way to start a process; the dual build made every kernel file exist twice and put an unproven tool (our eraser) between the proof and the product. Kani checks the code rustc actually compiles, needs no change to it, and gives panic and overflow freedom plus functional properties for all inputs up to a stated size.
**Alternatives.** Verus or Creusot (unbounded proofs, but they require writing the code in their dialect or annotating it, which is not "separate"; kept as the stretch REQ-VER-006 for K2 and K3); Aeneas or hax with proofs in Lean or F* (separate, but heavy); tests only.
**Consequences.** Guarantees are bounded, and the bounds are stated per harness. None of the Rust verifiers is in nixpkgs, so the verification packet must package Kani for the Nix dev shell; until then the verification step of the gate is skipped and says so.

## D9. Nix manages the tooling (2026-12-22)

**Decision.** `flake.nix` pins every tool. Scripts re-enter the dev shell when called from outside it. `nix build` builds the product and `nix flake check` runs the fast gate.
**Why.** The project owner's direction; identical tools for every agent and for CI; no reliance on what the host happens to have.
**Consequences.** The first run downloads the tools. The flake only sees files that Git tracks, so new files must be added to the index before Nix builds see them.

## D10. Local commits, one per accepted packet (2026-12-22)

**Decision.** The architect commits each accepted packet on the branch `dev`. No pushes. Agents do not commit.
**Why.** Approved by the project owner. A commit per packet gives review baselines, rollback and bisection.
