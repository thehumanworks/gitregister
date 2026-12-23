VERDICT: BLOCK

The implementation follows the written merge rules, but those rules do not fully deliver the withdrawal guarantee in REQ-LINK-009. I also found a ledger path conflict and an inconsistent reference fixture.

## Findings

### 1. Blocking — Independent withdrawals can become one record

**`crates/core/src/ledger/plan.rs:75–84`, `crates/core/src/ledger/pair.rs:124–140`**

Two clones independently withdrawing the same pair in the same second produce identical Void records.

1. Clones A and B start with the same observed link.
2. Both run `unlink` in the same second, while offline.
3. A corrects its withdrawal with `link`, without seeing B's withdrawal.
4. They merge. The two Voids have identical bytes and IDs. A's correction answers the only distinct Void, so the manual link counts.

I verified the record identity and resulting state against `trees.json:1544` and the implementation of D25. The existing tests cover repeated withdrawals on one clone and concurrent withdrawals with **different** IDs.

This satisfies FORMATS §3.2 but conflicts with the last sentence of REQ-LINK-009. Both clones converge, but the independent withdrawal loses.

**Fix:** Give independently issued withdrawals distinct identities, preserved across retries. Update the format decision first, then add a two-clone regression test with equal timestamps.

### 2. Major — A future record class can conflict with the required `format` file

**`crates/core/src/ledger/tree.rs:186–188`, `crates/core/src/ledger/mod.rs:87–96`**

The unknown-type rule accepts any valid class outside the four known classes. The name `format` satisfies that grammar.

A future class named `format` would require the root entry to be both the mandatory regular file and a directory containing records. The flattened ledger representation accepts both paths, but they cannot form a normal Git tree.

**Fix:** Reserve `format` explicitly in FORMATS §3.0 and reject it as a record class. Add a regression test alongside `crates/core/tests/ledger.rs:288`.

### 3. Minor — A reference manifest counts a response that does not exist

**`docs/spec/vectors/trees.json:3366–3370`**

Snapshot `2e3a72e…` reports one prompt and one response. Its transcript contains exactly one JSON line, of type `user`.

The manifest hash, transcript hash and size agree. The response count does not describe the fixture. The current tree tests correctly check structural validity and therefore miss this inconsistency.

**Fix:** Correct the fixture's response count in the independent vector generator and regenerate the affected identifiers and expectations. Keep semantic transcript validation in the adapter or capture tests.

### 4. Minor — The session merge vector test silently accepts malformed expectations

**`crates/core/tests/session_tree_vectors.rs:161–164`**

`result.as_array().map_or(vec![], directories)` treats every non-array value as an empty result. The vector contract permits only `null` or an array.

For the purge case, replacing `null` with `false` would still pass. The comparison also ignores transcript files in the expected result.

**Fix:** Match `Json::Null` and `Json::Array` explicitly. Reject every other value. Read nonempty expected trees through `SessionTree::read` before comparing their IDs.

## Requirements checked

Statuses refer to the responsibilities assigned to these two M1 packets.

| ID | Status | Evidence |
|---|---|---|
| REQ-STORE-002 | met | Session tree representation and deterministic parentless commit bytes. |
| REQ-STORE-006 | met | Known record paths and hashes checked during ledger reads. |
| REQ-LEDGER-001 | met | Append-only insertion and byte-preserving `extends` checks. |
| REQ-LEDGER-002 | met | Kernel union, merge permutations, associativity and idempotence tests. |
| REQ-LEDGER-003 | not met | Structure validation has the file/directory conflict in finding 2. Content measurements and manifest projections otherwise agree with the vectors. |
| REQ-LINK-001 | met | Pairs grouped by commit and session. |
| REQ-LINK-004 | met | Evidence union, earliest observation and repeat suppression. |
| REQ-LINK-006 | met | Logical links retain kind, origin and evidence. |
| REQ-LINK-009 | not met | Independent same-second withdrawals collapse into one record. |
| REQ-CAPTURE-005 | met | Replacement, divergence, conflict ordering and missing-content behavior agree with the reference cases. |
| REQ-PRIV-002 | met | The content model excludes purged sessions from judgment and merge. |
| REQ-PRIV-003 | met | The content model excludes scrubbed snapshots while retaining their replacement effects. |
| REQ-NFR-007 | met | Unknown records survive union byte for byte. Newer session formats receive a distinct result. |
| REQ-NFR-008 | not met | Finding 2. Fetch-wide limits and Git object validation belong to the host. |
| REQ-VER-001 | met | No prohibited panicking constructs, I/O or hidden mutable state found in the reviewed production modules. |
| REQ-VER-002 | met | Ledger and tree decisions are pure functions over supplied values. |
| REQ-REDACT-001 | not in this change | No transcript writer in these modules. |
| REQ-SYNC-002, REQ-SYNC-004, REQ-SYNC-006 | not in this change | Publication eligibility, transport and remote ref updates belong to M4. |

## Verification

- Confirmed that all 15 reviewed source, test and vector files match the supplied diff byte for byte.
- Ran **60 tests using existing binaries**. All passed, with none ignored.
- Independently recomputed all 27 ledger expectations, 10 ledger unions, 28 command plans, eight session judgments, nine session merge results and three commit vectors. All matched, including the SHA-1 and SHA-256 Git tree IDs.
- Found no production recursion or operation exceeding linear-times-logarithmic work in the reviewed functions under the specified record-size bounds.

The read-only sandbox prevented Nix from opening its lock file. I could not perform a fresh build or gate run. I did not conduct adversarial security testing or review proof harnesses. No files were modified.

## Questions for the architect

1. **Should independent same-second withdrawals remain distinct?** I recommend yes, to preserve REQ-LINK-009. D25 needs a further decision on withdrawal identity.
2. **Should `format` be explicitly reserved as a class name?** I recommend yes, in both the specification and ledger reader. This preserves the ability to write every accepted ledger as a Git tree.