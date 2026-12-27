MODEL: announce

STATUS: done (round 5: D85 is the text of the model; words only)
REQS: REQ-CAPTURE-009, REQ-STORE-007

**In short**

- `Announce.tla` and its README rows say D85 now. `Announce.cfg` gives **26,845 states** again. No step, promise or constant changed.
- **(a) The model has only the row in the table**, no `repair` or `purge` that gives way. For `repair` the row is enough. **For `purge` it is not**, and D85 point 3 lacks a condition there: a purge that stood still for an hour can say "finished" while a drain puts the state files back (15 states). That is worth a small round before M3-22 builds the purge half (decision 2).
- **(b) Yes.** The end of a session can be lost while a version of D41 and a new one run beside each other, and no hour is needed. No such version was released, so point 5 of M3-22 can stay as it is.
- **Five sentences of M3-22 would lead an implementer wrong** (rows 4 to 8). Row 4 is the worst: built as it is written, no drain ever finishes in a new clone.
- **Found on the way, for M4-4a, with locks too:** after a `purge`, the next turn of the same session brings one state file back. §5.6 and the model `purge` say that it does not (decision 1).

"The text" is that of commit e01424d. The two paragraphs of §5.1 are the same at d9d1749.

## What changed

In `/Users/tomas/experiments/gitregister/.work/model-store`; I staged nothing.

- `verification/models/drain/Announce.tla`: comments only. New in the header are the single steps of the file system, what the time of a directory is, the gap for `purge`, and a row for a name that comes again.
- `verification/models/README.md`: a copy of the main tree's at d9d1749, with four of the eight rows changed. The other four named no rule. The row of `NoEventIsLost` has the corrected check of row 8.
- This report. The line in `verification/models.txt` stays.

## Evidence

`Announce.cfg`: no error, 26,845 distinct states, depth 28, 18 s, on the final bytes. Without its comments the file is the main tree's, byte for byte. Every quotation in it is in the text. I did not run `Announce.full.cfg` again, because the steps are the same.

Trials, on changed copies (`.work/_scratch/model-store/round5/variants.py`). "The 6" are the promises that are not about time:

| What was changed | Promises | Result |
|---|---|---|
| write, rename, empty and remove are steps of their own; a removal can fail; a change in a directory makes it young again | 5 of the 6 | hold, 377,148 states |
| the same, and a drain goes on after a removal that failed | 3 | fail: 15, 18, 21 states |
| who gives way takes no old directory away | the 6 | hold, 369,748 |
| any drain can be taken for old at any moment, any number of times | the 6 | hold, 941,702 (worlds of `Announce.cfg`) |
| the same, with one reader; with two that keep coming at the same time | `EveryEventIsTaken` | holds, 228,969; fails, 19 states |
| a name comes again while its first owner still runs | 3 | fail: 10, 15, 17 |
| `repair` announces itself and puts events back | the 6; the 2 about time | hold, 721,818; 36,161 |
| `repair --nothing-running` typed while drains are at work | 3 | hold, 7,092,441 |

## Needs a decision

**1. May an event that comes after a purge leave a state file? (M4-4a; with locks too)** Somebody purges a session whose agent is still open, and the next turn ends. The drain drops the event and writes `state/sessions/<id>` again: the transcript's path, the working directories, the times. `status` says nothing of it, `repair` leaves it, and only a second `purge` removes it. Tried with the program of M4-4a as built at 07:34, in a temporary repository (`.work/_scratch/model-store/round5/real/later.py`).

§5.6 has such an event "dropped before anything else about it is judged". The code follows packet M3-5a, section 2, where "the state is written" first (`fold` in `crates/core/src/drain/round/mod.rs`, before the ledger is asked; it is on `dev`). The model `purge` promises "no state file" in `FinishedHereIsGoneHere` and leaves these events out, because "the next drain drops them".

- *Keep the file and say so* in §5.6 and in the model's header. It has names and times, no content. **I lean to this one.** The link decision asks the state which sessions are open in a worktree (`members` in `decision.rs`), also for a purged one.
- *Write no state for a purged session.* Then the text is true as it stands. But a commit that this session makes later is decided as if nobody else had been at work there, which could favour another session. That is by reading, not tried.

**2. (a) A purge without locks: one more condition, and a small round.** A drain is stopped by its rename. A purge does not replace, it removes, and nothing stops a removal. A trial with one session, the purged one, and the promise "once its file says that the removal here is finished, no state file of the session is here". A drain that knows of the tombstone writes no state in it, so decision 1 plays no part.

| Without locks, a purge that | Result |
|---|---|
| announces nothing, as M4-4a builds it | fails, 12 states |
| announces itself (D85 point 3), and no hour passes | holds, 138,121 |
| the same, and stands still for an hour | **fails, 15 states** |
| looks at its end whether its directory is still there, and if not leaves `here` in the file | holds, 2,742,352 |

The 15 states, as steps of the product:

1. A session ends. Before the drain of its hook begins, somebody types `purge` for it. The purge announces itself, finds nobody, and its machine sleeps for an hour.
2. The drain announces itself, takes the purge's directory away, and reads the queue and the ledger. There is no tombstone yet, so it captures the session.
3. The purge goes on: it writes the tombstone and removes the state files.
4. The drain writes its state files. By the code `state/facts/<id>` is one of them, with the paths of the files that the session edited.
5. The purge removes the events and says that the removal here is finished. Its check asks the store for objects, not for state files.

