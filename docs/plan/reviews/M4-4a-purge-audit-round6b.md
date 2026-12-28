# M4-4a (`purge`), round 6, points 11, 12 and 13: short re-audit

Date: 2026-12-28. Auditor: the `spec-auditor` of round 6, in its own clean clone (`.work/_scratch/audit-m44a-r6/tree`), with `m44a-r6-p11-13-delta.patch` applied on the staged state of round 6. The auditor writes no files; the architect saved its answer here and added the last section.

VERDICT: **FIX**, two narrow points. Findings 2, 3 and 5 of the audit of round 6 are answered in the code and held by tests. What is left:
- The command that the new advice names fails in the commonest case (finding 1).
- The implementer's own doubt is real: a second `--nothing-running` can delete the only copy of a commit (finding 2). That rule is older than this delta and needs a decision.

The delta was applied in the clone with `git apply --index`. The result has the same changed lines as `m44a-r6b.patch`.

| Point | Met | Tested | Evidence |
|---|---|---|---|
| 11, D96 point 8 (REQ-INST-006) | yes | yes | 228 trials with each Git, below |
| 12, hooks end | yes | by its nature only by hand | the hook was gone 370 s after its test was killed |
| 13a, the walk counts every object (REQ-STORE-007) | yes | yes | break `last-object-only` is caught now |
| 13b, who needs the pack | sentences true; **advised command fails** (finding 1) | yes, except the command itself | by hand, both Gits, text and `--json` |
| 13c, the five breaks | yes | yes | all five caught |

## Findings (most severe first)

**1. MINOR, but it defeats point 13b. `git … for-each-ref`, as advised, fails when the ref's own commit is only in the refused pack.**
- **Place:** `crates/cli/src/repair/leftovers.rs:177`.
- **Why:** Git's default format asks for the object's type.
- **What happens, both Gits:** status 128 and "fatal: missing object … for refs/heads/mine". The list stops there. 2.34.8 prints less of it than 2.56.1.
- **It happens for:** a ref of a person, a remote's copy, and a strange name under `sessions/`.
- **It works when** only a deeper object is missing. A garbage ref shows up as a warning. For `HEAD` the list works, but `HEAD` is not in it.
- **Fix, tried with both Gits:** `for-each-ref --format='%(refname)'` lists every ref and ends with 0. For `HEAD` the advice needs a word of its own.
- The test only checks that the words are printed. It should run the command.

**2. MEDIUM, rare, older than this delta. Two runs of `repair --nothing-running` delete a commit that a ref named (question 6).**
- **State:** memory is short, so a good pack is refused. Only `refs/register/sessions/cd` (in the way, D35) or a strange ref under `refs/register/tmp/` leads into it.
- **First run:** status 2. It says that the pack stays because a ref needs it, and in the same run it deletes that ref ("removed 1 ref in the way" or "removed 1 strange ref"). No name or ID is printed.
- **It then advises** "see that there is room in memory and on the disk, then run this again".
- **Second run with memory still short:** "removed 1 unindexed pack", status 0. The commit and its file are gone.
- **Control:** when the pack has its index, the same ref is deleted too, but the objects are still there after two runs.
- **Can a person still have wanted it?** Yes. A strange `tmp` ref can be a newer version's, as D35 itself says, and D96 point 3 says that every ref is somebody's work. If the pack is truly bad, nothing more is lost.
- **Possible rule, not tried:** while a refused pack stays, `--nothing-running` deletes no ref in the way and no strange ref, and says so.
- **Reproduction:** `d35.sh` in the auditor's scratch directory.

**3. MINOR. One new sentence has no test.** For a pack that only others need, `repair` leaves out "which then says what is lost, if anything is". With the sentence put back, all 93 CLI tests that the auditor ran pass (break `says-verify`). The product is right today.

## The questions

**1. Finding 2 of round 6: closed.**
- `index::a_damaged_pack_stays_whichever_blob_is_cut` fails with `=` in place of `&=`, and no other test in the selection does. It also catches `content-unread`.
- The other breaks of the walk (`missing-passes`, `walk-status`, `named-fails-passes`) are each caught by at least one test.
- The sweep again: the needed pack stayed in 152 of 152 trials with each Git. With nothing damaged it goes.

**2. The sentences are true.**
- **The register needs it:** in 114 trials with `--nothing-running` per Git (each of 38 objects cut, empty or gone), it always named the register and never "others".
- **Only others need it:** right for a remote's copy, `refs/heads/mine` (tip missing, only its file missing, garbage), `HEAD`, and a strange name under `sessions/`. When a remote's copy and a session of ours both need it, `repair` names the register.
- **The reason was not found out:** not reached by hand. The test `a_refused_pack_that_cannot_be_removed_is_needed_by_nobody` covers one way.
- **A remote's copy:** "neither the ledger nor a session of the register" is true, if one reads "the ledger" as this clone's own.
- **Names:** `repair` printed no ref name in any of these cases, text or `--json`. The advised Git command prints them, as it must.

