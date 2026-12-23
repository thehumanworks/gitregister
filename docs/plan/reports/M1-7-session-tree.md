PACKET: M1-7-session-tree
STATUS: done
REQS: REQ-STORE-002, REQ-CAPTURE-005 (content part), REQ-PRIV-002 (content part), REQ-LEDGER-003 (content part), REQ-NFR-007, REQ-NFR-008, REQ-NFR-006 (messages of this module)

All vectors of the four sections pass, commit bytes included, and I changed none of them. No property failed for the merge. Reading FORMATS §4 against §3.0, §3.3 and the sync steps left six questions. The first three concern content that comes back, stays or gets lost through sync, and the code of this packet cannot settle them.

## What changed
- `crates/core/src/session_tree.rs`: the module, with the names of the packet.
- `crates/core/src/lib.rs`: the module line.
- `crates/core/tests/session_tree_vectors.rs` (vectors), `session_tree.rs` (edges), `session_tree_properties.rs` (properties).

`SessionTree` keeps the manifests only. A valid transcript has the size and hash that its manifest states, so a second copy of them would say nothing new.

How I read three points of the packet:
- "First problem in path order" holds for the whole tree. A missing file counts at its own path, so a snapshot without its transcript is reported before a broken file later in the tree.
- `Newer` wins over everything, also over a wrong mode, a repeated path, or a manifest that is not under its own hash.
- A tree that holds only `format` is valid and empty; `commit` gives `None` for it.

## Evidence
- gate: `RESULT: PASS`
- tests added: 4 in `session_tree_vectors.rs`, 10 in `session_tree.rs`, 8 in `session_tree_properties.rs`. They add about 4.3 s in a debug build.
- Acceptance 1 to 4: every case passes. Each invalid tree is checked for its problem and its path, each merge in both orders with its flags.
- Acceptance 5a and 5: tables in `session_tree.rs`.
- Acceptance 6, 10,000 cases each. False entries, circles of replacement, tombstones, records of another session and one newer record take part:
  - (a), (b), (c): `merge_is_commutative_associative_and_idempotent`. The kept set also equals a formula written a second time in the test.
  - (d): `a_new_record_adds_no_snapshot_but_the_one_it_describes`, slightly stronger than asked: only the true entry of a snapshot can add it. One random record is added per case.
  - `a_replaced_or_purged_snapshot_never_comes_back`: what one ledger calls replaced, scrubbed or purged is in no merge of any two trees, under that ledger or any that extends it.
  - `clones_that_sync_in_any_order_end_with_the_same_snapshots`: three clones and a remote, where each sync merges the ledgers first and then the trees.
  - `any_tree_is_read_whole_or_refused_at_its_first_problem`: valid trees with up to three random changes, against a second statement of the rules.
  - Another test requires that the cases contain what the properties are about.
- A bug that the last property found: a transcript with a wrong mode and without a manifest was reported as `Mode`, although the missing manifest comes first in path order. Fixed, with a case in the table.
- Long run in a scratch copy, release build, 1,000,000 cases for each randomly generated property and 3,000 sessions instead of 120: no counterexample.
- Real Git, in temporary repositories: for the three commit vectors, `git write-tree` gives the stated tree ID. `git fsck --strict` accepts the stated commits, and commits of the same form at time 0 and at the latest time (99,999,999,999).
- Mutation testing (`scripts/qa/mutants.sh` on the new file, with the three new test files): 61 mutants, 46 caught, 15 unviable, **0 missed**.
- mutation check by hand in the scratch copy, 12 changes, each caught by the edge or property tests:

| Change | Caught by, among others |
|---|---|
| any entry of the snapshot is enough | `a_tree_is_judged_as_its_ledger_says` |
| a replaced snapshot that has its entry is used | `a_replaced_or_purged_snapshot_never_comes_back` |
| merge keeps the mismatched ones of the other side | `merge_is_commutative_associative_and_idempotent` |
| merge keeps everything of its own side | `clones_that_sync_in_any_order_end_with_the_same_snapshots` |
| the commit takes the earliest end | `a_commit_is_made_at_the_latest_end_of_its_snapshots` |
| `read` stops at the first problem | `a_newer_manifest_is_reported_before_any_other_problem` |
| a transcript with a wrong mode is not noticed as present | `the_first_problem_in_path_order_is_reported` |
| of two problems at a path the later one is reported | `the_first_problem_in_path_order_is_reported` |
| any measured hash of 64 characters is accepted | `a_measured_transcript_counts_like_its_bytes` |
| a missing transcript is accepted | `any_tree_is_read_whole_or_refused_at_its_first_problem` |
| trees of two sessions are mixed | `a_tree_of_another_session_adds_nothing_to_a_merge` |
| only versions that do not start with 1 are newer | `a_format_file_with_a_larger_number_is_newer_and_any_other_text_is_bad` |

## Not done / known gaps
- I wrote the module before its tests, not after them. That the tests can fail is shown by the mutation checks.
- Not run: `scripts/gate full`, `nix build`, `nix flake check`, Linux. The new files are untracked, so Nix does not see them until you stage them.

## Needs a decision
1. **A purge by a newer version can be undone by this one.** A tombstone of version 2 is of unknown format, so `Ledger::session` does not see it, and `judge` and `merge` go on using the snapshot. If this clone still has the content, step 7 of ARCHITECTURE §5.5 uploads it again after the newer client deleted it. §3.0 only asks for a note that the result may be incomplete. Recommendation: while the ledger has a record of unknown format under `sessions/` or `tombstones/` for a session, `sync` leaves that session's ref alone and uploads nothing for it. `Ledger` needs a query for this, for example `unknown_of_session`.
2. **A purge that arrives from elsewhere, and a tree of a newer format.** §4 says to leave such a ref exactly as it is, except for "a purge it is asked to make". That can mean only the `purge` command on this clone. Then a purged session stays in every other clone, against REQ-PRIV-002, and anybody who can push `gitregister-session 2` into the ref keeps it there. Recommendation: a purge tombstone in the ledger deletes the ref whole, whoever made it and whatever the tree holds. The host can do this without `SessionTree`.
3. **A snapshot whose entry has not arrived yet is dropped.** Clone A publishes its ledger. Clone B then publishes an entry and its transcript. A now fetches the session ref for step 7, does not know the entry, drops B's snapshot and pushes; the expected old value matches, so the push succeeds. B's snapshot is gone from the remote until B syncs again, or for good if B no longer has it. Recommendation: when a fetched tree has a snapshot without any entry in the ledger, `sync` goes back to step 1 before it writes the ref. `ignored` does not tell these from replaced ones, but `SessionState::entries` does.
4. **Snapshots with two entries.** §3.3 says that `sync` does not publish the transcript of such a snapshot. The merge vector "a true and a false entry describe the snapshot: it is kept" keeps it, and I followed the vector. Recommendation: `merge` stays as it is, and step 7 leaves out a snapshot in `SessionState::conflicts` that the remote does not hold already. The text should say so.
5. **Two trees of different sessions in `merge`.** The packet does not say what happens. I ignore `theirs`: a union would be a tree that every reader refuses, and an empty result would delete the ref. So for such a pair the order of the arguments matters. Recommendation: keep it.
6. **An invalid tree on a remote** (not a newer one). §4 says that a reader refuses it, not whether `sync` may replace it. If it may not, one bad file in the ref stops every later update of that session there. Recommendation: treat it as holding nothing, replace it with the expected old value, and report it.

## Out-of-scope observations
- REQ-NFR-007 is the right ID for the newer formats; the packet does not list it.
- A version 2 manifest that is larger than 65,536 bytes or not canonical is reported as damaged, because its version cannot be read. FORMATS could say that such a change needs a new number in `format`.
- `read` stops at one problem. As for the ledger, `verify` will need a function that goes on.
