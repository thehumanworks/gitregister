VERDICT: BLOCK

The fix closes the missing session-ref checks and enforces the 511-snapshot limit. However, cleanup can still remove a live writer’s lock on filesystems without advisory locking. `status` can also report an incorrect transcript count during a concurrent write.

I verified that the code in the supplied diff matches commit `147c436`. Later documentation changes are excluded. The concurrency findings below follow from source inspection. I could not run the Git integration tests in the read-only sandbox.

## Findings

### 1. Blocking — Cleanup can remove a newly acquired Git lock

`crates/host/src/store_io/leftovers.rs:163–170,282–294`  
`crates/host/src/store_io/apply.rs:40–47`

Without advisory locking, cleanup checks the age of each file and collects its pathname. It removes the files in a separate pass. Nothing establishes that the file being removed is still the one whose age was checked.

A failing sequence is:

1. Writers A and B both find an abandoned `ledger.lock` older than one hour.
2. A finishes checking its age and pauses.
3. B removes the abandoned lock and starts its transaction. Git creates a fresh `ledger.lock`.
4. A resumes and removes B’s fresh lock using the pathname it saved.

The one-hour threshold offers no protection against this sequence. Both writers can have started seconds apart. Git’s expected-old-value checks rely on its ref locks remaining intact.

The current tests cover disappearing files, but do not cover replacement at the same pathname.

**Fix:** Require exclusion between cleanup and writers before automatically removing Git locks. Where that exclusion cannot be established, reserve destructive lock cleanup for confirmed quiescence. Add a deterministic test that replaces an aged lock between `metadata` and `remove_file`.

### 2. Major — A transient locking error defeats the guarantee that a lock holder is alone

`crates/host/src/files.rs:158–168,183–190`  
`crates/host/src/real.rs:90–97`  
`crates/host/src/store_io/leftovers.rs:98–104`

Every locking error except `WouldBlock` becomes `Locked::Unsupported`. That includes temporary failures such as exhaustion of system lock resources.

Consider a filesystem that supports locking. Writer A encounters a temporary locking failure and proceeds without a lock. Writer B subsequently acquires the advisory lock successfully. B now considers itself alone and can immediately remove A’s unfinished files.

The error classification predates this commit, but the new cleanup rules make its consequences more serious. The existing unit test explicitly requires every refusal to mean unsupported.

**Fix:** Distinguish confirmed lack of filesystem support from transient and unexpected errors. Return an error for the latter and retain the work for retry. Test a temporary failure followed by successful acquisition from another host.

### 3. Major — `status` can combine two different revisions

`crates/cli/src/status/recorded.rs:26–55,80–98`  
`crates/cli/tests/cli/counting.rs:420–446`

The new reader resolves the ledger and session refs in two separate Git commands. It subsequently uses immutable commit IDs, but those IDs can already describe different revisions.

A session has snapshot A locally. `status` reads the ledger that names A. A concurrent import replaces A with B and updates the ledger. `status` then reads the session commit containing B and looks for A in it.

It reports one missing transcript with an exact count. Both completed store states have zero missing transcripts.

The new test named `a_session_that_moves_while_it_is_counted_is_seen_in_one_state` never moves a session. It checks the order of calls against a stationary store.

**Fix:** Check the ledger head again after obtaining the session refs. Retry a bounded number of times when it changes, then report that the count could not be established. Insert a real replacement between the two lookups in the test.

### 4. Major — A non-UTF-8 ref can prevent cleanup and ordinary writes

`crates/host/src/store_io/refs.rs:62–85`  
`crates/host/src/store_io/leftovers.rs:173,324–339`

The filesystem walk skips and counts non-UTF-8 names as required. The subsequent `for-each-ref` reader decodes the entire output as UTF-8 before examining individual names.

I confirmed that Git 2.56.1 accepts a ref name ending in byte `0xff` under both `refs/register/tmp/` and `refs/register/sessions/`.

A valid Git ref with such a name under the temporary namespace makes `find` return `Unexpected`. Every nonempty `apply` calls this reader. Under the sessions namespace, the same issue prevents `status` from counting otherwise readable sessions.

The new non-UTF-8 test injects a directory-listing count. It never exercises the Git output parser with non-UTF-8 bytes.

**Fix:** Parse ref listing lines as bytes. Skip and account for names outside gitregister’s grammar without invalidating unrelated results. Keep strict checks for explicitly requested register refs. Add fixtures containing actual non-UTF-8 ref names.

### 5. Minor — The capture limit is checked after processing all supplied content in the pure reader

`crates/core/src/session_tree.rs:126–167,337–348`

`SessionTree::read` collects and sorts all leaves, processes their manifests and compares transcripts before checking the snapshot count.

A direct caller supplying 512 complete snapshots therefore incurs the work of checking their content before receiving `TooManySnapshots`. The host’s default 1,023-file ceiling protects the ordinary Git read path.

**Fix:** Establish the snapshot count before processing transcript content, preserving the specified precedence for newer formats and structural errors. A small parameterized counting function would also make future bounded verification easier.

### 6. Minor — The revised atomic-write test no longer establishes preservation of an existing file

