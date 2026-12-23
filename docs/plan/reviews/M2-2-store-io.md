VERDICT: BLOCK

The ref transaction can report success after another writer changes a session that the plan depends on. Recovery also assumes that acquiring the store lock proves every earlier Git process has stopped. That assumption is false when only the parent process is killed.

I reviewed the supplied diff and confirmed it exactly matches `bb4a043..d687d36`. The findings below follow from the code and specifications. I could run the existing 14 core plan tests, which passed. The read-only sandbox prevented a fresh build and the Git integration tests.

## Findings

### 1. Blocking — The transaction omits session refs that already match the plan

`crates/core/src/plan/refs.rs:119–149`  
`crates/host/src/store_io/apply.rs:49–67`  
`crates/core/tests/plan.rs:571–579`

`Written::decide` removes sessions whose current commit already equals their intended commit. The resulting transaction neither updates nor verifies those refs.

A failing sequence on a filesystem without advisory locks is:

1. Writer A reads ledger L and session S at commit X. Its plan adds a ledger record and requires S to remain at X.
2. A reads the refs for `apply`.
3. Writer B makes a session-only update from X to Y. The ledger remains L.
4. A commits its ledger update. Git has no instruction to check S.
5. A returns `Done`, although S is at Y.

This is particularly relevant to completing an interrupted capture under D29. The ledger can acquire the missing entry after the corresponding snapshot has disappeared.

The test explicitly asserts that the session ref is absent from the transaction.

**Fix:** Include a `verify` instruction for every already-satisfied session whenever the transaction changes another ref. Verify absence for an already-completed deletion. Add a two-writer test that changes the session between reading the refs and submitting the transaction.

### 2. Blocking — A surviving Git child can lose its working files and locks

`crates/host/src/store_io/leftovers.rs:22–26, 37–51, 74–103`  
`crates/host/src/store_io/apply.rs:40–49, 105–113`  
`crates/host/src/real.rs:97–119, 188–194`  
`crates/host/src/process.rs:29–40`

The advisory lock belongs to `RealHost`. The Git process that performs the write runs separately and does not retain that lock across execution.

A writer can be killed while its `fast-import` child is still producing a pack. The operating system releases the parent's lock. The next writer acquires it and immediately removes the unfinished pack files, even though the previous Git process is still using them.

The same problem applies to a surviving `update-ref` process. After a failed update and an unchanged ref listing, the new writer removes real ref locks and `packed-refs.lock`. Waiting one second does not establish that their owner has died.

This contradicts D29's statement that nothing else can hold those locks and D30's requirement that every object writer holds the store lock.

**Fix:** Make exclusion cover the lifetime of the actual Git writer. Cleanup must establish that the previous writer has finished before removing its files. Add a deterministic test that pauses Git after it acquires its files, kills only its parent, and starts another writer.

### 3. Major — A killed writer can permanently prevent writes on a filesystem without locks

`crates/host/src/store_io/apply.rs:93–113`  
`crates/host/src/store_io/leftovers.rs:54–80`  
`crates/host/tests/store/apply.rs:537–587`

The existing test demonstrates the failure. It creates stale Git locks, calls `apply` with `Locked::Unsupported`, and expects an error with every lock still present. It then changes the filesystem assumption to `Locked::Held` to complete recovery.

On a filesystem that actually lacks advisory locking, that transition never happens. A stale ledger lock prevents every subsequent ledger update. A stale packed-refs lock can also prevent removal of temporary refs.

The one-hour rule covers temporary refs, while their Git lock files remain indefinitely.

**Fix:** Define a supported recovery mechanism for this filesystem case and test repeated recovery with `Locked::Unsupported` throughout. Until then, D26's claim that ref transactions alone provide correctness and REQ-STORE-007's recovery guarantee are stronger than the implementation.

### 4. Major — Cleanup misses stale locks outside the next plan

`crates/host/src/store_io/apply.rs:45–49, 105–113`  
`crates/host/src/store_io/leftovers.rs:83–103`  
`docs/spec/ARCHITECTURE.md:173`

