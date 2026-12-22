# Decisions

One entry per decision that changes scope, architecture, the verification
perimeter or a contract. Only the architect adds entries. Newest last.

## D1. Store everything in Git refs (2026-12-22) — refined by D11

**Decision.** Shared data lives under `refs/register/` in the repository. No server.
**Why.** The request is one tool for GitHub, GitLab and local Git. The Git protocol is the only thing all three share. It also removes GitRegister's operational cost (server, Postgres, object store, token exchange) and gives offline use.
**Rejected.** A server like GitRegister's (GitLab-only auth, hosting burden). Git notes (`refs/notes/*`, as git-ai uses): one ref for everything, write contention, and forges drop notes on server-side squash and rebase. One orphan branch holding transcripts (as Entire's default): transcripts cannot be withheld or deleted without rewriting history.

## D2. Ledger and transcripts are separate refs (2026-12-22) — refined by D12, D14

**Decision.** One small ledger ref; one ref per session for content.
**Why.** GitRegister separates a `links` permission from transcript reads; refs give the same separation with Git's own access control, allow a different remote for transcripts, on-demand fetch, and real deletion of one session.

## D3. Content-addressed, grow-only ledger with a deterministic merge (2026-12-22) — tie-break removed by D13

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

## D11. The local copy is a private store inside `.git` (2026-12-22)

**Decision.** Locally, register data lives in a bare repository at `<git common dir>/register/store.git`. The code repository gets no register refs or objects. Remotes hold `refs/register/*` as in D1.
**Why.** Design review 1 showed what sharing the code repository's ref space costs: an ordinary `git fetch` can replace an unpublished ledger, `git push --mirror` sends transcripts that were meant to stay local, fetched remote objects land in the user's object database before we can look at them, thousands of session refs slow ordinary Git commands, and `git log --all` fills with our commits. A separate store removes all five at once, makes worktrees share data without extra work, and makes uninstalling a directory removal.
**Cost.** Transport must run in the store while using the code repository's remotes and credentials. We include the code repository's configuration in those commands (ARCHITECTURE §5.5). This is the first thing M4 tests end to end; the fallback is to push from the code repository with the store as an alternate object directory.
**Rejected.** Remote-tracking refs inside the code repository (fixes the fetch problem only). A store outside `.git`, for example under `~/.local/share` (loses the tie to the repository when it moves, and worktree sharing).

## D12. Sharing is per remote, by consent, and limited to what the remote already has (2026-12-22)

**Decision.** Nothing is sent until `git register share <remote>`. What is sent to a remote is the set of records about commits reachable from that remote's branches and tags, and the sessions those records name. Each remote has its own published ledger; the local ledger is a superset of all of them. Automatic publication is opt-in, runs after a push has succeeded, and never inside the push.
**Why.** The first design pushed transcripts to the code remote by default and from inside `pre-push`. A transcript can hold proprietary code and private conversation even with perfect secret detection; a public repository would have received it. Publishing the whole ledger also disclosed links for branches the user had not pushed. And a push started inside `pre-push` runs before the server accepts the user's push, runs on `--dry-run`, and can delay or fail the user's command. Selection by reachability also means that tentative records (an aborted rebase, an abandoned branch) are never published, without tracking them.
**Cost.** The default is less magic: a team must run `share` once per clone, or set it in their onboarding. `sync --dry-run` and `status` exist so that this stays visible.

## D13. Records are stored at the hash of their whole content; merge is plain union (2026-12-22)

**Decision.** Every ledger record's path ends in the SHA-256 of its canonical bytes. Two observations of one logical link are two records. Merge is map union; the same path with different content is an integrity error. Records carry no free text and no author field.
**Why.** The first design hashed only a link's identity, so two writers could produce different blobs at one path, and the tie-break (smaller bytes win) silently discarded one writer's evidence, which `verify` then accepted. Tombstones had the same flaw without a tie-break. With full content addressing the merge cannot lose anything, the append-only rule has no exception, and the kernel property K3 becomes simpler. Who wrote a record is the author and signature of the ledger commit that added it.
**Rejected.** Keeping identity hashing and merging the evidence arrays (a merge that rewrites records is no longer append-only).

## D14. Sessions are sets of snapshots; session refs are replaced, not appended (2026-12-22)

**Decision.** A capture is a snapshot named by the hash of its manifest. A session ref points to a parentless commit holding the current snapshots. The ledger's SessionEntry binds a snapshot ID to the transcript's size and hash. Updating a session ref is a compare-and-swap; merging two versions is the union of their snapshots minus the replaced and the tombstoned. The normalized AgentSession record is derived when read, not stored.
**Why.** The first design ordered ledger entries and session refs by different wall-clock rules, so the ledger could describe one capture while the ref held another, and a later clock could discard a longer transcript. Snapshot IDs bind the two. Parentless commits keep storage equal to the current content, so `purge` and `scrub` remove old content at once, and fetching a session never transfers its past. The audit trail of captures is the ledger. Storing one transcript instead of two halves the size and gives redaction a single input.
**Risk.** A host that refuses non-fast-forward updates of `refs/register/sessions/*`. The compatibility table (REQ-SYNC-009) checks this per host; the fallback is delete-then-create.

