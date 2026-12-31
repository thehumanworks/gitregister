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

**Decision.** The architect commits each accepted packet on the branch `dev`. No pushes. Agents do not commit. (Changed by the owner on 2026-12-23: the architect also pushes `dev` to the owner's remote `origin` after each accepted packet, without asking. Nothing else leaves the machine without the owner. Added by the owner on 2026-12-28: every push of `dev` to `origin` is followed by a push of the same commit to `main` on the owner's private GitHub remote `gh`, so that GitHub `main` always equals GitLab `dev`. Where the environment has no GitLab login, the push to GitHub alone is enough, as long as the owner is told that GitLab is behind.)
**Why.** Approved by the project owner. A commit per packet gives review baselines, rollback and bisection.

## D11. The local copy is a private store inside `.git` (2026-12-22) — transport replaced by D18

**Decision.** Locally, register data lives in a bare repository at `<git common dir>/register/store.git`. The code repository gets no register refs or objects. Remotes hold `refs/register/*` as in D1.
**Why.** Design review 1 showed what sharing the code repository's ref space costs: an ordinary `git fetch` can replace an unpublished ledger, `git push --mirror` sends transcripts that were meant to stay local, fetched remote objects land in the user's object database before we can look at them, thousands of session refs slow ordinary Git commands, and `git log --all` fills with our commits. A separate store removes all five at once, makes worktrees share data without extra work, and makes uninstalling a directory removal.
**Cost.** Transport must move the store's objects while using the code repository's remotes and credentials. Revision 2 planned to include the code repository's configuration in store commands; design review 2 showed that this cannot work in general, and D18 replaces it.
**Rejected.** Remote-tracking refs inside the code repository (fixes the fetch problem only). A store outside `.git`, for example under `~/.local/share` (loses the tie to the repository when it moves, and worktree sharing).

## D12. Sharing is per remote, by consent, and limited to what the remote already has (2026-12-22) — refined by D20

**Decision.** Nothing is sent until `git register share <remote>`. What is sent to a remote is the set of records about commits reachable from that remote's branches and tags, and the sessions those records name. Each remote has its own published ledger; the local ledger is a superset of all of them. Automatic publication is opt-in, runs after a push has succeeded, and never inside the push.
**Why.** The first design pushed transcripts to the code remote by default and from inside `pre-push`. A transcript can hold proprietary code and private conversation even with perfect secret detection; a public repository would have received it. Publishing the whole ledger also disclosed links for branches the user had not pushed. And a push started inside `pre-push` runs before the server accepts the user's push, runs on `--dry-run`, and can delay or fail the user's command. Selection by reachability also means that tentative records (an aborted rebase, an abandoned branch) are never published, without tracking them.
**Cost.** The default is less magic: a team must run `share` once per clone, or set it in their onboarding. `sync --dry-run` and `status` exist so that this stays visible.

## D13. Records are stored at the hash of their whole content; merge is plain union (2026-12-22)

**Decision.** Every ledger record's path ends in the SHA-256 of its canonical bytes. Two observations of one logical link are two records. Merge is map union; the same path with different content is an integrity error. Records carry no free text and no author field.
**Why.** The first design hashed only a link's identity, so two writers could produce different blobs at one path, and the tie-break (smaller bytes win) silently discarded one writer's evidence, which `verify` then accepted. Tombstones had the same flaw without a tie-break. With full content addressing the merge cannot lose anything, the append-only rule has no exception, and the kernel property K3 becomes simpler. The author and signature of the ledger commit that added a record say who published it, which is not always who observed it: a merge commit carries records that other people made (ARCHITECTURE §5.6, "Authority").
**Rejected.** Keeping identity hashing and merging the evidence arrays (a merge that rewrites records is no longer append-only).

## D14. Sessions are sets of snapshots; session refs are replaced, not appended (2026-12-22) — refined by D19

**Decision.** A capture is a snapshot named by the hash of its manifest. A session ref points to a parentless commit holding the current snapshots. The ledger's SessionEntry binds a snapshot ID to the transcript's size and hash. Updating a session ref is a compare-and-swap; merging two versions is the union of their snapshots minus the replaced and the tombstoned. The normalized AgentSession record is derived when read, not stored.
**Why.** The first design ordered ledger entries and session refs by different wall-clock rules, so the ledger could describe one capture while the ref held another, and a later clock could discard a longer transcript. Snapshot IDs bind the two. Parentless commits keep storage equal to the current content, so `purge` and `scrub` remove old content at once, and fetching a session never transfers its past. The audit trail of captures is the ledger. Storing one transcript instead of two halves the size and gives redaction a single input.
**Risk.** A host that refuses non-fast-forward updates of `refs/register/sessions/*`. The compatibility table (REQ-SYNC-009) checks this per host; a host that refuses cannot hold transcripts, and `sync` says so (D18 dropped the delete-then-create fallback).

## D15. Hooks queue events; a drain does the work (2026-12-22) — refined by D22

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

## D18. Transport runs in the code repository; objects go to the store through Git's object-directory variables (2026-12-22) — replaces the transport paragraph of D11

**Decision.** `ls-remote`, `fetch` and `push` for `refs/register/*` run in the code repository under the remote's name. A fetch sets `GIT_OBJECT_DIRECTORY` to the store and names an explicit source ref with no destination, so objects land in the store and no ref or `FETCH_HEAD` is written; gitregister writes the store's ref afterwards, for validated content only. A push sets `GIT_ALTERNATE_OBJECT_DIRECTORIES` to the store and pushes commit IDs to explicit refs, session refs with `--force-with-lease=<ref>:<expected>`.
**Why.** Design review 2 showed that including the code repository's config file in store commands (`-c include.path`) cannot reproduce the user's effective configuration: `includeIf` conditions are evaluated against the store, per-worktree config is missed, and unrelated settings (`core.bare`, fetch mappings) leak into the store command. Running in the code repository uses Git's own resolution, so credentials, URL rewrites, push URLs and SSH settings are exactly those of the user's pushes. It also gives validation before reachability for free: fetched objects have no ref until they pass.
**Evidence.** A spike on Git 2.56.1 (two clones and a bare remote, 2026-12-22): after the fetch the code repository had the same object count and refs as before and could not read the ledger commit, while the store could; create, replace, stale-lease refusal and delete of a session ref all behaved as a compare-and-swap; `receive.denyNonFastForwards` did not stop the replacement (it applies to branches only); `git push --mirror --dry-run` listed the register refs for deletion. The spike becomes the first M4 packet, extended to Git 2.34, partial clones, linked worktrees and several push URLs.
**Consequences.** Consent is recorded for the URLs a remote name resolves to, and asked again when they change. A remote configured as a mirror is refused. The delete-then-create fallback of D14 is dropped: it had no concurrency protection, and no plain Git server needs it.

## D19. The ledger alone decides which snapshots are current (2026-12-22) — refines D14

**Decision.** Currency is computed from SessionEntry records and tombstones only. A session tree is content: the union of two trees is filtered by the ledger, a snapshot without an entry is ignored, and a current snapshot without content is unavailable, never replaced by an older one. Two different entries for one snapshot are an integrity error (D24: one that is reported and contained when the ledger is read, not one that stops a merge). A capture decides "unchanged" and "what it replaces" from the ledger and the new transcript (the old transcript is a prefix of the new one, tested by hash), with local state as a second source only for the case where redaction rules changed.
**Why.** Revision 2 said "minus those replaced by a snapshot present". With A replaced by B replaced by C, a clone that still held A and merged a tree holding only C brought A back, and the result depended on merge order (design review 2, C1). Entries are in the ledger, which only grows, so the answer is the same everywhere.
**Alternatives.** Keeping every replaced manifest in the tree as a marker: grows forever and duplicates the ledger. A hash of the unredacted source in the manifest, to recognise continuations after a rule change: it would publish a fingerprint of unredacted content.

## D20. What a remote may receive (2026-12-22) — refines D12

**Decision.** Sharing levels are `none`, `ledger` and `all`; there is no transcripts-only remote. A record-only repository names the code remote whose commits decide eligibility (`register.<remote>.commits`). Published commits are read from what the remote advertises at sync time, not from remote-tracking refs. `private` withholds a session's links as well as its transcript. A session with other, unpushed commits keeps its newer snapshots local until they are pushed or the user allows it. Provider fields in shared records are identifiers without spaces or slashes.
**Why.** A transcripts-only remote had no ledger to authorise, replace or tombstone its content, and no way to say which code commits it was for (review 2, C3). Selecting links by commit alone published the existence, provider and timing of a private session; a session that continued after its first push made its later, unrelated work eligible; and the provider grammar allowed sentences (C2).
**Cost.** Two `ls-remote` calls for a record-only remote. A session that was linked to a commit the user abandoned on a local branch is held until the branch is deleted, the link voided, or `allow` is run; `sync --dry-run` and `status` say why.

## D21. A void covers the pair for everything observed; a person can link again (2026-12-22)

**Decision.** A Void withdraws every Link of its commit and session, whenever recorded. A `manual` link can answer Voids by listing their record IDs in `after`; when every Void of the pair is answered, the pair's manual links count again (the exact rule is D24's). Evidence per kind is a closed table. `tool-commit` needs a shell call of the session that overlaps the commit in time and either names `git` or printed the commit's ID; when several sessions qualify and the output does not single one out, none gets it.
**Why.** A void that could never be undone left no way to correct a mistaken `unlink` (review 2, H7); a void listing record IDs would let the same link come back from another clone's observation. Naming the voids a manual link comes after is reversible, needs no clock and converges under union. An open evidence grammar would let two validators disagree (H1). Time overlap alone called a person's commit an agent's whenever the agent had a test run going (H2).
**Limit, stated in the product.** `assisted` says which files a session edited, not who wrote the commit. REQ-LINK-007 is worded accordingly.

## D22. Local writes: objects first, then one ref transaction; only `sync` publishes (2026-12-22) — refines D15

**Decision.** The drain builds objects with `fast-import` under temporary refs, then moves the ledger and session refs in one `update-ref --stdin` transaction with expected old values. An event is deleted only when its effect is present in the store, and recovery completes whichever half is missing. The drain never uses the network. `pre-push` records only that a push was attempted; the background sync it may start decides what is eligible from what the remote advertises.
**Why.** `fast-import` updates refs one by one and refuses the non-fast-forward update that replacing a session commit is; a crash could leave an entry without its snapshot, and the old recovery rule then stopped early (review 2, C6). Comparing pushed commits with remote-tracking refs did not prove a push succeeded, and letting every draining command publish meant a query could upload (review 2, section 3).

## D23. Disposition of design review 2 (2026-12-22)

The review is `docs/plan/reviews/spec-r2-formats.md` (gpt-6.3-astra, on revision 2, the formats, the vectors and packets M1-1 to M1-4).

| Finding | Disposition |
|---|---|
| C1 Merging session trees can bring back replaced snapshots | Accepted: D19, FORMATS §3.3 and §4, ARCHITECTURE §4.4 |
| C2 Publication can disclose private sessions and unrelated work | Accepted: D20, ARCHITECTURE §5.5, REQ-PRIV-004/005, REQ-SYNC-004 |
| C3 Separate ledger and transcript remotes have no protocol | Accepted by removing the mode: D20, REQ-SYNC-002 |
| C4 Purge and scrub can be undone by a later sync | Accepted: FORMATS §3.4 (a purged session is never captured again), ARCHITECTURE §5.5 step 7 and §5.6, with the remaining window stated |
| C5 Redaction guarantees | Accepted: REQ-REDACT-004 reworded (values, not bytes, for JSON), stored form in FORMATS §5 with short escapes so an unredacted line never grows, stored lines must be readable, overlap and boundary rules in DETECTORS §1, what the type barrier does not show in ARCHITECTURE §6 |
| C6 One `fast-import` run is not a transaction | Accepted: D22 |
| H1 Evidence validity | Accepted: closed table in FORMATS §3.1, vectors for each refusal, an exhaustive test in packet M1-4 |
| H2 Attribution by coincidence | Accepted: D21 |
| H3 SessionEntry not bound to the manifest | Accepted: one entry per snapshot, projection equality (FORMATS §3.3, `verify`) |
| H4 Snapshot identity and incremental capture | Accepted: D19, ARCHITECTURE §5.3; title derivation and times without timestamps in FORMATS §3.3 and §4 |
| H5 Session commits not deterministic | Accepted: FORMATS §4 fixes the commit's bytes, the time, the tree shape and the empty case |
| H6 Unknown versions and paths | Accepted: FORMATS §3.0 (envelope, unknown types, what a reader may do); a local reverse index in state |
| H7 Void semantics, repeated observations | Accepted: D21, ARCHITECTURE §4.3 |
| H8 Event size, push events | Accepted: FORMATS §6 (split rewrite events, no push details, order by kind) |
| Mirror push deletes remote register refs | Accepted as a limit: warning in `pre-push`, `sync --restore`, REQ-SYNC-006 reworded |
| Remote-tracking refs do not prove a push | Accepted: D22, D20 |
| `--dry-run` must show transcripts; queries must not publish | Accepted: ARCHITECTURE §5.5 step 5, REQ-SYNC-003/008 |
| Authority for fetched voids and tombstones; missing remote ledger; publisher is not author | Accepted as a stated trust model: ARCHITECTURE §5.6 "Authority", REQ-LEDGER-005, `sync --accept` |
| Objects arrive before validation; fetch limits | Accepted in part: no ref before validation (D18). A size limit on what a fetch may download is a hardening item for M7 |
| Lazy fetch in queries | Accepted: ARCHITECTURE §7.1 and §7.3 |
| Forge behaviour tested too late | Accepted in part: the plain-Git spike opens M4. Live GitHub and GitLab rows still need the owner's test repositories |
| Gate: full gate fails without Kani; requirement tracing; perimeter | Accepted: V-1 lands before M1 closes. Tracing by test name instead of text position, and comparing harness bounds, are part of V-1 |
| Vectors: mixed ID lengths, trailer origin, version order | Accepted: origin has the commit's length; vectors regenerated with 30 more refusals, `invalid_snapshots` and unknown-type cases |
| Packets M1-1 to M1-4 | Accepted: depth ceiling (M1-2), SHA-256 length domain (K5), `Eq` values, indexed span errors, stable tie-break, no linear-time claim, records keep their encoded bytes and never hash a fallback, `register_core::json` in tests, exact title rule, dependencies in the roadmap. `Json::Number` holding unchecked text stays: only the reader builds numbers on the path to storage |
| Transport by `include.path` | Rejected by the review and replaced: D18 |
| Dependency prohibition | Unchanged: reviewed at the end of M2 |

## D24. Disposition of the check of revision 3 (2026-12-22)

The check is `docs/plan/reviews/spec-r3-check.md` (gpt-6.3-astra). It confirmed the classification of all 80 refusal and unknown-format vectors and found these gaps, all accepted:

| Finding | Change |
|---|---|
| `after` holds at most 16 Voids but had to name all of them, so a seventeenth Void made a pair uncorrectable | The rule is per Void: a Void is answered when some manual link of the pair names it. Several manual links answer together; there is no ceiling (FORMATS §3.2) |
| Two `unlink`s in one second were one record, so the second did nothing after a correction | A new Void's `at` is later than every Void of the pair |
| The repeat check dropped a correcting `link` (its evidence is empty, so it "added nothing") | Observations and a person's `link` have separate rules (ARCHITECTURE §4.3) |
| A newer Link need not say which session it is about, so "publish by class" could leak | Records of unknown format are never sent to a remote that lacks them |
| A source that returned to an earlier state produced the ID of a replaced snapshot | A prefix of a current snapshot is nothing new; a snapshot ID is never captured twice (ARCHITECTURE §5.3) |
| "Merge refuses" two entries for one snapshot, against REQ-LEDGER-002 | Merge stays the plain union; the conflict is contained at read time and reported (FORMATS §3.3) |
| An entry already on a remote let later content through after `private` | Sharing state is checked again when snapshots are selected |
| A scrub that leaves nothing needs the remote ref deleted even when nothing is sent | Step 7 covers refs that hold what is no longer current |
| A text line whose redacted form parses as JSON; invalid UTF-8 | The line is processed again as JSON; the U+FFFD exception is stated (FORMATS §5, REQ-REDACT-004) |
| An interrupted capture versus "nothing is new" | Missing content of a current snapshot is written, with no new record |
| `echo git` counted as a Git command | The command must name a commit-making subcommand; still called a heuristic |
| Rewrites A→B, B→C are not order-free | Stated; one batch is applied to a fixed point |
| Third parties can also restore a pair; trailer fallback on withdrawn pairs | Authority paragraph; fallbacks skip withdrawn pairs |
| `+1` as a number | Numbers are `[1-9][0-9]*` |

Left for packet M1-6: paths for the unknown-format vectors, and tree vectors that show these rules in every merge order.

## D25. The time of a new Void starts at the clock, not after the latest Void (2026-12-23) — refines D21

Packet M1-6 found that the rule "a new Void's `at` is later than every Void of the pair" lets anybody who can push to the remote make a pair impossible to unlink: a Void at the latest time that the format allows, and a manual link that answers it. The next Void would need a time that does not exist. REQ-LINK-009 promises any number of corrections.

**Decision.** `unlink` takes the first time from the current time on whose Void no manual link of the pair names (FORMATS §3.2). That Void is new and open, by the same argument as before, and the search is as long as the `after` lists of the pair at most.

**Alternatives.** Keep the rule and raise the time limit: the same hole one step further. Give a Void a counter or a random part: a new field in a record format for something a rule can do. Refuse Voids with a time far in the future: a clock rule in a format that otherwise has none, and it breaks merging (a record valid on one machine and not on another).

**Cost.** A Void's time no longer orders the Voids of a pair. Nothing depended on that: which links count is decided by which Voids are named, not by times.

## D26. The store lock is an advisory lock of the operating system (2026-12-23) — refines D22

Revision 3 described `lock` as a file that exists while a process holds it, taken over "after the holder's process is confirmed dead or the lock is older than a bound". Each half is weak. A process ID can belong to another process by the time it is checked, an age bound either interrupts a long capture or leaves a repository stuck for that long, and two processes that find the same dead holder can both take over unless a second lock guards the first.

**Decision.** `register/lock` is a file that stays in place, and the holder has an exclusive advisory lock on it from the standard library (`File::try_lock`, which is `flock` on macOS and Linux). The operating system releases it when the holder ends, also when it is killed. There is nothing to take over and nothing a person has to remove. Where a filesystem does not support such locks, commands run without it and `doctor` says so; this is safe, because the lock was never what protects the store: every ref moves in a transaction with the old value that the plan was computed from (D22), so of two writers that overlap one finds its transaction refused and starts again from the store as it is.

**Alternatives.** A lock file with a process ID and a time: above. A lock directory with a heartbeat file: a thread or timer in a tool that otherwise has neither. Git's own `*.lock` files alone: they protect one ref update, not the read, plan and write of a drain, so two drains would do the same capture twice before one of them fails.

**Cost.** Advisory locks do not work on some network filesystems; there the ref transactions alone carry correctness, at the price of repeated work when two drains overlap.

## D27. Store commands use no user or system Git configuration; Git 2.34 is the oldest supported (2026-12-23)

**Decision.** Every Git command that names the store runs without the system and the user configuration, with maintenance and hooks off, and names the store as a safe directory on the command line (ARCHITECTURE §7.1). Commands that name the code repository, the transport commands of §5.5 among them, keep the user's configuration, because there the point is to behave exactly as the user's own Git does (D18). What gitregister needs from the user's configuration for the store (whether to sign, and with which key) it reads from the code repository and passes explicitly.

Git 2.34 (November 2021) is the oldest version that every command accepts. It is what Ubuntu 22.04 ships, it has SHA-256 repositories, reference transactions on standard input and `--path-format=absolute`. `GIT_NO_LAZY_FETCH` needs 2.45, and ARCHITECTURE §7.3 says what is skipped below that.

**Alternatives.** Let the store follow the user's configuration: then a `core.hooksPath`, an alias or `gc.auto` of the user changes a private repository that the user never works in, and a bug report cannot be reproduced without their configuration. Write the settings into the store's own `config` file: a user or system setting that the store does not override would still apply, and there is no end to that list.

**Cost.** A user who wants to change how Git treats the store (for example its `core.fsync` level) cannot do it through their Git configuration. No requirement asks for that.

## D28. Two withdrawals of one pair in the same second are one record (2026-12-23) — refines D21, D25

The review of M1 (`docs/plan/reviews/M1-ledger-session.md`, finding 1) showed this case: two clones withdraw the same pair in the same second, each offline. Their Voids have the same bytes, so they are one record. One of the two people then links the pair again. After the merge the pair is linked, although the other person's withdrawal was never seen by the one who linked. REQ-LINK-009 said that between clones that do not know of each other the withdrawal stands.

**Decision.** The format stays. A Void states that a pair is withdrawn as of a second; two people who state that in the same second state one fact, and one record holds it, as for every other record (REQ-STORE-006). A person who links afterwards has answered that fact. The result is also what the order of the clock gives: a withdrawal at a time, and a link by a person at that time or later. REQ-LINK-009 and FORMATS §3.2 now say so, and a merge vector fixes it.

**Alternatives.** A random part in each Void, as the review proposed: it makes the two withdrawals two records and would also make the search of D25 unnecessary. But the tool has no source of randomness and needs none anywhere else; equal facts would stop being equal records, in the one record type where two machines are most likely to write the same thing on purpose (a scheduled job that withdraws the links of a session on every clone); and the person who linked would have to link a second time after the next sync, for a withdrawal that says nothing the first one did not. A per-clone identity in the Void: the same, and it puts an identifier of a machine into shared records, which REQ-PRIV-005 keeps out. Time in nanoseconds for Voids: a random part by another name.

**Cost.** In this one-second coincidence a withdrawal made on one clone is corrected by a link whose writer saw only the other clone's. `show --all` still shows the Void and the link that answered it.

## D29. A killed Git may leave a transaction half done; every half is valid and the next writer completes it (2026-12-23) — refines D22

Packet M2-2 killed writers at spread moments (`crates/host/tests/store/killed.rs`). Git takes every lock of a ref transaction first and then moves the refs one after another. A Git that is killed in between leaves some refs moved and others not, with their lock files. D22 said that a transaction changes all refs or none; that holds for every failure except this one.

**Decision.** The design does not need more than Git gives. Each ref alone is at a valid value, old or new, because objects are complete before any ref moves. A ledger that has a SessionEntry whose snapshot is not in the session tree is the ordinary state of a clone that has the ledger and not the content, so readers handle it already. A session tree with a snapshot that the ledger does not name is ignored by readers (FORMATS §4). The next writer reads each ref as it is and plans from that: the capture decision writes the missing half (ARCHITECTURE §5.3 names both cases), and an event is deleted only when both halves are there (§5.1). A writer that holds the store lock removes the lock files of refs that a killed Git left; nothing else can hold them then.

**Alternatives.** The `reftable` backend, whose transactions are one append: not in Git 2.34, and the store would then not be readable by the oldest supported Git. One ref for everything (ledger and sessions in one tree): fetching the ledger would then fetch transcripts (REQ-STORE-002). A journal of our own beside Git's: a second mechanism for a state that is valid without it.

**Cost.** Between the kill and the next write, `show` can name a session whose content is "not here yet" on the machine that recorded it. The next drain or command that writes ends that.

## D30. gitregister packs its store itself, in the drain (2026-12-23) — refines D27

Store commands run with `gc.auto=0` and `maintenance.auto=false`, so that Git never starts maintenance inside a hook or leaves a detached process behind (D27). Packet M2-2 pointed out the other side: nothing ever packs. Each write adds loose objects (six for one link), and the timings of REQ-NFR-005 are for a packed store.

**Decision.** The drain, after its write and under the store lock, runs `git gc --auto` in the store with fixed thresholds and no detaching. (Replaced by D102: one form of `git gc` for all, and the drain sees for itself when the store is due.) It is the one place that already runs in the background, holds the lock, and has just written. `repair` packs without thresholds. Unreachable objects are kept two weeks, as Git does; `purge` and `scrub` prune what they remove themselves. Because a running `gc`, `fetch` or `fast-import` has unfinished files that look like a killed one's, every program that writes into the store holds the lock while it does.

**Alternatives.** Leaving `gc.auto` on: Git would then pack from whichever command crosses the threshold, including one a person waits for, and detach. Packing in every writing command: tens of milliseconds added to `link`, which has 100 ms in all. A separate `gitregister maintenance` command: one more thing to remember, for work the tool can do unasked.

**Cost.** A store that only ever sees foreground commands (hooks never installed, `link` typed by hand) is packed only by `repair`. `doctor` reports the number of loose objects.

## D31. Git writers hold the store lock themselves; without locks, age decides (2026-12-23) — refines D26, D29, D30

The second-model review of M2-2 (`docs/plan/reviews/M2-2-store-io.md`, findings 2 to 4 and 6) showed that "I hold the lock" did not mean "no earlier writer is at work". The lock belonged to the gitregister process; a `git fast-import` or `git update-ref` that it had started lives on when only gitregister is killed, and the next writer, with the lock in hand, removed that Git's unfinished pack and its ref locks.

**Decision.** The lock is given to the Git processes that write. It is an `flock` on an open file, and a child that inherits that open file keeps the lock until it ends; the standard library can hand a child an open file only as one of its three standard streams, so writers get it as their standard error, opened for reading only (what Git would print there is lost, and was never used or logged). With that, holding the lock proves that every earlier writer has ended, and the holder may remove everything a killed writer left: all ref locks under `refs/register/`, not only those of its own plan. `.keep` files are removed only when `fast-import` wrote them.

On a file system without locks nothing proves that. There, leftovers are removed when they are older than one hour, and `repair` removes them at once on the person's word. D26 said that ref transactions alone carry correctness without the lock. That stays true for what is recorded: nothing is lost or written twice. It is not true for getting on with work: after a kill, writes can fail for up to an hour. D26's cost paragraph is corrected by this one.

The same review (finding 1) showed a transaction that did not name a session ref which was already where the plan wanted it. Every ref that a plan depends on is now in the transaction, as a change or as a check.

**Alternatives.** Waiting for the child's process ID to disappear: the ID can be another process by then. A second lock file that Git children take themselves: Git has no such option. Ending the child from the parent on every exit path: a kill has no exit path. Removing leftovers by age everywhere: an hour of failed writes after every kill, on the file systems where the exact answer is available.

**Cost.** Standard error of Git's writers is not available for diagnosis; their exit status and what they print on standard output still are. A Git writer that hangs keeps the store locked until someone ends it; `doctor` shows the lock as held.

## D32. A sub-agent's transcript is a session of its own that names its parent (2026-12-23)

Looking at what Claude Code and Codex write today (by key names and counts only, `scripts/dev/transcript-shape.py`) showed that a sub-agent's work is not in the transcript of the session that started it. Claude Code writes each sub-agent to a file of its own beside the session's file, with the same session ID and an agent ID; the session's own file has only the call that started it and its last message. Codex gives a sub-agent a thread and a rollout file of its own. In an orchestrated session nearly every edit and many commits are made there. Reading only the main file would give such commits no `files` evidence and often no link, and would store none of the work that led to the code.

**Decision.** Each such file is captured as a session of its own (REQ-CAPTURE-010). Its key is formed by the adapter from what the agent program wrote (Claude Code: `<session ID>.<agent ID>`; Codex: the sub-agent's own thread ID), and its manifest has the optional key `parent` with the native ID of the session that started it. Links are decided per session as before, so a link says which transcript has the evidence; only the marker of the committing process, which cannot tell sessions of one program apart, goes to the root of the family (ARCHITECTURE §5.2). A sub-session is shared and kept private with its root (§5.5).

**Alternatives.** One session whose snapshot holds several files: a change of the session tree and of every reader, and a transcript that grows in several places at once breaks the rule by which a capture continues another (the first bytes of the file). Folding the sub-agents' edits into the parent's facts and storing only the parent's file: the link would name a transcript that does not show the edit. A naming convention in the key alone: Codex's sub-agents have IDs of their own, so the key cannot carry the relation for every provider.

**Cost.** A session with many sub-agents is many session refs (one fetch and one ref each); the limit of 1,000 per session is a guess that the first large stores will test. Outputs must group by root, or a commit of one orchestrated session looks like the work of twenty.

## D33. A marker can name its session; a commit can find its transcript (2026-12-23)

The marker of a committing process (`CLAUDECODE=1`) said which program committed, not which of its sessions. With two sessions of one program in a worktree it decided nothing, and a session whose hooks were not installed was not known at all. Reading the programs' documentation and this project's own environment (`docs/research/agent-hooks.md`) showed that Claude Code sets `CLAUDE_CODE_SESSION_ID` in every command it runs, and that the Codex binary has a `CODEX_THREAD_ID`. It also showed that Codex runs a hook only after the user has trusted it in the program, so no installer can make Codex's hooks active.

**Decision.** The commit hook records, with each marker, the session ID that the environment names, when it is a valid native session ID. In the link decision a marker with a name gives `env:<provider>` to the named session and to no other of that provider (ARCHITECTURE §5.2); a marker without a name, or with a name the clone knows no session for, decides as before. A commit whose marker names a session without a known transcript makes the drain look for the file in the one place the adapter derives from the ID (§5.3). The evidence tag stays `env:<provider>`: the record says what was seen in the environment, and the session key of the link says which session.

**Alternatives.** Relying on the agents' hooks alone: Codex sessions would be captured only after a manual step that `init` cannot check, and any session started before `init` would be missed until `scan`. A new evidence tag `env-session`: a format change for a difference a reader can already see (the link's session), and old clients would refuse the record. Scanning the agents' directories at every commit: unbounded work in the drain for what one derived path gives.

**Cost.** The variable names are the agents' and can change; `CODEX_THREAD_ID` is not documented and is confirmed only by the end-to-end run of M3. A wrong or stale ID in the environment (a shell that a session left behind, used later by a person) gives that session an `agent` link it should not have; the link's evidence shows `env` without `tool-commit`, which is how a reader can tell, and `unlink` removes it.

## D34. Hooks are installed where they touch nobody else's file; the agents' hooks are the user's (2026-12-23)

