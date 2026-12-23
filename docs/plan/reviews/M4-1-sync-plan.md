VERDICT: BLOCK

Two publication decisions need correction before M4-2 uses this planner. I also found a dry-run discrepancy and gaps in the verification evidence.

## Findings

### 1. Blocking — A withdrawn manual link can count as a shared link

**`crates/core/src/sync/view.rs:106–116, 163, 188–197`**

`links(remote)` collects every Link record, including withdrawn ones. `View::new` matches those records against the merged ledger by kind and origin. Two manual links for the same pair always match on those fields.

**Failing scenario.** The remote has a manual link followed by an unanswered Void. The local ledger has a subsequent manual correction. The commit is `Other`, so the correction cannot go. The planner nevertheless counts the withdrawn manual link as present and selects the session entry and available snapshot. The remote's resulting ledger still has no counting link.

**Fix.** Compute remote link presence from `remote.pairs()` and its counting links. Retain the merged ledger's withdrawal checks. Add a regression test using two manual links.

The existing test at `tests/sync/scenarios.rs:433–447` uses an agent link followed by a manual correction. Their different kinds conceal this error.

### 2. Blocking — Step 7 loses knowledge of newer records held locally

**`crates/core/src/sync/push.rs:28–37, 92–94, 143–167`**

Selection checks for unknown-format entries and tombstones in the merged ledger. Both `sessions_to_visit` and `session_push` check only the destination ledger. Unknown records deliberately stay out of that ledger when the destination lacks them.

**Failing scenario.** A session has a newer-format entry locally. The destination knows that snapshot A was replaced by B, but its ref still holds A. Selection correctly withholds content. The visit planner nevertheless schedules the ref, and `session_push` returns `Delete` when A is its only snapshot.

FORMATS §3.0 explicitly requires leaving that session's ref alone on every remote. A readable purge remains the exception.

**Fix.** Carry the merged ledger's unknown-format information into both step 7 functions. Continue using the destination ledger to determine currency. Test the complete `select → after → sessions_to_visit → session_push` sequence with the newer record present locally only.

### 3. Major — Dry-run can announce content that step 7 will refuse

**`crates/core/src/sync/select.rs:29–32, 244–248, 281–286`**  
**`crates/core/src/sync/push.rs:97`**

Selection represents remote content as a set of snapshot IDs. It cannot distinguish an absent ref from a ref whose tree has a newer format.

**Failing scenario.** A shareable session has a published link, a current local snapshot and a destination tree of a newer format. With no readable remote snapshot IDs, `select` announces the snapshot for upload. `session_push` subsequently returns `Leave(NewerTree)`.

**Fix.** Give selection the relevant remote tree status and report the snapshot as held back when the tree is newer. Add a test comparing the announced selection with the resulting push decision.

### 4. Major — Ancestry processing scales quadratically

**`crates/core/src/sync/sharing.rs:128–153`**  
**`crates/core/src/sync/view.rs:137–141, 153–156, 202–211`**

`Above::of` terminates because it tracks visited sessions. However, every invocation independently traverses all reachable ancestors. The planner repeats this traversal several times per session.

**Failing scenario.** A chain of 10,000 sessions requires 49,995,000 ancestor visits for just one traversal per session. The actual planner performs several. FORMATS limits the ordinary family walk to 16 steps, but the additional privacy walk has no comparable bound beyond ledger size.

**Fix.** Build the parent relation once and reuse computed privacy and pending-work results. Preserve conservative handling of disagreements, cycles and excessive depth. Add a large-chain test and explicit 16-step and 17-step cases.

The operation count follows from the implementation. I did not benchmark elapsed time.

### 5. Minor — Requirement traceability overstates retry coverage

**`crates/core/tests/sync/cleanup.rs:67`**  
**`crates/core/tests/sync/push.rs:101, 191, 297`**

These tests claim `REQ-SYNC-005`, which requires bounded retries after a moved remote and remembered permission refusals. They exercise arrival counts, tree decisions and visit selection. None exercises the retry or refusal behaviour.

**Failing scenario.** The requirement trace reports coverage even if M4-2 never implements permission-refusal handling.

**Fix.** Remove the unrelated requirement annotations. Assign `REQ-SYNC-005` to the transport tests that exercise its actual guarantees.

## Requirements checked

The ratings cover the responsibilities assigned to M4-1.

| Requirement | Status | Evidence |
|---|---|---|
| REQ-SYNC-001 | Met | `consent.rs:76–93` compares fetch and push URL sets, level and commits remote. Missing consent and disabled sharing return `Never`. |
| REQ-SYNC-002 | Met | `select.rs:115–118, 244–286` and `push.rs:101–119` enforce level, entry presence and snapshot currency. |
| REQ-SYNC-003 | Not met | Finding 3. Selection cannot represent a newer destination tree. |
| REQ-SYNC-004 | Not met | Finding 1. Individual links and voids require `Published`, but a withdrawn manual link can incorrectly qualify a session. |
| REQ-SYNC-005 | Not in this change | Retry and refusal handling belong to M4-2. Finding 5 concerns misleading coverage. |
| REQ-PRIV-002 | Met | `view.rs:202–214`, `push.rs:85–91` and `cleanup.rs:45–50` enforce readable purges, including over newer trees. |
| REQ-PRIV-003 | Met | Readable scrub tombstones accompany eligible entries. Scrubbed content is excluded through ledger currency. |
| REQ-PRIV-004 | Met | Explicit private state, mixed scope, ancestor privacy and pending-work overrides are checked. Tombstone propagation follows the architecture's explicit exception. |
| REQ-NFR-006 | Met | Within the specified URL display grammar, `consent.rs:190–235` omits URL fields from debug output and removes authority credentials, queries and fragments from scheme URLs. |
| REQ-NFR-007 | Not met | Finding 2. Unknown records are preserved and withheld correctly, but the destination ref can still be changed. |
| REQ-VER-001 | Met | No new I/O, hidden mutable state, unchecked indexing, unchecked arithmetic or unbounded recursion found in product code. |
| REQ-VER-002 | Met | Publication decisions and cleanup are pure functions of supplied values. |

## Verification and missing tests

I verified that the code portion of the supplied diff matches `c538e42`. The subsequent commit changes documentation only.

The saved Nix build log records **83 passed, 0 failed, 0 ignored**. I matched all 83 test names against the reviewed source. My independent Cargo run was blocked by the read-only sandbox when opening `.cargo-build-lock`. No files were modified.

The scenario helper checks complete selections, including ordering and held-back reasons. The generated tests also check that their generator produces nonempty selections and multiple withholding reasons. I found no weakened lint or proof harness.

Additional missing cases:

- A withdrawn manual link followed by a local manual correction.
- Unknown-format records known only through another remote, combined with ref cleanup.
- Dry-run agreement with newer remote trees.
- Privacy inheritance and pending work across exactly 16 and 17 parent steps.
- SHA-256 commit IDs. `tests/sync/world.rs:32–34` always constructs 40-character IDs.

## Questions for the architect

1. **Where is the M4-1 mutation evidence?** The packet requires `.work/m41-mut` and explanations for survivors. That directory and the packet report were absent from this checkout. I could not verify acceptance criterion 6.
2. **Should an existing empty remote ref be visited when nothing is selected?** `session_push` deletes an empty tree, but `sessions_to_visit` can skip it. I recommend making the two decisions consistent and specifying the behaviour for a tree containing only snapshots without entries.