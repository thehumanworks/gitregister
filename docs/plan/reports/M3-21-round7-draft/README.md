# Draft: drain model, round 7 (the rebase race)

Kept so that it is not lost. **Not for landing:** the lead did not check it, no code follows it, and it was written
before the integration of M3-21 to M3-25 on `main`, which has its own rule (D105). Its report and TLC numbers are the
model agent's claims; three configurations show no state count in its summary below.

---

MODEL: drain
STATUS: done, round 7. One rule did not meet the architect's condition as the program is today: a worktree that counts as busy "for the turn" can stay so for good. It meets it with two changes in the program (`turn-ends`, steps 7.11 and 7.12). All other rules meet it as they are. No rule needs a change of a format, a new state file or a new event, and none can lose a session. Order 10 is cheap in the architect's sense and is closed (step 7.10). All sixteen configurations pass.
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-LINEAGE-001

The whole report, with every trace, the texts for the specification, the twelve steps, the tests and the lines for `verification/models.txt`: `/home/user/gitregister/.work/model-drain/docs/plan/reports/MODEL-drain.md`. Everything down to its "Out-of-scope observations" is of round 7; the report of rounds 6 and 6b follows it.

**If a step 7.10 from my messages of 18:06 or 18:28 is anywhere, it has to go.** The one of 19:07 is right, and it is the one in the report. The two older ones would have broken the sentence of 5.4 "changes which commits are named as origins and never which sessions the new commit gets", and the test `a_temporary_commit_changes_no_session`.

## The condition: every wait has an end

- What did not meet it: an event that a round left alone (its worktree was busy, or it failed) waits today for the end of the turn, and a turn goes on for as long as commits come elsewhere. So a rebase that is over, or an event that failed, could wait for ever.
- The way out, `turn-ends`: after a round that left something alone, the drain of a hook gives `lock` back when there is more to do, and begins again. What it left keeps its place over the turns, or 10,000 such events would fill every batch. A turn that leaves nothing alone can still go on while commits keep coming, as today: nothing waits for its end.
- With it the pair that waits for the own event of its new commit ends after 60 seconds, or with that event (a minute, three drains or a day). The squash mates end after this drain and the next two. The worktree that counts as busy ends after one round and the wait for `lock` (up to 10 seconds). For each of them a scenario has the awaited event never arrive, and `EveryWaitEnds` holds. It bites when the way out is taken away (seven changes, 31 to 60 steps), and in `Drain.tla` `NoEventIsHeldUp` fails without `turn-ends` (117). The report has the table of all waits with what ends them in the program.
- Three waits have no bound, as before, and a person ends them: a pause, a rebase that somebody leaves in the middle, and a partial clone with a Git that is too old.

## What goes into M3-21

Seven rules. With all of them every promise holds, and without any one of them at least one breaks.

| Rule | What breaks without it |
|---|---|
| `list-again`: after both questions to Git, a round lists the queue once more. A rewrite of a free worktree that its own listing did not have, or the own event of a commit that one of its rewrites names, makes that worktree busy for this round | the fault of the packet, and a session that is lost for good after a stop, an `exec` line or an amend before the rebase |
| `turn-ends`: as above | the next round takes the event of the rebase alone |
| `unsure-stays`: a worktree of which nobody could say how it stands is busy for the rest of the drain | the same, after a question without an answer |
| `later-counts`: for a command that reads, a rewrite that came after its first look makes the worktree busy | a session is lost, without any race inside a round |
| `own-event`: a pair whose new commit is gone stays as long as that commit's own event | a session is lost (order 7) |
| `squash-stays`: what leads to the same commit as a held pair is held with it, for the drain | orders 8 and 9, now only for a command that reads in more than one round |
| `copied-at-once`: what the ledger has is copied at once, whatever keeps the old commit of a pair | orders 10, 11 and 13 |

New since the decision: order 11 (a round without room for one transcript), order 13 (the same with a squash that one session begins and a person ends) and order 14 (a listing that misses the event of an old commit). All three are closed by the rules above. Two limits stay. Order 12 is one of 5.4: an origin too many in a rare case, never a lost session. Order 6 is that of D56, point 6, and there a session can be lost for good, which D56 does not say today: when a batch ends inside the pairs of one rebase, some 10,000 events into the queue. Text (d) corrects it.

Step 10 of round 6b gets a point (e): `Matched::searches` asks whether any case with the worktree of `first()` has the session in its `search`. That is one line and takes the place of the implementer's `Carried.no_room`, which holds as well when it is read as "one of the commits that name it".