The round would also have to answer **what a purge does to the objects without locks**. §5.1 says that our own `gc` prunes nothing there, but for `repair --nothing-running`. §5.6 says that a purge removes the objects before it ends, and nothing of locks. An `import` or `sync` announces nothing, so D85 does not keep it away from the purge's `git gc --prune=now`. And Git does move a ref to a commit whose content is gone (tried with 2.56.1: it checks the commit only). The comment in M4-4a, "Git then refuses to move that writer's refs", is true of the commit alone.

I recommend the round: a purge without locks as a world of its own in `Announce.tla`, before the purge half of M3-22, which waits for M4-4a anyway.

**3. (b) An old and a new version beside each other: nothing to do.** The version of D41 leaves directories out when it looks (`announced`, "What is no file is none"). So it does not see a new drain at work, starts beside it, and nothing stops its replacement. The end of a session is lost after 14 states when the old one is a hook's drain, after 15 when it is a command that reads; the store loses nothing. The other way round is safe, because the new one sees the old one's file. It takes a file system without locks and both at work in the same second, and the README says "no release yet". If it ever matters: a new drain that also leaves a file of the old form is seen, and then the 6 hold again without an hour (169,426 states). Tried in the model, not with two programs.

**4. Words that should change.** For 4 to 8 it is the packet:

| | Where, and what it says | What is wrong | Words |
|---|---|---|---|
| 1 | §5.1, D85 point 3: `purge` announces itself | decision 2 | "It says that the removal here is finished only when its directory is still there; otherwise `here` stays in the file." |
| 2 | the same: only `purge` | every `sync` and `fetch` do the same removal, and so does a clone that a tombstone reaches (§5.6) | "whichever command does the removal here of §5.6" |
| 3 | §5.1, "The order of `repair`": the announcements go "before it drains" | `repair` now looks before it puts events back, so that is too late; D85 and M3-22 have it right. And its own drain would give way to `repair`'s own directory | "before it puts events back"; "its own directory goes before it drains" |
| 4 | M3-22 point 2: a call that "writes and renames without making a missing directory" | in a new clone `state/sessions/` is missing too. The rename then says "not found", as after a take-over (tried on this disk), so every drain ends and no event is ever taken | "without making its own directory again; that of the target is made as today" (`files::rename` does that) |
| 5 | M3-22, "Your choice: the names" | "the names never come again" (D85) is what the rule rests on: with one that does, `NoEventIsLost` fails (17 states). A process ID and a count come again; the name of today does not | "names that never come again, made by a call that fails when one is there" |
| 6 | M3-22 point 1: "the process ID and a count are at hand" | both come again, and two machines can have the same. `Temporary::open_apart` ends with an error when the name is there, so a killed program's leftover would cost a hook its event | "and takes the next count when the name is there" |
| 7 | M3-22 point 4: status 1 | §5.1 has 2 for a busy lock | 2 |
| 8 | M3-22, acceptance 2: the state "equals the fold of all events that came and no longer wait" | false after 8 states, with nothing wrong: a drain killed before it deletes an event leaves a state that knows an event that still waits | "knows every event that came and no longer waits; after one reader that comes alone, an hour later, it equals the fold of all that came" |
| 9 | §5.1: "the hour only says how long a killed drain is in the way" | a directory that nobody can take away (another user's, with something in it) keeps every drain away for good. Until now such a file was passed over. Giving way is right, but somebody has to see it | "`status` and `doctor` name one that cannot be taken away" |
| 10 | §5.1, M3-22 point 4: `repair` and `purge` "say that another command is running" | after a kill that is not so, for up to an hour. And it is open whether the rest of `repair` goes on; by the model `store` it may | the message names `repair --nothing-running`; "only putting events back waits" |

**What the model has differently, and nothing breaks** (trials above):

- "First what is in it, then the directory; when that fails, the drain gives way": one step here, together with the look, and it always succeeds.
- "Ends without touching anything": here a drain that gives way also takes the old directories away.
- "The time that the file system gives it" (D85 point 4) is the time of the last change in the directory. Here old stays old; in the product a drain becomes young again with each state file that it replaces. So D85's "a round that takes longer than an hour is done again" holds only for one that replaces nothing for an hour.
- "No promise rests on [...] anybody's clock" is true of the state. `EveryEventIsTaken` does rest on it: with clocks that are always more than an hour apart, two that keep coming at the same time take each other's directory away for ever. This belongs to item 94.
- The table of steps in M3-22: the model's names are `Announces`, `LooksAround` (which also takes away) and `GivesWay`. `DeletesEvent` is missing there: a drain that lost its directory after its last replacement still deletes its events, and has to.
- "Because they change what a drain replaces": so does `import` (`state/captured/<id>`), and a later step of `repair` removes such files. By reading, harmless, because the file only saves work.
- D85's "a wrong `--nothing-running` can no longer undo a state file" was in no model. It holds (above).

## Not done / known gaps

- The trials are as bounded as the model. The one of the purge has no store, no objects and no remotes, and one set for all state files.
- Decision 1 is one run of a program that another agent still changes.
- In the first trial a killed reader does not come again, and `AKilledDrainIsInTheWayForAnHour` is not checked, because a drain gives way there for a second reason too. The trial of the clocks was too large for the worlds of `Announce.full.cfg`; I stopped it after 20 minutes.
- Two sentences of the list are by reading only: `import`'s file is harmless; the rest of `repair` may go on.
- I did not run the gate, and no cargo.

## Out-of-scope observations

- `status` and `pause` call whoever is in `state/drains/` a drain (`drain::running`). With D85 point 3 it can be a `repair` or a `purge`.

---

The report of round 4, as it was. Its decisions are taken as D85.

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
