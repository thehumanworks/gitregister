MODEL: announce

STATUS: done (round 4 of `store`: the words of D80 there, and a new model for D41)
REQS: REQ-CAPTURE-009, REQ-STORE-007

**In short**

- **(a) The text and the model do not differ.** D80 and the sentence in §5.1 say what `AGcCanBeAtWork` does. Only comments of `Store.tla` changed, and its two fast configurations have the same numbers of states as before.
- **(b) D41 has a model now**, `verification/models/drain/Announce.tla`. D41 keeps all that you asked for, **as long as no drain at work is older than an hour**.
- **"A file older than one hour is a killed drain's" is false for a drain whose machine slept.** Then the fault for which D41 was made is back: the end of a session is lost, and the session counts as open. The built program does it, in 20 of 20 rounds.
- Decision 1 is a rule that closes this without a clock: a drain's announcement is a directory, and each state file is renamed into its place out of it. The model has the rule, marked as proposed.
- **A correction to my round 3, for M2-9.** I said that one run of `repair --nothing-running` is enough, with locks and without. Without locks it is not, when a drain was killed in the hour before: by §5.1 `repair` drains first, and its own drain then gives way to the killed one's announcement. The model `store` has no announcements, so my trial could not see it. Decision 2 is half a sentence.
- Decision 3: `repair`, and `purge` as M4-4a builds it, change what a drain replaces and do not announce themselves.
- On the same file systems item 29 of M7-5 costs more: two hooks at once lost an event in 22 of 60 pairs. The model assumes that it is done, so it should come first.

"The text" below is ARCHITECTURE and DECISIONS on `dev` at ee6428b.

## What changed

In `/Users/tomas/experiments/gitregister/.work/model-store`; I staged nothing.

- `verification/models/store/Store.tla`, comments only. "Proposed" and "NOT IN THE TEXT YET" are gone and D80 is named. D41 points to the new model. One quotation of §4.3 has the words of D83 (`transcript --fetch` ends a cut merge too, which is the step the model has). The commit it names is ee6428b.
- `verification/models/README.md`: D80 in three rows of `store` (`RefsNameWhatIsThere`, `APackWithoutItsIndexStays`, `ADrainCanPack`), and eight new rows for `Announce.tla` after those of `Drain.tla`. The rest of the file is that of an older `dev`, so take these eleven rows and not the file.
- New, to be staged: `verification/models/drain/Announce.tla`, `Announce.cfg`, `Announce.full.cfg`, and this report.

**Why `drain/`.** The model is about drains, the queue and the state of a session; it has nothing of the store. It is a file of its own there, as `Scrub.tla` is in `purge/`: `Drain.tla` has one drain at work at a time and asks what a round decides, and here two to four are at work at once and it does not matter what they decide. The name is that of the code's module, `crates/cli/src/drain/announce.rs`.

One line of `Drain.tla` is out of date with it. In its header, for "File systems without locks (D35, D41), and what a killed writer leaves in the store beside the refs: the model `store`.":

```
\*   - File systems without locks, where two drains can be at work at once: `Announce.tla` beside this file (D41). What a
\*     writer removes there (D35), and what a killed writer leaves in the store beside the refs: the model `store`.
```

M7-5 item 89 is done with this model.

## Evidence

| Configuration | Gate | What it checks | Distinct states | Depth | Time |
|---|---|---|---|---|---|
| `Announce.cfg` | fast | the 8 promises, 3 worlds: a kill; a kill and an hour; two readers that come again and again, and an hour | 26,845 | 28 | 16 to 27 s |
| `Announce.full.cfg` | full | the 8, 5 larger worlds: two kills; a kill and an hour; three hooks; two hours; two readers, a kill and an hour | 367,578 | 35 | 7 min 9 s |
| `Store.cfg` | fast | as in round 3 | 184,885 | 81 | 15 s |
| `Store.ends.cfg` | fast | as in round 3 | 17,269 | 54 | 23 s |

No error in any. Two workers, beside the work of other agents (load 47 to 91). `Store.tla` without its comments is byte for byte that of `dev`.