## What changed

Only these files, all in the clone `/home/user/gitregister/.work/model-drain`:
- `verification/models/drain/Rewrites.tla` and its nine configurations: new. The steps of Git and of a round interleave, with eighteen shapes of rebases and amends.
- `verification/models/drain/Drain.tla` and its seven configurations, one of them new (`Drain.broken.cfg`): the rules `found-for-first` and `turn-ends`, the promise `WhatIsLeftEndsTheTurn`, eight scenarios, and a command that reads in four older ones.
- `verification/models/README.md`: the index, with the name of the test that carries each promise.
- `docs/plan/reports/MODEL-drain.md`.

## Evidence

TLC 2.19 from the dev shell, two workers, other builds on the machine. No error in any of the sixteen configurations. The six fast ones ran once more on the files in the clone. The ten others ran on the same model, before the numbers were filled into its header. Distinct states:
- Fast gate: `Drain.cfg` 80,205 (depth 66, 68 s); `Drain.news.cfg` 68,290 (depth 146, 63 s); `Drain.files.cfg` 143,780 (depth 112, 89 s); `Rewrites.cfg` 293,132 (depth 82, 37 s); `Rewrites.reads.cfg` 174,726 (depth 51, 17 s); `Rewrites.ends.cfg` 77,314 (depth 69, 12 s).
- Full gate: `Drain.ends.cfg` 409,652 (depth 253, 21 min 57 s); `Drain.broken.cfg` ?; `Drain.full.cfg` ?; `Drain.files.full.cfg` ?; `Rewrites.batches.cfg` 852,809 (depth 98, 2 min 17 s); `Rewrites.full.cfg` 3,617,055 (depth 102, 12 min 27 s); `Rewrites.reads.batches.cfg` 3,834,042 (depth 104, 10 min 45 s); `Rewrites.reads.full.cfg` 1,888,130 (depth 84, 4 min 9 s); `Rewrites.twice.cfg` 146,270 (depth 117, 34 s); `Rewrites.two.cfg` 4,677,534 (depth 115, 12 min 1 s).

What bites:
- Without each of the seven rules at least one promise breaks. Without all of them, as the program is today: `NoTemporaryOrigin` after 14 to 16 steps in 13 shapes, `NoSessionIsLost` after 18 to 28 in six.
- 47 changes of `Rewrites.tla`, each in a copy, break a promise. The table is in the header of the model and in the report.
- The 123 older changes of `Drain.tla` were made once more. Twelve did not bite at first, because with `turn-ends` the drain of a hook has no later round in a turn in which something stayed. A command that reads has, and with one in those scenarios they bite again. So steps 1 to 3 and 5 of round 6b now matter for a command that reads only, and so does step 7.9. They have to stay, and their tests need such a command.

Git 2.56.1 and 2.34.8, tried in repositories under `mktemp -d`: `post-rewrite rebase` always runs while `rebase-merge` or `rebase-apply` is there, and Git waits for it. `--quit` and `--abort` run no hook.

## Not done / known gaps

- No test was run and no code was changed. That the program does what the traces say is by reading.
- `Rewrites.tla` has one worktree, one rebase (two in the shape `Twice`) and at most two temporary commits. Two faults at once were looked at in six shapes.
- By reading only: a pair whose old commit belongs to another busy worktree (step 7.10), and the place of what a pause keeps (step 7.12).
- The model says nothing of how often the race comes.

## Needs a decision

1. `turn-ends` with steps 7.11 and 7.12, in place of "busy for the rest of the turn". I recommend it: without it the condition is not met. It changes the drain's loop beyond the rebase.
2. "in name order" in the three steps of 5.1: a word for what the program does today, because the order is part of the protocol.
3. That the second listing also counts the own event of a commit that a rewrite names (order 14). I recommend it: the files are opened anyway, and without it a session can be lost for good, very rarely.
4. Order 12 as a known limit, with the words of text (h).

`verification/models.txt` needs the sixteen lines that the report gives. They take the place of the six of `Drain.tla`.

## Out-of-scope observations

- A commit that is set aside after three failures does not take its pairs along. When `repair` puts it back later, its links are recorded for the old commit, and the new one never gets them. The program does so today.
- The known limit "An old pair without a note" needs no kill. A round that lasts longer than a minute does it, too. Text (c) says so.

No stored memory was used, and nothing here needs to be saved to it.

GATE-BLOCKED: model only, no cargo gate was run