`crates/host/tests/host/files.rs:26–46`

Each round now deletes `state` before starting the writer. After killing the writer, the test accepts a missing file because it checks the content only when `fs::read` succeeds.

An implementation that removes the destination before installing its replacement could pass this test even when an interruption loses the previously committed value. A leftover temporary file from the previous round can also satisfy the next round’s readiness condition.

**Fix:** Seed an existing value before every replacement round. Require the destination to exist after the kill and contain either the complete old value or a complete new value. Coordinate readiness with the current writer.

## Original findings

| Finding | Assessment | Evidence |
|---|---|---|
| 1. Missing session verification | Closed | `plan/refs.rs:160–179` verifies matching commits and completed deletions. The race test changes both kinds of session state. |
| 2. Surviving Git child | Partially closed | The real host duplicates the held file into writer stderr and releases it by closing. Finding 2 above remains. |
| 3. Recovery without locks | Not closed | Aged locks are recoverable, but concurrent cleanup is unsafe. |
| 4. Cleanup independent of plan | Closed for exclusive writers | `tidy_and_find` walks the ref hierarchy before a nonempty plan. Standalone `tidy` supports subsequent drain and repair work. |
| 5. Unreadable oversized session trees | Closed for the default store | Planner, reader and merge agree on 511 snapshots. The import test covers refusal and replacement at capacity. |
| 6. Intentionally retained packs | Closed for standard Git pack names | Cleanup checks the exact `fast-import` marker. The test creates an intentional `index-pack --keep=reason` marker and checks its contents after repacking. |
| 8. Failed performance lookup counted | Closed | `measure.rs:54–57` checks the returned ledger commit on every timed lookup. |

## Requirements checked

Assessments apply to the behavior introduced or changed by this commit.

| ID | Result | Evidence |
|---|---|---|
| REQ-STORE-001 | Met | Store operations remain directed at the separate repository. |
| REQ-STORE-003 | Met for the reviewed representation | Both object ID lengths are supported. The new transaction race tests cover SHA-1 and SHA-256. |
| REQ-STORE-007 | **Not met** | Findings 1, 2 and 4. |
| REQ-LEDGER-001 | Met for plan generation | Addition checks remain in place. Already-satisfied session refs now participate in transactions. |
| REQ-LEDGER-002 | Met for the reviewed ledger merge | Ledger union is unchanged. The new truncation applies to session content. |
| REQ-CAPTURE-005 | Met for the specified storage limit | The planner refuses a 512th snapshot. Merge retains the smallest 511 eligible IDs. |
| REQ-QUERY-009 | **Not met** | The exact missing-transcript count can combine different revisions. |
| REQ-INST-003 | Partially met | Doctor shares the cleanup classifier and distinguishes retained packs. The non-UTF-8 listing failure remains. |
| REQ-INST-006 | Not in this change | The cleanup primitive is present. The repair command belongs to M2-6. |
| REQ-REDACT-001 | Met for the existing type barrier | New transcript content still requires `&Redacted`. |
| REQ-NFR-005 | Not in this change | The measurement now checks its result. Performance budgets were not independently measured. |
| REQ-NFR-008 | **Not met** | The default file ceiling and mode checks are present. Finding 5 identifies a remaining validation-order issue. |
| REQ-VER-001 | Met for the changed pure code | Source rules passed. No new unchecked arithmetic, explicit panic or recursion was apparent. |
| REQ-VER-002 | Met for transaction planning | The transaction decision and snapshot selection remain pure functions. |
| REQ-VER-004 | Not in this change | I could not independently rerun mutation testing. |

I found no unrelated product feature, weakened lint, changed proof bound or ignored test in the commit. I did not establish broader security guarantees for REQ-STORE-004 or REQ-NFR-006.

## Verification

- **Passed:** All 16 prebuilt core plan tests and 12 prebuilt session-tree tests, including the new boundary and transaction cases.
- **Passed:** Diff whitespace checks, source rules, verification perimeter, requirement references, shell lint, formatting and the separate locked offline dependency check.
- **Unverified:** Fresh compilation, Clippy, Git integration tests, process-kill tests, mutation testing and performance measurements. The prebuilt binaries are supplementary evidence because I could not rebuild them from the reviewed commit.

## Questions for the architect

1. **Should automatic lock removal remain enabled without advisory locking?** I recommend requiring confirmed quiescence until cleanup and writers have a shared exclusion mechanism. D31’s one-hour rule alone cannot establish safety.
2. **Does merge-order independence apply when the ledger changes between merges?** Keeping the smallest 511 IDs is order-independent under a fixed ledger. Suppose a merge discards snapshot 512, then a later ledger tombstones snapshot 1. Merging with that ledger earlier would have retained snapshot 512. I recommend explicitly defining the guarantee and adding this case before M4.
3. **Has the `fast-import` marker been independently confirmed on Git 2.34?** The new test checks the installed Git. I could verify the available version was 2.56.1 only.

**GATE-BLOCKED:** The read-only sandbox denied creation of `/tmp/gitregister-deps.*` and `target/debug/.cargo-build-lock`. The blocking verdict follows from the concurrency findings independently of the gate failure.

No files were modified.