A real session ref lock is removed only after a transaction fails and only if that session occurs in the new plan.

Suppose a writer is killed while holding the lock for session A. Every subsequent writer records links or updates session B. Those transactions can succeed without touching A's lock, which consequently remains indefinitely. An empty plan returns before doing any cleanup at all.

The new architecture paragraph says the next writer removes the ref locks left by the previous writer.

**Fix:** Once exclusive access to all earlier Git writers is established, make recovery independent of the next plan's session list. Test a killed session update followed by an unrelated ledger-only write.

### 5. Major — The writer produces session trees its own reader refuses

`crates/core/src/plan/mod.rs:175–182, 249–298`  
`crates/host/src/store_io/mod.rs:29–41`  
`crates/host/src/store_io/session.rs:105–106`  
`crates/host/src/store_io/objects.rs:102–112`

The default reader accepts 1,024 session files. Each snapshot needs two files, and the tree also needs `format`.

A plan containing 512 distinct valid snapshots produces 1,025 files. `session_commit` validates the manifests and transcripts without checking this count. `apply` has no corresponding write-side check.

The resulting session cannot be read with the default limits. This can arise from repeated divergent captures or combining snapshots held by different machines.

**Fix:** Check the resulting session tree against the supported reader limits before creating objects or moving refs. Define what happens to an additional divergent capture at the limit. Test 511 and 512 snapshots, including an existing tree that gains one snapshot.

### 6. Major — Cleanup deletes intentionally retained packs' protection files

`crates/host/src/store_io/leftovers.rs:37–51`  
`crates/host/tests/store/apply.rs:512–534`

Every regular file ending in `.keep` under `objects/pack` is classified as unfinished work.

Git also uses `.keep` to protect a completed pack from repacking. Its documented `index-pack --keep=<msg>` operation can leave a marker intentionally, with a description of why the pack should be retained.

The next locked `apply` removes that marker, regardless of who created it or whether the associated pack is complete. D30's subsequent garbage collection can then repack a pack that was expressly retained.

The current test expects unconditional removal of such a marker.

**Fix:** Limit cleanup to files known to belong to interrupted gitregister operations. Preserve unrelated retention markers. Add a test with a complete pack and an intentionally retained `.keep` file.

### 7. Major — The recovery specification gives two different snapshot times

`docs/plan/tasks/M2-4-import.md:36, 58`  
`docs/spec/FORMATS.md:173, 203`  
`docs/spec/DECISIONS.md:259`

The import packet assigns `ended` the import time when the transcript contains no timestamps. FORMATS assigns it the source file's modification time when there is no hook event.

The distinction determines the snapshot ID because `ended` is part of the manifest.

Consider a timestamp-free transcript imported at second 100. Git is killed after the session ref moves but before the ledger entry appears. The same unchanged file is imported again at second 110. Following the import packet produces a different manifest and snapshot ID.

The new crash-test requirement promises the same state as an uninterrupted run. The two time rules make that outcome inconsistent.

**Fix:** Use the stable time specified by FORMATS, and explicitly describe how recovery reuses an existing manifest or entry. Add both half-completed states with a changed wall clock and no transcript timestamps.

### 8. Minor — The performance measurement accepts a failed head lookup

`crates/host/tests/store/measure.rs:54–57`  
`docs/plan/reports/M2-2-store-io.md:51–60`

The measurement calls `drop(fixture.store().ledger_head())`. An error or an absent ledger counts as a completed measurement.

For example, an implementation that always returns `Ok(None)` would still produce a reported `ledger_head` time. The later measurements use the independently constructed commit ID, so they do not establish that the measured lookup succeeded.

**Fix:** Assert that every timed lookup returns the expected commit. Keep the timing informational as the packet requires.

### 9. Minor — The change introduces conflicting repository publication instructions

`docs/plan/STATUS.md:48`  
`AGENTS.md:81`  
`docs/spec/DECISIONS.md:57–60`

The new status note instructs the architect to push after every accepted packet. The repository instructions and D10 say commits stay local.

This is unrelated to store I/O and leaves later sessions with conflicting instructions about an external operation.