## D15. Hooks queue events; a drain does the work (2026-12-22)

**Decision.** A Git or agent hook writes one small event file and starts a detached `drain`. The drain takes a lock, turns queued events into one idempotent plan, and writes it with one `git fast-import` run. Every reading command drains first.
**Why.** It makes the hook budget trivially met and failures recoverable: a crash leaves events to repeat. It gives one place for the link decision, which removes the contradictions the review found between the commit hook, session end and backfill. It serializes local writers without ref races. `fast-import` writes blobs, trees and commits in one process, which is what keeps a ledger of 100,000 records fast to append to.
**Cost.** Results appear a moment after the commit, not inside it. Signing cannot happen in the drain; only published ledger commits are signed (REQ-LEDGER-004).

## D16. Scope changes after design review 1 (2026-12-22)

**Decision.** The local server has no write endpoints and is SHOULD. Agent Trace export, statistics, `why`, patch-equivalence fallback, forge comments and extra adapters are SHOULD. `status`, `sync --dry-run`, `repair`, `scrub`, `unlink`, `private` and `fetch` are added as MUST. The commit trailer is off by default. Minimum Git is 2.34. Requirement levels (MUST/SHOULD) are stated on every requirement.
**Why.** The review's judgement, which the architect shares: the value is capture, reliable attribution, reading sessions from commits, control over what is shared, and recovery. Features that suggest more certainty than the data has (line-level attribution, authorship statistics) are narrowed to say what they know.

## D17. Disposition of design review 1 (2026-12-22)

The review is `docs/plan/reviews/design-review-1.md` (gpt-6.3-astra, on the first design, before D8).

| Finding | Disposition |
|---|---|
| 1 Fetch can discard unpublished records | Accepted: D11, REQ-SYNC-006 |
| 2 `pre-push` publication | Accepted: D12, REQ-SYNC-003/005/008 |
| 3 Unsafe privacy defaults | Accepted: D11, D12, REQ-SYNC-001, REQ-PRIV-005, REQ-CAPTURE-007 |
| 4 Ledger not immutable | Accepted: D13 |
| 5 `purge` over-promises | Accepted: REQ-PRIV-002/003, ARCHITECTURE §5.6, PRODUCT §4 |
| 6 Redaction contract inconsistent | Accepted: ARCHITECTURE §6, K4 restated, REQ-REDACT-003/004 |
| 7 Ledger and session ref can disagree | Accepted: D14 |
| 8 Local transactions and recovery | Accepted: D15, REQ-STORE-007, REQ-INST-006 |
| 9 Worktrees and concurrent sessions | Accepted: ARCHITECTURE §5.2, REQ-LINK-007/008 |
| 10 Rewrite handling | Accepted: ARCHITECTURE §5.4, REQ-LINEAGE-001/003 |
| 11 Valid ledger is not trustworthy provenance | Accepted: REQ-LEDGER-003/005, REQ-FORGE-003, ARCHITECTURE §5.8 |
| 12 Trust boundary for remote content | Accepted: ARCHITECTURE §7.2, REQ-NFR-008 |
| 13 Shallow and partial clones | Accepted: ARCHITECTURE §7.3, REQ-NFR-009; Git minimum raised to 2.34, with a stated fallback below 2.45 |
| 14 Forge support assumed | Accepted in part: "any Git host" removed, compatibility table required (REQ-SYNC-009). Live tests on GitHub and GitLab need the owner's test repositories, so they are in M7 and not M0 |
| 15 Ledger scaling | Accepted: D15 (`fast-import`, batching), incremental `verify`, REQ-NFR-005 with a defined fixture |
| 16 One ref per session | Accepted in part: none locally (D11), no history (D14); one ref per shared session stays on the remote, measured in M7, with a separate transcript remote recommended for large teams |
| 17 Versioned wire format | Accepted: `docs/spec/FORMATS.md` and `docs/spec/vectors/` |
| 18 Status, outgoing and recovery commands | Accepted: REQ-QUERY-009, REQ-SYNC-003, REQ-INST-006 |
| 19 Hook installation contract | Accepted: REQ-INST-001/002/004 |
| 20 Features with poor cost to value | Accepted: D16 |
| Requirements table | Accepted; each row is reflected in revision 2 of PRODUCT.md |
| 21 to 23 Rattle | Moot: D8 |
| 24 Gate gaps | Accepted: the perimeter check compares against the last commit, tests are the only place a requirement ID counts as covered, milestones list their requirements in `docs/plan/required.txt` |
| 25 Dependency prohibition | Kept (D5), with the server reduced (D16). Reviewed again at the end of M2 against the time spent |