**3. Point 11 holds, and the advice to move the pack is safe as worded.**
- 228 trials per Git, with and without the word: no "missing", no "damaged", no `update-ref`.
- In 24 of them (a cut or empty ledger blob) the line "captures cannot be compared … run 'gitregister verify'" still appears. That is finding 4 of round 6, which waits for point 10.
- **Moved out and put back,** with a new session imported in between: `repair` made the index, everything was valid and `verify` ended with 0. When the ledger itself is only in the pack, `import` fails the same way with the pack in place or moved.
- **After the move,** `repair` says what is missing and names `update-ref`. Only following that advice loses something, and the moved file still has it.
- "Move … and keep it" would be a little safer, because the text never says to keep the file.
- When only others need the pack, `repair` ends with 0 after the move and says nothing of their broken ref. The advice does not promise that it would.

**4. Finding 5: all five caught.**

| Break | Caught by |
|---|---|
| `first-words` | `index::what_git_said_of_the_pack_alone_is_the_reason` |
| `failed-is-no-wait` | `repair::beside_a_pack_that_git_was_not_asked_about_nothing_is_called_missing` |
| `refused-is-wait`, turned round | `repair::beside_a_pack_that_git_refused_nothing_is_called_missing` and one more |
| `any-error-waits` | `repair::beside_a_pack_without_an_index_no_ref_is_to_be_removed` |
| `named-twice` | `repair::a_pack_that_waits_is_named_once` |

In all 16 breaks were run: 15 caught, `says-verify` not. The auditor's own on the new code were sessions not counted as ours, the ledger not counted as ours, the old advice for a lost object, the gc file named again, and the ledger called missing. All five were caught.

**5. Point 12.**
- No expectation changed; the diff touches only the hooks and comments.
- The test process of `two_senders_and_a_purge_do_not_lose_the_remote` was killed while its hook waited. A `git push` and a `git-receive-pack` lived on, and nothing was left after 370 s. So a hook can outlive a killed test by about six minutes, not for good.
- The other five hooks were not tried that way.
- The loops without an end in `sync/answers.rs:346` and `sync/meanwhile.rs:210` are still there, outside this packet, as the report says.

**6.** See finding 2: yes to both parts, with both Gits.

**7. Changed expectations: none is bent.**
- The words "while a pack has no index" follow from point 11, because they now cover both kinds of pack.
- The four host tests expect the same as before and also who needs the pack, so they are stricter.
- In `a_damaged_pack_goes_only_when_every_ref_can_be_walked`, the broken `refs/register/sessions/ab/x` counts as "others". That is right, because it is no session's name.

## Out of scope
- `Needed` and `Tidied.needed` are new public API of the host crate, and point 13b needs them.
- No new command, flag, key or dependency. `forbidden.sh`, `perimeter.sh`, `deps.sh` and `req-trace.sh --required docs/plan/required.txt` end with 0.

## What was run and what was not
- **Ran:** host `lock` 16 and `store` (index, leftovers, unreferenced, commands) 56; CLI `repair`, `doctor`, `purge::left` 93; `purge::senders`, `purge::traces`, `install::news`, `amended`, `moved` 41. All passed. The trials by hand used a binary that the auditor built, with 2.34.8 and 2.56.1.
- **Not run:** Linux, `scripts/gate`, the whole suite, end-to-end and mutation tests, a real shortage of memory (a stand-in for `index-pack` fails). By hand only SHA-1 stores.
- **Refused:** nothing.
- **Disk:** `.work/_scratch/audit-m44a-r6/` holds 10 GB, 9.8 GB of it in `tree/target`. New there: `sweep4.sh`, `q.sh`, `d35.sh`, `mv.sh`, `hook.sh`, `fmt.sh`, `breaks3.py` and their logs.

## The architect's answers (2026-12-28)

The architect ran none of the above; it is the auditor's evidence.

1. **Finding 1: taken.** Point 14a of the packet: the advice names `git --git-dir=<store> for-each-ref --format='%(refname)'`, `HEAD` gets a word of its own, and the test runs the advised command with both Gits against a store whose ref's own commit is only in the refused pack. To the purge implementer, together with point 10.
2. **Finding 2: real, and it must be closed before the purge lands.** Deleting refs in the way and strange refs is on `dev` (D35); removing a refused pack that nobody needs comes with the purge (the words "unindexed pack" are in no file of `dev`). So the loss is made by the two together, and only the purge brings it. The possible rule is not given to the implementer yet: the store modeler gets the case first, in its round 7c (D66, and the lesson of round 7b that a cure is not taken before the model has it). Three candidates go to the model: (A) while a refused pack stays, `repair --nothing-running` deletes no ref in the way and no strange ref, and says so; (B) it deletes none of them that leads into a pack without an index; (C) it deletes them as today and a refused pack that a deleted ref needed is kept and named in the same and every later run until its index can be made. Point 14c of the packet is held open for the model's answer.
3. **Finding 3: taken.** Point 14b: a test for the sentence that is left out when only others need the pack.
4. **"Move … and keep it": taken**, with point 14a (one word in the advice).
5. Finding 4 of round 6 (the line about captures beside a cut ledger blob) stays with point 10, as said.
6. The auditor's `tree/target` (9.8 GB) stays until point 10 is audited in the same clone.