**Fix:** Reconcile the publication policy in the authoritative instructions and decision record separately from this packet.

## Requirements checked

The assessments apply to the implementation in this packet. They do not establish end-to-end product compliance.

| ID | Result | Evidence |
|---|---|---|
| REQ-STORE-001 | Met | Store operations use `Repo::Store`. The integration fixture checks the code repository's footprint. |
| REQ-STORE-002 | Met for local representation | Separate ledger and parentless session commits. Remote transport remains in M4. |
| REQ-STORE-003 | Met for the reviewed representation | The plan supports both object ID lengths. Integration tests cover both formats and shared worktrees. |
| REQ-STORE-005 | Not in this change | Source and redacted capture-size enforcement belongs to M2-4. |
| REQ-STORE-006 | Met | Record files come from `Ledger::files`, preserving canonical bytes and content-derived paths. |
| REQ-STORE-007 | **Not met** | Findings 1–5. Recovery and concurrent updates have unresolved cases. |
| REQ-LEDGER-001 | Met for ordinary additions | The stream adds files and the host checks additions against the parent trees. |
| REQ-LEDGER-002 | Met for the reviewed merge path | The merge test checks both parents and preservation of unknown records. |
| REQ-LEDGER-003 | Not in this change | The complete `verify` command belongs to M2-6. |
| REQ-CAPTURE-005 | **Not met at the storage boundary** | Finding 5. A valid set of divergent captures can become unreadable. |
| REQ-REDACT-001 | Met for the new-content type barrier | `Transcript::New` requires `&Redacted`. Detector effectiveness was outside this review. |
| REQ-NFR-005 | Not in this change | The packet supplies measurements for two operations. Full command budgets remain unverified. See finding 8. |
| REQ-NFR-007 | Met for ledger preservation | The merge test checks byte-for-byte preservation of a newer record. |
| REQ-VER-001 | Met for the reviewed plan code | The source-rule check passed. No new unchecked arithmetic, recursion or explicit panic path was apparent in `core::plan`. |
| REQ-VER-002 | Met for command planning | Stream generation and ref decisions are pure values. |
| REQ-VER-004 | Not in this change | The report records mutation results. I could not independently rerun them. |

I did not assess adversarial object construction, command-injection paths, or argument combinations that circumvent repository protections. REQ-STORE-004, REQ-NFR-006 and REQ-NFR-008 therefore remain unassessed as security guarantees.

## Verification and missing tests

- **Passed:** All 14 existing core plan tests, source rules, verification perimeter, requirement references, required-ID coverage, shell lint, formatting, locked offline Cargo metadata, and `git diff --check`.
- **Blocked:** A fresh build, Clippy and the Git integration suite. The sandbox denied creation of `/tmp/gitregister-deps.*` and `target/debug/.cargo-build-lock`.
- **Missing:** A deterministic surviving-child test using a real advisory lock, concurrent session changes after ref lookup, recovery without advisory locks, cleanup following an unrelated write, and session-tree count boundaries.
- **Weak evidence:** `crates/host/tests/store/killed.rs:32–40` passes `Locked::Held` without taking the lock. Its timing-based kills cannot establish that the exclusion mechanism works. The test should coordinate the interruption at a known Git write step and exercise the real lock.

No files were modified.

## Questions for the architect

1. **Does REQ-STORE-007 apply without filesystem advisory locks?** D26 currently says it does. I recommend retaining that guarantee only once recovery can be demonstrated on that path.
2. **What should happen at 511 current snapshots?** I recommend refusing a further capture before writing anything, with an explicit explanation, until a format or storage strategy supports more.
3. **How will D30 distinguish background drains from foreground drains?** ARCHITECTURE §5.1 says every reader drains first, while D30 says a person never waits for packing. The drain and repair packets need an explicit rule for when packing runs.
4. **What durability evidence is required for Git 2.34 and 2.35?** The implementation report identifies an unresolved power-loss question. I could not verify those versions.

**GATE-BLOCKED:** The read-only sandbox prevented the fast gate from completing. The blocking verdict is based on the correctness findings above, independently of that environmental failure.