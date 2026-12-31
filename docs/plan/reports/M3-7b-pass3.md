PACKET: M3-7b-scan
STATUS: done
REQS: REQ-PRIV-004, REQ-LINK-008, REQ-CAPTURE-007, REQ-CAPTURE-008, REQ-CAPTURE-010, REQ-NFR-005, REQ-NFR-007

Third and last pass, on the five points of the task. All five are done. Gate and end-to-end suite pass on the final tree. `nix build` passes from a copy of the tree, not in place: four new source files are not tracked yet, and Nix does not see them.

The architect has to stage:

- `/home/user/gitregister/crates/cli/src/drain/look/withheld.rs`
- `/home/user/gitregister/crates/cli/src/drain/history/oracle.rs` (test)
- `/home/user/gitregister/crates/cli/tests/cli/drain/excluded_since.rs`
- `/home/user/gitregister/crates/cli/tests/cli/scan/excluded.rs`
- this report

## What changed

### 1. A recorded session that `register.exclude` covers since

It gets no new link any more, from a drain or from a scan, whether its transcript is unchanged, gone, shortened, too large, unreadable, moved out of the agent's folder or held back by a pause. Links that exist stay.

- `drain/look/withheld.rs` (new) has the check. It asks the names that the stored facts have. It reads the stored transcript only when the facts cannot tell: they are partial or missing, or the session is of Antigravity. The answer is kept for the round, and without `register.exclude` nothing is asked.
- `look/facts.rs`: `stored_facts` gives none for such a session. `look.rs`: one field. `family.rs`: `member` and the search for a session without a file give `Excluded`.
- `scan_commits.rs`: a covered session counts as excluded. If that cannot be told, the scan does not link it, and a later scan can.
- `stated.rs`: facts also count as partial when an edit has a name that is not absolute. The facts drop such a name, but the exclusion has to look at it.
- `import/read.rs`: the check of the names is split off so that both can use it. Same behaviour.

The other branch adds the same `SessionFacts::parent()` in core `drain/facts.rs` at the same place, so expect a trivial conflict there.

### 2. Second look at F6 and F9

- **F6 is right; its code is unchanged.** New property test `history/oracle.rs`: random histories (several roots, merges, octopus merges, two commits of one parent with different files, shallow clones, SHA-1 and SHA-256, 260 commits asked at once) against a slow reference made from the trees.
- **F9 had one fault, fixed** in `core/src/scan/links.rs`. A marker without a session name belongs to the root of the family (ARCHITECTURE 5.2). When the root itself had done nothing in the worktree, the scan gave the marker to a sub-session or to nobody, while the drain gives it to the root. `members` now adds the sessions that started the chosen ones. Test: `a_marker_without_a_name_goes_to_the_root_of_the_family`.
- I read the rest of F9 (unknown, excluded, purged, of another clone, several events of one commit, waiting) and found it equal to the drain.

### 3. Black-box tests of scan

No failure, so I changed no test: `scan` 34 passed, `scan_commits` 21 passed, before my changes and again on the final tree.

### 4. What main brought

- `core/src/scan/captures.rs` now hands on the hash that the capture has made, as `round/finish.rs` does since M7-7. Before, the scan hashed each new transcript twice.
- `config.rs`: one blank line less. The merge had left two, and the format check fails on that.
- Nothing to change in the command table, `help`, `help --all`, the text of `init`, the dispatch, or how `scan` evidence is shown.

### 5. Texts

- `sessions`: "No session is recorded yet. '<program> scan --since <day>' records those that ran here since that day, and '<program> import <file>' records one from its transcript."
- `help resume`: "... What happened meanwhile was not noted; '<program> scan' finds the sessions and commits of that time."

## Evidence

- gate: `scripts/gate fast`: `RESULT: PASS` on the final tree (third run). The first failed in clippy only: a file mode in my test was not written in octal. The second passed; after it I replaced one test.
- e2e: `cargo build --workspace`, `cargo test -p e2e --no-fail-fast`: 562 passed, 0 failed. After it only files under `crates/cli/tests` changed.
- nix build: exit 0 (it also runs the unit and property tests) from a copy of the final tree in a throwaway repository with all files tracked. In place it fails to compile until the new files are staged (`E0583`, the module file is not there).
- red first: the first seven tests of point 1, the test of F9 and the two tests of the texts failed before their fix. For the three tests in `scan/excluded.rs` that I added after the mutation check, the evidence is the mutant that they catch. The hash of point 4 changes no result and has no test of its own.
- mutation check, by hand:
  - `family.rs`, `member` without the check after the look: caught by `a_recorded_session_that_is_excluded_since_gets_no_new_link` and four others.
  - Point 1: 14 single breaks and 2 double ones. Six single ones survived at first, so I extended the tests; four of them are caught now. Two survive:
    - `stored_facts` without its check: every caller asks as well. With the caller's check gone too, `a_session_of_which_the_exclusion_cannot_be_told_is_not_linked` fails.
    - `unless_withheld` that ignores an error: only a Git failure in the middle of a round gets there, and no test makes one.
  - F6: 6 breaks, all caught (one only after I improved the histories).
- verification: none beyond the small models in the gate. No `scripts/gate full`, no `cargo mutants`. No model is changed, and the code needs no step that `Scan.tla` does not have.

## Not done / known gaps

- A session of which this clone has no content (another clone captured it) cannot be checked against `register.exclude`. A marker that names it still links it.
- The check uses the snapshot that counts (the last capture of this clone, else the first current one), not every diverged one.
- With `register.exclude` set, a session with partial facts, and each one of Antigravity, costs one read of its stored transcript in a round. I did not measure it.

## Needs a decision

**Copied links.** After an amend or a rebase, the links of the old commit are copied to the new one, also for a session that is excluded now. The drain already did this for changed transcripts, and the scan does the same. ARCHITECTURE 5.3 says that no link names an excluded session; the task says that existing links stay. I left it. I recommend keeping it: the copy says nothing that the record of the old commit does not say, and without it an amend would lose a link that the user has not withdrawn. If you agree, 5.3 should say so.

## For the architect

Wanted text:

- ARCHITECTURE 5.3: "The exclusion is asked again of what the store has when the transcript is not read, because somebody can have set it since. The links that exist stay. When it cannot be told, no link is made." If you agree with the decision above: "A copy of a link for a rewritten commit is no new link."
- ARCHITECTURE 5.10: `scan` counts a recorded session that is excluded now under `files.refused.excluded` and not under `sessions.unchanged`.
- ARCHITECTURE, the list of commands (D63): "Recording" does not name `scan`. The program has it after `import`, and its test expects that.
- FORMATS section 6, `partial`: also true when a name that is not absolute was left out. Facts that were written before this change do not have that mark; for those sessions such a name is not seen until the facts are made again.

## Out-of-scope observations

- **A commit can lose a link without a word.** When the state file of a session is of a newer version and a marker names that session, the drain takes the commit from the queue without a link and logs nothing (seen once by hand, without `register.exclude`, so not from this change). The events of the session itself do wait for the newer version. It needs a downgrade to happen.
- The messages in `transcript/missing.rs` name only `import`; for a session that was never captured `scan` could help too.
- `/tmp` has about 1,300 empty `nix-shell.*` directories, left by `nix develop`. I did not delete them.