**(a) `AGcCanBeAtWork` against D80 and §5.1.** Both say: no index while there is a `gc.pid.lock`, or a `gc.pid` younger than 12 hours, looked at just before the index gets its name; `repair --nothing-running` does not ask; until then the pack stays and nobody packs. The model is coarser in two places, and neither is a difference:

- The look and the rename are one step. D80 says "just before".
- "An hour passes" and "12 hours pass" are one step. With the hour alone as a step too, the 19 of `Store.cfg` hold (209,320 states in the small worlds, 543,530 in the large ones without locks).

**(b) What you asked for:**

| Your words | In the model | Fairness it needs |
|---|---|---|
| No two drains fold the same session's state at once | `NoTwoFoldAtOnce`, `WhoWritesHasSeenWhatIsThere`, `NoEventIsLost` | none; but the rule of decision 1, or no drain at work older than an hour |
| A killed drain keeps nobody away for longer than the hour | `AKilledDrainIsInTheWayForAnHour`, `NoFileWithoutItsDrain` | none |
| Events are not left for good when hooks or readers keep coming | `EveryEventIsTaken`, `ADrainEnds` | A drain that runs goes on; while events wait somebody comes again; time passes. Where two keep coming **at the same time**, also luck: both can give way each time, and nothing in the product makes one come alone |
| Two that start in the same instant both give way, and that is all | `WhoGivesWayTouchesNothing` | none |

**The fault** (`NoEventIsLost`, 15 states, world `Slept` without the proposed rule), as steps of the product:

1. The `start` of a session waits. A reader's drain announces itself, finds nobody, reads the queue and the state. Then its machine sleeps.
2. The session ends. The drain of that hook announces itself, finds an announcement that is older than an hour, takes it away, and reads `start` and `end`.
3. It replaces the state and deletes `end`.
4. The machine wakes. The first drain replaces the state with its own, which has only `start`. Nothing says any more that the session has ended.

The sentence that allows it is D41's "A file older than one hour is a killed drain's". Besides sleep, these do it: Ctrl-Z on a command that reads, a network file system or a Git that does not answer, a clock that is set, and two machines whose clocks differ by an hour.

*With the built program* (the code of `dev` today; `flock` made to answer "not supported"; temporary repositories): the drain of a `Stop` hook is held at its `git update-ref`, and the clock of the `SessionEnd` hook and its drain is 61 minutes ahead.

| | While the first drain is held | In the end |
|---|---|---|
| 61 minutes ahead, 20 of 20 rounds | phase `end`, no event waits | phase `stop`, no event waits, one line in the log about Git |
| the same clock, 20 of 20 rounds | the second gave way, 2 events wait | phase `end`, no event waits |

What it costs: the session counts as open, as after an agent that crashed, so what waits for it waits until the day has passed (§5.2). The store loses nothing. It needs a file system without locks and a drain that is stopped in its second of work; closing the lid right after an agent's turn is such a moment.

**It bites.** Each rule taken back, the others as they are, with the length of the trace in states:

| Taken back | What fails |
|---|---|
| nobody gives way | `NoTwoFoldAtOnce` 7, `WhoWritesHasSeenWhatIsThere` 12, `NoEventIsLost` 14 |
| a drain looks first and announces itself after that | `NoTwoFoldAtOnce` 7, `WhoWritesHasSeenWhatIsThere` 12, `NoEventIsLost` 15 |
| it reads the queue and the state before it looks | `WhoWritesHasSeenWhatIsThere` 13, `NoEventIsLost` 15 |
| its file goes before it has replaced the state | `EveryEventIsTaken` 15; without the proposed rule `NoEventIsLost` 14 |
| the events go before the state is replaced | `NoEventIsLost` 7 |
| a file counts whatever its age | `AKilledDrainIsInTheWayForAnHour` 7, `EveryEventIsTaken` 9 |
| a file goes whatever its age | `WhoGivesWayTouchesNothing` 6 |
| a drain that gives way leaves its file | `NoFileWithoutItsDrain` 7, `EveryEventIsTaken` 15 |
| a drain that gives way does the work all the same | `WhoGivesWayTouchesNothing` 7, `WhoWritesHasSeenWhatIsThere` 10 |
| a drain that ends leaves its file | `NoFileWithoutItsDrain` 9 |
| **the proposed rule (the text as it is)** | `NoTwoFoldAtOnce` 8, `WhoWritesHasSeenWhatIsThere` 13, `NoEventIsLost` 15 |
| of the proposed rule: nothing is read before the old announcement is gone | `NoTwoFoldAtOnce` 8, `WhoWritesHasSeenWhatIsThere` 13 |
| somebody replaces a state file and has not announced himself (`repair`) | `NoEventIsLost` 11, `WhoWritesHasSeenWhatIsThere` 17 |
| one drain has a lock, which the others cannot see | `NoTwoFoldAtOnce` 6, `WhoWritesHasSeenWhatIsThere` 11, `NoEventIsLost` 13 |
| a drain that runs need not go on | `EveryEventIsTaken` 18, `ADrainEnds` 17 |
| nobody has to come; no time has to pass | `EveryEventIsTaken` 13; 12 |
| the first piece of luck; the second; both | `EveryEventIsTaken` 15; 14; 16 |