`init` has to add four Git hooks to repositories that often have hooks already, kept by a hook manager, tracked in the project, or shared through `core.hooksPath`. Renaming an existing hook and calling it from ours breaks every hook that looks at its own name (husky's stubs do), and a wrapper cannot keep a program's name. Since 2.54 Git runs hooks that the configuration defines, beside the hook file; tried here with Git 2.56.1: they run before the hook file, each gets the arguments and its own copy of standard input, they run in linked worktrees, and a command whose program is missing stops a commit.

**Decision.** Three ways, in this order (ARCHITECTURE §5.9): own files in the repository's own hooks directory when nobody else's hook is there (every Git runs them); hooks in the repository's configuration when Git runs those (nobody's file is touched); lines added to existing shell scripts only when neither applies. One shell text for all of them, which cannot fail and falls back to nothing when the binary is gone. The agents' hooks go into the user's own files (`~/.claude/settings.json`, `~/.codex/hooks.json`), changed as text so that every other byte stays, and `uninstall` removes them only with `--agents`.

**Alternatives.** Configuration hooks always: a Git client older than 2.54 (a bundled Git of a graphical client, Apple's Git) would run nothing, in the many repositories where plain files disturb nobody. Hook files always: the cases above. A file in `.claude/` of the working tree for the agent hooks: it changes the working tree, which no command of ours does, and a new worktree would not have it. Writing JSON back from a parsed value: it reorders and reformats a file that people edit by hand.

**Cost.** Two mechanisms to test, and `doctor` has to say which is in effect and whether it still is (a hook manager installed later takes the own files out of use until `init` runs again). The agents' files are outside the repository: a repository-level command changes a user-level file, which is why `init` names each change and has `--dry-run`. With hooks in the configuration, a commit made through an older Git client leaves no event and is found by `scan`.

## D35. Without locks, a lock file of Git is removed only on the person's word; a failed lock is not "no locks" (2026-12-23) — refines D31

The second-model review of M2-2b (`docs/plan/reviews/M2-2b-store-hardening.md`, findings 1 and 2) showed two holes in D31's rule for file systems without locks.

First, the age of a file says nothing about the file that is removed a moment later. Two writers find the same hour-old `ledger.lock`; one removes it and starts its transaction, in which Git makes a new `ledger.lock`; the other, which looked at the age before, removes that new one by its name. Second, every failure to take the lock counted as "this file system has no locks", so a writer that could not get the lock for a passing reason went on without it, while another writer, with the lock in hand, took itself to be alone and removed the first one's unfinished files.

**Decision.** Without locks, a writer removes only leftovers whose names no later writer makes again (temporary refs, which are deleted in a transaction that names their old value; `tmp_*` packs and objects; `fast-import`'s `.keep` files and crash reports), and only when they are older than one hour. Files with fixed names (ref locks, `packed-refs.lock`, `packed-refs.new`) are removed only by `repair --nothing-running`. "Without locks" means only that the operating system answers "not supported"; every other failure to lock fails the write, and the events wait.

**Alternatives.** Renaming the lock file away before judging it: the writer whose lock was renamed fails, and renaming it back races in the same way. A lock made of a directory (`mkdir` is atomic everywhere): it goes stale with a killed holder, and judging its age is the same race one level up. Keeping D31's rule and accepting the race: its result is a ref transaction that loses its lock under it, and the argument that nothing is lost would then rest on what Git does in a state its authors never meant to exist. Treating "no locks available" (`ENOLCK`) as "not supported": the same number is the answer of a server without a lock service and of a system that has run out of lock records, and the second passes.

**Cost.** On a file system without locks (rare: some network and user-space file systems), a Git writer that is killed while it holds a ref lock stops capture in that repository until the person runs `repair --nothing-running`; `status` and `doctor` say so, the events wait, and nothing is lost. On a file system that answers `ENOLCK` for good, nothing is written at all and `doctor` says why.

**Added with M2-2c (2026-12-23).** "Not supported" is `ErrorKind::Unsupported`, and on Apple systems also error 45, which this Rust does not map to that kind and which is what macOS answers for a file on such a file system. Every ref under `refs/register/tmp/` is the register's: one whose name is not that of a temporary ref of this version is counted, mentioned by `doctor`, never removed by a writer (a newer version may have made it), and removed on the person's word. (Taken back by D101: gitregister removes no ref that it did not make.) Without locks a writer looks for a fixed-name lock of Git before it makes any object, so failed writes leave nothing behind.

## D36. A compressed transcript is unpacked by the `zstd` program, when there is one (2026-12-23)

The counting run of M3-3 over the owner's Codex sessions found 3,657 of 3,728 rollout files compressed: Codex turns a file that is about a week old into `.jsonl.zst`. A capture at the end of a session, or at a commit, reads the file long before that. `scan` and `import` do not: on a machine where gitregister is installed today, nearly all earlier Codex sessions are in files it cannot read, and linking those is the first thing a new user sees.

**Decision.** The shell unpacks a file that begins with the zstd frame mark by running `zstd -dc` on it, with the same size limit on the output as on any transcript, and only in `scan` and `import`, never in a hook. Without the program on `PATH` such a file is counted and named as "compressed; install zstd", and nothing else changes. The adapters stay pure: they are given the unpacked bytes, and given packed ones they say so with an error of its own.

**Alternatives.** A decoder of our own in `std`-only Rust: about two thousand lines that read bytes other programs wrote, to maintain against a format that still grows, for a case where the reference program is one package away. Leaving the files unread and documenting it: honest, and it makes `scan` useless for Codex after a week. A third-party crate: against rule 1.

## D37. An agent's own files and temporary files do not make a session `mixed` (2026-12-23)

**Decision.** For the scope of a session, a directory or a written file under the agent's own directory or under a temporary directory of the system counts neither as inside nor as outside the repository. Every other place outside this repository's worktrees makes the session `mixed`, as before, and a session still needs one directory inside a worktree to be `repo`. A temporary directory under which a worktree of the repository itself lies is no temporary directory for this rule.

**Why.** The end-to-end tests showed that the scope looked only at working directories; with the files that a session wrote taken in (ARCHITECTURE §5.3, as the text always said), an agent that writes its plan, its memory or a scratch file makes every such session `mixed`, and `mixed` is not shared until a person allows it. Agents do this in most long sessions, so sharing would hold back most of what people turn it on for. Those two kinds of place are not work on another project: one is the agent's bookkeeping about this session, the other is scratch space by convention. The packet that builds this counts, over real transcripts and by classes of place only, how many sessions each rule makes `mixed`, and the numbers are added here.

**Alternatives.** Every place outside is `mixed` (the letter of the old text): safest, and it turns the default into "nothing is shared". Only another Git repository makes a session `mixed`: closer to the purpose, but it needs a walk up the directories for each place, and a private file outside any repository (a dotfile, a note in the home directory) would pass. A list that the person configures: one more thing to set before the tool is useful; `register.exclude` already lets a person keep sessions out by path.

**Counted (2026-12-23, packet M2-3c).** Over the main sessions with a directory on the first machine (90 of Claude Code, 1,579 of Codex), with the first directory a session names standing in for its worktree, and by classes of place only: `mixed` by the old rule 37 (41%) and 201 (13%); by this rule 8 (9%) and 108 (7%). 29 of the 37 and 93 of the 201 were `mixed` only for the agent's own files or temporary files. The numbers overstate `mixed` (a session started in a subdirectory counts the rest of its repository as elsewhere) and miss files that a shell command wrote, which no transcript lists.

**Addition (2026-12-23).** Three sessions of Codex had a place under `worktrees/` in the agent's directory. That directory holds checkouts of projects, so it is a place like any other, and work on a second project there is not shared unasked; a worktree of this repository there is inside, as everywhere. And because a variable can name any directory as the agent's, an agent's directory that is the home directory or lies above it, or that a worktree of this repository lies under, says something after all: it is treated like any other place.

**Counted again, and one exception (2026-12-23).** With the addition: `mixed` 10 of 91 (Claude Code) and 111 of 1,579 (Codex). The three sessions of Codex are those under `worktrees/`; two of Claude Code have their first directory inside the agent's directory, which stands in for the worktree in this count. A worktree of this repository in the agent's `worktrees/` does not make the agent's directory a place like any other: Codex puts worktrees there itself, and otherwise every session of such a repository, also one in the main worktree, would be `mixed` as soon as the agent wrote a plan or a memory file. Only a worktree elsewhere under the agent's directory does.

## D38. What a stand-in in a proof harness may be (2026-12-23)

**Decision.** A harness may replace a function of std by a stand-in of one of four kinds: equal to the original within a stated bound, by a harness of its own; any answer, with the original's answers among them; a value the harness knew beforehand, failing for any other input; and no `Drop` for a std collection that holds no product type with a `Drop`. ARCHITECTURE §8.2 states them and §8.4 states what each leaves open. The model-checking step may take about an hour; it runs only in the milestone gate. What the solver cannot reach of the canonical codec (the order of keys, repeated keys, two entries, escapes of control characters) is covered by an exhaustive test of the kernel over a small alphabet against a grammar written separately.

**Why.** The rule before this one asked that a stand-in be proven equal to the original for every input. The harnesses for K2, K3, K4 and K6 (packet V-2) showed that this cannot be had: the solver does not get through std's `Drop` of a nested value (three of five harnesses tried with it did not end), nor through `str::from_utf8` and `split_once` on texts as long as a ref name. The four kinds are those for which the argument of soundness is short: an over-approximation proves more, not less; a known value is checked by the stand-in itself; a missing `Drop` cannot change an answer. Without the fourth kind 14 of the 19 harnesses of K2 go, and K2 keeps little more than the ceiling of 64 levels.

**Alternatives.** Keep the old rule and drop the harnesses that need more: the properties would then rest on tests alone, which is less. Shorter bounds to keep std's own functions: tried, the solver does not end even at the smallest sizes that mean something. Run the harnesses in parallel to cut the hour: possible later, memory limits it (one harness takes up to 10.7 GB), and the script reads Kani's output line by line.

## D39. A hook does not flush its event file to the disk (2026-12-23)

**Decision.** Event files, and the commit message file when the trailer is added, are written whole under a name of their own and not synced. The files that a person's command writes and everything in the store keep their syncs; the drain's state files lost theirs the same day (below).

**Why.** Measured in packet M3-4 (release build, 200 runs, macOS): starting the process 3.9 ms, one `git rev-parse` 8.1 ms, one file with a full sync 5.0 ms. With the sync `post-commit` took 14.9 ms at the 95th percentile, `post-rewrite` with 1,000 pairs (four event files) 30.8 ms and `prepare-commit-msg` with the trailer 22.9 ms, against the 20 ms of REQ-NFR-004. The sync buys nothing that matters: the commit that an event tells of is not flushed that way by Git, a damaged event file is already handled (it is set aside and shown by `status`), and `scan` recovers what no event told of. Rust's std offers a full flush or none on macOS; an ordinary `fsync` would need a foreign call, which the product does not make.

**Extended the same day to the drain's state files** (`session-state`, `captured/`, `facts/`, `tried`), after packet M3-5b measured 22 of 25 seconds in their syncs for 1,000 sessions captured at once. They hold nothing that cannot be made again: a missing or cut file costs one more look at a transcript, and a session whose remembered start is lost is found again by its next event or by `scan`. One thing a lost `session-state` cannot give back is `outside` (FORMATS §6), which only a hook's event says; the snapshot keeps it instead: a capture after a `mixed` snapshot is `mixed` (ARCHITECTURE §5.3, re-audit of M6-5), so that only a `repo` snapshot whose state was lost before the next drain misses it. They are still replaced in one step, so a reader never sees half a file from a writer that is alive.

**Alternatives.** Keep the sync and raise the limit: every commit of every user pays for a guarantee that the commit itself does not have. One event file for all pairs of a rewrite: possible up to 256 pairs by the format, and a rebase of 1,000 commits would still be over. Sync in the drain instead: the drain reads the events at once and deletes them; there is nothing left to sync.

## D40. The start of the first prompt is kept in the manifest (2026-12-23)

**Decision.** A snapshot's manifest gets, beside the optional `title`, the start of the redacted text of the first prompt that a person typed, and that prompt's whole length. Like the title it is covered by the snapshot ID, is not part of the SessionEntry (the ledger holds no free text), and goes where the transcript goes. `show` prints it from the manifest and opens no transcript. FORMATS 4 and the vectors change with the packet that builds it (M2-8), after the packets that are running on today's format have landed; until then `show` reads the transcript for it.

**Why.** REQ-QUERY-001 wants the first prompt in `show`, REQ-NFR-005 wants `show` to open no transcript. Measured in packet M2-5b: the first prompt of a 30 MiB transcript costs 130 to 150 ms, of which 77 ms is the SHA-256 of the whole transcript that must be right before one byte of it is shown, and the rest is Git handing it over. A commit with five sessions pays that five times. The title does not replace the prompt: for Claude Code it is usually a name that the program made up. Nothing has been released, so the format can still change at no cost to anyone.

**Alternatives.** Show the title only: loses what was asked for exactly where the title is a made-up name. Read the transcript only when it is small: two behaviours, and still a transcript read in a command that promises none. A cache outside the store: one more thing that can be stale, and it does not travel with the session.

## D41. Without locks, a drain announces itself and gives way to another (2026-12-23)

**Context.** On a file system without locks (`Locked::Unsupported`, D35) two drains can run at once. The store is safe: every ref is written with its expected old value. The state files are not: drain A reads a session's `start` event, drain B reads `start` and `end`, B writes the folded state and deletes both events, A then replaces the state with its older fold. Both events are gone and the session counts as open for ever (review `docs/plan/reviews/M2-5d-M3-5b.md`, finding 4).

**Decision.** A drain that gets `Unsupported` creates `state/drains/<time>-<random>` (a name of its own), lists the directory, and ends without doing anything when another file there is younger than one hour. It removes its file when it ends. A file older than one hour is a killed drain's and is removed by any drain, as other leftovers with names of their own are (ARCHITECTURE §5.1). Two drains that start in the same instant both give way.

**Alternatives.**
- *Read the state again and fold into it just before the write, and check it after.* Narrows the window and does not close it: a rename has no "only if unchanged".
- *A lock file or directory with a fixed name, taken over by age.* The take-over has the race that D35 names for Git's own lock files: between reading the age and removing the file another drain can have put its own there.
- *The smaller name wins when two see each other.* A drain that listed before the other announced itself cannot know that it was seen, so the later one must give way whatever the names say; a rule by name only helps the case where both wait anyway.

**Consequences.** On such a file system a drain that is killed delays capture by up to one hour (readers say `queueNotRead`; `status` and `doctor` show a drain that seems to be running, with its age; `repair --nothing-running` removes the file). `tried` needs nothing more: it is written by one drain at a time now. Where locks work nothing changes and the directory is never created.

## D42. A commit whose marker names a session that is not here yet waits for it (2026-12-24)

**Context.** Seen when packets M3-6 part b and M3-5c met (the test `what_the_hooks_queue_is_done_in_the_background`): a commit whose committing process named a session (D33) was decided by a quick drain before anything of that session had reached the register. Nothing was open in the worktree, so nobody was waited for, the commit's event went, and the session that was captured seconds later never got its link. The same happens to a session that was started in another directory and commits here (`git -C`, a `cd` inside a shell call, a monorepo with several repositories): its transcript is not in the folder that belongs to the commit's worktree, where the drain looked, and its own hooks say nothing to this repository because its working directory is elsewhere.

**Decision.** When the marker of a commit names a session of which the register has no snapshot and no event:

1. The drain looks for the transcript by the session's ID in every folder where that agent keeps transcripts (ARCHITECTURE §7.2), not only the one of the commit's worktree, within a bound on the directory entries it looks at. A file it finds is captured like any session and then read from the store.
2. If it finds none, the commit waits as it does for a transcript that is behind (ARCHITECTURE §5.2, decided again): it is decided again when a session with that ID is captured, and one last time when its day is over.

A session found this way is in scope for this repository because it committed here; the scope rules for its content (`register.exclude`, the size limit) apply as to any session.

**Why.** The marker is the strongest evidence there is and the only one that needs no guessing; losing it to timing or to where the agent was started makes the automatic link unreliable in ordinary use. Waiting costs nothing between decisions (`state/tried`).

**Alternatives.** *Leave it to `scan`*: a scan sees no committing process, so the marker is lost for good and only `tool-commit` or `files` can come back. *Let the hook resolve the transcript*: the hook has 20 ms and must not read the agent's folders. *Capture every session of the agent on this machine*: out of scope and a privacy problem.

**Cost.** A commit whose marker names a session that never shows up (a stale `CLAUDE_CODE_SESSION_ID` in a shell that a session left behind, D33) waits one day before it is decided without it; `status` counts it among the commits waiting for a transcript.

## D43. `scan` takes its commits from the `HEAD` reflogs, and its sessions from what the transcripts say (2026-12-24)

**Context.** REQ-CAPTURE-007 asks `scan` to find the sessions that the hooks missed, and ARCHITECTURE §5.2 lets it link them with the evidence `scan`. Two questions were open: which commits a scan may decide, since no hook told in which worktree a commit was made, and how it knows that a session worked in this repository.

**Decision.**
1. *Commits.* Only commits that an entry of a worktree's `HEAD` reflog says were made there (`commit`, `cherry-pick`, `revert`), from the bound on, and still reachable. The worktree of the decision is the reflog's. An amend entry also gives a rewrite pair.
2. *Sessions.* The adapter names the places where a session of these worktrees can lie; the transcript decides: a session is taken when an entry of it worked inside a worktree. For Codex, whose files are not sorted by project, that means reading every file of the days in the bound, in memory.
3. *The bound.* `init` records when it first ran (`state/since`); `scan` goes back further only when asked with `--since`.

**Why.** The decision function is scoped to a worktree (REQ-LINK-008), and `files` evidence holds for any commit that changed a path the session had edited: decided for a commit that a colleague made and the user pulled, it would link their commit to the user's session. The `HEAD` reflog is the one local record that says "this commit was made here", and it also gives the amend pairs that a lost `post-rewrite` event would have given. Reading a transcript of another project in memory to learn that it is another project's writes nothing and prints nothing; not reading it would miss every Codex session.

**Alternatives.** *Every commit of the local branches by the user's e-mail address*: the user's own commits from another machine arrive by pull and would be linked to sessions here. *Commits by committer time inside a session's time*: misses the commit a person makes after the session ended, which is the main case of `assisted`. *Trust the folder name for Claude Code*: the name is the path with `/` and `.` replaced, so two projects can share a name, and a session can leave its directory.

**Cost.** Commits older than the reflog (90 days by default, or a fresh clone) are not linked by `scan`; `link` and, in M5, `resolve` remain. `scan --since all` on a machine with thousands of Codex files takes minutes, most of it unpacking.

## D44. `uninstall` leaves hooks outside the repository unless told; hook changes are serialized (2026-12-24)

**Context.** The second-model review of M3-6 part b and M3-5c (`docs/plan/reviews/M3-install-commit-links.md`, findings 1, 2 and 10). `uninstall` took the existence of a register as permission to remove lines from a hooks directory that `core.hooksPath` names: with two repositories on one such directory, uninstalling in one removed the capture of the other. And `init` writes the two keys of a configured hook in two Git processes while `uninstall` took no lock: an `uninstall` between them leaves an event without a command, which stops every commit (ARCHITECTURE §5.9).

**Decision.** `uninstall` removes from a hooks directory that is not the repository's own only with `--shared-hooks`, the option that `init` needs to write there. `init` and `uninstall` change hooks under the register's `lock`. A configuration section is ours by its command, not by its name: foreign keys in it stay, and a foreign command under our name is left alone.

**Alternatives.** *Record in the register which repository wrote the shared lines*: the record dies with `--delete-data` or a deleted clone, and the lines would then belong to nobody. *One Git process for both keys*: Git has no command that sets two keys at once, and writing the configuration file ourselves gives up Git's own locking and includes.

**Cost.** A person who installed with `--shared-hooks` and runs a plain `uninstall` keeps the shared lines, which do nothing in a repository without a register, and is told the option.

## D45. What plain Git does to the transport of D18, and what gitregister does about it (2026-12-24) — refines D18

**Context.** Packet M4-0 tried the commands of ARCHITECTURE §5.5 against Git 2.56.1 before anything was built on them (`docs/plan/reports/M4-0-transport-spike.md`, `tests/e2e/tests/transport_spike.rs`). The design holds: objects reach the store and leave it through the object-directory variables, a session ref is a compare-and-swap, two clones that race have one winner, with SHA-1 and SHA-256. Ten things do not go as §5.5 said, three of them without an error.

**Decision.**

1. *A fetch refspec over `refs/register/` makes a push write a ref into the code repository.* Such a remote is refused by `share` and by `sync`. Deleting the ref after each push would be a write to the code repository, and a process that dies in between leaves `git gc` broken there.
2. *`ext::` and `fd::` remotes get the object-directory variables.* Refused. The tests stand in for ssh with a replacement of the `ssh` program, not with `ext::`.
3. *A partial clone's filter applies to the fetch.* `--no-filter`.
4. *Git leaves out of the store what the code repository has.* Three things together, tried on Git 2.34.8 and 2.56.1: `fetch.unpackLimit=1`; a negotiation that offers only what the store has (`core.alternateRefsCommand=true` with `--negotiation-tip`, or the `noop` algorithm for the first fetch); and a check after each fetch that the store alone holds what was fetched, with a pack made from the code repository's objects where it does not. `--refetch` would download the whole ledger at every sync and needs Git 2.36.
5. *`pre-push` is not told about the deletions of `--mirror`.* The hook warns for a remote configured as a mirror; the next look reports the missing ledger. REQ-SYNC-006 says so now. Reading the command line of the pushing Git from the process table was not taken: it costs a process in a hook that has 20 ms, and its format differs between systems.
6. *An empty hooks path does not turn off hooks of the configuration.* Each is turned off by name, and gitregister's own hook commands end under a Git that gitregister started.
7. *Git has many words for "the remote moved", and a hook's refusal looks the same.* No words are read: after a push that was not taken, look again and compare. A push that was refused although its ref has the expected value is made once more before it counts as refused (follow-up 1 of the spike: the remote refuses for a moment when the deletion of a neighbouring ref removes the directory in which this push locks its ref; Git 2.56 says `failed to update refs` then, 2.34 `failed to update ref`; follow-up 2: while neighbouring refs come and go the remote can also answer `missing necessary objects`, with the pushed ref absent as before, and in 200 forced refusals on each Git and 15 unforced ones the second try was always taken).
8. *Settings of the user can make a push do nothing, or stop it.* The line of the ref decides, not the status. Submodule recursion is off and push options are cleared; signing stays the user's setting, because a server that demands signed pushes must get them.
9. *`ls-remote` matches the ends of names and its `--exit-code` counts branches.* Whole names are compared.
10. *`fetch.writeCommitGraph` writes a graph of the code repository's commits into the store.* Off.

What the implementation of the transport found beyond the spike (M4-2a, the same day), each decided for the reading that leaves the user's repository untouched:

11. *A push can write objects.* Git 2.34 in a partial clone fetches the old value of a replaced ref by itself. A push therefore has the store as its object directory and the code repository as the alternate, like a fetch.
12. *`fetch.bundleURI` writes refs into the code repository, and `push.negotiate` starts a fetch without our settings.* Both are turned off on the command line.
13. *A ledger that somebody fetched by hand, shallow or without its files, leaves a gap that the code repository cannot fill.* The shallow file is out of sight, and a last fetch runs with the code repository's objects out of sight; its status is not read, only what the store holds alone. The alternative, to refuse such a clone, would punish a user for a harmless command.
14. *What cannot be made safe is refused:* a hook name that `-c` cannot carry, a remote without a URL, an empty URL, a URL that is not UTF-8.
15. *`LC_ALL=C` on the three commands.* Two phrases of Git about its own failure choose the advice ("no such repository", "a password was wanted"); nothing is decided by them. The cost: a user with another language reads Git's refusal in English, as the rest of gitregister.
16. *A branch called like the ledger blocks its push.* Git has no refspec that names a destination by its whole name only. The expected value keeps anything from being written; `sync` names the branch (M4-2b).

**Not known.** Nothing of this was run on ssh or on http(s). The spike's tests pass on Git 2.34.8 (the dev shell has one, `nix/git-old.nix`) and on 2.56.1; on 2.34.8 a remote that moved during the push answers `[remote rejected] (failed to update ref)`, and a few warnings are spelled differently, which point 7 makes harmless.

## D46. The three commands of sharing (2026-12-24)

**Decision.** `share <remote> [none|ledger|all]`, `fetch [<remote>]`, `sync [<remote>] [--dry-run] [--accept | --restore]` (ARCHITECTURE §5.5, "The commands").

1. *The level is a word after the remote, the same word as in the configuration.* Options (`--all`, `--transcripts`) would be a second vocabulary, and `--all` means "every remote" elsewhere in Git. `share <remote>` without a level changes nothing unless the configuration already has a level; then it is the renewal that REQ-SYNC-001 asks for after a change of URLs.
2. *`share` asks no question.* The command is the consent: it shows what it records, and `share <remote> none` takes it back. A prompt would not work in a script and adds nothing that the printed view does not say.
3. *The consent is written last, the configuration first.* Whatever interrupts the command, nothing is enabled that was not shown.
4. *A dry run writes nothing but objects.* It must fetch to know what the remote lacks. The fetched objects stay without a ref; no ref, no state file and no merge is written, so that `--dry-run` twice gives the same answer and a user who only looked has changed nothing.
5. *No state file for the remote's session refs.* The store's refs under `refs/register/remotes/<remote>/sessions/` say the same and keep the objects; a file beside them could only disagree. (ARCHITECTURE §4.5 had listed one.)
6. *`--restore` pushes what was trusted, `--accept` starts from what is there.* Restore is for a remote that lost the refs (a mirror push): the history that others have fetched comes back as it was. Accept is for a history that was replaced on purpose.
7. *One remote that fails does not stop the others,* and the status is 2 when any was not done.

## D47. Only the published commit is signed, by the user's Git, under gitregister's name (2026-12-24)

**Decision.** ARCHITECTURE §5.5 "Signing" and the `signatures` row of §5.8.

1. *What is signed.* The commit of step 6 and nothing else. A local ledger commit is made by the drain inside other people's commits and must not ask for a passphrase (D15); a merge is local; a session commit has fixed bytes so that two machines make the same one (FORMATS §4), which a signature would end. The published commit is the one that others fetch, and its tree holds every record that was published before it, so one signature covers what a remote's ledger says at that point.
2. *Who signs.* The user's Git with the user's configuration. gitregister starts `git commit-tree -S` in the code repository, as it does for transport, with a directory of the run's own as object directory (D99, which replaces "with the store as object directory"). Reading the signing settings and starting `gpg` or `ssh-keygen` itself would be a second implementation of what Git does, and would be wrong for every setup that Git learns later.
3. *The identity stays `gitregister`.* A ledger commit names no person (REQ-PRIV-005 is about records, but a name and an address in every published commit would be personal data that nobody asked to share). Git's verification does not compare the committer with the key (OpenPGP checks the signature and the trust in the key; SSH finds the principal by the key in the allowed-signers file). A forge's "verified" mark does compare them, but no forge shows `refs/register/`. The cost: the default key of OpenPGP is found by the committer's name, so gitregister passes the key that Git would have used for the user (`user.signingkey`, else the user's name and address).
4. *A commit that cannot be signed is not published,* and the failure is remembered for the remote like a refusal: a background sync that fails at every push, or opens a passphrase window at every push, is worse than one line in `status`. A `sync` by hand tries again.
5. *`verify` checks what was published, with the user's trust.* The commits with one parent in a remote's ledger history are exactly the published ones. Which signers count is Git's and the user's decision (keyring, allowed-signers file), not gitregister's: there is no list of keys in the register. A team that wants to enforce it runs `verify --require-signed` where it decides (CI, or before a release).
6. *`fetch` does not refuse an unsigned ledger.* A clone that requires signing would otherwise stop receiving links the moment one colleague publishes without a key; `verify` reports it and names the commit.

**Alternatives.** Signing every ledger commit (prompts inside commits). The user's identity on the published commit (personal data in every clone; nothing gained for Git's own check). A signature inside a record (a second trust model beside Git's).

## D48. `purge` and `scrub` act at once, need no consent, and keep what is unfinished (2026-12-24)

**Decision.** ARCHITECTURE §5.6 "The commands".

1. *No question, no `--yes`.* The session must be named exactly (a key, or digits that name one session). The moment somebody runs `purge` is the moment after a leak; a second step would be skipped by habit within a week and would stand in the way in a script. `--dry-run` is there for whoever wants to look first.
2. *A key that is unknown here can be purged.* "Never record this session" is a wish a user has before the session was captured (a capture that failed, a session on another machine).
3. *Deleting needs no consent.* Consent protects against sending content to a place the user did not agree to. A tombstone holds an ID and a time, and a deletion sends nothing. Requiring a level would make `share <remote> none` a trap: the data stays and the tool that could remove it refuses.
4. *The expected value of a deletion is what the remote has now,* not what the store remembered: the aim is that the session's content is gone there, and a colleague's newer snapshot of the same session is content of that session. The remembered value only decides which remotes are visited.
5. *One publishing commit for the tombstones alone.* A purge that also published forty waiting links would be a `sync` that nobody asked for, to a remote whose consent may not stand.
6. *Scrub removes everywhere and sends only where sending is allowed.* The removal is a deletion (point 3); the replacement is content and follows §5.5.
7. *The agent's own file is not touched,* and the commands say that it is still there. gitregister never writes outside the register and the places `init` named; deleting a file of another program on a guess of its path is how a tool loses a user's work.
8. *Objects are removed before the command ends,* not at the next packing: "deleted" must be true when the command says it.

**Not covered, and said by the commands and the documentation:** a copy at a URL that the remote's name no longer points to; objects on a forge until the forge prunes them; clones that never sync again.

## D49. A transcript is fetched only when asked, kept under the remote's name, and never passed on (2026-12-24)

**Decision.** ARCHITECTURE §5.5 "A transcript that is not here" and the additions to "Auto".

1. *`--fetch`, not by itself.* A query that sometimes uses the network is slow or hangs when offline, can ask for a password, and breaks the rule that the user can list every network use (REQ-PRIV-001). The message of a command that lacks a transcript names the option.
2. *Only `transcript` has it* (and `scrub`, which needs the content). `show` and `sessions` print what the ledger knows; the first prompt is in the manifest, which travels with the transcript, so a session that is not here is shown without it.
3. *A fetched transcript is the remote's, not this clone's.* It is kept as the store's ref of that remote. If it became a session ref of this clone, the next `sync` to another remote at level `all` would publish a colleague's conversation to a place they never chose. Reading needs no such ref.
4. *The automatic sync never asks and never repeats a failure.* It runs when nobody looks. A password prompt, a passphrase window or the same refusal at every push would make users turn the feature off, or worse, type a password into a window they did not expect.
5. *No command to fetch all transcripts.* One session at a time is what the requirement asks; a mirror of every conversation of a team on every laptop is what the design avoids (D8).


## D50. One repository for each remote name, and what else the sharing tests found undecided (2026-12-24) — refines D45, D46

**Decision.** The acceptance tester wrote the tests of `share`, `fetch` and `sync` from the specification before any of the three existed, and listed 35 places where the specification allowed two readings (`docs/plan/reports/M4-6a-e2e-sharing.md`). ARCHITECTURE §5.5 and FORMATS §6 and §8 now say one thing in each. The ones that change what a user gets:

1. *A remote with more than one push URL is unfit.* gitregister looks at a remote where it fetches. With two push URLs, a repository that misses one push (it was down for a minute) never gets that commit: the next run finds everything at the fetch URL and has nothing to send, and every later push carries an expected value that the second repository does not have, so it refuses for good, with no command of gitregister that mends it. The alternative was to look at each push URL in every run and to keep a trusted ledger for each: a second set of state for a rare setup. A remote name for each repository gives exactly that with what is there (a consent, a trusted ledger and an error file each), and `sync` without a name serves them all. Transport keeps reading the result for each URL, because the configuration can change after the check.
2. *One push URL that is spelled differently from the fetch URL is taken for the same repository.* Fetching over https and pushing over ssh is common, and no comparison of texts can tell it from a fork. Refusing it (the tester's proposal) would refuse the common case. Where the two are different repositories, the second run reports the ledger as missing, and that message names the cause; `share` says beforehand that the two must be one repository.
3. *`trusted` belongs to the remote's name, not to its URLs.* A consent that is renewed for new URLs keeps it. Dropping it would be the easy way for a moved project, and it would also drop the one check that notices a replaced history, at the moment when the destination changes. A project that moved to a new, empty repository gets `missing` and the two ways out, of which `--restore` is the one it wants; `share` says so when it renews a consent.
4. *A clone that is behind publishes less, and says why.* A commit counts as published only below a head that the remote advertises and that the code repository has. A head that the clone lacks proves nothing, and remote-tracking refs can be stale in both directions. In practice a branch that was just pushed is such a head, and what lies below it counts. `sync` gives the number of heads it could not use and names `git fetch`.
5. *Anything that is not as agreed stops sending, a lowered level excepted:* changed URLs, a raised level (also a level in the configuration with no consent at all), another `commits` remote. Sending at the old level meanwhile would be allowed by the consent, but a run that silently sends less than the configuration says is harder to notice than one that stops with status 2 and names `share`.
6. *`--accept` and `--restore` with nothing to do go on as a plain `sync`,* so a run that was interrupted can be repeated word for word. `--restore` never sends without a consent.
7. *A dry run drains.* Its promise is the list of what a run would send (REQ-SYNC-003); events that still wait would make the list wrong. "Writes nothing" is about the remote and its state.
8. *`fetch`, `sync` and a `share` that sets a level make the store.* A colleague who clones and wants to read the records should not need `init`, which installs hooks.
9. *Removing is not bound to the level.* A remote that got transcripts at `all` and is now at `ledger` still loses each transcript whose snapshot was replaced: the ledger there says it is not current, and what the ledger does not describe must not stay.

The rest are shapes of the output (FORMATS §8: `changed` is an array, one item and one reason for each thing held back, `headsNotHere`, `isShallow`, the `remotes` of `status`, where `error` stands) and which settings stop a fetch as well as a push.

## D51. What the second review of the transport found (2026-12-24) — refines D45

**Decision.** The second model read the transport packet (`docs/plan/reviews/M4-2a-transport.md`, verdict BLOCK: one blocking finding, four major, two minor). Six findings are taken and get a failing test and a fix in packet M4-2d; one is rejected, with a test that shows why.

1. *A push can never be written to a name that only ends like the ref* (finding 1, blocking; D45 point 16 said that the expected value keeps anything from being written). It does not in one case: the ref disappears from the remote between the look and the push, and a branch `refs/heads/refs/register/ledger` holds exactly the expected commit. Git then takes the branch for the destination, and the expected value fits it. Git has no refspec for "this whole name only", but it takes the first expected value whose name fits the ref it is about to write, and a whole name fits only itself. So each push carries an expected value "absent" for each of the five other names before the one for its ref. The remote then refuses in the same step, with no window. If a Git that gitregister supports does not behave so, the packet's test shows it, and the fallback is to refuse the push when the look shows such a name and to read the result for the whole name (which is done in any case).
2. *What is pushed is of the store* (finding 2). A new value must be a commit that the store holds by itself, with what it leads to. The alternate is there so that Git finds what the remote already has, not so that a caller can publish a commit of the code repository.
3. *`Whole` is said of a commit only* (finding 3). The walk that shows completeness succeeds for a blob and a tree too; the type is read first.
4. *In a partial clone a push holds the lock* (finding 5). Git 2.34 fetches there during a push, and a session's old value is not something a caller can fetch first. One rule for every Git, not a list of versions: partial clones are rare and their pushes then wait for a running drain, and a drain for them.
5. *The size limit of a transcript is for transcripts* (finding 6): the copy path applies the metadata limits to the marker and the manifests, as the store's reader does.
6. *The result of a push is read against what was asked* (finding 7): a line whose source or flag does not fit the change (a deletion reported for an update) is not a push that was taken, and the tests use lines as Git prints them.

**Rejected: the lock does not reach Git's pack writer** (finding 4). The lock is lent to `git fetch` as its standard input, and `index-pack` gets the pack there instead. When every other process of a fetch is killed and `index-pack` lives on, another writer can take the lock and remove the unfinished pack under it. That is true and it stays: the standard library can hand a child only its three standard streams (anything else needs `unsafe`, which rule 2 forbids, or a shell around every fetch), and nothing is lost by it. Nobody waits for that fetch any more. The pack writer then fails at its last step, or it finishes and leaves a pack of objects that no ref names, which the store's maintenance removes. The packet adds the test: a real `index-pack` that is fed slowly, a cleanup while it runs, and a store that `verify` and `git fsck` find whole afterwards.

**Alternatives.** For 1: refuse on what the look saw only (leaves the window between look and push); look again after the push and repair (the branch on the remote has moved by then). For 4: hold the lock during every push (a slow push would stall every drain in ordinary clones for nothing); read Git's version and lock only below 2.45 (a second rule for the same rare case). For finding 4: start every fetch through `sh` with the lock on a fourth descriptor (a shell in the path of every fetch, for a case without a loss).

**Also decided here** (numbers 36 to 40 of the tester's second round, `docs/plan/reports/M4-6a-e2e-sharing.md`): the ledger and the transcripts are separate pushes, so `records` has the ledger's numbers when a transcript was refused; a message about several push URLs names `remote.<name>.pushurl`, or `remote.<name>.url` when that holds them; the sentence of `share` about two spellings has the words "one repository"; the message for a missing ledger with two different URLs shows both and says which is for fetch and which for push; `--restore` without a consent is a plain `sync` when the remote has a ledger, and status 2 naming `share` when it has none.

## D52. Reading history: what a message says, `log`, `blame`, `resolve`, `check` (2026-12-24)

**Decision.** ARCHITECTURE §5.7, FORMATS §7 "Reading" and §8. Milestone M5.

1. *A session that a message names is shown everywhere and recorded nowhere by itself.* The trailer fallback (REQ-LINEAGE-002) costs one message per commit, so every command that shows commits applies it. It is listed apart from links under its own words, because a line in a message is what somebody typed: it satisfies no policy until `resolve --write` records it, and then the record says `derived` with evidence `trailer`.
2. *Any line of the message, not only its trailers.* GitHub's squash puts the squashed commits' messages into the body, so the trailers of the originals stand in the middle of the new message. The line must be the name and a valid key and nothing else, so running text never matches.
3. *Patch equivalence only in `resolve`.* It needs the patch ID of every linked commit; in `show` and `log` it would make a cheap query slow for the sake of a guess. `show` names the command for a commit without sessions.
4. *A candidate is written only with `--accept-candidates`.* FORMATS §3.1 already said "after the user confirmed". One flag for the run, not a question per candidate (agents and scripts cannot answer one) and not one command per commit (a rebase on a forge of twelve commits would be twelve commands). What was written is listed, with the origin of each.
5. *`--from` is a statement, not a search.* For the squash of a branch nothing can be compared: the user says which commits it came from, and the record says `range`.
6. *`blame` uses Git's `blame --porcelain`.* The alternative, an own walk with `diff-tree`, would attribute lines differently from the user's `git blame` (moves, ignored revisions, `-w`), and two answers to "which commit" are worse than one command outside the plumbing list.
7. *`log` writes in pieces and has no default limit.* It is "`git log` with a column"; a default of 50 would surprise, and one answer at the end would make a long history look hung.
8. *`check`: a violation wins over what could not be checked.* A marked commit without a link is a certain no whatever else was unreadable. Otherwise anything unread is status 2, never 0.
9. *`linked` wants the link to the session that the message names*, not just any link: the remedy is always the same (`resolve --write`), and a commit that names one session and is linked to another is the case a reviewer wants to see.
10. *An agent's address as author or committer is a mark too.* Some agents commit under an identity of their own and add no co-author line. The requirement's wording changed with this.
11. *`transcripts` looks at every session linked in the range*, not only those of marked commits: the question a reviewer has is whether they can read what is linked.
12. *`signed` checks the whole published history of each remote's ledger copy* and is not narrowed to the range: finding the ledger commit that first held a record costs a walk per record, and one unsigned commit anywhere means the ledger's content has no signature from there on.
13. *The built-in list of agents' addresses is short and says where each comes from.* Only Claude Code's is confirmed from the vendor's documentation (the pages of the other two could not be read on 2026-12-24). A wrong entry costs nothing unless a person commits under that address; a missing one is what `register.check.agent` is for. To confirm before the release (M7).

**Alternatives.** Showing named sessions as links with a weaker kind (a reader of `--json` would count them as recorded); writing them at the first query (REQ-LINEAGE-005 forbids it, and a query would write); trailers only in the last paragraph (misses every squash); a question per candidate; `check` reading a remote by itself (a network use that nobody asked for, D49).

## D53. `why`, `stats`, `export` and the forge commands (2026-12-24)

**Decision.** ARCHITECTURE §5.7 (`why`, `stats`, `export`), §5.11 (forges), FORMATS §8 and §9. The SHOULD items of milestone M5.

1. *`why` says `exact` only for text it found in a tool call that wrote that file.* The stored transcript keeps each tool call's arguments and the files it wrote (FORMATS §5.1), so "this call wrote these lines" can be read off without knowing any agent's tools by name: the path is among the call's files and the lines stand in one of its arguments. No list of tool names, no parsing of patch formats beyond one leading `+`.
2. *A short line is never exact by itself.* A closing brace matches a call in every session. The line takes up to two neighbours on each side from the same commit, and 12 bytes that are not blanks are the least a block needs. The number is a judgment (an identifier and an operator); it is one constant.
3. *No match is `candidate`, not "the person wrote it".* A formatter, a shell command or a redaction gives the same picture. The requirement's three words are kept and nothing stronger is said.
4. *Sub-agents are looked at.* An edit is often made by a session that the linked session started, and the link is to the parent.
5. *The export claims what `why` could show, and `unknown` for the rest.* A record that called every line of an agent's commit `ai` would be read as authorship by every tool that takes the format. The `human` type is never written: gitregister has no evidence of a person's hand.
6. *A conversation is a URN of the session ID.* The format wants a URL to the conversation and nothing here serves one. A URN is a URI, names the session for whoever has the ledger, and promises no web page.
7. *One record a commit, a stable `id`.* The format leaves both open. One record for each revision is what its lookup ("the trace for that revision and file") implies, and an ID that is the same at every export lets a receiver replace instead of pile up.
8. *The forge is reached through `gh`, `glab` or `curl`.* The product has no third-party crate (rule 1) and writes no TLS. The forge's own program has the user's login and host; `curl` with a token is for pipelines. The token goes through standard input, never through an argument.
9. *An unknown host is not guessed.* A wrong guess would send a comment's request, with a token, to the API path of the wrong product.
10. *`forge sync` writes at once and has `--dry-run`* (as `purge` and `scrub` do, D48): the user states with the command that the forge's word is to be recorded, and what it writes is `derived` with the request's number, never a candidate.
11. *A rebase merge is left to `resolve`.* The forge names one merge commit a request; giving the last rebased commit the sessions of all would be a guess for the others.
12. *The comment has no title.* A title is cut from the first prompt (FORMATS §4), so it is transcript text, and a comment is readable by everyone who can read the request, which is more people than a remote's `refs/register/`.

**Alternatives.** For 1: a table of each agent's editing tools and their argument names (wrong the day a tool is renamed, and blind to every new agent). For 5: whole files as `ai` for commits of kind `agent`. For 8: a minimal HTTP client over a `openssl s_client` child (a second TLS setup to get wrong). For 10: `--write` as in `resolve` (two words for one habit; `sync` already means "do it").

## D54. What the review of the M5 design found (2026-12-24)

The second model read D52, the specification of M5 and its six packets before any of it was built (`docs/plan/reviews/M5-design.md`: revise before implementation; three critical, five high, three medium findings and seven on the packets). All are taken, two of them in another form than recommended.

**Decision.**

1. *`signed` and `verify` check every commit of a remote's ledger history, the first included* (finding 1). D47 point 5 said that the published commits are those with one parent; the first publication has none and was outside the check. No rule of allowed shapes is added: every commit of that history is checked, so a commit with two parents, which only `sync --restore` pushes (D78), needs a signature like any other.
2. *A policy holds only when what was read establishes it; a violation is said only of what is certain* (findings 2, 8, 11). A record of a newer format or unread links on a marked commit make it not checked whether the link was found or not, because an unknown record can withdraw. The same on any commit of the range makes `transcripts` not checked for that commit: the set of sessions may be larger. A queue that was not read to its end turns the violations of absence (`no link`, `never captured`) into not checked: the missing thing may be waiting there. What the ledger states (purged, scrubbed) and what was seen (damaged, a bad signature) stays a violation.
3. *What `--fetch` found is kept apart* (finding 8): no remote has it, when every remote that could was asked and answered, is a violation; a remote that was not reached is not checked. Each current snapshot of a diverged session is judged.
4. *Three things end `check` before any verdict* (finding 11): no store, no local ledger, a range that Git cannot list. A store without a ledger would otherwise call every marked commit a violation in a pipeline that only forgot `fetch`. An empty range holds: a merge request without commits is ordinary, and the answer says that nothing was looked at.
5. *A closed pipe never makes a verdict 0* (finding 3). The rule is written for every command whose status is an answer, not for `check` alone; `verify` had the same fault.
6. *`--write` records what the command line states* (finding 4). With `--from` only the range's links; without it the named sessions, and with `--accept-candidates` every candidate shown, all of them. A flag for each candidate would be a dialogue; who wants fewer names fewer commits.
7. *What is recorded already is an observation with that evidence, not a logical link* (finding 5). FORMATS §3.1 makes records of one logical link observations of it and REQ-LINK-004 keeps different evidence. A pair with any Void gets nothing, answered or not, since only a person's link counts there. A range's commit that is the commit itself is left out.
8. *`blame` runs without text conversion* (finding 6). Tried by the architect on both Gits (`.work/_architect/trials/blame.sh`): with a conversion that has a cache, `git blame --porcelain HEAD -- f` wrote two objects and `refs/notes/textconv/x`; with `--no-textconv` it wrote nothing; the index file was untouched in every case; a clean filter ran once when the working tree's file was blamed and not with a revision. The clean filter is left to run: it cannot be switched off without naming it, the user's own `git diff` runs it, and a blame of the working tree that skipped it would attribute wrongly every file that has one.
9. *What is walked is decided once, and pieces double* (finding 7). The recommended single streaming walk needs a host that reads a child's output while it runs; the host hands back whole answers, and every fake and recording of the test suite is built on that. Walking from fixed IDs gives the same stability. Pieces of a fixed 1,000 would walk a history of a million commits a thousand times; doubling to 100,000 makes it about ten.
10. *`hasEntry` in place of `isKnown`* (finding 9): what one lookup by path can answer. Recommended was a key that is absent when unknown; a key that says exactly what was looked up needs no third state.
11. *`sessions` is the catalogue of recorded sessions* (finding 10), and REQ-LINEAGE-002 now names the commands that fall back.
12. *The packets* M5-1 to M5-6 and M4-3 are changed with this decision: the tests of the reading core ask for the line, not the key, as a whole line; `log` cuts no subject (nor does `show`) and the limit it leaves behind is `show`'s 1,000; a porcelain header line can be as long as a subject; `resolve` may take the kill-at-each-Git-call harness out of `concurrency.rs` to share it; the acceptance of `check` splits the named, the address and the candidate case; the tester's tests may fail for behaviour that is missing as well as for a command that is; and an implementer's e2e run is the package as it is on `dev` plus its own file, the tester's file landing with the packet that makes it pass.

**Alternatives.** For 1: a rule that a remote's ledger is a line, with `history` failing on a merge (more to specify, nothing more caught). For 4: status 1 for an empty range (breaks every pipeline on an empty merge request). For 9: a streaming host call (right in the long run; a packet of its own when something needs it).

## D55. Rewrites as they are in practice: two amends in a row, a squash, and a hook that comes too early (2026-12-24)

The implementer of M3-7a met three things that the packet and §5.4 had not foreseen, built an answer to each, and asked. All three are kept.

**Decision.**

1. *A rewrite whose new commit is gone waits 60 seconds when it had links to pass on.* The packet said such a pair is done. With A amended to B and B to C in quick succession, the first drain can run when B is already unreachable and the event B to C is not in the queue yet; the session would be lost for C for good. An aborted rebase leaves the same picture, so the event cannot wait for ever: 60 seconds is far more than two hook calls need, and an event that waits costs one file.
2. *A squash gets its links from the commits Git names, not from the temporary ones.* Git reports the amends of its temporary commits too, and the chain rule made a fourth link whose origin nobody ever saw. The link through a vanished commit is kept only when it is the only way a session reaches the new commit (the chain of point 1).
3. *The drain that `post-rewrite` starts waits for the rebase to end,* at most 10 seconds, without the lock. Otherwise "after a rebase the new commits show the sessions, with no command in between" would be false in the most common case: the only hook Git calls comes while the worktree still counts as busy. Only the detached drain waits, and only for a `rebase` event of the last 10 seconds; nothing a person runs is slowed.
4. *A defect found beside it gets a packet of its own* (M3-12): a commit that waits for a session the register did not know stays without its link for a day when another commit's drain captured that session first. It is on `dev` since M3-5d.

**Alternatives.** For 1: follow the reflog to find what became of B (the reflog can be off, and is per worktree). For 3: a second hook (Git has none after a rebase); leaving it to the next command (the links would appear late, and a push right after the rebase would publish without them).

## D56. What the audit of the rewrites found (2026-12-24)

The spec audit of M3-7a (read only, nothing run) found nothing blocking, two major points and a conflict in the specification itself.

**Decision.**

1. *A commit that is gone is still decided when a queued rewrite names it as old* (the audit's M3). §5.1 dropped the event of every unreachable commit, and §5.1 also let a rewrite "stay for what comes later". After an amend or a rebase the old commit is always unreachable, so nothing came later: a link that was not recorded yet (the commit waited for a transcript, or no drain had run) was lost to the new commit whenever the rewrite was not made by the agent itself. The object of the old commit is still in the repository, so its decision can be made as for any commit. An aborted rebase is not touched by this: no rewrite names its commits.
2. *A rewrite that waits costs nothing* (M1). As built, a rewrite kept on purpose counted as work, and every `show` took the lock and ran a round until the old commit was decided, a day at most. The rule for waiting commits (§5.2) holds for it. That a rewrite was handled cannot be seen from the queue (one that has just arrived looks the same), so `decided` in `state/tried` names it, as it names the commits that wait; no new field, and files without rewrites keep their bytes. The other way, a field `kept` of its own, would have made every `tried` file written before it count as damaged.
3. *A chain is set aside together* (m1). Otherwise the 60-second rule ends the first half of a chain while the second lies in `events/failed/`, and `repair` puts back an event with nothing to copy.
4. *`drain` typed by hand waits like the hook's drain* (m2). It is the same command, documented as what the hooks start; telling the two apart would need an option that no requirement names. §5.1 and the help say it.
5. *"Nothing else in the batch" means no other pair* (m3). A link of the new commit's own event does not suppress a `rewritten` one.
6. *Accepted as it is:* a squash whose amend events and rebase event fall on two sides of the bound of 10,000 pairs a round can get one link with a temporary origin (m4). It needs a rebase of ten thousand commits with a squash at that place.
7. *Tests* (M2, m5): the rule that a rewrite waits while its old commit's event failed, had no room or is busy gets a test for each of the three that fails when the rule is taken out; the test of "what comes later" shows a link that arrives later; the abort test uses a commit that would have got a link.

**Alternatives.** For 1: keep dropping and say that such links are found by `scan` (they are not: `scan` reads the reflog of commits that are still named). For 4: a hidden option that the hook passes.

## D57. What the deletion tests found undecided (2026-12-24) — refines D48, D50

The acceptance tester wrote the end-to-end tests of `purge`, `scrub`, transcripts on demand, signing and the automatic sync from the specification alone (packet M4-6b) and listed eighteen places where two readings were possible (its list, 41 to 58). Six of them could lose content, show it, or leave a user stuck.

**Decisions.**

1. **A scrub deletes only what it looked for everywhere (46).** "Content that cannot be obtained" is said only when every remote that may hold something of the session answered and none has it. If one did not answer, `scrub` writes nothing and ends with status 2. (Made exact on 2026-12-24: this is about a snapshot whose content was not obtained. When every current snapshot's content was obtained, a remote that is away holds nothing back; the reason below does not reach that case.) Read the other way, a scrub without network in a clone that has only the ledger would tombstone the snapshot and so delete the one shared copy for everybody.
2. **The redacted transcript never exists nowhere (47).** A clone that fetched the content for a scrub keeps the new snapshot whenever no remote took it in that run. The fetched old content is never kept.
3. **A deletion does not wait for a signature, and never publishes an unsigned commit (44).** When signing is required and fails, the session ref is deleted (or rewritten) all the same and the tombstones wait: the remote ends as `not signed`, stays in `purging/`, the status is 2. An unsigned tombstone would make the remote's ledger fail `verify` for every clone (D54); a deletion that waits for a key leaves a leak published. Another clone that still has the session may publish it again before the tombstone arrives; the unfinished deletion removes it again.
4. **The automatic sync signs (51).** "Nothing that runs from a hook signs" meant the hooks and the drain. An automatic sync that never signs would never publish where signing is required, and the `error` file with the kind `unsigned` exists so that it does not try at every push. A key agent's own window cannot be stopped by gitregister and is the user's arrangement.
5. **The automatic sync cannot ask for a password (53).** `GIT_TERMINAL_PROMPT=0` does not stop `GIT_ASKPASS`, `core.askPass` or `SSH_ASKPASS` (the tester tried Git 2.56.1 and 2.34.8). The background sets `GIT_ASKPASS` and `SSH_ASKPASS` to a program that fails without asking, and `GCM_INTERACTIVE=never`. A credential helper that opens a window of its own cannot be stopped; the documentation says so.
6. **The log has a line for each automatic sync, without the remote's name (49).** A background run that leaves no trace cannot be told from one that never started, so §4 now allows a line for each run. The name stays out: an entry has no place for text (REQ-NFR-006), and `status` `remotes` says which remote has a push waiting or an error.
7. **An automatic sync that did not reach the remote (52)** writes no `error` file, so the next push tries again, and leaves the `pushed` marker: `hasPushWaiting` stays true and `lastFailure` is its line.
8. **A refused tree's objects are removed before the command ends (54)**, as purge removes objects. They came from outside and no redaction of this clone has seen them.
9. **A refused deletion is remembered like a refused push (57)**: `remotes/<remote>/error`, so the automatic sync does not ask at every push; `purge`, `scrub` and `sync` by hand try again.
10. **Smaller readings.** `here.bytes` of `purge` counts transcripts (41). A full key that the register does not know is accepted by `purge`; the packet was wrong (42). `import` of a purged session ends with 0 and the result `purged`, as today (43). `redactions` of `scrub` is the new snapshot's count, and §5.6 now says the same (45). After a scrub the new entries follow the SessionEntry row of §5.5; the tombstones always go (48). `transcript --fetch` uses no network when the transcript is here (50). A second `scrub` finishes unfinished remotes (56). A `sync` that could not finish an old deletion ends with 2 and an `error` for the remote (58). The push delay is REQ-NFR-004 (the packet named REQ-NFR-003).

**Left open.** FORMATS §8 has no entry for `verify --json` (55), nor for `doctor`, `import`, `redact` and `repair`; they are written from the binary before M7's documentation.

**Alternatives.** For 3: publish the tombstone unsigned (breaks `verify` for the remote, D54), or hold the whole deletion until a key is there (the leak stays published). For 4: never sign from the background (signing and automatic sync could then not be used together). For 6: the remote's name in the log (text from the configuration in a file that promises to hold none).

## D58. What the audit of the reading core found (2026-12-24) — refines D52, D54

Packet M5-1 (the pure rules of `resolve` and `check`) was audited against §5.7 before any command uses it. One finding was a place where the specification disagreed with itself.

**Decisions.**

1. **`transcripts` never holds over an unread queue.** The table named the queue only for a transcript that counts as never captured; the general rule says that what something unread could change is not checked. A waiting event can link another session to a commit of the range, so with every known transcript good, or with no link at all, the answer was `holds`. It is `not checked` with `queue not read`. What the ledger states (purged, scrubbed, damaged, no remote has it) stays a violation.
2. **A session linked only through a commit that was not read whole is not judged**, also when the ledger calls it purged: the record that was not read may withdraw the link. This is D54 point 2 said in full.
3. **An observation beside a hook's or a person's link is not written** (`already linked`). REQ-LINEAGE-002 makes the trailer a fallback for a commit without a direct link, and `resolve <range> --write` over ordinary history would have written one more record for every commit. Two `derived` observations beside each other are still both written (REQ-LINK-004).
4. **`leftOut` may lack `session`** in one case: a commit of `--from` that is the commit itself and has no session.
5. **`signed` is told whether a history was listed whole.** A part of a history is not judged (`history not read`).
6. **Smaller.** The order of reasons in `leftOut` is fixed in FORMATS §8. A `Co-authored-by` line without a name is read: it can only add a mark, which is the careful side. `linked` over an unread queue is not checked also for a named session whose pair was withdrawn, as the table says: softer than needed, and never a false pass.

**Alternatives.** For 1: follow the table (a pass that a waiting event could make wrong, in the one command whose status a pipeline trusts). For 3: write every trailer (complete evidence, at the price of a ledger that doubles when somebody resolves a whole branch).

## D59. The viewer: one request at a time, no script (2026-12-24)

REQ-SERVE-001 to 003 ask for a local read-only viewer with the features of GitLab's viewer design (metadata block, kind filter, find in log) and the publicly known read endpoints.

**Decisions.**

1. **No script in any page.** The filter and the search are done by the server from the query: `?kind=`, `?find=`, `?at=`, `?page=`. The content security policy then allows no script at all, so transcript text that got past the escaping cannot run, and the features are ordinary functions of `render` that the gate tests and mutates. A script would need a JavaScript test tool in the flake or go untested.
2. **One request at a time, connection closed after each.** No thread pool, no shared state, no keep-alive. One person on one machine is served; a slow client is bounded by the time limits.
3. **Refusals by `Host`, `Origin` and `Sec-Fetch-Site`.** This is what stands between a web page somewhere else and the transcripts of this machine: rebinding a name to 127.0.0.1, a form posted from elsewhere, and an embedded URL are each refused before a path is looked at.
4. **The server writes nothing**: no drain, no lock, no fetch. It answers as a query that could not drain, and says what waits.
5. **Port 7788 by default**, the address GitLab's viewer prototype used for its local GitRegister; `--port` is the only option.
6. **`client_ref` is the session key** (same shape, ARCHITECTURE §3), and `/agent_sessions/<id>` takes our session ID or key. No token: there is no reader but the local user.

**Alternatives.** A first-party script for search in place (nicer stepping through matches; untested code that touches untrusted text). Threads for each connection (no benefit for one user, and shared readers of the store). Binding to other addresses with a token (a viewer for a team is the forge's job, and a non-goal here).

## D60. More agents: Antigravity is read, Cursor and OpenCode come through the generic format (2026-12-24) — changes REQ-CAPTURE-004

**Context.** REQ-CAPTURE-004 asked for adapters for Gemini CLI, OpenCode and Cursor. `docs/research/more-agents.md` has what was found: Gemini CLI was replaced by Antigravity in June 2026; Cursor became Grok Build, and the one account of its transcripts shows lines without times and without the results of tools; OpenCode keeps sessions in a SQLite database whose tables were renamed within a year. Grok Build also runs the hooks that `init` writes for Claude Code.

**Decision.**

1. **Antigravity gets an adapter and hooks** (provider `antigravity`, format `antigravity-jsonl`, FORMATS §5.5). Its transcript has a time on every line and the results of its tools, so the link rules of ARCHITECTURE §5.3 work as they do for Codex. The session is `antigravity:<conversation id>`; the ID stands in no line, so it comes from the hook's `conversationId`, or for a file that a person imports from the name of the folder `<id>/.system_generated/logs/`. The working directory comes from the hook (`workspacePaths`), because no line states it: a file imported by hand has none, and its calls are no evidence for a place.
2. **Hooks for Antigravity** are one named hook `gitregister` in `~/.gemini/config/hooks.json`, with a handler for `SessionStart` and one for `Stop`, each with a timeout of 5 seconds. The command prints `{}`, since the program expects an object, and nothing else. The hook's working directory is the folder of `hooks.json`, so `gitregister hook agent antigravity` records the event in each of the first eight `workspacePaths` that lies in a repository with a store.
3. **No sessions are found by `scan` for Antigravity**: nothing in a transcript says where the session worked. `scan` says so.
4. **Cursor, Grok Build and OpenCode get no adapter.** A Cursor transcript without times supports no link, and a reader written from one forum post would be a guess; OpenCode's database cannot be read without third-party code and would break with its next migration. Both are reached through `import` with the generic format, and the documentation shows the lines to write. When Cursor's transcripts carry times, or a file of one can be studied, an adapter is one packet.
5. **A hook of ours that another program runs records nothing.** `gitregister hook agent claude-code` drops an event whose input has the key `cursor_version`, or whose environment has `CURSOR_VERSION` or `GROK_HOOK_EVENT`; an input without `session_id` (the terminal program's, in camel case) already records nothing, and a test now says so. Without this every Grok Build user with Claude Code's hooks would get a session `claude-code:<id>` whose transcript is not Claude Code's, and an error in `status` at each turn. `doctor` says in one line that Grok Build runs Claude Code's hooks and that gitregister ignores those calls.

**Alternatives.** An adapter for Gemini CLI's old chat files (nobody writes them any more). Reading OpenCode's database through the `sqlite3` program (a tool that may be missing, and SQL against tables that change). A Cursor adapter that links by the times of hook events (a new kind of evidence that says less than the three there are; it would put commits on sessions that only happened to be open). Recording Grok Build's calls of the Claude hooks as Cursor sessions (the same guess about the transcript).

**Open.** Whether a command that Antigravity runs carries a marker; until a real run shows one, its commits are linked by `tool-commit` and `files` only. Whether a hook that prints nothing is an error for Antigravity (ours prints `{}`). Whether Antigravity's sub-agents write transcripts of their own. None of this was run against the real program: that needs the owner's word.

## D61. `resolve` never makes a register (2026-12-25)

**Context.** ARCHITECTURE §5.7 said that `resolve --write` without a store makes one when there is something to write, as `link` does. Packet M3-11 then fixed who may create the register's directory (§4.1, §5.9: `init`, `import`, `link`, `fetch`, `sync` and a `share` that sets a level, each only when it finds none at its first look), so that a register that was deleted stays deleted. The join of M5-4 onto M3-11 had to choose.

**Decision.** `resolve` is not among them. Without a register it ends with status 2 and the sentence that names `init`, with or without `--write`, and a register that goes while it works is not made again. `link` stays as it is: there a person names one session and one commit and means to record them here.

**Alternatives.** Keeping `resolve --write` beside `link` (one more command that makes a register as a side effect of a search, in a repository whose owner may have just removed it; the links that it would record there are found again by the same command after `init`).

## D62. The viewer asks for the key of its run, and does not wait for a connection that says nothing (2026-12-26) — changes D59 point 6 and REQ-SERVE-003

**Context.** D59 said "No token: there is no reader but the local user". That is false on a machine with more than one user (a shared development host, which is also where people forward a port to their own browser): every user there can connect to `127.0.0.1:<port>` and read every transcript while the viewer runs, though the store's files are the owner's alone. The implementer of M6-2 raised it. The same report measured that a connection which sends nothing held the next request for the whole 5 s of the request limit, and browsers open such connections ahead.

**Decision.**

1. **A key for each run**: 16 random bytes, in the address that `serve` prints (`/-/enter/<key>`), then in a cookie for the browser, or in `Authorization: Bearer` for a program. Everything but the two probes needs it (ARCHITECTURE §5.12). The key is not stored: a new run has a new one.
2. **The enter path is the only one that another site's link may open**, because the key itself proves who asks. It answers with a page of our own and not a redirect, so that the request for `/` that follows comes from our own page and carries the cookie (`SameSite=Strict`).
3. **0.5 s for the first byte** of a request, then the 5 s for all of it. A connection that says nothing is closed without an answer.

**Alternatives.** Leaving it and saying so in the help (the product treats every byte of a transcript as sensitive; a sentence in a help does not keep another user out). Asking the system who the peer is (not possible with the standard library alone and no `unsafe`). A Unix socket in place of TCP (no browser opens one). A key that stays between runs (it would have to be stored, and a stored key is one more secret). Looking at several connections in one thread, for the waiting (more code than one shorter limit, for one user).

## D63. The list of commands comes in two tiers (2026-12-26)

**Context.** The list that `gitregister` prints without a command had 39 lines with 26 commands, and the test of REQ-INST-005 holds every help under 40 lines. `serve` and `sync` together are one too many, and nine more commands are planned. REQ-INST-005 asks that every command has `--help`; "the list fits on a screen" was the test's reading of it, and a good one for what a person sees first.

**Decision.** The short list has the commands of every day, named one by one in ARCHITECTURE §7.5, and stays under 40 lines; `help --all` has every command under headings and may be longer. The test keeps its limit of 40 lines for the short list and for the help of each command, and its limit of 80 columns for all three.

**Alternatives.** Shortening the text above the list by a line each time (it ends with the next command). Several names on a line without their sentence (a list that explains nothing). Raising the limit to 50 (the same question again at 50, and a first screen that scrolls).

## D64. The key of the viewer's run is in the path of its pages, and in no cookie (2026-12-26) — changes D62

**Context.** D62 put the key into a cookie that a page to enter by sets. The security audit of M6-2 showed what that costs: a browser does not tell the ports of a host apart for cookies, so the cookie is sent to every other server on `127.0.0.1`. `HttpOnly` does not stop it, and `SameSite=Strict` does not either, because another port is the same site. The auditor entered the viewer, asked a second server on another port, and that server received the key and read a session with it. The one who gains is the user that D62 wants to keep out: he listens on a port of his own and needs the owner's browser to load one page of it. A development server of the owner that logs its request headers would write the key into its log.

**Decision.** The address that `serve` prints is `http://127.0.0.1:<port>/<key>/`, every page is under that segment, and the pages use relative links, so that no page holds the key. No cookie, no page to enter by, no refresh. The JSON endpoints stay at the root with `Authorization: Bearer <key>`. A request under the right key is not refused for its `Sec-Fetch-Site`. ARCHITECTURE §5.12 has the rules.

**What it costs.** The key shows in the address bar for as long as a page is open, and every page's address is in the history (with D62 only the first). Whoever sees the screen sees it; he also sees the transcript that is on it, and he must be on the same machine while the viewer runs to use it.

**Alternatives.** A cookie with a `Path` that is a second random value, with the pages under that path (the auditor's proposal: a picture of the window then shows only the path; two secrets, a cookie, a page to enter by and an exemption for it, for a gain against somebody who sees the screen and is on the machine). A `__Host-` cookie (it needs `Secure`, which not every browser accepts on plain `http://127.0.0.1`, and it does not tell ports apart either). Asking the system who is at the other end of the connection (no portable way without a third-party crate). Accepting it and saying so in the help (the viewer shows other people's text and possibly secrets; D62 was made for exactly this reader).

## D65. A purge is finished here only when the store can say so for more than the commits (2026-12-26) — extends the `here` list of §5.6; its list and its rule for a purge that was cut short are replaced by D70

**Question.** Round 2 of M4-4a built the list `here`: the commits that the refs of a purged session named, asked of the store after the removal. Its implementer then showed four ways in which content of the session stays while every commit of the list is gone. A ref that is not gitregister's keeps the transcript behind another commit with the same tree, or behind the tree or the blob. Such a ref keeps an earlier commit of the session, which no ref of gitregister names any more. A kill between the tombstone and the note leaves the refs of the session with nothing that makes `sync` or `fetch` finish the purge, on this clone and on the remotes. And when the removal of a state file or of an event fails while the objects go, the note goes too, and only another `purge` tries again.

**Decision.** Three rules, in ARCHITECTURE §5.6. (1) A commit leaves the list only after a removal here in which nothing failed, so a half-done removal is done again by the next `purge`, `sync` or `fetch`, whatever it was that stayed. (2) After such a removal, when the store has refs that gitregister does not know, the command asks whether one of them holds an object that no ref of gitregister reaches; if so the purge stays unfinished and the command says that these refs keep objects that may be content of the session. (3) A session with a purge tombstone and still a ref in the store is a purge that was cut short, and `purge`, `sync` and `fetch` finish it. The format of `purging` does not change: only when a commit leaves `here` does.

**What it costs.** A ref of somebody else that keeps objects of its own in the store, also ones that have nothing to do with any session, keeps every purge unfinished, with status 2 from `sync` and `fetch`, until the ref is deleted. That is wrong for a store that somebody uses for his own refs, and nobody has a reason to: it is inside `.git/register`, and every message names the refs and the command that deletes each. Without such a ref nothing is asked and nothing changes.

**Alternatives.** Listing the blobs of the manifests and transcripts beside the commits (exact for content behind another object, and no false alarm; it changes the format of `purging`, the list can have two thousand entries, and it knows nothing of an earlier commit of the session, whose blobs no ref of gitregister names when the list is written). Reading the objects that only such refs keep and recognising a session tree or a manifest of the session (it finds an earlier commit; a ref on a transcript's blob alone still shows nothing, and it makes `purge` read what it is about to call gone). Saying in the help that `purge` vouches for the commits only (the command exists for the case where the content is a secret). Refusing to purge while the store has a ref of somebody else (the tombstone and the deletion on the remotes should not wait for that).

## D66. Protocols are modelled in TLA+ before they are built (2026-12-26)

**Question.** The verification layer was about code: Kani for the kernel, property tests, mutation testing, end-to-end tests against real Git. On one day two faults of design came out of audits after the code was written and accepted in parts: a drain that never ends with nothing failing (§5.1, M3-20), and a `here` list of purge that the store cannot answer for in four ways (§5.6, D65). Each cost rounds of implementation and audit. The owner asked that every implementation start from a reviewed TLA+ specification, and that property-based tests then confirm the code.

**Decision.** Every protocol has a TLA+ model under `verification/models`, checked with TLC (pinned in the flake; `scripts/qa/tla.sh`; the small configurations in the fast gate, all in the full gate; REQ-VER-007, ARCHITECTURE §8.5). A packet with a protocol does not go to an implementer before a `modeler` agent has reviewed, changed or written its model and TLC has checked it; the packet names the model and the invariants, and the implementer's property tests carry them. A counterexample in a faithful model is a fault of the specification and is decided like one. `verification/models.txt` lists what the gate runs, with the least number of states each configuration must reach and the properties it must name, and only the architect changes it, so that a model cannot be made to pass by being made small. For the protocols that exist already (drain, store, sharing, purge) the models are written now, beside the work in progress, and what they find goes into the open rounds.

**What it costs.** A day or two of modelling for what is already built, and some hours before each later packet with a protocol. A Java runtime in the dev shell. A second statement of the design that must be kept true: a model that has drifted from ARCHITECTURE is worse than none, so the specification, the model and the packet change in that order, and the auditor compares the model's actions with the code.

**Alternatives.** Property tests alone, with generated interleavings (they are there and stay; they found neither fault, because the generator did not know the shape to look for, and a model checker does not need to know). Kani on the core's drain (it checks code within a bound on data, not interleavings of programs and crashes across a store and a remote). PlusCal (easier to write; the text that is checked is then a translation, not what is read). Apalache or a proof in TLAPS (unbounded where they succeed; much slower to write, and the faults so far were found within two clones and three events). Models only for new work (the protocols with the known faults are the old ones).

## D67. No host is taken for a forge by its name (2026-12-26) — changes §5.11

**Context.** §5.11 took a host whose first label is `github` or `gitlab` for that forge. The implementer of `forge sync` pointed out what follows: a remote at `github.evil.example` is asked with the user's token. With `curl` gitregister hands over the token itself. With `gh`, a host that is not `github.com` gets `GH_ENTERPRISE_TOKEN` from the environment (its manual); `glab` sends an environment token only to hosts it already trusts.

**Decision.** `github.com` and `gitlab.com` are known. Any other host is asked only when a person set `register.forge`, or when the pipeline's own environment names that host as its server (`CI_SERVER_HOST`, the host of `GITHUB_SERVER_URL`): the environment that brings the token also says whose it is. With `curl` the token variables and their hosts are those of `gh`, and `curl` follows no redirect.

**What it costs.** A person with a company forge sets `register.forge` once in each clone. A pipeline there needs nothing.

**Alternatives.** Keep the guess and send no token to a guessed host (then nothing works there, and the refusal is harder to explain than "say which forge this is"). A list of trusted hosts as a new configuration key (one more key for what `register.forge` already says).

**Added after the audit of `forge sync` the same day.** With `register.forge` set, every remote's host was given that forge's token, also the other forge's public host, and a value in the user's own configuration did so in every clone. So the two public hosts are what they are whatever the setting says (only `none` counts there), and for another host the setting counts only from the repository's own configuration. A host with a port, and the name an ssh configuration gives a host, are other hosts.

## D68. A GitLab job token is not used (2026-12-26) — changes §5.11 and REQ-FORGE-002

**Context.** §5.11 and REQ-FORGE-002 named `CI_JOB_TOKEN` as the fallback in a GitLab pipeline. GitLab's list of what a job token may reach (https://docs.gitlab.com/ci/jobs/ci_job_token/, read 2026-12-26) has the merge requests of a commit and a single merge request, but neither the commits of a merge request, which `forge sync` and `forge comment` both need, nor the creation or change of a note, which `forge comment` is.

**Decision.** GitLab is reached with `glab` or with `GITLAB_TOKEN`. With only a job token the forge commands end with status 2 and say that `GITLAB_TOKEN` is needed. `docs/ci/gitlab-ci.yml` says how: a project access token (role Reporter and scope `api` for the comment, `read_api` for `forge sync` alone) as a masked variable.

**What it costs.** One token to create per project, which a pipeline that comments on merge requests needs with every tool.

**Alternatives.** Send the job token and report GitLab's refusal (a pipeline that fails at its last step with a 403 nobody can act on). Take the request's commits from Git (`refs/merge-requests/<n>/head` and the merge base) instead of the API: it would let `forge sync` work with a job token, at the cost of a second way to read a request, and the comment would still need the token.

## D69. The comment on a request is kept by rules that a model checked (2026-12-26)

**Context.** `forge comment` (REQ-FORGE-001, REQ-FORGE-002) was specified as "creates one comment, or replaces the one it made before": one listing and one write. The forge is not ours: it has no lock, and the documentation of neither forge (read 2026-12-26: GitHub's issue comments, GitLab's merge request notes) describes a write that is refused when the comment has changed, or a key that makes a create happen once. The model `verification/models/comment` (report `docs/plan/reports/MODEL-comment.md`) checked the specified text before any code was written. Two of its four promises did not hold: two runs at once leave two comments and no later run removes one (a trace of 9 states); and a run in a clone with an older ledger puts its older text over a newer one, also when the runs do not overlap (10 states), so that a withdrawn or purged session can come back on the page.

**Decision.** ARCHITECTURE §5.11 "The protocol":
1. *One comment.* A run keeps its own comment with the smallest ID and deletes its others; after a create it lists once more; it creates once at most and lists five times at most (the model's R1).
2. *The newer text stays.* A second hidden line names the format, a digest of the commit list and the number of ledger records the body was made from; a run leaves a comment made for the same list from more records (R2).
3. *Pages from the last to the first* when the list has more than one (R3).
4. *Pipelines:* one job of a request at a time, with the fetch inside it (R4).
5. *The first line never changes*; the format number is in the second line, and a run leaves a comment of a newer format. A number in the first line would have made every new format a second comment for good.
6. *The account is asked, not guessed,* and compared by ID. A run that cannot learn it writes nothing.
7. *The body is a function of the commit list and the ledger.* "Whether its transcript is shared with a remote" is left out of the comment: it is what one clone knows, and two clones with equal ledgers would have replaced each other's text at every run.
8. *Bodies are compared without carriage returns and white space at line ends,* which GitLab's documentation says it removes; otherwise every run would send a replace.

**What it costs.** A new kind of write, the deletion of a comment (only of its own account's, only one that begins with the first line). One more listing when a comment is created; twice the listing requests for a request with more than 100 comments. About 60 bytes in the body. A copy of the comment that a person posts under the same account is deleted. A comment says less than it could about where a transcript is.

**What stays open,** and is said in §5.11: two runs by hand at the same moment under one account; a late write, a person's change, a list that lags, each until the next run that ends well; diverged ledgers, where the larger number wins. TLC finds no rule that closes these while a comment is replaced in place and the forge has no conditional write.

**Alternatives.** Each run keeps the comment that it created (two runs delete each other's and none is left). Delete only at the first listing (needs a later run, which nothing starts after the last push). The commit ID of the clone's ledger in the body (another clone does not know that commit) or of the remote's (it moves with every request's records, so either every run writes or an old text stays). A short ID for each record instead of their number (exact for diverged ledgers, about 9 bytes a record; the number was taken, the limit is said). Never replace, always create a new comment and delete the older ones (closes the open case, but everybody is notified at every change, and a person's edit at the wrong moment can leave none). Take every comment that begins with the first line for one's own where the forge does not name the token's account (somebody else's comment is replaced). Leave the rare page case out (one more exception to two promises; the rule is small).

**Not confirmed.** That GitHub's GraphQL `viewer` names the account of the Actions workflow token (its REST `GET /user` is not among the endpoints for such tokens, and no page that was read says under which account the token writes), and that a GitLab project access token may ask `GET /user`. Both need a run against the real forges (M7-5 item 62). If the Actions token cannot learn its account, this decision is opened again for point 6.

## D70. A purge by seven rules that a model checked (2026-12-26) — replaces the list and the third rule of D65

**Context.** D65 was the third design of "finished" for a purge, and its second audit found four holes the same day. The model `verification/models/purge` (two clones, one session, two remotes, two programs at work, two mishaps; report `docs/plan/reports/MODEL-purge.md`) has a trace for each of them, of 3 to 13 states. It also showed that the replacement the architect had in mind (the note before the tombstone; "removed" judged by absence; an unknown ref is somebody else's) is right for one clone that is alone at work and not for more: six further traces leave a transcript on a remote, or bring it back into a clone, while everything says finished, and five of the six need no crash. Among them: the purging clone's own `sync` lands its push after the purge has ended; a second remote that only the receiving clone uses; `transcript --fetch` crossing a purge; a merge that was killed halfway.

**Decision.** ARCHITECTURE §5.6 and §5.5, FORMATS §7:
1. *The file first.* `purging/<session id>` is written before the tombstone, by `purge` and by a clone that a tombstone reaches. Every `purge`, `sync` and `fetch` goes on from a file it finds; a file without its tombstone looks the remotes up again and writes the tombstone with the file's `session` and `at`. Nothing is concluded from which ledger has the tombstone.
2. *The file stays until the removal here ended without a failure,* also where there was no ref to drop (`here` is a flag, not a list of commits).
3. *Absence.* After such a removal the store is asked for every object that no ref of gitregister reaches. While there is one the removal is not finished, whatever keeps it. A ref that gitregister neither reads nor deletes is none of its refs, also below `refs/register/`.
4. *A clone that a tombstone reaches visits remotes too,* and carries the deletion to another remote only with a consent that stands there; `purge` by a person orders it for all. No file where the clone has nothing of the session at all.
5. *A last look.* A remote leaves the file after a deletion that was taken, or after a look that comes after the tombstone is there and here, whose ledger and refs are one answer, with the store's copy of the remote's ledger unmoved since, and with the remote's entry in the file unchanged.
6. *Ask under the lock.* Whoever fetches content of a session or writes a ref of it looks for the tombstone in the hold that covers both; and the sender of a session ref asks once more in the hold that keeps what it pushed, and notes in the file what it sent.
7. *The copy first.* A merge moves the store's copy of the remote's ledger before the local ledger.

**What it costs.** One walk of the store in each command that has a purge to finish. An object that has nothing to do with the session keeps a purge open. One look more at a remote. A file in every clone that held something of a purged session, until its removal and its remotes are done; a remote without a consent stays in a receiving clone's file until a person runs `purge` there or gives it up. One `update-ref` more in every merge. Round 4 of M4-4a.

**What stays open,** said in §5.6: a `sync` killed between the landing of its push and its note while a purge of the same clone looks for the last time; a clone that has not learned of the purge and pushes after everybody's last look, until it next fetches; a push that a server applies after the connection was cut; a remote whose ledger was lost and is restored by a clone that has not learned. The model is bounded and checks the design, not the code.

**Alternatives.** For the push that is under way: a lock for each remote that a push holds to its end and a purge waits for (closes the case in one clone, at the price of a new lock and a wait; not built). One `git push --atomic` of the transcript with the ledger, each with its expected old value (a transcript lands only when no tombstone came in between, so `done` would be final and the window of "Why a later sync cannot undo either" would close; tried by the modeler with Git 2.56.1 and 2.34.8 against a local repository; it changes step 7 of the accepted `sync`, one refused ref then refuses all, and the forges were not tried: a packet of its own that starts in the model of sharing). For the receiving clone: delete on every remote without asking (whoever may push to one remote then makes a clone delete on another); visit nothing, as before (the transcript stays and both clones say finished). For "gone": the list of commits of D65 (blind after a kill, and to what no ref names). D65's rule for a cut-short purge stays only as a net for a store of an earlier version and for a power loss.

## D71. The order of a scrub (2026-12-26)

**Context.** §5.6 had `scrub` write the ledger commit (the new entries and the tombstones of the old snapshots) and then the session ref. The model `verification/models/purge/Scrub.tla` kills it between the two (7 states): the ledger names the new snapshot and tombstones the old one, the session ref still holds only the old one, and nothing names the new objects. The next `sync` drops the old snapshot because it is scrubbed, and then the new objects because nothing refers to them; where a remote has the old transcript, the same `sync` deletes that too (12 states). The redacted transcript then exists nowhere, unless the agent's own file is still there. One transaction for both refs does not help (D29).

**Decision.** The file; the session ref with the new snapshots beside the old ones; the ledger commit; the session ref without the old ones; the objects; the remotes. A `sync` that finds a scrub's file without its tombstones says to run `scrub` again and leaves the file. One file a session: a purge takes a scrub's over, a scrub refuses a purge's. The scrub asks for the purge tombstone under the lock in which it writes. The rules 3 to 7 of D70 hold for a scrub as for a purge.

**What it costs.** One more write of the session ref. For a moment the store holds the old and the new snapshot under one ref, which is what it held before the scrub and more, never less.

**Alternatives.** The old order with a repair at the next command (the next command is a `sync`, which cannot redact). A draft ref for the new objects (a third ref with its own sweep; the session ref can hold them).

## D72. The store beside a Git that gitregister did not start: six rules that a model checked (2026-12-26) — refines D26, D29, D30, D31; replaces the hour of §5.6

**Context.** D30 and D31 rest on "every program that writes into the store holds the lock while it does". That is true of gitregister's programs and not of a `git gc` that a person types in `.git/register/store.git`. The model `verification/models/store` (writers, crashes, a person's gc, with and without locks; report `docs/plan/reports/MODEL-store.md`) found that with locks and only gitregister's own programs the design holds: no crash loses a reported record, a queued event or a ledger commit, and no hook waits. Beside a person's gc it does not: four ways lose records, two of them the whole store, and all four were seen with real Git (the fourth only with 2.34.8). Two more gaps need no person: a kill between two refs, and the order of `repair`. Without locks two of the four need only two of our own writers.

**Decision.** ARCHITECTURE §5.1, §5.6, §4.3, §7.1:
1. *A pack without its index gets its index and is never removed* by a writer. `repair`, `purge` and `scrub` make the index; every other writer leaves the pack; the drain packs nothing while one is there. (Removing it, at once or after an hour, lost the store in 134 of 134 trials between the two names.)
2. *`gc.pid` is left to Git.* No writer removes it; `repair` runs its gc anyway and says when Git refuses. (Removing it lost the store in 27 of 80 rounds with Git 2.56.1 and 80 of 80 with 2.34.8; left to Git, none of 40 each.) `gc.pid.lock` goes after an hour.
3. *A gc drops no old objects beside a writer:* `gc.pruneExpire=never` in the store's own `config`; our own gc passes its two weeks, and nothing where there are no locks.
4. *A person's gc does not pack the refs:* `gc.packRefs=false` there; our own gc passes `true`.
5. *The session refs move in a transaction of their own, before the ledger.* A kill then leaves a snapshot without its entry, which `repair` completes, and never an entry without its snapshot.
6. *`repair` looks last:* events back and the drain first, then one hold of the lock for the rest and the answer.

Not decided here, written down as known: without locks an `init` beside an `uninstall` can leave a hook's event without its command (M7-5 item 67); `repair` names a merge with a remote's ledger that was cut short and does not finish it (item 68); nobody removes the temporary files of a killed program outside the store (item 69); with Git 2.34.8 a second `repair` packs again while a young object that nothing reaches is there (item 70).

**What it costs.** One `index-pack` after a gc that was killed at one instant. After a killed gc, packing can wait up to 12 hours when its process number lives again or the machine has another name. One more `git update-ref` in each write that has a session ref and the ledger (a drain's round, an `import`). Two keys in the store's `config`, also for a store that exists. Without locks, what nothing reaches stays until `repair --nothing-running`.

**Alternatives.** An age for the pack and for `gc.pid` (every age that was modelled loses the store, awake or after the machine slept). Hands off while a young `gc.pid` is there (the same). One transaction that names the session refs first (held in 13 of 13 kills, but Git does not promise the order). Telling people not to run Git in the store and nothing else (a `git gc` there is what somebody who finds the directory would type; three commands are named that stay forbidden, because no rule of ours can make them safe).

## D73. The drain's rules after its model (2026-12-26) — refines the rules of M3-20, D39

**Context.** The model `verification/models/drain` (report `docs/plan/reports/MODEL-drain.md`; 26 scenarios, among them every queue of three events out of five kinds) checked the three rules of ARCHITECTURE §5.1 "A drain ends" and the sentence that round 2 of M3-20 proposed for what one turn of a drain may keep for the next. The rules hold in the 15 scenarios of the audit's kind. Five faults lie outside them: a reading command that does not end while sessions keep beginning; with secrets named, a family of sessions that needs two rounds and is never done while every round gives way; a link to a session that the store lost between two turns; a session without hooks that is not looked at again after a kill between `tried` and `captured/`; and a decided commit that stays in the queue after a power cut. Round 2's own rule for secrets (what was learned outlasts the turn when the queue has no new event) closed the second fault with two gaps: a queue of 100,000 files never becomes quiet, and an event can be taken as done by a capture that is older than a secret which was named between two turns.

**Decision.** ARCHITECTURE §5.1:
1. A reader's rounds take only the events that its first look had.
2. What a turn learned is kept unless the secrets changed, and the drain compares them in memory. The question for new events and its limit go.
3. What a turn learned of the store counts only while the store has it; a register that was made anew begins the drain anew.
4. A missing `captured/` counts as changed.
5. After a power cut a decided commit can stay in the queue for its day; §5.1 says so. No flush is added.
The words of rules 2 and 3 follow the program where the model found both right: a drain stalls only when the round that settled nothing left work without room, and while a family of sessions waits for room the due commits wait with it.

**What it costs.** One more read of a transcript after a kill at one instant. Events that come while a command reads wait for the next drain. Nothing is written or kept that was not before.

**Alternatives.** Round 2's rule with the question asked in every round (closes the second gap, checked with 424,223 states; the first stays and needs a limit). A digest of the secrets on the disk (lets somebody guess a short secret). A flush of `tried` before `captured/` in a round that decides a waiting commit (about 5 ms; only the event stays without it). A family's event done "in some round that had listed it" (closes the second fault too, and changes when an event leaves the queue; not needed).

## D74. `why`: the text that a call takes away is no evidence (2026-12-27) — refines D53

**Context.** D53 let `why` say `exact` when the block stands in any argument of a call that wrote the file, with no agent's tool known by name. The implementer of M5-7 showed what that costs: an edit has its old text among its arguments, so a line that a call replaced and a person put back reads `exact`, and unchanged lines that an edit repeats are credited to it. REQ-QUERY-004 says "never more certain than the evidence". From the arguments and the file alone the old and the new text of an edit cannot be told apart: a call that put A in place of B, and a call that put B in place of A which a person then undid, leave the same file and the same two strings.

**Decision.** ARCHITECTURE §5.7 step 3: a string under one of four keys (compared in lower case without underscores: `oldstring`, `oldstr`, `oldtext`, `targetcontent`) is not searched, and a call that has the block whole in such a string is no writing call for that block. The keys are those of the editing tools of Claude Code, Cursor, Gemini CLI, OpenCode, Antigravity and the text editor tools that take `old_str`; a patch needs none, because a line that it takes away begins with `-` and is no whole line of the file. Still no tool is known by its name, and a tool that is not on the list is treated as before; §5.7 says what can then be read wrongly. `export` (M5-8) uses the same function.

**Alternatives.** The file of the parent commit as the judge (the old text of an edit stands there when it is older than the commit; it does not when the same commit's work wrote it, which is the case that matters). A call with two texts of which one lacks the block is never `exact` (then no edit is, and edits are most of what agents write). A member of the generic format that names the old text (more to write for every reader; can follow when an agent needs it).

## D75. A purge's file after the second round of its model (2026-12-27) — refines D70, D71

**Context.** The second round of `verification/models/purge` (report `docs/plan/reports/MODEL-purge.md`) modelled D70 and D71 as written, with two programs in one clone. Two rules did not hold. Rule 5 of D70 took a remote out of the file "only when the remote's entry is what it was at the last look", and nothing in an entry is sure to change when a `sync` notes a push: a session commit has fixed bytes, so the second push of a session notes the commit that is there already. A `sync` that sent the session again while the clone purged left the transcript on the remote with no file that says so (20 states, no kill); so did two `sync`s that had both decided to send before the purge began (24). And rule 6 named a fetch and a ref, while the tree that a `sync` builds for a push is written into the store in a hold of the lock of its own; in the order of §5.5 for a transcript on demand, a kill between the fetch and the question left the transcript in a clone that said finished (17).

**Decision.** ARCHITECTURE §5.6 and §5.5, FORMATS §6 (the file is there, not in §7 as D70 says):
1. Every entry of the file has a stamp, `noted`, new whenever the remote is put into the file and whenever a `sync` notes a push there. A purge takes a remote out only when the stamp is the one that it read before its last look.
2. Whoever writes content of a session into the store (a fetch, the tree for a push, a ref) asks for the purge tombstone first, in the hold of the lock in which it writes.
3. The sender asks also after a push that ended without an answer. Only a kill is left of the exception of D70.
4. A merge that brings records of a session which is purged here, from a remote without its tombstone, writes the file for that remote. Before, a remote that had nothing of the session got no tombstone, and a clone that shared the session there afterwards was never told.
5. The sender deletes the ref that its own run sent also when the file is of a newer version.
The text is corrected where the model showed it to say something else than the design (the file before the tombstone; what `fetch` does; which remotes a `sync` goes to; `held`; `isOrdered` for an entry that is added later; when a remote leaves the array).

**What it costs.** One field in each entry. One look at the ledger after a push without an answer. One more reason to write a file.

**Alternatives.** The last look in the hold of the lock in which the remote leaves the file (holds, with FORMATS unchanged; a remote that does not answer then keeps every other command of the clone waiting). A time in whole seconds, a number that each note raises, or the time of the last note alone as the stamp (traces of 27 and 24 states). One `isOrdered` for the whole file (the model has all entries alike; not worth a change of format in round 4).

## D76. The store beside a person's Git, after the model's second round (2026-12-27) — refines D72

**Context.** With the six rules of D72 as its text the model `store` keeps its 26 promises, with one assumption: that a live `git gc` does not stand still for an hour in the instant in which it has `gc.pid.lock`. D72 removed that file after an hour. A machine that goes to sleep in that instant and wakes later breaks the assumption: a writer removes the file, the gc goes on without a `gc.pid`, gitregister's own packing starts beside it, and each can delete the pack that the other relies on (`RefsNameWhatIsThere`, 26 states). Three smaller points: with Git 2.34.8 the `gc` of `repair` deletes a pack that could get no index; a store that an older version made has neither of the two keys until a person runs `init` or `repair`; and a `git config` that is killed leaves `config.lock`, after which neither key can be written with `git config`.

**Decision.** ARCHITECTURE §5.1:
1. `gc.pid.lock` is left to Git, as `gc.pid` is. Only `repair --nothing-running` removes it; `repair` and `doctor` name it.
2. A drain that is about to pack gives a pack without its index its index first. Nobody packs, `repair` neither, while a pack is there that could get none.
3. A drain that is about to pack writes the two keys into a store that lacks them, as `init` and `repair` do. The keys are written by replacing `config` whole by a rename.
4. `init` reads its section back after its last write (M7-5 item 67).

**What it costs.** After a `git gc` that was killed while it had `gc.pid.lock`, nothing packs until a person runs `repair --nothing-running`; the store grows and loses nothing. One `index-pack` in a drain after a `gc` that was killed between its two names.

**Alternatives.** The hour (can cost the store after a sleep). The drain packs nothing beside any pack without its index (holds too; then nothing packs until a person runs `repair`, and only `doctor` says so). The keys by `git config` (a leftover `config.lock` then needs a rule of its own).

**D73, note of 2026-12-27 (the model's second round).** Point 5 said that after a power cut nothing is lost because the store has the session and the link. The link can be missing until the commit's day is over: a round stores a session and leaves a commit of it to the next round for lack of room, the power goes, and the disk has the old `tried` that calls the commit decided. The link is written when that day is over. ARCHITECTURE §5.1 says so now. Not taken into this decision: an order for the transcripts of a round (M7-5 item 78, packet `M3-21`).

## D77. What the third round of the purge model changed: a scrub's fetch, and four sentences (2026-12-27) — refines D71, D75

**Context.** The third round of `verification/models/purge` (report `docs/plan/reports/MODEL-purge.md`) has the text of D75 and all eleven configurations hold. One fault is new, in `scrub`, which is not built yet. A scrub removes the old snapshot here and then goes to the remotes; the session ref there has to be rewritten, and step 7 of `sync` fetches it for that, because a ref is replaced only when the store holds its old value and the tree to push keeps what only the remote has. The clone that shared the session itself has to fetch too, since its removal took that commit away. So the fetch brings the old snapshot, with the secret, back into the store, nothing removes it, and `scrub` says finished (14 states, no kill). The same happens without a `scrub` running: a clone that has not learned of the scrub sends the old snapshot again, and the next `sync` here fetches it to rewrite the ref (21 states, no kill). The modeler read the code that `M4-4b` will call and found it does this.

**Decision.** ARCHITECTURE §5.6 and §5.5, FORMATS §6:
1. Whoever fetches the session ref of a remote for a session with a scrubbed snapshot writes `here` into the session's file first, in the same hold of the lock (a new file when there is none), and does the removal here once more after the push.
2. Rule 4 of D75 holds for a scrub: a merge that brings the entry of a snapshot which is scrubbed here writes the file for that remote. Without it nobody says that the old text is on a remote for which this clone has no consent.
3. The merge of step 6 writes the file of §5.6 first, as that of step 4 does, and step 4 writes it for records that come back before any ref moves.
4. Four sentences corrected: what "records that come back" are new to (the store's copy of that remote's ledger); when a late push of a clone that has not learned of the purge is found (a `sync` with a consent, and a merge only where the remote has no tombstone); that four things stay open, not two; that a remote that is given up leaves the file without a look and without the stamp.

**What it costs.** One write of the file and one removal more, only where such a ref has to be fetched. A new clone that fetches two remotes, one with the tombstone and one that never got it, has one waiting deletion for each such session; that is right, because the records are there without a tombstone.

**Alternatives.** The removal behind the remotes (one removal less; a slow remote then keeps the secret here for as long, and the later `sync` needs the rule all the same). Deleting the ref unseen, as for a purge (loses a snapshot that only the remote has). A file that names the remote alone for records that come back, without `here` (holds in the model and saves a removal; one more kind of file to explain).

## D78. Sharing after its model: seven faults of design and nine silences (2026-12-27) — refines D46, D50, D70, D72, D75

**Context.** `verification/models/sharing` (report `docs/plan/reports/MODEL-sharing.md`; two clones, one or two remotes, a mirror push that deletes the register, a kill in a merge) holds its sixteen promises with the specification as it stood: in no order of steps is anything private, above the level or unpublished sent. Seven further promises fail with that text, each with a trace, and hold with the rule proposed. Five of the seven are in `sync` and `fetch` as `dev` has them.

**Decision.**
1. *A withdrawal arrives where the link did.* A Link or Void is also eligible for R when R already has a link of the pair: a Void whatever the sharing state and wherever the commit is now, a Link unless the state is `never`. Before, a Void was held back when the branch was gone (a squash merge), the session `private` or of mixed scope, and the remote called the pair linked for good. REQ-SYNC-004, REQ-PRIV-004.
2. *`--restore` joins a replaced ledger.* Where the remote's ledger does not descend from what was accepted last, `--restore` checks it as step 3 does and pushes a commit with both as parents and the union as its tree; that commit is signed where signing is required. Before, a clone that was behind put back its older ledger and every other clone was told `replaced` for ever, with `--accept` as the only way, which sends only what may go now (links of branches that a squash merge deleted stay away). REQ-LEDGER-005.
3. *A `--restore` that was cut short is finished by running it again:* it puts back the session refs that the store knows and R lacks also when the ledger is there. A ref goes only when R's ledger has the entry of every snapshot in it. `--restore` asks for the purge tombstone after each session ref it pushed (rule 3 of D75 did not name it).
4. *`transcript --fetch` does not refuse an honest transcript* (`M4-5a`, not built): one `ls-remote` for the ledger and the session's ref; when the ledger moved, steps 2 to 4 first; a snapshot without an entry is refused only when a second look finds the ledger unmoved.
5. *No push goes without its sync unseen* (`M4-5b`, not built): the automatic sync waits for the lock, and a run clears only the marker that it read before its look and whose push had ended by then (`pusher` in the marker, FORMATS §6).
6. *What was accepted last* is the store's copy of the remote's ledger where it continues the commit in `trusted`, and that commit otherwise; `--restore` asks for it once more before its push; a pushed commit is taken only when it continues what is accepted now.
7. *A copy that is ahead of the local ledger is a merge that was cut short,* and `fetch`, `sync` and `repair` end it first, from the store alone, through step 4 (the file first for a tombstone). Decides M7-5 item 68: `repair` ends the merge and does not only name it. With the bare records instead, a clone says that a purge is finished with the transcript in its store (21 states in a copy of the purge model).
8. The silences: the window of a push for `private` and `share none` is said, and both commands say it (item 8); REQ-SYNC-004 excepts `--restore` (9); step 7 adds only what step 5 selected (10); `fetch` removes only an error of a kind that a fetch can have (11); `private`, `allow`, the level and pending work speak for one clone, and the text says so (12); a session of mixed scope bars `--restore` in every clone whose user has not allowed it, which stays, and `docs/guide` says that often only the owner can restore (13).
9. Three go to the model's second round before they become text, because no run of TLC has them: a push to R starts the automatic sync of each remote whose `commits` is R (14); a `sync` at the level `all` fetches the session ref only of a session of which it sends a snapshot or which this clone captured itself, so that REQ-SYNC-007 holds again, where by the modeler's reading of the code it fetches the ref of every session it knows (15; what `--restore` can put back is then what this clone captured or asked for); pending work counts what a remote-tracking branch of another remote reaches (16).

**What it costs.** A remote learns when a pair that it has was withdrawn, also of a private session. `--restore` takes in what a replaced remote has now, validated, which REQ-LEDGER-005 left to `--accept`. One comparison of two trees when a run begins. A background process that lives up to ten seconds longer, and one member in the `pushed` marker. A packet, `M4-7`, for what is on `dev`, after round 4 of `M4-4a` (it changes the same merge) and the model's second round.

**Alternatives.** The local ledger first in a merge (no trace for fault 7, 417,473 states; a purge needs the copy first, D70). `repair` adds the bare records of a copy that is ahead (fails `FinishedHereIsGoneHere`). One push for transcript and ledger (holds every promise in a scratch variant, closes the window of §5.6 and makes a cut `--restore` harmless; a transcript then waits for everybody who pushes a record meanwhile, which has to be measured against the forges: a packet of its own, not decided here).

## D79. `why`: five more things that are no evidence (2026-12-27) — refines D53, D74

**Context.** The audit of M5-7 (`docs/plan/reviews/M5-7-audit.md`) reproduced answers of `exact` that the evidence does not carry, with the built binary. Two are faults of what I wrote. D74 says "a patch needs none": Codex records a deleted file as `{"type":"delete","content":<the whole old file>}`, and its reader lists the deleted path in `files`, so the deletion was named as the writer of every line of a file that came back. And §5.7 placed a call's file by the end of its absolute path alone, so a call that wrote `docs/README.md` wrote the root's `README.md` too (every `package.json` and `Cargo.toml` of a repository with several packages). Three more follow from D53's "any argument of a call that wrote the file": a call that wrote several files counted for each of them; a call made after the commit counted (a later whole-file write took over every older line, since the last call wins); a call that failed counted.

**Decision.** ARCHITECTURE §5.7, step 3, as five rules.
1. *The file.* A path of `files` names the blamed file only when no longer end of it is a file of the blamed commit. The root of a repository at the time of a session is not recorded (a session can come from another clone, and agents work in worktrees that are removed afterwards), so the directory cannot be the judge; the commit's tree is known for certain and costs one question to Git. Two ends that both exist make the call no evidence for the shorter one.
2. *Which file of several.* With more than one path in `files`, only a string below a member named by that path counts.
3. *The text taken away* gets one more form: every string below an object with a member `type` of the value `delete`.
4. *The time.* A call later than the commit's committer time is no writing call. The committer time is that of the amend or rebase, so the rule does not take away what was written before a commit was made again; a commit made with a committer time of the past (`--committer-date-is-author-date`, a tool that sets it) loses calls and reads `candidate`, which is the careful side.
5. *The end.* A call with the status `failure` or `cancelled` is no writing call.

Further: a started session whose own pair with the commit a person withdrew is not looked at; an `exact` answer says when a session that was looked at could not be read, and has `mayBeIncomplete`; the tool's name and summary are cut in the text and in the document (a transcript put 6 MB on the terminal); `line too short` is answered without reading a transcript, and the text says so. What still reads `exact` wrongly is listed in §5.7 and in the help of the command. `export` (M5-8) uses the same function with the same five rules.

**Alternatives.** The session's directory as the root (a session's directory can be a subdirectory, and then the wrong file is placed as before). The worktrees of this clone as the roots (right for a session of this clone while its worktree stands; after an agent's worktree is removed, every line it wrote would read `candidate`). The longest end that is in the commit wins (a repository checked out in a directory that has the name of one of its own directories then names the wrong file as `exact`; with "no evidence" it names none). A new reason `could not be placed` (one more word of a closed list for a case that the sentence of `no tool call matches` can carry). The reader of Codex leaves a deleted path out of `files` (transcripts that are stored already keep it, and the matcher reads what is stored).

## D80. A pack gets its index only when no `git gc` can be at work (2026-12-27) — refines D72, D76

**Found by** the model `store`, round 3 (`docs/plan/reports/MODEL-store.md`), after D76 was in it, and seen with real Git. An earlier `gc` of ours dropped a pack that nothing had reached for two weeks and was killed when it had deleted the index and not yet the pack. A person's `git gc` of Git 2.34.8 lists the packs, this one too. `repair`, or a hook's drain that is about to pack, gives the pack its index (D72 rule 1, D76 rule 2). An `import` of the same session, or a `sync` of the same ledger, finds its objects there, writes nothing and moves its refs. The person's `git gc` goes on and deletes the pack that it had listed, and a ref names a commit that is gone. No kill is needed at that time. With Git 2.34.8 held at that place by a wrapper: 20 of 20 rounds, also when our own Git is 2.56.1. Git 2.56.1 does not list such a pack (0 of 20), so with these two versions the fault needs both on one machine, as when an IDE brings a Git of its own.

**Decision.** A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours (as long as Git respects one), looked at just before the index gets its name. `repair --nothing-running` does not ask: the person has said that nothing is at work. Until then the pack stays, nobody packs (D76 rule 2), and `repair` and `doctor` name it. With the look: 0 of 20 rounds, and TLC finds no error in the four configurations of `store` (28 promises).

Small corrections of the text that the same round found, made with this decision: a merge that was cut short is known by a record that the copy has and the ledger lacks, a comparison of trees, not by "ahead" (ARCHITECTURE §4.3, §5.5; D78 point 7 said "ahead", and a `repair` that asked Git for that left the merge and said "in order", 42 states); the index is made with `--no-rev-index` under a name that begins with `tmp_`; a purge stays open for a `gc.pid.lock` as for a `gc.pid` and names `repair --nothing-running`; a killed `git gc` leaves three things that are not removed, not two; `repair --nothing-running` removes Git's lock files in its drain already, and never `register/lock` (D26).

**What it costs.** When a `gc` was killed in one of the short moments in which a pack has no index (between its two names, or while it deletes an old pack), nothing packs for up to 12 hours, and a purge stays open for as long; `repair --nothing-running` ends the wait at once. `repair` after such a kill ends with status 2 and names the pack. D76 said "one `index-pack` in a drain after a `gc` that was killed": for a pack whose index cannot be made it is one in every drain that comes to its packing (M7-5 item 88).

**What is left.** A `git gc` that starts between the look and the rename: before it lists the packs it has to start another program (28 ms or more in 60 runs of each Git on a busy machine), and the look and the rename are two calls one after the other. And Git's 12 hours: a machine that sleeps for longer than that while a person's `git gc` runs in the store (M7-5 item 88).

**Alternatives.** A pack waits only when it is not younger than the `gc.pid` (holds too, 576,056 states; it saves the wait after a kill between the two names and not after a kill between two deletions, for one more rule). Ask whether the process in `gc.pid` lives (heals at once; `std` cannot ask, and the file can name another machine). Pack first and give the index afterwards (the older Git deletes the pack, against §5.1). Take Git's own `gc.pid.lock` meanwhile (exact; a kill leaves a file that only the person's word removes). Set the time of a `gc.pid` to now before our own `gc`, so that Git's 12 hours never end for a `gc` that slept (proposed by the modeler; rejected: a `gc.pid` that a power cut left, whose number belongs to another program after the restart, would then never be taken over, and nothing would pack until a person ran `repair --nothing-running`; that is likelier than a sleep of more than 12 hours in the middle of a `git gc` that a person typed inside the register's store, and it still left two faults after such a sleep).

## D81. The comment on a request: held sessions, what counts, whose number, and where a list ends (2026-12-27) — refines D69

**Found by** the audit of `M5-10a` (`docs/plan/reviews/M5-10a-audit.md`, BLOCK). Four places where §5.11 was wrong or silent; the code followed it.

1. *A session that this clone holds back is shown by its digits only.* §5.11 said "a session marked private". A session of mixed scope is held back until `allow`, its links included (§5.5, REQ-PRIV-004), and the comment gave its provider, model and the kind and time of its link to the forge. The comment now makes the judgement that `sync` makes, by the same function and with the same ancestry (the comment's own reading stopped 17 levels up).
2. *Records of a held session do not count in `records`.* With them, a clone with two private sessions wrote the comment from 4 records, and a pipeline with a newer link and 2 records left it and advised a `fetch` that can never bring them. The cost: the number falls in a clone that marks a session private after it was shared, so that clone leaves the comment of the others (and says that it holds sessions back); it cannot take the provider and model off the page, which the others have anyway. Two clones of which one holds a session back still make different texts from equal numbers, and the one that runs last wins; in a pipeline that is the pipeline.
3. *The pipeline's number is used only for the pipeline's own project.* `--remote <other>` in a pipeline without a number wrote into request 7 of another project. The variables are from the forges' documentation and were not tried in a real pipeline; in a GitLab pipeline of a fork the request's project is `CI_MERGE_REQUEST_PROJECT_PATH`, not the fork.
4. *A list ends where the forge says so.* A page with fewer than 100 comments was taken for the last. The auditor recalls that GitLab removes from a page what the account may not read after it has cut the page (not verified); with a stand-in that does so, three runs made three more comments, each with status 0, because no run saw page 2. The `Link` header is the forge's own word for both forges (seen on GitLab's notes in the trial of 2026-12-26); without any `Link` header a full page still means "go on", so that a proxy that drops headers does not hide page 2. This is the rule for every list of §5.11, those of `forge sync` too. The model `comment` had pages of one size as an assumption; it is reviewed before this point is built (D66).

**Not decided here, with the modeler first:** a comment that the run has just created and that a person took over before the second listing is still replaced or deleted (the model does the same; at 200,000 cases the property test of `ANewerTextIsLeft` fails on it); of two comments of the account, only the oldest is asked whether it is newer than this clone.

**Alternatives.** Leave a mixed session shown and say so in §5.11 (the comment would then publish what `sync` holds back). Count every record and document the standing comment (a developer with one session of mixed scope who runs the command by hand would silence the pipeline's comment). Read on until an empty page (one more request for every list, and 100 more for a forge that answers a page beyond the last with the last). Take the pipeline's number everywhere and trust `--remote` (a mistake there notifies strangers).

## D82. The drain: only the place of what waited is carried, and a transcript that cannot be read counts by its last capture (2026-12-27) — refines D73

**Found by** the audit of `M3-20` round 3 and the model `drain`, round 3 (`docs/plan/reports/MODEL-drain.md`), and by the property test of round 4 (M7-5 items 86, 87).

1. *Only its place is carried.* §5.1 said that what waited in a full batch "is carried to the next turn like everything else that waited", and round 3 of `M3-20` carried the judgement too: a commit that another drain had news for between two turns, and no room to decide, was then taken for one that still waits, and stayed in a quiet queue. No configuration of the model had two drains, a waiting commit and a full round together; the new scenario `NewsBetween` (`Drain.news.cfg`, 12,398 states, in the fast gate) has, and fails with that fault after 38 steps. The model and round 4 of the packet already do what the sentence now says.
2. *A transcript that cannot be read counts by its last capture.* A commit was judged while the file of an open session could not be read, and `state/tried` named it as decided. When the file could be read again, unchanged, nobody said so, and the link was late; when the file was gone at the end of the session's day, the link was lost although the store had the transcript that shows it (confirmed in the code by the audit of round 4). The facts of the last capture are kept already (`state/facts/`), and were used only while the file is as it was captured. In copies of the model, with files that fail for a while: late after 31 and 33 steps and lost after 15 as the text was; with this rule every promise holds in the 25 scenarios tried. The model gets the rule before packet `M3-21` is written (D66).

Item 86 is the code's alone (a failure is remembered for the whole drain, where §5.2 and the model say "in a round"); `M3-21` puts it right, and no text changes.

**What it costs.** Nothing that the modeler or I see: without kept facts the commit waits as it does today.

**Alternatives.** Not naming the commit in `decided` while a file cannot be read (the implementer's idea: no delay, but the link is still lost when the file is gone for good, and every drain and every reading command has a round for that commit meanwhile). A known limit (late and lost).

## D83. Sharing after the second round of its model: two sentences that lose or bring back, and the three open rules (2026-12-27) — refines D78

**Context.** `verification/models/sharing`, round 2 (`docs/plan/reports/MODEL-sharing.md`): the rules of D78 are the model's text now, 12 configurations pass (7 fast, of which the gate runs 6; 5 full), and the seven promises that failed in round 1 hold. Two sentences that I wrote for D78 are wrong, and the three rules that D78 left to this round (its point 9) each have a promise that fails today and holds with the rule.

**Decision.**
1. *Which pushed commit step 6 takes* (finding 17, `WhatCameInStays`, 30 states). Only when the store's copy of the remote's ledger and `trusted` are still what this run left there. "Only when it continues what is accepted from the remote now" loses a record: another clone publishes a new start, an `--accept` here is killed inside its merge (`trusted` still names the old history), and a push of this clone that comes late continues that old history, is taken, and puts the copy back over the sign of the cut merge. `take_pushed` on `dev` asks whether the copy moved and not `trusted`, which does not lose the record; it gets the second question.
2. *By which ledger `--restore` judges a session ref after a join* (finding 18, `ARestoredTranscriptHasItsEntry`, 32 states). By what the remote's ledger says then, the joined one too: it must have the entry of every snapshot and call it current. By the clone's own ledger, a transcript that another clone's new start replaced goes back to the remote.
3. *A push starts the sync of each remote that follows its commits* (D78's 14). `pre-push` to R writes one `pushed` event for each remote whose `commits` is R, R itself included, and starts one process that does those with `auto`, one after another; each run clears only its own remote's markers. Before, a push to the code remote left the transcripts' remote of REQ-SYNC-002 without its sync, and `status` showed nothing (3 states). REQ-SYNC-008 says so now.
4. *Whose transcripts a `sync` fetches* (D78's 15). Only of a session that this clone captured, at every level, or to take away what a scrub removed; a purged session's ref is deleted unseen by any clone, as before. Before, a clone at the level `all` fetched the ref of every session with a replaced snapshot on the remote to make the tree anew, and so came to hold its colleagues' transcripts, against REQ-SYNC-007 (15 states; at the level `ledger` the same by the modeler's reading of `look_at_sessions`, with no trace). The modeler's narrower wording left a purge out; the text keeps it. The exception for scrubs is argued from §5.6 (the secret would stay on the remote until the clone that captured the session syncs again), not checked: the model has no scrubs.
5. *Work that only another remote has is pending work* (D78's 16). A commit that a remote-tracking branch of another remote than R's `commits` remote reaches, and that is not published for R, holds the session's new snapshots back like a commit on a local branch (9 states: a commit pushed to a fork, its local branch deleted, and the transcript that tells of it went to the shared remote). D50 stays: such a ref never makes a commit published.
6. Smaller sentences, as the model has them: a merge that was cut short is ended each time that a run starts, by `transcript --fetch` too, and `trusted` does not move by it; a dry run does not end it; "what was accepted last" in the place of "`trusted`" in step 3 and in "Signing"; `--accept` holds for the history that the run saw first; `transcript --fetch` in §5.5 has the text of D78 point 4; three things go wherever the commit is now (REQ-SYNC-004), not two.

**What it costs.** Point 4: a clone is no backup of its colleagues' transcripts (it was one only by accident, for sessions that it happened to clean), so after a mirror push the transcript of a clone that is gone, and that nobody asked for, is lost; "Mirror pushes" and REQ-SYNC-006 say so, and a replaced snapshot of somebody else's session stays on the remote until its own clone syncs. Point 5: after a squash merge through a fork the transcript waits until the fork's branch is pruned here, or for `allow`; the reason names the branch (M7-5 item 92 for a rule that would know a squashed commit by its lineage). Point 3: one process more after a push to a code remote that another remote follows.

**Not taken.** For a remote whose ledger is only older, `--restore` could push what was accepted last as it is, with no join and nothing to sign (every promise holds, by the modeler); the join stays for now, one rule for both cases. `--restore` beside a purge is in neither model (M7-5 item 84).

**Alternatives.** For 4: only with something to send (leaves a replaced transcript on the remote for good, 26 states); also what the store has already (refreshes transcripts unasked). For 5: leave it (the transcript of a security fix in a private fork goes to the shared remote once the local branch is deleted). To build: packet `M4-7`, after round 4 of `M4-4a`; point 3 with `M4-5b`.

## D84. `why`: the file is placed by two trees, and a submodule or a link in the way is not looked through (2026-12-27) — refines D79

**Found by** the audit of M5-7 round 3 (`docs/plan/reviews/M5-7-audit-round3.md`), with the built binary: rule 1 of D79 still read `exact` for a line of the root's `README.md` when the call had written the same line to `sub/README.md` with `sub` a submodule of the commit, to `link/README.md` with `link` a symbolic link, to `Docs/README.md` beside the commit's `docs/README.md` on a file system that ignores case, and to `docs/README.md` that was committed one commit later. `git ls-tree` prints nothing for a path behind a submodule or a link, and the blamed commit does not have a file yet that an agent wrote in the same stretch of work and committed in the next piece.

**Decision.** Rule 1 asks two trees, the blamed commit's and that of the commit that the blame started from, and a longer end that is a file in either makes the call no evidence for the shorter one. An end one of whose directories is a submodule or a symbolic link in the tree counts as a file. The case of the letters, a file of another repository, one never committed, and one committed later and gone again stay limits, named in §5.7 and in the help. Two things of the implementer's round 3 become text: all ends of one question have at most 64 KiB, the latest calls first, and what did not fit names no file; and only a session's own pair counts for a withdrawal.

**What it costs.** One more call of Git when the two commits differ, and the directories of the ends in the question (more names within the same 64 KiB). A repository checked out in a directory that has the name of one of its own directories loses `exact` in one more case, on the careful side as before.

**Alternatives.** Comparing names without their case (Git's `ls-tree` has no such question, and a repository whose names differ only by case exists on Linux). The whole list of the commit's files (megabytes for a large repository, for every question).

## D85. Without locks, a drain replaces a state file only out of a directory of its own (2026-12-27)

**Context.** D41 had no model (M7-5 item 89). It has one now, `verification/models/drain/Announce.tla` (report `docs/plan/reports/MODEL-announce.md`): two to four drains at once on a file system without locks, kills, and hours that pass. D41 keeps its promises as long as no drain at work is older than an hour. Its sentence "a file older than one hour is a killed drain's" is false for a drain that stood still: a machine that slept, a command that was stopped with Ctrl-Z, a file system or a Git that did not answer, a clock that was set, two machines whose clocks differ by an hour. Then the fault of D41 is back (15 states): drain A reads `start` and the state and stands still; the session ends; drain B finds A's announcement older than an hour, takes it away, folds `start` and `end`, replaces the state and deletes the events; A wakes and replaces the state with its own, which has only `start`. The built program does it in 20 of 20 rounds when the second drain's clock is 61 minutes ahead. The session then counts as open, as after an agent that crashed, and what waits for it waits until the day has passed (§5.2); the store loses nothing. The model found three more things: after a drain that was killed in the last hour, one `repair --nothing-running` left the events waiting when its drain came before the removal of the announcements (9 states); `repair` (when it puts events back and an entry of `state/tried` has lost its event) and `purge` change files that a drain replaces and announce nothing (11 states for `repair`; for `purge` by reading the code of M4-4a, not tried); and D41 does not say whose clock counts.

**Decision.**
1. The announcement is a directory with a name of the drain's own in `state/drains/`. What the drain replaces in `state/` it writes in that directory first and renames from there. It makes the directory once and takes it away when it ends. One that is older than one hour is taken away by any drain before it reads anything: first what is in it, then the directory; when that fails, the drain gives way. A drain whose directory was taken away replaces nothing any more: its rename finds nothing to rename, it ends, and its events stay. The look and the replacement are one step of the file system, and the names never come again, so the race for which D41 rejects a directory with a fixed name is not there.
2. `repair --nothing-running` takes the announcements away before it puts events back and drains.
3. `repair`, before it puts events back, and `purge` announce themselves in the same way where there are no locks, and say that another command is running when they have to give way.
4. The age of an announcement is the time that the file system gives it against the clock of the drain that looks; a time that is more than an hour ahead counts as old. With point 1 no promise rests on it: the hour only says how long a killed drain is in the way.
5. The events of two drains that both gave way wait for the next hook or reader "that comes alone" (the words of §5.1).

**Alternatives.**
- *The drain looks at the clock right before each replacement and ends when half an hour is over.* About 15 lines. Holds only while the time from the look to the rename and the difference of the clocks are less than half an hour together; a machine that sleeps between the look and the rename is the very case (17 states).
- *The drain looks whether its file is still there.* A whole other drain fits between that look and the rename (17 states).
- *Leave it as a known limit.* The fault is rare (no locks, and a drain that stands still in its second of work), but closing the lid right after an agent's turn is such a moment, and the cost of point 1 is small.

**Consequences.** About 100 lines without the tests, by the modeler's reading: the announcement, the three places where a drain writes to `state/`, `repair`'s look at the drains, and one call of the host that writes and renames without making a missing directory (every write of the host makes one today, and a drain would bring its own directory back). A drain that cannot take an old directory away gives way, where today it goes on. A drain's temporary files have names of their own and go with the directory (M7-5 items 29 and 69, for drains). A wrong `--nothing-running` can no longer undo a state file. A round that takes longer than an hour is done again by the next drain. Packet `M3-22` builds points 1, 3 and 4, with M7-5 item 29 first, because the model assumes that two hooks at once lose no event; point 2 is `dev`'s order today and `M2-9` must keep it. Not taken, and in M7-5 item 94: a file system that has locks for one machine and none for another; a drain without locks that asks again as one with a lock does. Not tried: a network file system.

## D86. Sharing, after the model's round 2b: the words of D83 as the model has them (2026-12-27)

**Context.** The three rules of D83 (points 3, 4 and 5) are the text of the model `sharing` now: 14 configurations, eight in the fast gate, two of them new (`Sharing.follow.cfg`, a second remote that follows the first; `Sharing.fork.cfg`, work that only a fork has); promises `EveryPushIsFollowedEverywhere`, `AWaitingPushIsShownEverywhere`, `ATranscriptIsAskedFor`, `ASettledRemoteIsClean`, `WorkElsewhereIsHeldBack` (report `docs/plan/reports/MODEL-sharing.md`, round 2b). The modeler read the sentences of D83 against it: 16 did not say what the model has, five of them so that other code would follow.

**Decision.**
1. `--accept` holds for one history, the one that the run takes in: a run whose look was too old looks again and still accepts (as `dev` does); when the remote is replaced again after that, the run goes on as a plain `sync`. D83 point 6 said "the history that the run saw first".
2. A push to R writes a `pushed` event for each remote whose `commits` is R, and for R itself only when R follows no other remote. D83 point 3 said "R included": taken by the letter, a push to a remote that follows another leaves a marker for which nothing is started (3 states).
3. Step 5 knows the state of a session ref only where step 7 may write it. Of the ref of a session that only others captured the run knows that it is there and no more, and does not call the session's content `not here`.
4. `held` in `--json` gets an optional member `branch` for work that only another remote's branch holds (FORMATS 8).
5. A clone keeps what it fetched of a ref because of a scrub. It is one session, already redacted again, and REQ-SYNC-007 names the case; the other way (keep nothing, fetch again at every `sync`) costs a fetch for ever.
6. After an `--accept`, every record of a purged or scrubbed session that the new history brings counts as one that comes back, and the remote gets its line in the file of 5.6. The copy from before the loss had those records, so the comparison of D75 with the copy saw nothing new, and nobody said that the session was back on the remote (20 states; with the rule 55,794 and 93,874 states without an error, in a scratch copy of the model `purge` with a loss and `--accept`).
7. Smaller sentences: a cut merge is ended also when a run starts again; "accepted" for "trusted" in step 3; `--restore` asks the rules of step 5 for a session ref, whoever captured the session; a transcript is fetched when the user asks, not when "a command needs" it (REQ-SYNC-007); a further link of a pair that the remote knows goes unless its session is private, pending work does not hold it (REQ-SYNC-004); `--restore` puts back the remote's records as this clone accepted them last, everybody's with it, and of the transcripts those that it published or asked for (REQ-SYNC-006); the push that counts is the one to the remote whose commits a remote follows (REQ-SYNC-008, FORMATS 6 and 8).

**A correction to D83, "What it costs".** Before D83 a clone at the level `all` fetched and kept the ref of every session that the remote had one of: it was a full copy of everybody's transcripts, not "a backup only by accident". The rule of D83 point 4 stands (REQ-SYNC-007 always said on demand), but its price is larger than D83 says: after a mirror push or a lost remote, the transcripts of a clone that is gone and that nobody asked for are gone, where before any clone at `all` could have put them back.

**Consequences.** Packet `M4-7` is corrected before it goes out (eight tests on `dev` rest on a colleague's transcript after a plain `sync`; step 7 has three places in the code, not one; 14 promises; a wider generator). `M4-5b` has one remote in its goal and its hook, against point 2. `M4-6b` scenarios 1 and 6 and `M4-4b` acceptance 5 say what a clone has after `sync`. Round 4 of `M4-4a` gets point 6. Not in any model: `--restore` and `--accept` beside a purge (M7-5 item 84; after a loss a `sync` of the purging clone is stopped with `replaced` and does not put the tombstone back by itself), and scrubs.

## D87. After the words round of the announce model: what a purge leaves, and who announces a removal (2026-12-27)

**Context.** The modeler read D85, §5.1 and packet `M3-22` against `drain/Announce.tla` (round 5; comments only, 26,845 states as before). Ten sentences were wrong or open, five of them in the packet so that an implementer would have built a fault (as point 2 was written, no drain ever finishes in a new clone). Two things are decisions.

**Decision.**
1. *An agent that is still open brings one state file back after a purge, and that stays.* The drain drops the event of a purged session and still writes `state/sessions/<id>` (the transcript's path, the working directories, times), on a file system with locks too; §5.6 said "dropped before anything else", and the model `purge` promises no state file when the removal here is finished and leaves later events out. Kept, and said in §5.6: the link decision asks which sessions are at work in a worktree, and a purged agent that commits later must not be judged as if nobody had been there. The file has no content and never leaves the clone. Not taken: no state for a purged session (the text would be true as it stood, and a later commit of that agent could go to another session).
2. *Without locks the removal here announces itself, whoever does it, and says "finished" only with its directory still there.* D85 point 3 named `purge` alone and had no condition. A purge that announces nothing fails after 12 states; one that announces itself and stands still for an hour says "finished" while a drain puts state files back, `state/facts/<id>` with the paths of the edited files among them (15 states); with the look at its own directory at the end, and `here` left in the file otherwise, it holds (2,742,352 states, in a trial that is not in the gate). The removal is done by `purge`, by every `sync` and `fetch`, and in a clone that a tombstone reaches.
3. `repair` and `purge` that give way end with status 2 (packet `M3-22` said 1), and the message names `repair --nothing-running`. A `sync` or `fetch` that gives way goes on and leaves `here` in the file. Not taken now: a `repair` that does everything but putting events back (by the model `store` it may; not tried).
4. `status` and `doctor` name an announcement that cannot be taken away. Until D85 such a file was passed over; now it keeps every drain away, which is right and has to be seen.
5. `repair --nothing-running` takes the announcements away before it puts events back (§5.1 said "before it drains", which is too late since D85), and `repair`'s own goes before its drain announces itself.

**Not decided, and the reason for one more round of the model before the purge half of `M3-22`.** What a purge does to the objects without locks: §5.1 has our own `gc` prune nothing there but for `repair --nothing-running`; §5.6 has the purge remove the objects and says nothing of locks; an `import` or `sync` announces nothing, so D85 does not keep it away from the purge's `git gc --prune=now`; and Git does move a ref to a commit whose content is gone (tried by the modeler with 2.56.1), so "Git then refuses to move that writer's refs" in the code of `M4-4a` is true of the commit alone.

**Consequences.** §5.1 and §5.6 corrected; `M3-22` corrected in five places and split: the half of `repair` and of the drains can go out after `M3-20`, the half of the removal waits. An old version (D41's file) beside a new one can lose the end of a session without any hour passing (14 states), because the old one does not see a directory; no such version was released, so nothing is built for it (M7-5 item 94). The header of `Purge.tla` and its promise `FinishedHereIsGoneHere` get the words of point 1 with the next round of that model.

## D88. The drain, after the model's round 4: the last capture is what the store has, for every session that can have made the commit (2026-12-27) — refines D82

**Context.** Round 4 of the model `drain` has D82 point 2 as its text: transcripts that stop being readable for a while or for good, a `tried` file that cannot be read, the rule, and a new promise, `NoLinkIsOverlooked` (a commit that leaves the queue has the link that the last capture in the store shows, also when the file is gone and the day is over). Six configurations, three in the fast gate; `Drain.files.cfg` and `Drain.files.full.cfg` are new. Three things in D82 and §5.2 were wrong, all mine or taken over by me without a look:
- "(`state/facts/`)" is too narrow: a file of `facts/` that could not be written does not stop a drain and is then older than the store; read by the file alone the link is lost after 15 steps or late after 30.
- The sentence could be read as being about sessions without an event of their own; and "when the file is gone at the end of the day" leaves out a sub-session and a session that ended, for which no commit waits (lost at once, 22 steps).
- D82 says that the facts "were used only while the file is as it was captured". That is true of `crates/core` alone. The shell answers with what the store has when the file of a main session is gone or cannot be read, since packet M3-5c (`Looker::candidates`; test `a_commit_is_decided_from_what_is_stored`). Missing, by the modeler's reading: a sub-session (one whose file is gone is not even found, because a family is found by its files), a session whose own event failed in this drain, and M7-5 item 86.

**Decision.**
1. The sentence of §5.2 as it stands there now: every session that can have made the commit (main or sub-session, open or ended, also while an event of it is tried again); the last capture is what the ledger and the store have, and `state/facts/` only saves reading it; FORMATS 6 follows.
2. *When `tried` can be read again*: a sentence and no rule. While it cannot be read nothing is overwritten, and what waited in the turn before counts as decided (the code's rule; judged anew each turn, a full batch of waiting commits keeps the one behind it out of every round: 57 and 74 steps). A commit whose news came in that time and found no room is late afterwards (41 steps), not lost. A rule would cost more than it gives: either a session's event stays until every commit has heard of it, or the drain ends as for a newer ledger and nothing is captured meanwhile. The likely way there is two versions of the program on one machine.
3. *A commit whose session's event was set aside just before it* is decided without that session (41 steps in `SubVanishes`: three drains cannot read a sub-session, the session's event has three failures, the commit only two because a drain was killed between). Accepted, as §5.2 has it ("a session without an event of its own holds no commit up"); `NoEventIsLost` has an exception for it, and for nothing else. `scan` or `link` bring the link; `status` shows the session's event and does not name the commit (M7-5).
4. Packet `M3-21` is written after a short round 5 of the model, which takes M7-5 item 78 (which transcripts a round reads first; ready in a copy, `NoEventIsHeldUp`) and item 79 (a sub-session captured under its own name; no scenario yet) into its text, and the new sentence of §5.2 into its quotations. Both make a link late and lose none, and `M3-21` waits for `M3-20` anyway.

**For the packet, from the model.** `carried.failed` is not simply dropped: in a later round of a drain it is all that says that the session has an event of its own that is tried again; it counts only while the session cannot be read in this round, in both places. `core` has to hear of the failure and of what the store has, so that the rule is one function there and the test world answers as the shell does. A sub-session whose file is gone is found by the `parent` in the ledger's entries.

**Not closed.** Two faults at once still make a commit late: the store loses the snapshot while the file cannot be read and the file comes back unchanged; a drain is killed before it writes `captured/` and the file cannot be read from then on. A drain that dies at the same transcript every time is never set aside (the modeler's idea: write the try before the read and take it back at the round's end; not tried; it has to be squared with "a stalled drain counts no try"). All in M7-5.

## D89. Without locks a removal deletes no object, and `repair --nothing-running` finishes it under the ledger's lock file (2026-12-27)

**Found by** the model `drain/Announce.tla`, round 6 (`docs/plan/reports/MODEL-announce.md`), which now has the removal here of §5.6 as steps, by two small models of one purge and one writer that are in no gate yet, and with the built program. D87 point 2 holds as written and is now in the gate (`Announce.purge.cfg`, `Announce.purge.full.cfg`; D87 said "in a trial that is not in the gate").

**The fault.** §5.6 had every removal run `git gc --prune=now`, also where nobody can hold a lock. The store has content that no ref names (an `import` that was cut short left it); `purge` starts its gc, and Git lists what no ref names; an `import` of that transcript finds the content in the store, does not write it again, moves the refs and says "captured" with status 0; Git deletes what it had listed, and the ledger names a commit that is gone (15 states, no kill, no hour). With `dev`'s binary, every lock request answered "not supported" and an `import` beside a held `git gc --prune=now`: the store was damaged in 20 of 20 rounds.

**Decision.**
1. *Without locks a removal deletes refs, state files and events, and no object.* That is `purge`, `scrub`, and every `sync` and `fetch` that does the removal here. `here` stays while the store has an object that no ref of gitregister reaches; the command ends with status 2 and names `repair --nothing-running`, and no cause.
2. *`repair --nothing-running` finishes it*, in the five steps that §5.1 ("The order of `repair`") now has: announcements away and its own made; a `refs/register/ledger.lock` that is found means a `git gc` first and the file away only afterwards; the removal here for each file with `here`; its own lock file, `git gc --prune=now`, the lock file away, the store asked, `here` out; its drain and the rest last. Each part taken back fails in the small model (without the lock file after 24 states with one kill; the found file taken away at once, 26; the drain first as before, 30).
3. *Nobody removes `gc.pid`, `repair --nothing-running` neither.* When Git refuses a gc because one is at work, the command ends with status 2. A `git gc` goes on when its command is killed (seen with Git 2.56.1) and the person cannot see it; with the file removed two run at once (41 states, one kill). This takes back a sentence of §5.1 (D72, D76 keep the rest: `gc.pid.lock` is still removed by that command). It holds with locks too, by the same reasoning; only the world without locks was tried.
4. *Every transaction that gives a ref a commit names the ledger, at least as a check.* `dev` does it (`Written::decide`); §5.1 step 2 and §5.5 step 4 now say it, and M2-10's first transaction has to keep it. Git refuses each such transaction while the ledger's lock file is there (seen with Git 2.56.1), so no writer changes for point 2.
5. *Without locks `import` writes no `state/captured/<id>`.* It announces nothing, and one that read the ledger before the tombstone wrote that file after the purge said "finished" (12 states). Not taken: `import` announces itself like a drain (it would end with status 2 whenever a drain is at work).
6. *A removal that meets somebody waits before it gives way*: it keeps its directory, 10 seconds at most, until those are gone that it saw at its first look (all promises hold, 3,634,956 states in a copy; at once, it can lose every time beside an agent whose hooks come one after another). To become the model's text in its next round, which also says what `repair` does there.
7. *The events of a purged session go in the order `events/`, then `events/failed/`*; M4-4a has it the other way round (18 states: a drain that lost its directory moves one behind the removal).
8. A `sync` or `fetch` that gives way goes on and ends with status 2. The state file that a later event of a purged session brings stays until the session is purged again or the register is deleted: nothing removes a file of `state/sessions/` (§5.6 said "goes as the state of any session goes").

**What it costs.** On a file system without locks, one command for each purge and each clone, typed when nothing else runs there. Until then the content stays in that store with no ref that leads to it, and each `purge`, `sync` and `fetch` ends with status 2 and says so. A `repair --nothing-running` that is killed with SIGKILL leaves the ledger's lock file, and capture waits until the command is run again (D35 accepts the same for a killed writer). A `gc.pid` of a machine that is gone keeps `repair` from packing for up to 12 hours.

**Not closed.** A wrong word: whoever is at work when `repair --nothing-running` is typed, or an `import` that begins before the lock file is there, can still lose its content (24 to 26 states); a hook's drain that fires meanwhile sees the announcement and gives way. Two commands that replace `purging/<session id>` at once without locks (in no model; reading the file again right before `here` goes makes the window small). A scrub's file without its tombstones cannot be finished by `repair`.

**Alternatives** (each tried): every writer of the store announces itself (fails with a kill or an hour; holds when no announcement goes by its age, and then capture stops after every kill until a person acts); a writer waits while a file has `here` (holds, and capture stands still as long as any purge is open); a writer keeps a pack with all of its objects (holds, and every writer writes all of its content again each time); the purge itself holds the lock file and moves the ledger by a rename when its gc has ended (holds, a person is needed only after a kill, and gitregister would move a ref without Git and need a ledger commit after the gc). The last is the way if a purge ever has to finish by itself there.

**Consequences.** M4-4a's round of fixes gets points 1 and 7 (a removal without locks runs no gc; the order of the events). Packet `M4-8-removal-without-locks` gets points 2, 3, 5 and 6 and the removal's half of `M3-22`, after a round of the model `store` that has a program that purges, writers that come late, the lock file and points 3 and 4 in the gate (D66). `doctor` and `status` on `dev` do not show a `refs/register/ledger.lock` that stays (`doctor` calls the ledger readable, status 0) although §5.1 and D35 say they do, and `repair --help` says "It never deletes a record or a transcript": both go into that packet.

## D90. `repair --nothing-running` removes a pack without its index only when the refs can be walked without it (2026-12-27)

**Found by** the audit of M4-4a, round 4 (`docs/plan/reviews/M4-4a-purge-audit-round4.md`, finding 2), with both Gits: a store whose only pack had lost its `.idx`, and a file-size limit in place of a full disk. Plain `repair` kept the pack and named `repair --nothing-running`; that command removed the pack, and the ledger and all sessions were gone. §5.1 said that when the index cannot be made "only `repair --nothing-running` removes it", whatever the reason for the failure.

**Decision.** The pack goes only when `git rev-list --objects` over every ref of gitregister succeeds with the pack set aside. Otherwise it stays, the command names it and says that the index could not be made and why Git said so, and ends with status 2. The failure of `index-pack` is never taken as proof that the pack is damaged.

**Also from that audit.** (1) M4-4a does not land before the rule that no writer removes `gc.pid` or `gc.pid.lock` (D72, D76, D89 point 3) and the look of D80 are in its copy: `dev` never gives an existing pack an index, so the fault of D80 would be new with the purge (my earlier reason, that `dev` has the same fault, was wrong: `dev` has only the neighbouring one, that writers remove `gc.pid`). The round of fixes of M4-4a builds both for every writer; `M2-9` keeps the rest (the two keys of the store's `config`, the drain that packs, the order of `repair`, the traces beside a person's gc). (2) The long tests of the purge's steps run whole only in `scripts/gate full`: `scripts/qa/test.sh full` sets `GITREGISTER_TESTS=whole`, and the fast gate samples the sweep of kills and of lock requests (the nine seeded tests stay whole).

## D91. The comment on a request: what a page says counts, a newer second comment stays, what of a held session counts, equal numbers, and a link that only this clone has goes (2026-12-27) — refines D69, corrects D81 point 2

**Found by** the model `comment`, round 2 (`docs/plan/reports/MODEL-comment.md`; 51 changes that bite, five configurations in the gate; after round 2b, which has the case of point 3 as made exact and a session that a message names: 54 and six), after the audit of `M5-10a`.

1. *What the last page that showed a comment says of it counts, in both passes.* The run's memory of the comment that it created counts only until a page shows it. As built, a comment that another clone gave a newer text and that a person then took over was replaced from memory (`OnlyOursIsReplaced` after 12 states; seed 128999 of the property test). Round 1 of the model passed because its promise compared a write with the run's memory and the first pass was no step.
2. *A newer text in a second comment of the account stays, and the run then replaces nothing.* It deletes only the rest and says that two stay. Asking only the oldest (as specified) loses the newer text after 7 states; leaving all leaves a third for good; keeping the newest and deleting the others can leave none; copying the newest text into the oldest holds every promise but posts a text that this clone did not make, which can show what it holds back. The cost: two comments stay until a clone with the newer one's records runs or the list of commits changes.
3. *Of the records of a held session those count that other clones can have* (the copy of a remote's ledger has them, or they are a withdrawal or a tombstone that goes to that remote all the same, §5.5). D81 point 2 said that none count, "because no other clone can ever have them"; that is untrue for a session that was shared before it was marked. With D81's rule a clone that had not fetched counted more than one that had fetched a withdrawal and held a session back, and put the withdrawn session on the page again (12 states), which §5.11 promises does not happen. A record of a format newer than this version, which is never sent (FORMATS §3.0), counts by the same rule. Made exact the same day (the implementer of `M5-10a`, a case that the model does not have: a held session whose entry a remote has from a link to an older commit, and whose link to a commit of this request is only here): a held session is among the sessions named only when one of its records that count names it for these commits, or a commit's message does; otherwise this clone's number would be one higher than any other clone's can be. The model gets the case in round 2b.
4. *A text made from as many records stays, and the hidden line gets `text`.* Replacing on any difference of the body made two clones with equal numbers replace each other's text at every run (two ledgers that have diverged are enough). With the rule alone an edit by hand that keeps the hidden lines would stay too, so the line carries a digest of the text; when it does not fit, the comment counts as one without the line and is replaced as before. `format` stays 1: no version that writes the line is on `dev`. A later version that words the text differently raises `format`.
5. *A link of a held session that this clone has and no remote has goes from the page.* Only this clone can have written it, so its run replaces that text whatever the numbers, and deletes the comment when it is a second one. Three nearby rules fail in the model and are tests by name: any line that names the session (a session named in a commit's message is written by every clone without a record of it: the two take turns); any link of the session that no remote has, also one that this clone does not have (it takes another clone's for its own); the name of the AI model as well. The rule needs no request and no local state.

**What it costs and does not do.** A link that was shared before the mark stays on the page, with the name of the AI model. Only a run in the clone that marked the session, under the account that wrote the comment, takes off what no remote has. A write that got no answer can land after the next run read the page; the run after that puts it right. The rule believes the clone's copies of the remotes' ledgers: in a copied directory, after a push whose answer never came, or after a remote was removed, two clones can take turns until the next `fetch`. A forge that keeps the earlier texts of an edited comment still shows them (GitHub, from memory, not confirmed); deleting the comment is the sure way, and the sentence of `left` and the guide say so.

**Not modelled.** More than two clones for `ComesToRest` (an argument only); two held sessions together with runs without end; a clone that stops holding a session back; more than one remote; a purge (a purged session is held back and its tombstone counts when it goes to the remote, by argument).

**Alternatives.** Keep D81 point 2 and the way out by hand (the fault of point 3 stays whatever is decided on point 5). A keyed digest or a local note of what this clone sent last, to know its own text (holds only while no remote has the session, and needs local state). Both numbers in the hidden line (two clones take turns).

## D92. The drain, after the model's rounds 5 and 5b: which transcripts a round reads first, news of a family, and how long the commits wait with a family (2026-12-27) — refines D73, D88 point 4

**Found by** the model `drain`, rounds 5 and 5b (`docs/plan/reports/MODEL-drain.md`): six configurations, `NoEventIsHeldUp` a promise of the gate without an exception (fast: `Drain.cfg`, `Drain.news.cfg`, `Drain.files.cfg`; full: `Drain.ends.cfg`). Nothing here loses a link; each fault made one late.

1. *`fresh-first`* (M7-5 item 78). When there is no room for all, a round reads first the transcripts for which no round of this drain had room, between families and inside a family. §5.1 did not say; by the order of the keys an agent that writes on between two rounds had the room again and again, its sub-session never, and every due commit of the repository waited with that family (`HeldUp`, 52 steps).
2. *`family-news`* (M7-5 item 79). What is news of a sub-session is news for every commit that a session above it can have made, whatever event or commit a drain captured it for. A commit that waited for a sub-session which another commit's marker named was not decided again when that sub-session was captured, and waited until its day was over although the store had the transcript (`NewsElsewhere`, 28 steps; `NewsMeanwhile`, 20).
3. *`until-read`*. The commits that are due wait with a family only until each of its transcripts had room in a round of this drain. An agent and its sub-agent that both write on between every two rounds otherwise hold up every due commit for as long as they write (`Late`, 54 steps; `HeldBoth`, 70).
4. *The first commit is read whatever the room is, a commit of that very family included* (the modeler's way A). With point 3 built as a changed flag alone, the first due commit of the busy family is not read (its family was looked at in this round), is postponed, the round settles nothing and the drain ends; the commit behind it waits for as long as the agent writes (`HeldBehind`, 50 steps). Way B (the family's own commits wait on, the first of the others is read) holds every promise too, needs an exception in two sentences of §5.1, and gives a busy agent's commits their links only when it is silent for a round.
5. §5.2: "While a commit whose marker names such a session is in the queue, each drain asks …" (the earlier "waits for such a session" said less than the program does). Nothing is built for it.

**What it costs.** A drain goes over the families twice in a round with too little room. With point 4 a round reads one family's transcripts again for its commit although they had no room as sessions; the room of a round is not changed.

**Not closed.** A sub-session that no marker has named yet (its link only `scan` finds); the bounds of the model (two levels of a family, §5.3 allows 16); D88's "Not closed"; M7-5 items 106 and 107.

**Alternatives.** Leave the order to the keys and document it. Tell a commit only of the sessions that it knows itself (as built). Way B of point 4.

## D93. `transcript --fetch`, after its first audit: what Git brought is what is judged, and no fetch on demand without locks (2026-12-27) — refines D49, D78 point 4

**Found by** the audit of M4-5a round 1 (`docs/plan/reviews/M4-5a-audit.md`), each case reproduced with the built code of the copy.

1. *What is judged is what Git brought.* The transport answered "whole" when the store had the commit of the look, also when it had it before and Git brought another one (the session's ref moved between the look and the fetch). The old commit was judged and kept, the command said "only an older state", and the new commit, trees and transcript stayed in the store without a ref and without a check: with honest clones only, under one lock, with no kill. Now: when Git brought another commit than the look saw, nothing is judged by the old look, what was brought is removed, and the remote is looked at again. The packet said so ("start again, do not judge it by the old look"); §5.5 did not, and no test had a clone that already holds the old state. Whether `fetch` and `sync` leave a ledger's commit so is looked at in the same round, in the same function.
2. *Git's words* are shown as `fetch` shows them, and not in the sentence of the error: shortened as those of the ledger's fetch are, credentials stripped or the words held back as before, on standard error here because standard output is the transcript; `error` in `--json` has the remote's name and gitregister's own word and nothing of Git's. A remote's address and its own `remote:` lines are not a secret from the person at the terminal, and they do not belong in a member that programs read.
3. *A tree whose listing is over a limit* (nested trees that share subtrees) is the remote's fault and not this clone's: `refused (over a limit)`, and the next remote is asked. It ended the command with advice to run `doctor`.
4. *Without locks the command fetches nothing* and says why, with status 2. Reproduced: the tombstone is asked for and not there, a purge in the same clone runs whole, the fetch runs and is killed; afterwards the transcript is in the store, the purge's file does not name this clone, and `sync`, `fetch`, `repair` and `transcript --fetch` all leave it; only a second `purge` removes it. D89's note would not help, because at the moment of the purge nothing is unreached yet. No model has this step without locks, so by D66 it is not built: packet `M4-8` asks the model `store` for a rule (a note before the fetch that every later command finishes is the candidate) and lifts the refusal if one holds.

**Made exact after the second audit** (`docs/plan/reviews/M4-5a-audit-round2.md`, 2026-12-27; a remote that serves one of four commits at each of three connections, all 64 orders, from four states of the clone: unjudged objects stayed without a ref in 15 of 256 runs, nothing false was printed or kept under a ref in any).
5. *The fetch names the commit of the look, and a second look says whether it still counts* (model `sharing/OnDemand.tla`). Git does not say what it brought in any form that is meant for programs, and asking whether the store has the commit of the look proves nothing: a child of that commit brings it along as its parent, and a commit that only the code repository had is there whatever came. So Git is asked for the commit by its ID and not for the ref. It brings that commit or fails, and what a failed fetch leaves is removed, so nothing unjudged stays (point 7 excepted). A remote with protocol 2 also gives a commit that no ref has any more, one of a purged session too. So after the fetch the remote is asked again, in the same hold of the lock and in one answer, for its ledger and the session's ref. The ref has another commit or is gone: what came is removed and the remote is tried again, five tries in all. The ledger moved: it is taken in first, in this hold, and the commit is judged by it. A commit that the store already has whole is not fetched, and the first look is enough. The hold begins by ending a merge with this remote that another program of this clone was killed in since the look: otherwise the tombstone is in the copy of the remote's ledger, no look finds it new, and the ledger that is asked does not have it (model, 13 states). A purge counts when its tombstone was there, or the ref was gone, at the last look; one that lands later is removed by the next `fetch` or `sync`, as after every fetch. This holds for `transcript --fetch` and for `check --policy transcripts --fetch`, which fetches as it does; `fetch` and `sync` name refs as before, take what came and remove nothing (M7-5 item 114). `scrub` (`M4-4b`) goes on to the remote with what it fetched, a step that this model does not have: its own model (`purge/Scrub.tla`) gets the step before that packet is built (D66).
6. *A name that a remote chose* (a path in its ledger or in a session's tree) is in no sentence and in no `error`: the sentence has gitregister's own word for the fault. Point 2 said so for Git's words; the audit found a ledger's file name there.
7. *Accepted*: a remote can send more objects in a pack than the commit needs, and Git does not say what it brought; such objects stay without a ref until the next removal. Nothing judges, shows or sends them. Asking the store after every fetch for what no ref reaches would close it at the price of a walk of the whole store at each `--fetch`.

**The form of point 5** (decided 2026-12-28 from round 3 of the model `sharing`, report `docs/plan/reports/MODEL-sharing.md`; the architect ran the model's two configurations of the fast gate, not the one of the full gate). The transport's fetch writes no ref and no `FETCH_HEAD`, on purpose, and in that form Git does not say which commit it brought. The other form that was weighed is `-v -v`, where Git prints `want <ID> (<ref>)` on standard error. It is not taken. It is porcelain, which §7.1 does not read. A program of the remote writes to the same stream, and 64 KiB of it push Git's line out of what is kept. A bundle as the remote gives no such line, and no line also means that all was here already, whether or not the ref moved. A server with `uploadpack.allowRefInWant` sends what the ref has at the pack, while the line has what it had at the listing (both Gits). And it needs the same second look: without one, a purge whose tombstone is there and whose ref is not deleted yet is not seen, with honest clones only (model, 10 states). Not shown: the whole sequence was not run with real Git (each of its steps was, with both Gits and protocols 0 and 2 over `file://`); the tests of packet `M4-5a` do that. What GitLab and GitHub answer when they are asked for a commit whose ref was just deleted is not known (M7-5 item 122); the text holds either way, because a refusal is a fetch that failed and a commit that comes is met by the second look.

**What it costs.** A clone on a file system without locks reads transcripts of others only after somebody fetched them elsewhere, until M4-8. Git's words are no longer in the JSON document. Point 5, in connections: three where it was two for a transcript that is fetched, and one more when the ledger moved meanwhile; two where it was three when only the code repository has it; one where it was three when the store has it. The lock is held for one look longer.

**Not closed.** A run that is killed between the fetch and the removal leaves objects without a ref, with locks too: for a session with a scrubbed snapshot M4-4b writes the note first (D77); for a tree that would have been refused nothing notes it, and a later purge's removal or Git's own pruning takes them (M7-5; not Git's pruning when the `git fetch` itself was killed: its `.keep` file stays until a removal, M7-5 item 5). Since point 5 these can also be the objects of a session that was purged at the remote between the look and the fetch (protocol 2); when the tombstone reaches this clone, its removal takes them. If `git fetch` itself is killed, `index-pack` can write for a moment without the lock (`real.rs` says so).

**Alternatives.** Judge the old commit and remove the rest (the answer "only an older state" would be false). Keep Git's words in `error` (as built). Write a note before every fetch on demand now, without a model. For point 5: no look after the fetch (a purge that ended between the look and the fetch comes back); a look for the session's ref alone (a purge whose ref is not deleted yet, or a ref that an older clone put back, is not seen) or for the ledger alone (a purge that could not sign deletes the ref and leaves no tombstone there); to start again when only the ledger moved (simpler, but in a busy repository every move costs a download, and five moves the transcript); the removal after every fetch (closes point 7 too, at the price named there); a directory of its own for what comes (closes point 7 and the kill as well, and the purge would have to know that directory).

## D94. Without locks only `repair --nothing-running` ends a removal; its six steps; the sign of a gc is `gc.pid` (2026-12-27)

**Found by** the models `store/Store.tla` and `drain/Announce.tla`, round 7 (`docs/plan/reports/MODEL-store.md`, `MODEL-announce.md`), which now have D89 as their gated text: a purge, writers that come late, the ledger's lock file, `repair --nothing-running` without locks, a `git gc` that nobody sees, D90 and `transcript --fetch`. Three traces were also run with the built program and with both Gits.

**The faults of D89.**
- *A removal cannot end itself without locks, whatever the store answers.* An `import` that asked the ledger before the tombstone writes its objects after the purge has found the store clean and taken `here` out; Git refuses its transaction, it says "purged: not captured", and the transcript stays in the store with no file that says so (20 states, no kill; the purge that M4-4a built did it: status 0, no file, 12 objects that no ref names). And a plain `repair` that stood still for an hour moves an event of the session back into the queue behind the removal (17 states); for that one no order was found.
- *The sign of a gc was wrong.* D89 went by `refs/register/ledger.lock`. The gc of a killed drain or of a plain `repair` leaves no such file; an index that `repair --nothing-running` gives beside it costs a record (18 states; with Git 2.34.8 in 20 of 20 rounds), and with a full disk the pack that D90 lets go is one that this gc has just made: nothing is left of the store (9 states).
- *Announcements went at once.* That of a hook's drain which began a moment before the command went too, and what it had in the store was taken for leftovers (16 states; the ledger names what is gone after 30).
- *What killed writers left went last.* The content of the session stays under the temporary ref of a killed `import`, which is a ref of gitregister, so the store answers "nothing left" (27 states); and a killed Git's lock file of the session's ref keeps the purge open for ever.
- *The person's word was used for the whole command.* Once the command's own lock file is gone others work, and the rest of `repair` removed the temporary refs of a live `import` (39 states).
- *"No writer changes" was wrong.* Git refuses only while the file is there; a `git fetch` into the store beside the pruning lost a record in 6 of 13 rounds with real Git.

**Decision.**
1. *Without locks only `repair --nothing-running` takes `here` out*, whatever the store answers. A removal there (`purge`, `scrub`, `sync`, `fetch`) deletes refs, state files and events, runs no `git gc`, leaves `here`, ends with status 2 and names the command. It announces nothing, waits for nobody and does not look at a directory of its own: point 6 of D89 and the look of D87 point 2 go to `repair`. In the worlds in which a removal goes on whoever is there, every promise holds.
2. *`repair --nothing-running` without locks has six steps*, as §5.1 ("The order of `repair`") now has them: it announces itself and waits before it takes announcements away; it makes sure that no `git gc` is at work whenever there is a `gc.pid`, by a `git gc` that drops nothing (Git takes over the file of a process that has ended and refuses beside one that lives; whether a `gc.pid` is there afterwards is the answer, the status of that gc is not); what killed writers left goes before the removal; a missing tombstone is written first; the gc under its own lock file, the store asked, `here` out, the lock file away; the rest of `repair` last and no longer on the person's word. Each rule taken back fails (P1 to P8 in `MODEL-store.md`).
3. *`repair` waits as D89 point 6 had it for a removal*: at once, it can lose every time beside an agent whose hooks come one after another (19 states).
4. *Without locks `sync`, `fetch` and `transcript --fetch` look for a lock file of Git before every `git fetch` into the store*, as a writer does before `fast-import` (D35).
5. *What a killed Git left under a temporary name, and a crash report, keep a removal open as an object does*, with locks too: a person's `git gc` that is killed after the purge looked for leftovers leaves an unfinished pack that can have the whole transcript, Git shows no object of it, and `git gc --prune=now` of Git 2.56.1 leaves it where it is (28 states).
6. *`transcript --fetch` will fetch without locks too* (D93 point 4 is lifted by packet `M4-8`, not before): with point 1 the purge's own file is the note that the audit of M4-5a asked for, and a clone without locks needs `repair --nothing-running` after each purge anyway. A tree that the command brings and refuses stays in the store until that command, which then asks whether the store has something that no ref reaches, also when no file has `here`, and drops it at once, and which removes every `.keep` file first; `transcript --fetch` says so. This becomes the text of §5.1 and §5.5 when a round of the model has it as its gated text (round 7b of the model `store` has it, with the promise `WhatIsRefusedIsGone`; step 5 of §5.1 has the text since 2026-12-28, and §5.5 gets its sentence with packet `M4-8`, after the round of `sharing/OnDemand.tla` without locks, M7-5 item 123). Not taken: a note that every later command finishes (a writer beside that command loses a record, 27 states); a fetch into a directory of its own (the transcript is then not kept).
7. *D89 point 3 stays for a store with locks too*, for another reason than D89 gave: there a gc that outlived its command still has the lock. One rule.

**What it costs.** On a file system without locks every clone that knows a purged session needs one `repair --nothing-running`, also a clone whose store was clean at once and one that never had the transcript; until then each `purge`, `sync` and `fetch` there ends with status 2 and says so. One run finishes all files. The command takes up to 10 seconds more after a drain was killed, and one more `git gc` when there is a `gc.pid`.

**Not closed.** A wrong word, as before, and now for any command and not only an `import`. An hour that passes for `repair --nothing-running` before its lock file is there, and a hook's drain that is still at work after the 10 seconds: a drain then works beside that command in the store (the state files are safe). When somebody kills the `git gc` process alone, its `git repack` goes on and `gc.pid` names an ended process; no look sees that (with locks the child still has the lock). A clone that hears of a session and of its purge in the same merge writes no file (§5.6), and an `import` or a first capture of that very session which is at work there at that moment, without locks, leaves its objects with no file that says so (17 states; M7-5 item 111). Two writers of `purging/<session id>` and a scrub's own steps are in no model.

**Alternatives** to point 1: every writer that brings content of a session writes a file of its own before it asks the ledger, and a removal ends itself when the store is clean and no such file is there (holds in the model of the store, 700,381 states; more to build in the path of every capture, and the trace of the events stays); accept both traces (the event has no content, the objects do).

**Consequences.** Packet `M4-8` is rewritten (smaller: no announcement of a removal). `M4-4a` lands as it is: its test `without_locks_a_purge_of_what_is_not_here_is_finished` expects status 0 and no file and changes with `M4-8`; until then a purge without locks can say "finished" over the first trace. `M2-9` and `M3-22` get a section each. `scrub` and `check --policy transcripts --fetch` fetch a transcript as `transcript --fetch` does, and D93 point 4 says nothing of them: `M4-4b` and `M5-5` take the rule of point 6 as it stands when they are built.

## D95. What only this clone can have put on a request goes from it: links on any commit, captures, and texts changed by hand (2026-12-28; refines D91 point 5)

**Found by** the audit of `M5-10a` part B (findings 1, 2 and 6), and tried in the model `comment`, round 2c, before it was built (`docs/plan/reports/MODEL-comment.md`). The model had no push that takes a commit away; it has one now.

1. *A link counts as this clone's own whatever its commit.* D91 point 5 as built looked at the links of the request's present commits only. After a push that took the commit away the link stayed on the page beside a newer second comment (16 states).
2. *The line of a session names its capture* by the first 12 digits of the ID of the snapshot that the line was made from, and a capture that this clone has and no remote has is a sign like a link. D91 point 5 is right that the name of the AI model is none: two clones in which one session goes on have captures that read the same, and take turns (12 states). With the digits, the name of the model stays on the page only when a remote has that capture or another clone wrote the text.
3. *A text that a person changed goes when it has the digits of a held session* of which this clone has a link or a capture that no remote has, whatever its lines say, and also beside a newer second comment. Not every changed text: that loses a newer text without any held session (22 states).
4. *The sentence of `left` says to run `fetch` only when this clone surely lacks a record*: that text was made from more records than this clone has about the request, those that it holds back included. Otherwise a clone that holds back a session of these commits is told to delete the comment and to run again, and any other that `fetch` can bring more. Where nothing surely lacks, the sentence also names the deletion of the comment as the way to this clone's text, because after `private` and `allow` no `fetch` brings a record more. Two clones with as many records can each be told so; a person has to do it, so nothing loops by itself (2026-12-28).
5. *Not from the model, decided with it:* `--json` names a comment that this run created and that stays beside the one it is about (`createdId`, FORMATS §8), because the text says so and the document could not (audit of part C2, finding 3).

`format` stays 1: no version that writes the comment is on `dev`.

**What it costs.** Twelve more digits in each session's line, on a page that others read: they say nothing of a capture's content but let somebody who has the whole capture see that it is this one, as the session's digits do for the session. One more case in which the older text can stay until the next run (point 3: a person's edit, a newer second comment and two runs at once). After `private <session>` every request whose comment shows the session needs a run of its own, and nothing says which ones (M7-5 item 120).

**Alternatives.** Any text that reads like the one that this clone would write if it held nothing back (fails: a held session stays, and the clones take turns). A mark in the hidden line that says which clone wrote the text (holds, but it is an identifier on a public page and local state that can be lost). An entry shown only when a remote has it (two clones with the same ledger would write different texts). Every text that a person changed goes (see point 3). Not naming the capture: the name of the AI model then stays, and the user is told to delete the comment by hand.

**Not modelled.** A list of commits that comes back; more than one push; a withdrawn link of a held session; a purge; a clone that stops holding a session back; an identical capture in two clones that no remote has (scope `mixed`, held back in both until `allow`); how a link or a capture is found in a text (the tests' matter). An older hole in the promise `TheLastRunWins` is now named in the model's header: two runs at once, of which one was not shown a comment of ours, can leave only the older text until the next run that ends well; §5.11 says so under "What stays", and no rule closes it at a fair price because the forge cannot refuse a write that is on its way (D69). The architect ran the three fast configurations (406,405, 14,386 and 461,657 states) and not the three of the full gate.

## D96. A pack that Git refuses is tried beside nothing, and the walk reads what it walks (2026-12-27)

D95 was written the day after, from round 2c of the model `comment`.

**Found by** the audit of M4-4a, round 5 (`docs/plan/reviews/M4-4a-purge-audit-round5.md`, finding 1 and case B), with both Gits: all objects loose and in one good pack without its index, one loose blob empty. `index-pack` compares each object with the copy that the store has and stops at the damaged one ("cannot read existing object info"), so the good pack counted as refused. `git rev-list --objects` only asks whether a blob is there, so the walk of D90 succeeded, and `repair --nothing-running` removed the pack: the session's transcript was gone. A `git gc` that is killed between its two renames leaves exactly this pack beside the loose copies. D90 as I wrote it was met to the letter.

**Decision.**
1. *A pack that Git refuses in the store is tried once more beside nothing*: the same `index-pack` with an empty object directory, so that Git compares with no copy. When that succeeds the pack is good and has its index; what the pack has is found before a loose copy, so the damaged copy no longer matters. This is done by every writer that gives a pack its index (D80), not by `repair --nothing-running` alone. A thin pack fails there as it should: no pack in the store is thin (a fetch completes it).
2. *The walk of D90 reads what it walks*: the pack goes only when, with the pack set aside, every object that `git rev-list --objects` names can be read to its end. A blob that is there and cannot be read keeps the pack.
3. *Every ref of the store counts, and its `HEAD`*, not only those of gitregister: the store is gitregister's own, but a ref that a person or a tool put there (the audit's case B) is somebody's work, and the product loses nobody's (REQ-NFR-004). What a killed writer left under `refs/register/tmp/` goes first, as before.
4. The failure of `index-pack` stays no proof that a pack is damaged, and the command says what Git said (the host keeps Git's words for it: round 6 of M4-4a).

**Corrected the same day** (the modeler of `store`, round 7b, with real Git in temporary stores and the product's arguments; trials `.work/_scratch/model-store/round7b/real/d96k.sh`, `d96i.sh`): one clause of point 1 is untrue for Git 2.56.1, "what the pack has is found before a loose copy, so the damaged copy no longer matters". The second try makes the index every time with both Gits, but afterwards with 2.56.1 the `git gc` that `repair` runs ends with 128 ("unable to add cruft objects") while a loose copy is empty or garbage, and `cat-file --batch` stops at a loose blob that is cut in half although the pack has it whole; so each `repair` ended with status 2. `git prune-packed`, run once the index has its name, cured all 36 cases with both Gits. The program on `dev` shows the same with a damaged copy beside a pack that has its index. So:
5. *`repair` runs `git prune-packed` in the store* after packs have their index and before it reads the store, always and not only after a second try: a `repair` that is killed between the rename and that step would otherwise leave the damaged copy for good. It removes loose copies of what a pack with an index has, which every `git gc` does too.
6. *The second try of point 1 is `repair`'s*, with and without `--nothing-running`; point 1's sentence on every writer is taken back. Another writer leaves a pack that Git refuses, names it and says `repair`: the state needs a killed gc and a damaged object together, and one place for the second try and the step after it is one thing to model and to test.
Whether the step is right without locks beside a writer is the model's to say (round 7b has it as a proposed step); until then it runs when the lock is held or on `--nothing-running`.

**Point 5 is taken back, the same evening** (the same modeler, who had proposed it; trials `pp1.sh`, `pp3.sh`, `pp4.sh` in the same directory, both Gits). `git prune-packed` can delete the last whole copy of an object: (a) the mirror of the audit's case, where the pack's copy is the damaged one and the loose copy is whole: `repair` heals it today, because `git gc` takes the copy that is whole (6 of 6 cases), and after `git prune-packed` `verify` fails in 6 of 6; (b) beside a person's `git gc` with Git 2.34.8, between its listing of the store and its deletion of the old packs, what no ref reaches lies loose and in an old pack; `git prune-packed` removes the loose copies, the gc deletes the pack, and the objects are gone, with `gc.pruneExpire=never` too, and no lock of gitregister keeps a person's gc out. I had taken the proposal within minutes and sent it to the implementer before the model had it, with the reasoning that a `git gc` removes such copies as well; a gc reads what it keeps, and `git prune-packed` does not. D66 says model first, and that holds for a correction made in a hurry most of all. What cures a damaged loose copy after the second try (the modeler's proposal: `repair` runs its `git gc` also when it found an object missing or damaged and looks once more, and repeats a gc that failed with `--prune=never`) is decided when round 7b of the model has it. Point 6 stands.

**Costs.** `repair --nothing-running` beside such a pack reads the whole of what the refs lead to once; it is a person's command and rare. One more `index-pack` when Git refuses. A pack that is truly damaged beside refs that need it stays for good and is named at each `repair`, as with D90: taking it away is a person's decision.

**Not closed.** A pack that is good in part: nothing takes single objects out of it. A damaged object that both the pack and no other place has is lost whatever is done. The store's model has the index as one step that succeeds or does not; the modeler says in round 7b whether the second try needs a step of its own.

**Alternatives.** Reading the content in the walk alone (point 2 without point 1): the good pack of the audit's case would stay and never get its index. `git fsck` of the store: it also reads the code repository, which is the store's alternate.

**Point 8, the same night** (asked by the implementer of round 6; point 7 is kept for what round 7b of the model says about a damaged loose copy). *Beside a pack that Git refused, `repair` names no `update-ref -d`*, with and without `--nothing-running`. A refused pack is no proof of damage (point 4): when only memory was short, the objects that `repair` does not find are in that pack, and a person who deleted the ref as advised would lose what a later `repair` brings back. So while such a pack is in the store, `repair` says which pack Git could not read, what Git said, and that what it does not find may be in it; it calls nothing missing for good. A person who knows that the pack is bad moves it out of the store, and the next `repair` then says what is missing and how to go on: taking a pack away stays a person's decision. This is advice and no step of the store, so the model has nothing to add; round 5's rule for a pack that waits (packet point 5) is the same rule for the other kind of pack.

**Point 7, in the place of point 5** (round 7b of the model `store`, which has it as its text; trials with both Gits in temporary stores, `.work/_scratch/model-store/round7b/real/`). A `git gc` that packs everything puts a damaged copy right by itself: it reads the copy of an object that is whole, loose or packed, writes it into its pack, and deletes the others. (What it leaves out by name is point 9.) Two things kept it from that. Beside a loose file that is no object Git 2.56 ends a `git gc` that drops what is old with 128, whatever object that file has the name of, and a `git gc --prune=now` when no ref reaches that object. And `repair` left its `gc` out when it could not read an object. So:
1. *A loose file is no object* when it is there, the program can read it, and Git, shown the loose files alone, calls its object `missing`. Git is asked with `git cat-file --batch-check` and the names of all loose files, in an object directory that has a link to each `objects/xx` and no `pack`, without the code repository as alternate. Neither the first bytes of the file nor a phrase of Git about its own failure decides it.
2. *Who asks, and when.* `repair`, when the leftovers are gone and the packs have got their indexes, and before it reads the store for its plan or writes into it. A removal that takes objects away (§5.6, and `transcript --fetch` for what it brought and does not keep), right before its `git gc --prune=now`. So does a drain that packs, right before its `git gc`, where it has the lock (point 9 c; D102). Any other writer leaves such a file, unless it is empty (point 10), and `doctor` names it.
3. *What goes:* an empty file; one whose object the store has whole in a pack (read to its end, without the alternate); one whose object no ref of the store and not its `HEAD` needs (`git rev-list --objects --all`; when that ends with an error, only the first two go). *Any other stays and is named:* it is all that is left of an object that a ref needs, and to take it away is a person's decision, as with a pack (D90). A file at which Git stops with 128 instead of saying `missing` (its first bytes name no kind of object) stays and is named too: a stop is no proof, as in point 4. When Git cannot be asked at all, the command ends there with status 2: nothing goes, and nothing is written over such a file.
4. *An object that cannot be read does not keep `repair` from its `gc`.* It leaves the `gc` out only where that cannot help: a ref is damaged, or the object has no loose file that Git takes for it. `repair` reads everything that the refs of the store need, in every run, and calls a session valid only when its transcript was read to its end. It reads before it takes `lock`, so that nobody waits, and remembers only which transcripts it read whole; with the lock it looks once more, reads what is not among them, and only this look decides. After a `gc` that changed the store it looks again, and takes the step for captures and sessions once more when an object could not be read before or after it.
5. *When its `gc` ends with an error, `repair` removes what that left under a temporary name* before it answers, where it has the lock: where the object that has no whole copy is a blob, that is an unfinished pack, nearly as large as the store, one for each try.
6. *The `gc` has one form.* One with `--prune=never` can get through beside such a file but leaves unreachable objects in the store. A removal that waits for its `gc` would wait for ever, and if that one counted, the purge would say "finished" with the whole session in the store.
7. *Without locks* only `repair --nothing-running` lets gitregister itself remove such files, under its own lock file, because they have fixed names. A plain `repair` runs `git gc --prune=never`. Git can still discard a loose file whose object name appears in a pack index (`Store.GcDropsIndexes`). The test with a damaged loose copy and a whole packed transcript checks the bytes of the transcript after the gc. A second file whose name is in no pack stays.
8. *What `repair` advises.* While an object that it cannot read has a loose file, it names that file, to be moved out of the store before the next `repair`. It names the ref to delete and the import only when there is no such file and no pack that Git refused (point 8): with the damaged file in place an import writes nothing (the program on `dev`, 42 cases: after today's advice none can be read, and all can when the file was moved away first).

*Costs.* One question to Git in each `repair` and each removal: 34 ms with 100 loose files, 115 ms with 1,000, 318 ms with 6,700. One walk by name when there is such a file and no pack has its object.

*Not closed.* Two damages at once: a pack has an object whole, its loose file was cut, and the `gc` stops at another object that has no whole copy. Git 2.56 goes on stopping at the cut file, so that capture stays half done; nothing is lost, and point 8 is the way out. An object that nothing reaches, younger than two weeks, with a damaged file that Git still takes for it: `repair` ends with status 2 until it is old; a removal takes it away. A writer that writes an object again whose name a damaged file has (M7-5, item 124).

*Alternatives.* `git prune-packed` (point 5): deletes the whole copy where the packed one is damaged. The `gc` once more with `--prune=never`: above. To remove every file that is no object: no walk, but the last that is left of a needed object goes. Never to remove one that no pack has: no walk either, but a purge then waits for a person beside a file that nothing needs. To ask only after a `gc` that failed: `repair` has written by then, and Git does not write a blob or a tree again whose name such a file has. To move such files aside: a purge would have to clean that place too. `git fsck`: it speaks in phrases, and reads the code repository. To ask the packs without the loose files, and read every object of them: closes the two damages at once as well. (`repair` does read every transcript since, without the lock: 1.4 to 5.3 s for each GB of text.)

**Point 9** (round 7b of the model `store`; trials `pp26.py` to `pp39.py` in the same directory). What point 5 says of a `git gc`, that it "reads what it keeps", is not so in two cases. It leaves out by name what a pack with a `.keep` has. And `git gc --auto`, when too many loose objects make it run, leaves out what any pack has. At its end it deletes each loose file whose object some pack has. Where the copy in the pack is the damaged one, that was the last whole copy: a drain of the program deleted it in 14 of 14 cases with each Git, and `repair` beside a `.keep` in 14 of 14. So (a) every `git gc` that gitregister starts has `repack.packKeptObjects=true` on its command line, (b) a drain packs everything, as `repair` does, and sees for itself whether that is due, by Git's own measures (D30) (since D102 by how much more it weighs than at the last packing), and (c) right before that it removes the files that are no object, as a removal does (point 7), or Git 2.56 would stop at them each time. *Cost:* up to about two seconds more under the lock, in the background, each time that about 6,700 loose objects have come together (stores of up to 435 MB, on a Mac). *Alternative:* `git gc --auto` as long as `git count-objects -v` says `prune-packable: 0`. It is cheaper in a large store, and a second form of the `gc` to keep right.

**Decided 2026-12-28** (on the report of round 7b, `docs/plan/reports/MODEL-store.md`; the model `store` has point 7 as its text, and the three new promises `OneRepairIsEnough`, `TheLastTraceStays` and `RepairLeavesNothingUnfinished` hold it). *Point 7 is taken whole* and is built as point 10 of packet `M4-4a`. *Point 9 is taken with its three parts.* Part (a) is one argument and goes with point 10 of `M4-4a`: with it the `gc` of `repair` and of a removal is the one that the model has. Parts (b) and (c), and point 10 below, were measured in variants of the model and with real Git and are not its gated text yet, so round 7c of the model comes first and packet `M3-23` builds them after it (D66). Until then a drain of the program can delete the last whole copy of an object where the copy in a pack is the damaged one: this is in the product since D30, and the model had hidden it, because its `gc` packed everything. *Point 6 stays as it is:* a removal gets no second try at an index; a purge whose `gc` was killed between a pack and its index beside a damaged copy needs one `repair`, and its message says so. *D94 point 6 gets the two clauses of the round* (step 5 asks the store; every `.keep` file goes first). The promise `GcPidIsLeftToGit` stays in the gate, and `drain/Announce.tla` has D94 as its text. Both cures that were proposed before the model had them fail in it: `git prune-packed` after 4 states, a second `gc` with `--prune=never` after 17, 22 and 65.

**Point 10** (round 7b, its decision 4; a variant of the model, 434,486 states; trial `pp21.py`). *Whoever holds the lock removes the empty files under `objects/xx/` before it writes.* No Git writes a blob or a tree again whose name a loose file has, so a capture that is written over an empty file is called written, its event goes, and the ref cannot be read; `repair` does it too for an event that waits, because its drain comes before the question of point 7. With Git 2.34.8, which does not know `core.fsync`, a power cut can leave such a file while the event still waits. The look for leftovers lists these directories already, and the step needs no Git. A file that was cut and is not empty is not covered: only the question of point 7 finds it, at 30 ms and more for each write, so it waits for `repair` (M7-5, item 124). And two more keys in the store's own `config`, beside the two of D72: `repack.packKeptObjects=true` and `gc.bigPackThreshold=0`, so that a `git gc` that a person types in the store reads what it keeps as well (a person's own `gc.bigPackThreshold` leaves a pack out by name as a `.keep` does; trials `pp32.py`, `pp39.py`). Packet `M2-9` writes them, after round 7c. (With the two that D102 adds: `gc.auto=0` and `maintenance.strategy=gc`.)

## D97. What `export` never leaves out, and what it always does (2026-12-27)

**Context.** The audit of M5-8 (`docs/plan/reviews/M5-8-audit.md`) showed three places where a record of `export` said less or more than the specification allows, each reproduced with real Git.

1. **Binary is decided by the content alone.** A text file with the attribute `-diff` or `binary` vanished from its commit's record without a word, because Git applies the attributes of the worktree of today to a commit of any age; `why` of the same line said `exact`. A record with `files` empty says that the commit adds no line, which was false. Now: a file is left out as binary only when Git would call it so from the content of the two sides (a NUL byte in the first 8,000 bytes). No attribute, wherever it is set (a committed or uncommitted `.gitattributes`, `info/attributes`, `core.attributesFile`, a driver with `binary`), and no setting or environment variable of the user's (`GIT_DIFF_OPTS` among them) changes a record. How Git is asked is the implementer's choice and is shown with Git 2.34.8 and 2.56.
2. **`patchNotRead` is true only for what was asked, or says that it was not.** The limit of 200 failures counted over the whole run, and one unreadable commit costs about eight of them, so 50 unreadable commits among 2,000 gave 869 records that said "could not be read". Now the failures count in a row, a success starts the count again, and the note on standard error tells the commits that Git could not give from those that it was not asked for any more. `stats` reads through the same function and gets the same rule. A commit without parents counts as the end of a shallow clone's history only when the clone's own list of such commits names it; a true root is compared with nothing.
3. **A session that this clone marked `private` is not exported.** `private` "keeps everything about one session (its links and its transcript) from ever being shared" (REQ-PRIV-004). An Agent Trace record is made to be given to others, and it named such a session by key and ID in three places. Now `export` leaves it out as if the clone did not have it, with each session that it started (a sub-session goes with its root, as in ARCHITECTURE §5.5): its links do not count, its lines are `unknown`, a commit with no other link gets no record. The command says on standard error how many sessions it left out and names none; `allow` brings one back. `stats`, `why`, `show` and `log` are for the person at this clone and are unchanged.

**What it costs.** A person cannot export the whole of their own clone while a session is marked private: there is no flag for it, and none is added without a requirement. A commit whose only session is private looks, in the output, like a commit that no agent worked on: that is the purpose. A session that is held back by default (mixed scope, commits that are not pushed) is exported: holding back by default guards a transcript that may hold other work, and a record holds no transcript. Asking Git a second time for files that it called binary costs a read of their first bytes.

**Alternatives.** Following Git's attributes and saying so in the record: a record would then depend on files that are not in the commit, and differ between two clones of the same history. A warning in place of leaving a private session out: the person who pipes the output into a file has given the name away before reading the warning. Counting failures that halving spends apart from the others: more to get wrong for the same effect.

**Not closed.** Why the memory of `export` grows with the range when the register is over its size limit, and its 26 ms for a linked commit (M7-5 item 117). A session that was scrubbed was never exported in a trial.

## D98. A complex change is worked on again by a fresh agent, in the place of a review agent (2026-12-28)

**Decision (the owner's, 2026-12-28).** In the owner's words: "If a change is complex, prefer to run more than one pass on the change using agents with a fresh context instead of having a review agent. Ie agent 1 claims to be done - you run a fresh agent from that checkpoint to further improve, fix bugs… (max 3 changes). Simple changes likely just need proof of correctness and scope alignment. Complex arch decisions benefit from TLA+ specs ahead of implementation so the right architecture decisions are made". Read as: at most three passes on one change, the first implementation counted. The checkpoint is a commit; the fresh agent gets the packet and the code, not the claims of the one before. D66 (the model before the protocol) stays as it is.

**Why.** An audit names a fault and sends it back to the context that made it; the packets of M4 and M5 took up to six rounds that way. A fresh agent that may write corrects what it finds.

**What it costs.** Nobody who only reads looks at the last pass. The gate, the property tests that carry the model's promises, the trial by hand and the architect's own reading of the diff are what is left there. The closing review of a milestone by a second model (ROADMAP) is not changed by this.

## D99. A key is asked without the lock, in a directory of the run's own (2026-12-28) — refines D47 point 2

**Decision.** ARCHITECTURE §5.5 "Signing", by the rules that the model `Signing` found (packet M4-3, "After the model of signing"). The user's Git signs without `lock`, with its own copies of the tree and the parent, and gitregister brings the commit into the store itself, with `lock`. Rules 3 and 11, about the automatic sync, come with M4-5b.

**Why.** A key can wait for a person as long as it likes. With `lock` held, every other command of the clone is refused meanwhile. Without `lock` and in the store, a writer that takes leftovers away can take the file that Git is about to name. Git then ends as it does when the key says no, and no program can tell the two apart (23 of 300 signings under a sweep in a tight loop with Git 2.56.1, 17 of 300 with 2.34.8). D31 ("whoever writes to the store holds its lock") stays without an exception.

**Alternatives**, each with the promise that fails and the number of states in the trace:

| | Design | What fails |
|---|---|---|
| A | with the lock in hand | every other command is refused as long as the key waits (4); another run waits for ever (8) |
| B | without the lock, into the store | `unsigned` is remembered for a sweep (9); a purge finds something in the store and denies that it is finished (9) |
| B and one rule more | a failure is not the key's when somebody swept meanwhile | a real No after any drain is asked again (7); the purge stays denied (9) |
| C with the store as alternate | the run's own directory, Git finds tree and parent in the store | the tree was gone when Git started, and another sync makes it again before the run asks: `unsigned` is remembered (9) |
| **C with its own copies** | **as decided** | **nothing** |

Another last look (whether all that the commit adds may still go, and not whether the ledger is the same) would cost fewer signatures when a drain adds something meanwhile. It changes the look before every push, and was left.

**What it costs.** Five commands of Git more for each signed commit (20 to 35 ms in two trials), none when nothing is signed. A signature is lost when the lock stays busy after it.

## D100. Small decisions from the hardening list (2026-12-28)

From the sorted list of `M7-5` (`docs/plan/reports/M7-5-hardening.md`).

1. *Item 49.* `show` prints one row for a session of a commit, with the decision that counts; `--all` prints every record. JSON keeps all.
2. *Item 50.* At least 8 characters of the agent's own session ID name a session too, when exactly one session fits among those that the key or the digits could mean; when several fit, the refusal lists their keys (REQ-QUERY-010). The person has that ID in front of them; today they are told that nothing is recorded.
3. *Item 51.* A command that a person typed says once on standard error, after one second, that it waits for another gitregister command. Never `hook` or `drain`, never on standard output.
4. *Item 65.* `register.<remote>.forge` says the forge of one remote. `register.forge` holds only while the remotes of the clone name one host that is not public; with more than one it is refused and the message names the new key. Before, a token could go to a host that the person did not mean (REQ-FORGE-005).
5. *Item 66* is not built: one question more for each request, for a case in which `resolve` already offers the right candidate.
6. *Item 74.* The readings that the tests of `M5-6` took are the specification.
7. *Item 24.* One time limit for the lookups of Antigravity's hook, as a packet of its own after `M4-3`.

**What it costs.** Point 4 refuses a setting that worked by chance in a clone with two such hosts. Point 2 makes two kinds of names for one thing; a key is still what the program prints.

## D101. gitregister deletes no ref that it did not make, and says how a person does (2026-12-28) — takes back a part of D35, refines D94, step 5, and D96, points 3 and 8

**Context.** `repair --nothing-running` deletes two kinds of refs that this version did not make: those under `refs/register/tmp/` with a name that it gives to none (D35), and those that keep Git from writing a ref of the register (packet M2-6; no document said so). It prints how many, and no name and no ID. The audit of M4-4a, round 6b, showed a loss (finding 2): only such a ref leads into a pack that Git refused because memory was short. The first run keeps the pack and deletes the ref, the second finds that nothing needs the pack and removes it. The model `store` (round 7c, part 1) has it in 10 states, and a second way that needs no refused pack: the pack has its index, the ref goes, and the `git gc` of the same run drops what it led to when that is older than two weeks (13 states). Without locks that `gc` drops it at once, and with locks the next purge does, whatever its age. D96, point 3, says that a ref of the store is somebody's work whoever made it. To delete it together with all that it leads to is against that.

**Decision.** 1. *gitregister deletes no ref that it did not make*, with the word of a person either. A person deletes it, with a command of Git that `repair` prints. 2. *`repair` names each ref that is a disorder,* in every run that gets the lock, with and without `--nothing-running`, and whatever ended the run: one that is in the way of a ref of the register or of a copy of a remote's ref, and one that Git cannot walk, because it holds no object ID or leads to an object that cannot be read, `HEAD` and those copies included. Beside the second kind every `git gc` stops: nothing is packed and no purge ends. The answer is "something remains", status 2. Strange temporary refs that are neither are counted. 3. *The command has the ID and the quotes:* `git --git-dir='<store>' update-ref --no-deref -d '<ref>' <id>`. With the ID that `repair` read Git refuses it when the ref has moved since. `repair` says that what only this ref leads to goes with the next packing, and how to keep it (`git bundle create`). It says the same of what it cannot read, missing or damaged, because that can come back: a pack or a file that was moved out of the store is copied back first. For a ref that holds no ID, or has a name that Git does not take, it names the file, to be moved out and kept, and says that nobody knows what it led to; one that stands in `packed-refs` goes with the same command without an ID, which both Gits take. 4. *What can still have it whole comes before the command.* When everything that the ref leads to can be read, nothing does. Otherwise there is no command while a pack has no index, whatever the reason, while Git cannot read an index, or while an object that the ref leads to has a damaged file. `repair` says what to do about these, as in D96, points 7.8 and 8. The person moves out what this run names by its path, and nothing else, before anything else runs in the store, and keeps it. (A pack is named after its content. The path of an older run can be that of a pack that an unseen `git gc` is making.) A copy that is damaged in a pack is nothing to wait for, because only a backup of that pack puts it right: `repair` says so and gives the command. Whether the pack is damaged or its index, `git index-pack --verify` says beside nothing: it compares the index with the one that belongs to the pack, byte for byte, and writes nothing. `git show-index` takes some damaged indexes for good ones, and from a wrong place Git often reads another object. When Git ends for another reason (memory, for one), that is not known, and counts as an index that Git cannot read. 5. *Step 5 of `repair --nothing-running` without locks* counts what no ref of the store leads to, and not what no ref of gitregister reaches, unless a purge or a scrub is open here. Otherwise it would end with status 2 beside each ref of somebody else, for ever, and run a `gc` each time. 6. *A purge reaches nothing that a person has moved out of the store.* Whoever puts a pack back after a purge runs that purge again, which does all of the removal once more. `repair` says so when it names the pack.

**Alternatives** (each run as a change of the model). *(A) No such ref goes while a refused pack stays*, and *(B) none goes that leads into a pack without an index*: both close the first way and not the second (24 of 44 worlds fail). *(C) They go, and the pack is remembered*: the same 24, and it needs a new file and a format. *(E) With the person's word a ref in the way gets another name in one transaction, so that the objects stay*: it holds, and works with both Gits where the commit can be read. But it needs a place for such refs, which is a format and wants a requirement; it takes a newer version's ref from where that version looks for it; and a purge of what it leads to stays open until a person deletes the ref all the same. *(F) One goes when a ref of gitregister leads to all that it leads to*: that session can be purged later, and then somebody's ref no longer keeps what it kept (4 of the 44). *To print the name and the ID and then delete it*: the person reads it when the ref is gone, and what it led to can go in the same run. *No command either while the only copy is damaged in a pack*: a person without a backup has no way on, and no purge ends. *For point 6, that `repair` takes away what nothing reaches when it has given a pack its index after a purge*: that `gc` can be killed, and the next `repair` knows nothing of it.

**What it costs.** One command that a person types, for each such ref. Until then a ref in the way keeps the captures of the sessions that it blocks waiting, and one in the way of the ledger all of them. Strange refs of a newer version stay until that version removes them.

**Not closed.** A person who deletes the ref without reading loses what it led to. `repair` says so before. And without locks nobody can see the `git gc` of a killed `repair`: an older Git deletes a pack that is put back beside it. No ref leads into the pack then, else that `gc` would have stopped, and whoever copied the pack back still has it.

## D103: who follows a push whose own sync stepped back (2026-12-28)

The model `AutoSync` (packet M4-5b) showed that both ways of rule 11 of D99 lose a push: leaving the marker for the next automatic sync, and asking once more for a newer marker. Chosen: **rounds**. A run that finished with a remote clears its markers, reads the markers of that remote again, and begins another round there while there is a push that is over and that it did not know of. It costs one reading of the markers at the end of a run. The alternative, that nobody steps back and the second sync waits for the first one's answer with the same reading at the end, holds too and keeps one process for each push for as long as the key waits.

With it: the markers are read before the drain, and a run whose drain did not end clears none; a failure is removed only by the success that disproves it, and nothing is written over a No (FORMATS §6); what a later drain records about a pushed commit goes with the next push; a No to an older question stays (rule 6 of D99); a marker older than one day counts as over (not modelled); a process stops waiting for its Git after the ten minutes of the packet; a further round leaves only a line in `log`. The rules are numbered in `docs/plan/reports/MODEL-auto-sync.md`.

## D102. One form of `git gc` for all, and a drain packs when the store weighs enough more than at the last packing (2026-12-28) — takes the place of the measures of D30, and builds D96, points 9 and 10

**Context.** A drain packs with `git gc --auto`. D96, point 9, found that this form goes by names and can delete the last whole copy of an object, and left open by what a drain then sees that packing is due. "Git's own measures" are a number of objects and a number of packs. They say nothing about size, and each capture of a session that grows stores a whole new copy: 13 captures of 30 MiB left 190 MB (M7-1, finding 9), and an agent's Stop hook captures after every answer. Against packing by size stands the time: to pack everything takes 5 to 6 seconds for each GiB of packs, and the lock is held for it.

**Decision** (round 7c, part 2, of the model `store`, in three passes; the rule is the text of `Store.tla` and of the new `Due.tla`).
1. *One form.* Every `git gc` of gitregister packs everything and has `repack.packKeptObjects=true` on its command line. A drain never uses `--auto`.
2. *When a drain is due.* It asks when it has written, nothing is left to do and no command waits for the lock. The store is due when it weighs more than a note says, by more than 100 MiB and by more than a quarter of the note. The weight is one number: the KiB of loose objects and packs, and 12 more for each loose object and 2,048 more for each pack. `git count-objects -v` has all of it. So 6,400 of the smallest objects, or 50 small packs, weigh 100 MiB, which is about where Git's own maintenance begins. That question takes the place of the `git gc --auto` that a drain runs today, so a drain that is not due starts no more Git than now.
3. *The note* is `state/packed`: what the store weighed when a drain last packed it. A drain that is due writes it before anything else that belongs to packing, and again when that has ended, well or not. When it cannot be written before, nothing is packed. So a `gc` that fails, that is killed, or that leaves much as it was is tried again when as much has come once more, and not after the next answer.
4. *A drain that is not due* writes the note only when the store weighs less than it says. `repair`, a removal or a person can make the store smaller, and none of them writes the note. Without this, what comes after them would not count until the store is as heavy as before.
5. *A note that is not there counts as 0, and so does one that cannot be read,* because it is damaged or of a newer version. It is replaced like any other. For a newer version that is an exception to the rule of FORMATS §6. A drain that left such a note alone would never pack where only the older version is at work, or after every answer if it packed without a note. All that is lost is a number, and it costs one packing.
6. *What goes first.* Whoever holds the lock removes empty files under `objects/xx/` before it writes, and all leftovers before every `git fetch` into the store (D96, point 10). A drain that packs removes the files that are no object right before its `gc` (D96, point 9 c).
7. *Six keys in the store's own `config`:* the two of D72, the two of D96, point 10, and `gc.auto=0` and `maintenance.strategy=gc`.
8. *A command waits for a packing as it waits for anybody,* 10 seconds.

**Numbers** (synthetic sessions, real Git). In 100 captures of a session that grows from 30 to 45 MiB a drain packs 23 times with Git 2.56, for 2.5 to 5.3 s each, and the store weighs 180 MiB at the most. In a store that has 1 GiB of packs already it packs 5 times in 60 captures, for 10.5 to 13.4 s each; without the quarter it packed 13 times there, and took 1.6 times as long in all. With Git 2.34 it packs 10 times in 100 captures, for 1.5 to 3.2 s. So with Git 2.56 packing costs about 4 s for each 100 MiB that come, however large the store is.

**What it costs.** The time under the lock, in the background. From about 900 MiB of packs on, one packing takes longer than the 10 seconds for which a command waits. A command that a person types in its first seconds then says "another gitregister command is running; try again". Nothing was written, and running it again is safe. With 1.4 GiB of packs that is about 6 seconds for each 360 MiB that come (computed). An automatic sync that meets one leaves its marker; `status` shows it, and the next push or `sync` does its work. One file more in `state/`. One capture can weigh more than 100 MiB by itself: that of a session with more than that in pictures, which Git 2.56 stores as large as they are. Beside such a session a drain packs after each answer. A store may have 100 MiB, or a quarter of its weight, that is not packed yet. Git 2.34 keeps what no ref reaches as loose objects for two weeks, so there a growing session still leaves about 2 GB, whatever a drain does. The first drain after the update has no note, so it packs once every store that is over the limit, and that can take long (47 s for 1.5 GB of loose objects on a busy machine).

**Alternatives.** *Everything that the store has, or all its loose objects, above a limit:* due again right after each packing with Git 2.34 (94 packings in 100 captures), and with any Git when each `gc` stops at some damage. *The time of a file in place of the note* (the first pass: that of the store's `config`; what is later has come): needs a rule for times that are later than now, and with each such rule some clock keeps the store from being packed, or has it packed at every drain. Also others write that file. *A note after success only:* holds as long as nothing goes wrong, and packs at every drain beside damage. *Three numbers in the note, each with a limit of its own* (the second pass): holds too, but it is three comparisons where one does the same. *No second note:* what comes between a packing and the next drain does not count. *A second note only when the store is lighter:* a `gc` of Git 2.34 takes out of the packs what no ref reaches, and the store is heavier after it. A store that Git 2.56 and 2.34 pack in turn was packed 15 times in place of 9. *Nothing is packed beside a note of a newer version:* point 5. *A command waits longer while a `git gc` is at work* (the second pass: up to a minute, as long as the store has a `gc.pid`): no requirement asks for it, and the sign is not true. Git leaves that file when its `gc` is killed, until the next one, and by the note the next one comes only when as much has come again. Until then every busy lock would look like a packing. It would need a sign of its own, a lock of the operating system as `lock.wait` is one, and a round of the model. *A tenth in place of the quarter:* one packing is shorter, but there are more of them. Above 1 GiB of packs that costs 7 to 8 s for each 100 MiB that come in place of 4 to 5, and above 1.8 GiB commands even meet the lock for longer than with the quarter (both computed from measured times). *A drain that ends its own `gc` when a command waits:* loses nothing. But the work is lost each time, `std` cannot end the children of `git gc`, which have the lock, and a busy store would never be packed. *A `gc` of the drain without the lock, like that of a person:* loses nothing, but may drop nothing that is old, and every writer beside it makes it fail. *A drain that packs only what is loose, by name, and then deletes just those files:* loses nothing, takes about 3 s for 110 MiB whatever the store has, and makes the long packings about seven times rarer. It is the way to go if stores of more than a GiB are common. But it is a second form, gitregister would delete whole objects itself, and everything has to be packed at times all the same. *`git gc --auto` as long as `git count-objects -v` says `prune-packable: 0`:* loses nothing. It packs only what a ref reaches, so ten captures of 30 MiB left 200 of 223 MiB loose, and it would be a second form to keep right. *`git repack --geometric`:* goes by names (D96, point 9). *Only the KiB:* each `sync` that fetches leaves a small pack, and Git looks in all of them for an object that is not there (5,120 such objects: 51 ms with 1 pack, 4,045 ms with 800).

**Not closed.** Commands that a person types and that go by names whatever `config` says (§5.1). One packing too early after a `gc` that made the store heavier and that no drain saw to its end (one of Git 2.34 that somebody else ran, or one that was killed when its new pack was there), and one after the note was lost or a power cut brought an older one back. A register where only commands write, or a `state/` in which nobody can: no drain packs then, and `repair` does. A file system that says of no file how many blocks it has: there the size of loose objects does not count, and their number does.

## D104. Keep the evidence of a session until its state is safe (2026-12-29)

Refines D33, D42, D73, D82 and D88. This is the decision called D102 on the
drain branch, before the packing decision took that number. The cases and
counterexamples are in [rounds 6 and 6b](../plan/reports/MODEL-drain.md)
and [M3-21](../plan/reports/M3-21-drain-order-and-news.md).

1. Fold the session events that are still waiting each round. A turn can
   carry the folded state until it gives up its lock. It must retry the write
   and discard that memory when another writer can take over. Keeping it across
   turns can undo a purge or another writer's change.
2. When a session's state file cannot be written, its event stays in the
   queue without spending a try, even if capture also failed. Counting three
   failures would throw away the only record of the session. A reader says
   that work remains. Log one failure per session per drain.
3. Only the first such wait of each event counts as progress. Other events
   can finish while the write remains impossible.
4. A missing sub-session file affects a commit if the sub-session's own
   event still needs it. The parent's event alone does not fail for it.
5. An event can ask for capture again for as long as it stays in the queue,
   including after a pause ends within one turn.
6. A search for one marker can find the session of a second commit. Use
   every discovery for every commit of the round in the same worktree.
   Wait for an unreadable file as for an open session, at most one day.
   Keep enough room for a search in the first commit's worktree.
7. Without a previous state file the naming commit may be the only way to
   find the session again. Keep it out of the decided list while its state
   cannot be written.
8. A rewrite waiting for that commit must stay as well. Otherwise an amend
   can remove the last route to that evidence.
9. When the search locations cannot be inspected, retry the naming commit
   and unnamed commits of that worktree in this round. Deciding the latter
   in ignorance permanently loses links. Three failed attempts can set these
   events aside, where `repair` can recover them.

A failed state write and an unreadable existing state are different failures.
For the second the rule in §5.2 can still delay unrelated commits. A discovery
cannot change a decision that already left the queue, for example if the file
appears later or the only marker is held by a rebase. The model report records
the bounds of these guarantees and the rejected alternatives.

## D105. Keep the real origins of a squash through a restart (2026-12-29)

A hook records the final rebase pairs before Git removes its rebase
directory. A drain can see the earlier temporary commit and amend, then
find the worktree free. Writing that partial answer would give the
temporary commit a permanent place among the origins. A later union
cannot take it out.

Use the second look and the settlement order in §5.4. The second look
alone failed in the model when a clock change put the rebase file first
and the drain stopped just after deleting it. Sorting the whole queue by
event time gives the same failure. Waiting for an unchanged queue across
all worktrees would let unrelated activity delay the answer indefinitely.

The cost is one more directory listing for a batch with rewrites. The
model in `verification/models/drain/Squash.tla` checks that no temporary
origin is recorded. Its progress claim assumes Git eventually finishes,
drains recur and file removal eventually works.

## D106. Evidence for a child ending and work in another worktree (2026-12-29)

A sub-agent can finish while the parent continues. Turning the parent's
Stop into the child's unconditional End could recreate state after a purge
or give the child the parent's directory. Keep the Stop and make the extra
notice conditional (§5.1). A new event type lets an older drain leave the
notice alone. The later of a child's activity and its known parent's End
settles whether it is still active.

A session in one worktree can edit files in another. Use only the direct
paths in its redacted facts to add candidates for the ordinary link
decision (§5.2). Guessing from a common repository would admit every
session to every worktree. Recording those extra paths as hook directories
would change the scope of capture. The bounds on extra work can cost a
link when many sessions are active. See `SessionEvidence.tla` and
`docs/plan/reports/M7-5-106-107.md`.

## D107. Publish all of a repository's workspaces together (2026-12-29)

One Antigravity hook can name several directories in one repository. A
drain running between two event writes could read and store a transcript
before it learned of the directory that excludes it. Writing files under
consecutive names still has that window. An age limit on a partially seen
group could expose exactly the same data after a crash.

Use one bounded event per common Git directory. The first workspace is
`cwd` and the remaining ones are `also` (FORMATS §6). Sort them to
give a group one encoding. The single-directory spelling stays v1.
An older drain leaves a v2 event for a version that understands it.

At most eight items get a lookup. A further distinct absolute path might
belong to a repository already seen, so do not record this call at all.
An oversized group cannot be split. Other repositories with complete
groups can still record theirs. The guarantee concerns one hook call.
It cannot undo an earlier independent capture. See `Workspaces.tla`.

## D108. Revisit a waiting commit when a silent transcript changes (2026-12-29)

A session can have only a start, with no later event. Even the marker
of its commit can name only the agent. Another drain cannot discover
growth from the queue alone. An unchanged transcript, however, should
not make each query repeat Git work until the day ends.

With the lock, remember up to 64 observations in `state/tried`. One
connects a waiting decision to the state and file metadata of a silent
candidate it actually considered. A changed observation makes this
decision due again. The next decision still has to establish the link
from the usual evidence. Reading candidate transcripts for every query
would defeat the idle-drain bound. Watching every known session would
also open paths unrelated to the waiting commit.

An observation adds no raw path, native session key or transcript
content to `tried`. A state change makes the old observation useless.
A missing or unsupported observation leaves the marker and time rules
in place. A locked removal drops affected observations and decisions.
Without locks there is no safe extra rewrite of other events' counts.
An older digest can remain until the next ordinary rewrite and cannot
establish evidence or revive a session. Size and modification time can
both remain equal after an edit. This is a retry hint, with the normal
event and time fallbacks. See `Watching.tla` and FORMATS §6.

## D109. An unchanged rebase pair can name a real source (2026-12-29)

In the M7-5 drain trial, seed 45264, Git reported B1 → B1 in one event
and B1 → A0 in an amend. B1 itself was gone. The first event proved
that B1 was a real rebase source. A continuous drain remembered it. A
new turn after deleting the first event instead followed a path through
the cycle to A2. The same sessions reached the destination with different
origins.

Keep the event that proves the source while the amend needs it. An
identity pair supplies no link to copy. Treating it as a new edge would
also make the commit depend on itself. Saving another copy in memory
would still lose the evidence on process death. The existing queue
already has the proof and D105 gives the order in which to retire it.
Apply that order to a move to `events/failed/` as well. A failed file
operation can leave more work to do, so the next drain must be able
to make the same decision again.

The companion to `Squash`, `RealSource`, checks the live queue through
an interrupted retirement and a complete replay. It makes no claim of
atomicity for moving or restoring several failed files.

A second trial filled the 10,000-pair round after two failed writes.
The rebase also contained a pair that needed a write. Its last try
could move the proof to `failed/` before the amend had a place.
`SourceBatches` checks both orders. Defer the connected work before
spending a try. A waiting event frees its place on the next look. It
does not force an unrelated event to wait for the whole queue to fit.

## D110. An automatic sync needs evidence of a code update (2026-12-30)

REQ-SYNC-008 covers records that were ready to send before a push.
Suppose a developer pushes code with `--no-verify` and leaves a link
and a transcript in the local store. The next push is a dry run. Git
exits and the remote still advertises the first commit. Waiting for
Git and asking only which commits are reachable would publish both
records. A refusal by the server has the same effect.

Keep the D103 reminders and add evidence of the proposed changes.
The hook sees Git's old and proposed object IDs. It records digests
of changed branches and tags, with the identity of the code remote,
the endpoint, the full destination ref and the new object ID. The
background worker looks for one of those exact updates after the wait.
An unrelated ref at the right commit, an unchanged ref and another
endpoint cannot start the sync. The hook does no network work.

An initial run needs a match from this invocation. A further round
under D103 needs a match from the newly ended pushes, even when the
first round was a manual sync. An older matching marker cannot turn a
failed attempt into permission to send. An ordinary foreground sync
still follows the user's instruction. The other rules on consent,
signing, reachability and what is private remain in force.

Git supplies neither a post-push hook nor an exit status to this
worker. A simultaneous push of exactly the same change to the same
endpoint is indistinguishable and counts as an actual update. If a
ref moves again before the worker looks, it can miss a real push.
With no positive evidence the worker leaves a reminder for a later
sync. This can happen with old hooks, divergent fetch and push URLs,
a deletion-only push, an oversized proposal or a network failure.
Parsing process command lines would expose private arguments and
would still miss refusals by the server.

The `PushWitness` model covers admission. `AutoSync` continues to
cover marker handling, retries and signing when a run is admitted.

## D111. Keep the compressed pack of a large import (31 December 2026)

An import of a growing 30 MiB transcript spent almost a second of
CPU time in Git alone. Even a large transcript can arrive with only
a few other objects. Git then compressed the stream into a temporary
pack, took that pack apart and compressed the objects again. The
[measurements](../plan/reports/M7-7-capture-speed.md) cover both Git
versions, code, generated prose and a poorly compressible input.

Use the complete stream length available before starting Git. At
16 MiB and above, set `fastimport.unpackLimit=0` and use pack
compression level 4 for this invocation only. Below that size keep
the existing command. The threshold limits the extra packs to large
writes. A retained pack already has a 2 MiB charge in D102, in
addition to its actual bytes. Level 1 retained too much space after
`gc`. Level 4 cost up to 6.2% on the measured inputs and saved CPU
time on both Gits.

The [write sequence](ARCHITECTURE.md) and D102 stay the same. A
large plan can already leave a pack, regardless of the number of
bytes in its largest object. The change selects that existing Git
representation for a second class of input. There is no new
transaction, state file, ref, cleanup step or retry rule. A capture
still goes through redaction before any object is written.

## D112. Remember a session when cleaning up an abandoned draft (31 December 2026)

A writer can stop after creating its temporary session ref and before
the first ref transaction. That draft can be the clone’s only evidence
of the session. D102 point 6 removes leftovers before a fetch. D70
then sees an empty clone and accepts a tombstone without requesting
object removal. In a local trial on both Git versions, two fetches and
a sync all succeeded. The session was shown as purged. Its bytes were
still in the object store. An unrelated write before the fetch could
cause the same loss of evidence.

**Decision.** Keep both the cleanup and the empty-clone rule. Before
discarding an abandoned session draft, put an empty file at
`state/drafts/<session id>`. Use the synced atomic write even in a
drain. If the write fails, leave the draft ref for the next attempt.
This also applies when giving up a failed local write. A successful
ref transaction already has the session ref or ledger evidence.
A temporary ledger ref and a ref that belongs to somebody else give
no session ID. The rules for which refs may be removed are unchanged.

A receiving clone lists refs before checking the marker. With no
lock, another writer may create the marker and remove the ref between
those reads. In that order at least one will be seen. Either is reason
to record the removal locally before the first ledger moves. Only
after checking the objects, and before clearing `here`, remove the
marker for that session. D94 still requires `repair --nothing-running`
to finish without locks.

**Cost and alternatives.** There can be one empty file per session
with an abandoned draft, even after ordinary Git collection. Regular
captures do not write it. It can cause one conservative cleanup if a
tombstone arrives. Holding the ID in memory would lose it on a crash.
Deferring cleanup just during fetch would still lose it on an earlier
write. Checking for any unreachable object would also count a ledger
just fetched and still without a ref. Neither a transcript nor a
sharing decision can be recovered from the marker.

## D113. Give agents a read-only MCP interface to the current repository

**Decision.** Adopted 4/4 by the Aztec Decision Circle (protocol, transport, register queries and formal modelling). No dissent. The owner requested MCP on stdio and HTTP. An agent can find the sessions that led to a commit and, with launch-time consent, recover intent from the recorded conversation (PRODUCT §2). The server has no way to record, execute Git commands supplied by a client, or change sharing settings. It uses the existing ledger, machine, transcript adapters and HTTP machinery. See ARCHITECTURE §5.13.

**Evidence and tradeoffs.** The [July 2026 revision](https://modelcontextprotocol.io/specification/2026-07-28/changelog) puts negotiation on each request. Adding a session table or the old initialization handshake would add a second protocol. The viewer admits some requests without a bearer and can show private text. Reuse its framing and checks, keep the routes separate. Wrapping the CLI would drain queued work, and even a summary can include the first prompt. Instead return a small projection of eligible sessions. This costs a whole ledger read to apply inherited sharing decisions correctly. Refuse when the complete ledger cannot be understood. A launcher may enable transcript excerpts. An argument supplied by a client cannot grant that permission. Redacted text can still be sensitive and a client may forward it.

**Checks.** Exercise the same wire examples on both transports, including refused requests after successes. Cancel queued and running requests, change the ledger and marks during reads, and try a private ID directly. Run the MCP models in the fast gate and compare their actions with the generated tests. The last observation before release cannot prevent a change after it, nor detect a change reverted between observations.

**Integration.** The circle also voted 4/4 to keep the supplied checkout as the base and check compatibility separately with `2c58b3e`. That revision carries 124 further commits, including a separate packaging change, and already uses decision numbers through D112. Renaming this decision to D113 leaves the protocol and its models unchanged.

## D114. Ship the agent's guide with the command that it describes

**Aztec Decision Circle, V1, adopted 5/5.** The agent workflow, CLI and packaging, filesystem, modelling and integration members all supported it. No dissent. The viewer's D113 landed on the remote branch during this work.

PRODUCT §2 asks an agent to recover intent before changing code. That job needs local evidence and careful handling of earlier prompts. Diagnosing capture has a different trigger and can lead to changing hooks for every repository. Ship two independent [Agent Skills](https://agentskills.io/specification), each a single file. The default is history. The project's contributor skills describe building gitregister and stay separate.

- **One source per skill.** Compile the Markdown into the binary from under `crates/cli`, already in the flake's source set. Load and install use exactly those bytes. An agent with just the executable can load them offline, even if the user edited an installed copy. A runtime directory would couple the command to an installation layout.
- **One destination per invocation.** Use the personal locations documented by [Codex](https://learn.chatgpt.com/docs/build-skills) and [Claude Code](https://code.claude.com/docs/en/skills), including [Claude's configuration override](https://code.claude.com/docs/en/env-vars). Project installs conflict with REQ-STORE-004. Other agents can read standard output. Selecting one file avoids partial batch success. Keep skill installation separate from capture and from removing a repository's hooks.
- **Create once.** An edit and an old release can both differ from the current bundle. Keep either and tell the user how to compare. Writing directly exposes half a guide. Renaming over a checked path can destroy a concurrent winner. Even the store's usual temporary name can belong to somebody else here. Stage under a fresh exclusive name and link into place once (§5.9).

Check the publication and loading rules in `verification/models/skills/Skills.tla` before implementation. Reproduce the two competing writers, existing files, bad paths and the byte comparison with real files and both command spellings (M5-12).

**Worktree check reopened, V2 adopted 5/5.** The same five members supported the revision without dissent. In a linked checkout, Git 2.34.8 and 2.56.1 both listed a separate administrative directory as the main worktree. Its name can even end in `.git`. Probing only the nearest repository misses a surrounding checkout when the user's dotfiles have their own repository. Check the resolved ancestors of the destination against the active repository as well. This keeps unrelated dotfiles usable and needs no new Git command. A broken override can also hide the repository. These are cases of a blocked destination in the model. Exercise them with the real Git layouts under `Skills.OnlySafeInstallsWrite`.

## D115. Reading commits and sessions in the local viewer

The design circle voted **4/4** for a commit list with branches to its sessions and a transcript with a separate column of facts (REQ-SERVE-001). No dissent. A compact key index made people open each session to learn its purpose. Putting all metadata first pushed the conversation below the fold. A continuous graph would imply ancestry across filtered commits, so each branch ends at its own commit's last session. Counts describe the whole session. They cannot tell us the order of events. The circle also voted **4/4** to let readers select a count to see those entries. A zero or a count from an unavailable transcript stays plain text.

Use Blood for headlines, Blood Sans for reading and Blood Mono for identifiers and code. Embed the released WOFF2 files in the single stylesheet (REQ-SERVE-003). This costs about 90 KiB per page load. A local installation is unreliable and fetching fonts would introduce extra requests. Allow data URLs for fonts only. Keep the stylesheet constant and test the embedded fonts and absence of external resources.

Verify with a commit with several sessions, a missing transcript, a search hit in a folded tool result and a narrow screen in both colour schemes.
