PACKET: M1-6-ledger
STATUS: done
REQS: REQ-LEDGER-001, REQ-LEDGER-002, REQ-LEDGER-003 (structure part), REQ-LINK-004, REQ-LINK-009, REQ-CAPTURE-005 (ledger part), REQ-NFR-007, REQ-NFR-008, REQ-NFR-006 (messages of this module)

All vectors of the four sections pass, the regenerated `plans` included, and I changed none of them. `plan_unlink` follows DECISIONS D25: no Void or link that somebody else writes at the latest time can keep a pair from being unlinked.

This report covers both rounds of the packet. Round 2 changed `plan.rs`, `pair.rs` (it no longer keeps the times of Voids), the doc comment of `SessionState`, and the tests.

## What changed
- `crates/core/src/ledger/`
  - `mod.rs`: `Ledger`, `Stored`, `MergeError`; files, insert, merge, `extends`.
  - `tree.rs`: `read` and its errors.
  - `pair.rs`: which links count.
  - `session.rs`: which snapshots are current, and the one shown.
  - `plan.rs`: what `link`, `unlink` and an observation write.
  - `tests.rs`: merge conflict and changed bytes, which need a damaged ledger that no public function builds.
- `crates/core/src/lib.rs`: the module line.
- `crates/core/tests/ledger_vectors.rs` (vectors), `ledger.rs` (edges), `ledger_properties.rs` (properties).

There is no separate index. A path starts with the class and the commit or session, so the sorted map serves as the index: `pair`, `pairs_of_commit` and `session` read only the directories of their key.

Public items that the packet does not list: `Stored::bytes`, `Stored::known`, and the variant `MergeError::Unsorted`, which you confirmed.

## Evidence
- gate: `RESULT: PASS`
- tests added: 4 in `ledger_vectors.rs`, 19 in `ledger.rs`, 12 in `ledger_properties.rs`, 3 in `ledger/tests.rs`.
- Acceptance 1 to 4: every case of `ledgers`, `invalid_trees`, `merges` and `plans` passes. Each invalid tree is checked for its problem and the start of its path. Merges are folded from the left and from the right in every order of the parts.
- Acceptance 5: (a) to (f) hold for 10,000 cases each. Two more tests compare pairs and sessions with a second statement of FORMATS §3 written in the test. Another reads valid trees with up to three random changes: `read` never panics, gives the same answer for the reversed order of the files, and names the first problem.
- Revision 2, the rule for `unlink`:
  - The changed vector failed before the change and passes now, as does the new one.
  - Property `an_unlink_withdraws_a_pair_in_any_state`, 10,000 cases: for a pair that is not withdrawn, `plan_unlink` gives a Void, never an error. It is the first one from `now` on that no manual link of the pair names (found a second way in the test), it is new, and the pair is withdrawn with it. The times of these commands are far from the latest one.
  - Table `an_unlink_fails_only_when_every_second_up_to_the_latest_is_named`: with all of the last 41 seconds named, `plan_unlink` returns `BadValue("at")`. With any one of them left free, it takes that one.
  - Another test requires that the 10,000 cases contain more than 500 in which the Void at `now` is named before it is written, and more than 100 in which `unlink` writes although the pair has an answered Void at the latest time.
- Acceptance 6: for each record of a ledger, `extends` fails without it and names its path. It also fails when a path is there with other bytes.
- Long run, in a scratch copy with the same product source, release build, repeated in round 2: 1,000,000 cases for every property, from a pool of 300,000 records instead of 3,000. No counterexample.
- Comparison with `scripts/dev/gen-vectors.py` as changed for D25, in the same copy: for 100,000 random ledgers, its functions and this code gave the same pairs, sessions, unknown count and three plans. 0 differences.
- Mutation testing (`cargo mutants` with the options of `scripts/qa/mutants.sh`), **0 missed** in both rounds:
  - Round 1, all of `ledger/**`: 167 mutants, 118 caught, 49 unviable.
  - Round 2, `plan.rs` and `pair.rs`: 69 mutants, 46 caught, 22 unviable, 1 timeout. The timeout is the reversed test in the search of `plan_unlink`, which then looks for a named second and passes billions that are not.
- mutation check by hand in the scratch copy, 12 changes, each caught (the first three in round 2, the others in round 1):

| Change | Caught by, among others |
|---|---|
| `unlink` ignores the names in manual links | `every_plan_writes_the_stated_records` |
| `unlink` takes a time after the latest Void (the old rule) | `an_unlink_withdraws_a_pair_in_any_state` |
| the search goes in steps of two seconds | `an_unlink_fails_only_when_every_second_up_to_the_latest_is_named` |
| an observation is written on a pair whose voids are answered | `every_plan_writes_the_stated_records` |
| a second entry of a snapshot replaces nothing | `a_record_makes_no_other_snapshot_current_than_its_own` |
| a scrubbed snapshot stays current | `a_session_is_what_its_records_say` |
| a snapshot in conflict is ranked by its size | `an_empty_transcript_is_shown_before_a_snapshot_in_conflict` |
| an unknown type is accepted under `sessions` | `a_record_of_an_unknown_type_belongs_in_a_class_that_is_not_known` |
| a missing `format` is noticed only at the end | `any_tree_is_read_whole_or_refused_at_its_first_problem` |
| a known record is accepted under another key | `every_invalid_tree_is_refused_for_its_own_reason` |
| `extends` compares paths and not bytes | `a_ledger_with_other_bytes_at_a_path_does_not_extend` |
| observations count again after an answer | `a_pair_is_what_its_records_say` |

- Speed, measured in round 1 and not repeated, release build, 100,000 records (70 % links, 20 % entries, 10 % voids), one machine: `read` 0.44 s, `merge` with itself 0.06 s, `pairs` 0.04 s, 1,000 calls of `pair` 0.8 ms.
- Test time, debug build: the new tests add about 4 s, nearly all of it in `ledger_properties.rs`.

## Not done / known gaps
- In round 1 I wrote the vector tests before the code but did not run them against a stub. That they can fail is shown by the mutation checks, and in round 2 by the changed vector.
- Not run: `scripts/gate full`, `nix build`, `nix flake check`, Linux. The new files are untracked, so Nix does not see them until you stage them.
- `pair` reads all links and voids of its commit. If somebody puts very many records on one commit, each call costs that much.

## Needs a decision
none

## Out-of-scope observations
- The IDs that the packet names fit. The effect of tombstones on what is current belongs to REQ-PRIV-002 and REQ-PRIV-003 rather than REQ-CAPTURE-005. The tests do not name those two, because most of what they ask for is not in this packet.
- REQ-LEDGER-003 wants `verify` to name each problem, and `read` stops at the first one. The `verify` packet will need a function that goes on.
- REQ-NFR-007 wants a result that a newer record could change to say so. `unknown_format()` counts for the whole ledger, so a query cannot yet tell whether its own commit or session is affected.