The proposed rule was in force in all rows but its own and the one that says otherwise. By TLC's coverage every expression of every step is reached in the fast configuration.

**Trials**, on changed copies (`.work/_scratch/model-store/round4/final`: `variants.py`, `last.peel`, `last.trials`):

| What was changed | Promises checked | Result |
|---|---|---|
| the text as it is, and no drain at work older than an hour | all 8 | hold, 169,426 states |
| the listing looks at one file after another, in any order | 5 | hold, 11,568,402 states, small worlds |
| the old files are removed one after another | the 6 not about time | hold, 435,695 states |
| the state is read once and kept for all rounds, as the code does with `tried` | the 6 | hold, 421,982 states |
| a drain that gives way can ask again | the 6 | hold, 401,515 states |

## Needs a decision

**1. A drain whose announcement was taken away must replace nothing.** I recommend this text for §5.1, "Leftovers", in the place of "So a drain there announces itself first" to "like every other leftover with a name of its own":

> So a drain there announces itself first (DECISIONS D41): it makes a directory with a name of its own in `state/drains/`, lists `state/drains/`, and ends without touching anything when it sees that of another drain that is younger than one hour. What it replaces in `state/` it writes in its own directory first and renames from there. It makes that directory once, and takes it away when it ends. One that is older than one hour is that of a killed drain, or of one that stood still. Any drain takes it away before it reads anything: first what is in it, then the directory; when that fails, the drain gives way. A drain whose directory was taken away replaces nothing any more: its rename finds nothing to rename, it ends, and its events stay.

- *Why it holds.* The look and the replacement are one step of the file system. The names are the drains' own and never come again, so the race for which D41 rejects a directory with a fixed name is not there.
- *What it brings besides.* No promise rests on the length of the hour or on anybody's clock. A wrong `--nothing-running` can no longer undo a state file. A drain's temporary files have names of their own and go with the directory (M7-5 items 29 and 69, for drains).
- *What it costs.* About 100 lines without the tests, by my reading: `announce.rs`, `repair/drains.rs`, the three places where a drain writes to `state/` (`drain/round.rs:206`, `drain.rs:344` and `:351`), and `Host`. A round that takes longer than an hour is done again by the next drain; when every round takes that long and others keep coming, none is ever finished.
- *Two traps for the packet.* Every write and rename of `Host` makes a missing directory today (`before_write`, `create_parent`), and a drain would bring its own back: this needs a call that does not. And `announce` ignores an old file that it cannot remove; here it has to give way.

| Instead | Keeps the promises | Cost |
|---|---|---|
| the drain looks at the clock right before each replacement, and ends when half an hour is over | only while the time from the look to the rename and the difference of the clocks are less than half an hour together; otherwise `NoEventIsLost` fails (17 states) | about 15 lines |
| it looks whether its file is still there | no (17 states): a whole other drain fits between that look and the rename | |
| leave it, as a known limit in M7-5 | as in the fault above | none |

If the full rule is too much now, the clock is the next best. If you refuse both, the model loses one case of `WritesState`, `hours`, and a condition in two promises; that is a small round of mine.

