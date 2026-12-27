# AUDIT: M3-20 round 4

State: `.work/accept-m320d` at `aadb25e` (all four rounds), read-only; builds in `.work/_scratch/audit-m320d/copy`.

**VERDICT: PASS with notes.** The finding of the audit of round 3 is closed. M3-20 can land without the two older faults, but one sentence about them is wrong: either can lose a link, not only make it late.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-LINK-008, REQ-CAPTURE-009: every event is decided by some drain, also when two drains take turns | yes, but for faults A and B, which are older | yes | With the old rule put back in `Carried::is_handled`, the three `turns::what_a_*` tests, the rewrite test and the new property (seed 677) go red |
| REQ-CAPTURE-008: a drain ends | yes | yes | `placed` settles nothing by itself; all 238 core drain tests pass |

## Findings

**1. MINOR, older than M3-20: faults A and B can lose a link.** The report of round 4 and M7-5 items 86 and 87 say "late, not lost". That holds only while the agent's file is still there when the commit is decided at last. When the file is gone by then, the commit leaves the queue without the link, although the store has the transcript that shows it. Reproduce with `ab_b` and `ab_a_by_command` in `.work/_scratch/audit-m320d/probes.diff` (core `turns.rs`). Their controls, without the fault, have the link in every case.

**2. NOTE: the condition for rewrites does change results, for the better, and no test holds it.** See answer 3. Reproduce: `rewrites-diff.py` beside the probes puts the comparison into a copy of the crate; seed 12066, size 10.

## Answers

**1. Is the finding closed?** Yes. My three core probes pass (killed with a marker, killed without one, giving way). So does my trial with the real shell and Git: after the other drain was stopped, the first drain's next turn decided the commit and the queue was empty. The implementer's CLI test of the same case passes too.

**2. Does the code do what the model does?** Yes for what `decided` on the disk says: `tried` decides, and only the place is carried. Two small differences, neither of which leaves a commit for good:
- When `tried` cannot be read, what was carried counts. The model leaves that case out.
- A placed commit that `tried` still names counts as awaited, also if its session is no longer open. The model would decide it at once; from reading, the next drain does it here.

`placed.clear()` after a round that did not reach the event: tried with 10,000 waiting commits, one behind them, and 10,000 or 10,001 new session events.
- The round that takes only session events also leaves the commits' names out of `tried`. So a later round judges them again, once, and does not take them for waiting.
- The drain ended after 2 or 3 rounds, in turns and not, and the commit behind was decided.
- With the last session event taken away by another drain in between, the drain did not stall, and the next drain decided the commit behind.

I found no endless drain: a placed event does not count against the room of a batch, and what settles is still noted once for each drain. Judging a commit again adds no second link (`to_add` asks the ledger; from reading).

**3. Rewrites: do the two conditions differ in a result?** `unreached` makes no difference: only commit events get into it (`round/commits.rs:127`). `placed` against `tried` does. I ran both conditions on the same generated histories, with more rewrites than the suite has:

| Histories | Conditions differed in | Another end |
|---|---|---|
| 60,000 without circles | 6,481 | 29: the same links, another queue or other events set aside |
| 30,000 with circles | 4,613 | 23; of the three that I looked at, one had other links, and there the new condition had two more |

In the smallest case (seed 12066) the old condition leaves a handled rewrite in the queue after its commit was decided. In the seven cases without circles that I looked at, the new condition never left more in the queue than the old one. The new condition is the right one. The surviving mutant is not equivalent, and seed 12066 can become its test.

**4. Faults A and B.** Both confirmed in core, and both are older: the same probes give the same results on `706e802`, before M3-20. The line of A came with 727ad3e.

| | Commit after five more drains | Next event, file grown | Day over | Day over, file gone |
|---|---|---|---|---|
| A, link by an edited file or a marker | still queued, but its link is written at once | done | done | link there |
| A, link by a `git commit` call without the commit ID | still queued, no link | link | link | **no link** |
| B, no marker | still queued, no link | link | link | **no link** |
| B, marker | still queued, link by the marker | full link | full link | only the marker's link |

A next event with an unchanged file does not help in any of them.

M3-20 can land without them: it did not make them, and I saw no difference before and after. Items 86 and 87 should say that the link can be lost.

**5. Rules.** Nothing bent. No expectation of an existing test changed. `next` in `turns.rs` asks twice, as the shell does, and the second call drops nothing that the first one kept. The four helpers in `ends.rs` only became public. No new `allow`, no loosened check. The new property says in its comment what it leaves out; that limit is as wide as faults A and B need, and should go with them.

## Not verified

- The fast gate, the end-to-end suite, the whole CLI suite, Linux, TLC, `cargo-mutants`.
- Two real processes: the other drain is stopped by unwinding inside the test process.
- A and B with the real shell, and whether `scan` or `repair` brings a lost link back.
- The 29 and 23 cases of answer 3 one by one; I looked at ten.
