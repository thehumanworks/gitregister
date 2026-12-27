# Audit of M4-4a (`purge`), round 6

2026-12-27/28. The auditor read the patch `.work/_architect/m44a-r6.patch` (points 1 to 9 of round 6, on `d61ec9f`) in a clone of its own. Saved by the architect; the auditor writes no files. The architect's answers are at the end.

AUDIT: M4-4a (`purge`), round 6

VERDICT: **FIX**, narrow. No case lost a pack that a ref needs. I damaged every object in turn in four ways, with memory short and `--nothing-running`: the pack stayed in 152 of 152 trials with each Git. The fix is one missing test (finding 2) and three places where `repair` misleads the person (findings 1, 3, 4). Findings 1 and 4 could go into point 10 or 11, but neither point says so today.

| Requirement / decision | Met | Tested | Evidence |
|---|---|---|---|
| REQ-STORE-007, D96 points 1 and 6 (second try, `repair` only) | yes | yes | By hand with both Gits; breaks `person-tries-once`, `repair-tries-once`, `second-in-store` caught |
| REQ-INST-006, D96 point 2 (the walk reads everything) | yes | **in part** (finding 2) | 152 trials with each Git; `content-unread`, `missing-passes`, `walk-status` caught, `last-object-only` not |
| REQ-NFR-004, D96 point 3 (every ref and `HEAD`) | yes | yes | Cases A to D and N by hand; `tags-left-out`, `broken-own-only`, `head-missing-passes` caught |
| D96 point 4 (Git's reason) | yes | yes, one gap (finding 5) | "Out of memory, malloc failed" is printed; `raw-words`, `first-line` caught |
| D80 and packet point 5 (advice beside a pack that waits, `doctor`) | yes | yes, two gaps (finding 5) | By hand with both Gits, text and `--json` |
| REQ-INST-006, what `repair` says when it ends with 2 | **no** (findings 1, 3, 4) | no | By hand |

## Findings (most severe first)

**1. MAJOR (2.56.1 only). `repair` tells the person to delete a session's ref although the session is whole in a pack with an index.**
- **State:** every object is loose and in one good pack without its index. The loose copy of a snapshot's `manifest`, or of a session commit's `format`, is cut short.
- **What happens:** `repair` makes the index, then says in the same run: "missing in the store, or damaged there; … run 'git … update-ref --no-deref -d refs/register/sessions/…' and import the file again". Status 2. `--nothing-running` says the same, and `verify` ends with 1.
- **Following the advice costs the transcript here:** afterwards `verify` says "1 session has no transcript here".
- **Taking away only the cut loose file cures it:** the next `repair` ends with 0 and all sessions are valid.
- **How often:** 3 of my 38 objects, with each of two ways of cutting. With 2.34.8 all 38 end with 0.
- **Why it is not covered:** D96 point 8 and packet point 11 speak of a pack that Git *refused*. This pack has its index. The report's sentence ("a read stops at a copy that was cut") does not mention the advice. D96 says that `dev` has the same fault beside an indexed pack, so the patch did not bring it in, but this is now where the second try ends.
- **Place:** the advice comes from `crates/cli/src/repair/captures.rs`.
- **Reproduction:** `one.sh`, `sweep.sh`.

**2. MEDIUM. No test holds that the walk counts every object rather than the last one.**
- **Place:** `crates/host/src/store_io/index.rs:169`, `is_whole &= content.is_some()`.
- With `=` in place of `&=`, all 54 host tests and 93 CLI tests that I ran pass.
- The change is not harmless: a binary built with it removed the needed pack in 18 of 152 trials, with each Git.
- The test `a_damaged_pack_stays_beside_an_object_that_cannot_be_read` damages one blob per case, evidently the one read last. Cutting each blob in turn would close this.

**3. MINOR. "The pack stays, because the register cannot be read whole without it; … 'verify' says what is missing" can be untrue.**
- **Place:** `crates/cli/src/repair/leftovers.rs`, `WhyNot::Refused` with `is_alone`, and the packing step in `repair.rs`.
- When only `refs/heads/mine` needs the pack, `verify` ends with 0 and names nothing. The same text comes when `HEAD`, a broken ref of a person or a remote's copy keeps the pack; I did not run `verify` there.
- The person never learns that a ref of theirs is the reason. This follows from D96 point 3, which made such refs count.

**4. MINOR (2.56.1). Two other endings with status 2 mislead.**
- **Empty or garbage copy:** "`git gc` failed with status 128. Check the repository with `git fsck`, and its configuration …; run 'gitregister verify'". `verify` passes everything, and nothing says that a loose copy is damaged. It repeats at each `repair`. This is the state that waits for point 10.
- **Cut copy of the ledger's `format` or a session record:** "captures cannot be compared with the ledger … 1 thing remains that 'repair' cannot put right". The same run packs the store, and the next `repair` ends with 0. So the sentence is false, and this state is not in the report.

**5. MINOR. Five more breaks that no test catches.**
- `first-words`: the reason of the first try is printed instead of the second's.
- `failed-is-no-wait`: a pack with `WhyNot::Failed` does not count as waiting.
- `refused-is-wait`: a refused pack counts as waiting. Point 11 will touch this.
- `any-error-waits`: beside a waiting pack, damage other than "missing" is hidden too.
- `named-twice`: the pack is named again by the packing step.

**6. MINOR, older than this patch.** When `git for-each-ref` fails (a garbage `HEAD`), `repair` says "the refs of the store cannot be read" and also "sessions all valid" (`captures.rs`).

## The questions

**1. Round 5 findings**

| Round 5 | State | Held by a test that fails without the fix |
|---|---|---|
| 1, good pack deleted | closed | yes, except the gap of finding 2 |
| Case B, a person's ref or `HEAD` | closed | yes |
| 2, copies of a remote | closed | yes by reading (`every_ref_of_the_store_and_its_head_keep_a_pack` names one); I broke tags, not remotes |
| 3, sampled requests | closed: `(1, 5)`, comment says 1, 6 and 11 | is itself the test; the three `crosses_anywhere` tests pass |
| 4, advice beside a waiting pack | closed | yes (`cache-goes`, `events-tried`, `all-valid`, `until-swapped`) |
| 5, `doctor` | closed | yes (`doctor-order`, `doctor-more`) |
| 6, two uncaught breaks | closed | yes (`failed-goes`, `first-look`) |
| Question 1, Git's reason | closed | yes |
| Three hook tests | use `drains()`; they pass here | not run on Linux |

**2. Cases A to E, by hand.** A to D gave the same output with both Gits.

| Case | Result |
|---|---|
| A, own refs | stays; the index is made once memory is back |
| B, `refs/heads/mine`; `HEAD` with an ID; a broken ref of a person | stays, status 2 |
| C, a remote's copy | stays |
| D, a temporary ref | the pack goes with the ref, status 0 |
| N, needed by nobody | goes |
| E, damaged loose copy | index made, pack stays. 2.34.8: status 0. 2.56.1: see question 8 |

**3. The adaptation holds.**
- **By reading:** the host drops every `GIT_*` but `GIT_EXEC_PATH` and turns system and global configuration off. The later `--git-dir=/dev/null` wins.
- **By hand, through `repair`:** the user's environment had `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_CONFIG_COUNT` and `GIT_DEFAULT_HASH=sha256`. The index was made.
- **By hand, Git alone:** the command succeeds beside a damaged copy with each of `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_DIR` and `GIT_COMMON_DIR` set. I did not try a real global configuration file.
- **Temporary index:** `tmp_idx_…` has no `.idx` ending, so nobody takes it for an index. A planted one was swept by the next `repair`. Two `repair`s at once left one index and no temporary file.

**4. `prune-packed`.** Nothing is left in product code. The four uses in tests (`host/tests/store/untrusted.rs`, `plant.rs`, `cli/tests/cli/secrets.rs`, `purge/left.rs`) are test set-up and were all there at d61ec9f.

**5. Changed expectations.** Each of the seven follows from D96 point 1, 3 or 4, or from D80. None is weakened. `an_amended_commit…` also got two drains; it expects the same of the ledger.

**6. Breaks.** 31 ran: 24 caught, 7 not (findings 2 and 5, and the `HEAD` one). One more, without `--object-format`, did not compile, so I did not check it.
- **The implementer's uncaught break:** with real Git, a `HEAD` of `garbage`, `ref: foo` or nothing makes `git for-each-ref` fail with 128 earlier. The pack stays, status 2, with both Gits. So their belief is right and the line is only a second guard. `ref: refs/heads/none` counts as fine.

**7. Beside a pack that waits, both Gits, by hand** (this includes the trial that the implementer could not make).
- I tried `gc.pid` and `gc.pid.lock`; the only pack, and all objects loose too with an empty blob, a cut manifest, an empty ledger blob or a cut tree.
- `repair` never prints "missing" or `update-ref`. It names the pack, the file and how long it waits.
- `doctor` names both with full paths.
- `repair --nothing-running` makes the index: status 0 with `gc.pid.lock`. With `gc.pid` it is 2, and it says truthfully that packing waits.
- `verify` still calls the ledger and sessions missing in this state. The packet does not ask for more.

**8. Which states end with 2 that I saw**

| State | Said truthfully? |
|---|---|
| Pack waits for a gc | yes |
| `gc.pid` present, on a person's word | yes |
| Refused pack that the register needs | yes, except `update-ref` (point 11, known) |
| Refused pack that only somebody else's ref needs | no (finding 3) |
| `HEAD` unreadable | in part (finding 6) |
| 2.56.1, empty or garbage copy | no (finding 4) |
| 2.56.1, cut ledger blob | no (finding 4) |
| 2.56.1, cut manifest or `format` of a session | no, and harmful (finding 1) |

So more is hidden behind the known sentence. These are the states I tried, not a proof that there are no others.

**9. Rules.** `forbidden.sh`, `perimeter.sh`, `deps.sh` and `req-trace.sh --required docs/plan/required.txt` all end with 0. The patch adds no `allow` and touches no `Cargo.toml`, script or specification.

## Out of scope
- No new command, flag, key or dependency.
- `Leftovers::first` is new public API that `doctor` needs. The doc comment in `host.rs` had become untrue. Both are justified.

## Questions
1. Should D96 point 8 also cover finding 1: no `update-ref -d` while a loose copy may hide a whole object in a pack?
2. Should `repair` name the ref that keeps a refused pack when it is not one of gitregister's (finding 3)?

## What I ran and did not
- **Ran:** in my clone, host `lock` 16, `store` (index, leftovers, unreferenced, commands) 54, CLI `repair`, `doctor`, `purge::left`, `gc`, `lockless` 93, and `install::news`, `install::rewritten`, `crosses_anywhere`, `table` 26. All passed.
- **Not run:** Linux, `scripts/gate`, the whole suite, end-to-end and mutation tests, the whole sweep, a real full disk, a real file system without locks, a real `git gc` crossing a repair. By hand I used only SHA-1 stores.
- **Refused:** no command was refused in this round.
- **Left behind:** `.work/_scratch/audit-m44a-r6/` (7.3 GB, mostly `tree/target`), with the scripts `a.sh`, `e.sh`, `w.sh`, `n.sh`, `one.sh`, `sweep.sh`, `sweep3.sh`, `breaks.py`, `breaks2.py` and their logs. The clone has the patch staged and no unstaged change. The temporary repositories are gone and nothing of mine runs. I changed nothing in the main tree or in `.work/accept-m44a`.

## The architect's answers

1. **Findings 1 and 4 (Git 2.56, a damaged loose copy beside a whole packed one):** these are the state that round 7b of the model `store` is asked to cure (D96 point 7, packet point 10). Nothing is decided and nothing goes to the implementer before that round reports. When it does, point 10 must also say: beside a loose copy that cannot be read, `repair` names no `update-ref -d` and calls no session missing for good until the cure has run and the store was looked at again; and the two sentences of finding 4 become true ones. The auditor's scripts `one.sh` and `sweep.sh` are the trial to repeat. The auditor's question 1: yes in substance, with point 7, not as a wider point 8.
2. **Finding 2:** packet point 13(a): the test cuts every blob in turn.
3. **Finding 3, the auditor's question 2:** the sentence is made true and names no ref: when the register's own refs can be read whole without the pack, `repair` says that a ref or `HEAD` of the store that is not the register's needs the pack, and how to list them (`git for-each-ref` in the store), and does not point at `verify`. A name is not printed because copies of a remote carry names that a remote's side can influence (the rule of M4-5a round 3). Packet point 13(b).
4. **Finding 5:** packet point 13(c): a test for each of the five breaks.
5. **Finding 6:** older than the patch; M7-5 item 118.
6. Not checked by the architect: any of the auditor's trials. The 7.3 GB under `.work/_scratch/audit-m44a-r6/` stay until point 10 is in (its scripts are needed), then `tree/target` goes.