**2. `repair --nothing-running` takes the announcements away before it drains.** §5.1, "The order of `repair`", lets it drain first and remove leftovers after that, and only Git's lock files go earlier. So after a killed drain, one run ends with the events still waiting (9 states). With the announcements taken away first, one run in which nothing is killed leaves no event (31,776 states; `word-drains-first` and `word-tidies-first` in `variants.py`). The words, in that paragraph:

> with `--nothing-running` its drain already removes Git's lock files and, where there are no locks, the announcements of other drains, so that one run is enough.

This belongs to M2-9 too: to the point about the drain that already removes Git's stale lock files, and to point 6 of "After round 3 of the model", the test from my trial, which needs the announcement of a killed drain in its case without locks. The code of `dev` still has the old order (`repair.rs:111`, then `:114` and `:123`) and does it right.

**3. Whoever changes what a drain replaces announces itself too, where there are no locks.** D41 says that `tried` "is written by one drain at a time now". That is not so:

- `repair` reads and replaces `state/tried` when it puts events back and an entry there has lost its event (`crates/cli/src/repair/events.rs`, `move_back`, "The lock is held"), also when the answer about the lock was "not supported". It can then undo what a drain wrote there meanwhile (`NoEventIsLost`, 11 states): a failed event is tried once more, or a commit for which there was news waits until the day has passed.
- `purge` in `.work/m44a` (`purge.rs:107`; `purge/events.rs`, "so no drain is reading them") goes on after the same answer and announces nothing. A drain at work can then write `state/sessions/<id>` of the purged session again, with its transcript path and directories. This is by reading, not tried; it is for M4-4a.

Smallest rule, to follow the text of decision 1 in "Leftovers": "`repair`, before it puts events back, and `purge` announce themselves in the same way, and say that another command is running when they have to give way." In the model each is then one more of those that come.

**4. "The events wait for the next hook or the next reader, which is the ordinary case of a busy lock"** is true of the next one *that comes alone*. I would add these words. With a lock a drain also asks again for up to 10 seconds, and here it ends at once. Asking again breaks nothing (trial above) and would help where Git runs two hooks right after each other (`git commit --amend`). Optional.

**5. For M7-5, not for now: a file system that has locks for one machine and none for another.** The drain with the lock announces nothing, so neither sees the other (6 states). Where `state/drains/` is there, a drain that has the lock could announce itself too.

**6. D41 does not say whose clock counts, nor what a time ahead of it means.** The code takes one that is more than an hour ahead for old (`a_drain_gives_way_to_a_young_one`). With decision 1 no promise rests on it; one sentence in D41 is enough.

The lines for `verification/models.txt`. They have to come in with the files, because `scripts/qa/tla.sh` fails on a configuration without a line:

```
fast verification/models/drain/Announce.tla Announce.cfg 26800 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour EveryEventIsTaken ADrainEnds
full verification/models/drain/Announce.tla Announce.full.cfg 367000 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour EveryEventIsTaken ADrainEnds
```

## Not done / known gaps

- M2-9's test of one run, without locks: see decision 2. The trial of round 3 stands for all that the model `store` has.
- The bounds: four drains at once, three events, two kills, two drains older than an hour. The model says nothing of more, and nothing of the code.
- The proposed rule is not built, so nobody has seen it on a real file system. It needs that a rename out of a directory that is gone fails, with whatever error. That is so on a local disk; I had no network file system to try.
- D41 rests on a listing that shows what another machine has made before. If a network file system shows an older one, nothing here helps. Not tried either.
- Two property tests are named in the README and not written: `drains_without_locks_in_any_order_lose_no_event`, and with decision 1 `a_drain_that_was_taken_over_replaces_nothing` (both for `crates/cli/tests/cli/drain/unlocked.rs`). `Disturbed` can run a second drain inside a call of the first and end it at any call, which is enough for the traces of the fault and of decision 1. No test there today lets an hour pass for a drain at work.
- I ran the configurations one at a time, not the gate; no cargo.

## Out-of-scope observations

- The cause that item 29 of M7-5 gives as likely is still in the code: `Temporary::open` (`crates/host/src/files.rs`) removes the shared name with `fs::remove_file(&path)?`, and the second of two writers gets "not found". Not run again.
- `docs/plan/reports/MODEL-store.md` still calls the rule of D80 proposed. It is the report of round 3, so I left it.
