MODEL: announce

STATUS: done (a small round, together with round 4 of `sharing`, 2026-12-28: a drain that packs, D102). The gate is red until `verification/models.txt` has the lines of `MODEL-sharing.md`, section 6.
REQS: REQ-CAPTURE-009, REQ-STORE-007, REQ-PRIV-002

The report is the first section of `MODEL-sharing.md`: section 3 has the trace and the rule, section 4 a trial with `Store.tla`, section 5 the runs and what bites, section 9 the words for packet M3-22 (its point 6 is answered there) and section 10 those for M3-23.

**What changed, in short.** `Announce.tla` has the packing of D102: a hook's drain that has written can find the store due, writes its note, packs, and writes the note again. From about 900 MiB of packs on that takes longer than the 10 seconds for which `repair` waits, and `repair --nothing-running` then takes the drain's directory away. **A drain that goes on in its place after its packing does a round beside that command, and nobody sees it** (new promise `WhoWorksHasItsPlace`, 24 states, no kill, no hour, no wrong word). So without locks it begins a new turn instead, with a new directory, and it ends where the rename of a note finds nothing to rename. The older worlds have the same states as before. D101 changes nothing here.

---

The report of the small round beside 7b of `store`, as it was. Its rows of the README and its lines are in.

MODEL: announce

STATUS: done (a small round beside 7b of `store`: D94 is the text). Nobody asked for it; it can be left out without harm to `Store.tla`.
REQS: REQ-CAPTURE-009, REQ-STORE-007, REQ-PRIV-002

**Why.** The header still called two rules proposed that D94 has decided. And in most worlds a removal still announced itself, waited and looked at its own directory. Of the 12 worlds with a removal that check states, 3 had one that does none of these (the field `quiet`), and of the 5 that check the promises over time none. So over time the gate did not check what D94 point 1 decides.

**What changed**

- `Announce.tla`: a removal (`purge`, `sync`) deletes the state files and then the events, whoever is at work. Only `repair` announces itself, waits, takes announcements away and looks at its own directory. The field `quiet` is gone, and with it the worlds that were there twice.
- In their place the fast gate has one world more (a `sync` brings the tombstone beside a hook and a reader, and an hour can pass), and in the world with `purge`, `sync` and `repair` an hour can pass too.
- Drains alone are as before, to the state (26,845 states in `Announce.cfg`).
- The configurations are the same files. `verification/models/README.md`: two rows.

**Every promise holds**, on the final bytes, with two workers:

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Announce.cfg` | fast | 26,845 | 28 | 37 s |
| `Announce.purge.cfg` | fast | 281,344 | 48 | 12 s |
| `Announce.ends.cfg` | fast | 16,602 | 40 | 21 s |
| `Announce.full.cfg` | full | 367,578 | 35 | 1200 s |
| `Announce.purge.full.cfg` | full | 3,255,370 | 80 | 120 s |

The large configuration for removals has fewer states than before (4,732,175), because a removal without a directory has fewer steps. The lines for `verification/models.txt` are in `MODEL-store.md`.

**To leave it out:** keep the main tree's `Announce.tla`, and run `python3 .work/_scratch/model-store/round7b/report/readme7b.py without`. That writes the README in my copy without the two rows. Of the lines for `models.txt` take only those of `Store.tla` then.

**Every rule about `repair` and a removal, taken back again**, 14 rows of the header's table: each fails as before. A removal that ends itself now fails after 12 states (17 with all that D89 had). When `repair` gives way at once, it can lose every time (a loop of 20 states in this run, 19 in round 7).

**Not closed**, as D94 says: two commands that replace `purging/<session id>` at once.

---

The report of round 7, as it was. Its decisions are taken as D94.

MODEL: announce

STATUS: done (round 7: D89 is the gated text of `Announce.tla` and `Store.tla`). Two decisions are open, and M4-8 should not be built before them. Part B and your three later questions are in `MODEL-store.md`.
REQS: REQ-CAPTURE-009, REQ-STORE-007, REQ-PRIV-002

**In short**

- **D89 points 5, 6 and 7 are in the model and hold.** `repair` waits as a removal does (part A).
- **One sentence of D89 does not hold: a `purge`, `sync` or `fetch` cannot end a removal itself, whatever the store answers.** Each model has a trace (17 and 20 states) without a wrong word of a person, and the built purge of M4-4a does the second one. The rule I propose: without locks only `repair --nothing-running` takes `here` out (decision 1). A removal then needs no announcement, no wait and no look at its own directory, so M4-8 gets smaller.
- **The steps of `repair --nothing-running` need a wait at the beginning, another order, and another sign for a gc at work** (decision 2). The text for §5.1 is below, ready to paste.
- **"No writer changes" is not right:** `sync` and `fetch` need the look for a lock file that `fast-import` has (row 6).
- With that both models hold, with a kill and an hour here, with two kills in the store.

The text that I read is that of commit 1ba8914. The header of `Store.tla` names 1ba8914 and that of `Announce.tla` 049ced5; `docs/spec` is the same in all of them.

## What changed

Take the files from the working tree of `/Users/tomas/experiments/gitregister/.work/model-store`; its index has older versions, and the new `.cfg` files are untracked.

- `verification/models/drain/Announce.tla`: the wait; `repair`, with the person's word and without it; who ends a removal, and that `repair --nothing-running` waits before it takes announcements away (both proposed, and marked so); a world field for a removal that announces nothing. A new promise, `WhatWasSetAsideComesBack`.
- `Announce.cfg` and `Announce.full.cfg` name `SpecOfDrains` now. TLC takes twice the time for each "somebody comes again and again", so the worlds of drains alone have only the two that they need, and those with a removal the two about `repair`.
- `Announce.purge.cfg` is now about states and steps only. New: `Announce.ends.cfg` (fast) has the promises about time. `Announce.purge.full.cfg` is the same file with other worlds behind its name.
- `store/Store.tla` and its configurations: `MODEL-store.md`.
- `verification/models/README.md`: the main tree's of today with my rows changed. The tests of the removal are named for M4-8 and no longer for M3-22.

Lines for `verification/models.txt`, all that change or are new (those of `Announce.cfg` and those of `Announce.full.cfg` stay as they are):

```
fast verification/models/drain/Announce.tla Announce.purge.cfg 219000 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain FinishedHereIsGoneHere WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour
fast verification/models/drain/Announce.tla Announce.ends.cfg 16500 TypeOK EveryEventIsTaken ADrainEnds ARemovalIsFinished WhatWasSetAsideComesBack
full verification/models/drain/Announce.tla Announce.purge.full.cfg 4730000 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain FinishedHereIsGoneHere WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour
fast verification/models/store/Store.tla Store.cfg 189000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.purge.cfg 186000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted FinishedHereIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.ends.cfg 25200 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.full.cfg 2740000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.purge.full.cfg 4730000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted FinishedHereIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.ends.full.cfg 521000 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
```

## Evidence

On the final bytes, no error in any:

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Announce.cfg` | fast | 26,845 | 28 | 32 s |
| `Announce.purge.cfg` | fast | 219,825 | 57 | 11 s |
| `Announce.ends.cfg` | fast | 16,557 | 40 | 22 s |
| `Announce.full.cfg` | full | 367,578 | 35 | 643 s |
| `Announce.purge.full.cfg` | full | 4,732,175 | 80 | 158 s |

I measured the whole table of the header of `Announce.tla` again. The rows about a removal and `repair`:

| Taken back | Fails |
|---|---|
| a removal ends itself, as D89 has it | `FinishedHereIsGoneHere` 17 |
| the same, and it announces nothing | `FinishedHereIsGoneHere` 14 |
| the same, and it does not look at its directory | `FinishedHereIsGoneHere` 14 |
| `repair --nothing-running` announces nothing | `FinishedHereIsGoneHere` 16 |
| it does not look at its own directory at the end | `FinishedHereIsGoneHere` 19 |
| it looks, but before it removes the events | `FinishedHereIsGoneHere` 19 |
| a removal or `repair` goes on beside those that it sees | `NoTwoFoldAtOnce` 7, `WhoWritesHasSeenWhatIsThere` 11, `NoEventIsLost` 13, `FinishedHereIsGoneHere` 18 |
| it removes the events that were set aside before those that wait | `FinishedHereIsGoneHere` 43 |
| it forgets the events that were set aside | `FinishedHereIsGoneHere` 16 |
| D85 point 1 is not there for a drain | `WhoWritesHasSeenWhatIsThere` 12, `NoEventIsLost` 14, `FinishedHereIsGoneHere` 19 |
| a drain writes `captured/` and `facts/` also for a session that it knows to be purged | `FinishedHereIsGoneHere` 26 |
| `repair` puts events back and announces nothing | `NoEventIsLost` 11, `WhoWritesHasSeenWhatIsThere` 17 |
| the promise without D87 point 1: no event at all; no state file at all | 19; 26 |
| nobody types `repair --nothing-running` | `ARemovalIsFinished` 11 |
| nobody types a plain `repair` | `WhatWasSetAsideComesBack` 11 |
| no time has to pass | `EveryEventIsTaken` 14, `WhatWasSetAsideComesBack` 12 |

**Part A: what `repair` does.** The same wait, with the word and without it. When `repair` gives way at once it can lose every time beside an agent whose hooks come one after another: a loop of 19 states, as for `purge` (27). With the wait it comes through. The sentence of §5.1 should therefore begin "A removal and `repair` do not give way at once: each keeps its directory and waits [...]" (with decision 1 only "`repair` does not give way at once: it keeps its directory and waits [...]").

## Needs a decision

### 1. Who ends a removal where there are no locks?

The text lets each command that does the removal here take `here` out when the store has nothing left (and its own directory is there). Two traces against it.

*The store* (20 states, no kill, no hour):

1. An `import` of the session reads the ledger. There is no tombstone.
2. `purge` writes its file and the tombstone, removes everything, asks the store, finds nothing, takes `here` out, and ends with status 0.
3. The `import` writes its objects. Its transaction is refused, it reads again, sees the tombstone and says "purged: not captured".
4. The transcript is in the store. No file says so, so no later command looks.

I ran it with the purge that M4-4a has built (a copy of the binary in `.work/accept-m44a`, all locks answered "not supported", the `import` held before its `fast-import`): `purge` ended with 0 and left no file, the `import` ended with 0, and 12 objects stayed that no ref names, one of them with text of the transcript.

*The files* (17 states, one hour):

1. A plain `repair` lists the events that were set aside, and stands still for an hour (a machine that sleeps).
2. `purge` takes its directory away and removes the events that wait.
3. `repair` goes on and moves an event of the session from `events/failed/` back to `events/`. That is a rename in `events/`, so it asks for no directory.
4. `purge` removes `events/failed/`, finds its own directory, and says "finished". The event is still there.

- **Only `repair --nothing-running` takes `here` out.** Holds in both models. With the person's word neither the `import` nor that `repair` is at work. **I lean to this.** What it costs: a clone whose store was clean at once needs the command too. That is every clone that knows the session from a ledger and never had its transcript, after each purge of a colleague. D89 names that cost already ("one command for each purge and each clone"), and one run finishes all files. What it saves: the announcement, the wait and the look of `purge`, `scrub`, `sync` and `fetch`. In the worlds in which a removal announces nothing and goes on whoever is there, every promise holds. And `transcript --fetch` can work there (`MODEL-store.md`, the third question).
- *The writer says it.* That is your note of D93, for every writer that brings content of a session: `import`, a hook's drain, `transcript --fetch`. It writes a file of its own before it asks the ledger, and takes it away when its ref is there. A removal then ends itself when the store is clean (what only a temporary ref reaches counts as left) and no such file of the session is there. `Store.tla` holds with that (six worlds, two kills, 700,381 states; not in the gate). A person is needed only where a writer of that session was cut short or overtaken. It is more to build, in the path of every capture there, and the trace of the files stays. (For that one I found no order that works: when `repair` puts the event back through its own directory, in two steps, a drain can move it aside again in between, and `repair` then deletes it, `NoEventIsLost` after 25 states.)
- *Accept both.* The event has no content, and the next drain drops it. The objects do.

### 2. The order of `repair --nothing-running`, and what tells it who is at work

Three faults of the five steps, each with a trace:

- *The sign of a gc.* D89 goes by `refs/register/ledger.lock`. A gc of a killed drain or of a plain `repair` leaves no such file, and beside it the command can cost a record or the store (`MODEL-store.md`, your first question).
- *Announcements go at once.* That of a hook's drain that began a moment earlier goes too, and what this drain has in the store is then taken for leftovers: `OnlyLeftoversAreRemoved` fails after 16 states, and the ledger names what is gone after 30. No person sees such a drain. So the command waits first, like the others. Cost: 10 seconds after a drain was killed.
- *What killed writers left goes last.* It has to go before the removal (rows 4 and 5).

The text for §5.1, "The order of `repair`", from "Where there are no locks" to "(DECISIONS D35)":

> Where there are no locks, `repair --nothing-running` is also what removes the objects of a purge or a scrub, and only it says that the removal here is finished (§5.6; DECISIONS D89). Its order is another: (1) it announces itself and waits, 10 seconds at most as above, until those are gone that it saw at its first look, and only then takes away what is left of these: a hook's drain that began a moment before is at work, and the person does not know of it; (2) it makes sure that no `git gc` is at work, because one goes on when its command is killed: a `gc.pid.lock` goes on the person's word, and when there is a `gc.pid` it runs `git gc` with `gc.pruneExpire=never` and `gc.packRefs=false`. Git takes over the file of a process that has ended and refuses beside one that lives, so when a `gc.pid` is there afterwards, the command ends with status 2 and has removed nothing (the status of that gc does not say it: it fails too in a store in which a needed pack has lost its index); (3) it removes what killed writers left, Git's lock files and the temporary refs too, and gives a pack without its index its index; (4) it does the removal here for each file of `purging/` that has `here`; where the ledger has no tombstone yet, it goes on from the file as `purge` does (§5.6, "A purge that was cut short": the remotes are looked up again, then the tombstone, then the removal), and a scrub's file without its tombstones stays and is named; (5) when there was such a file, or there is something to pack, it makes `refs/register/ledger.lock` and runs `git gc` with `gc.packRefs=false` and `--prune=now`, or with `--prune=2.weeks.ago` when no file has `here`; when that has ended it asks the store (§5.6), takes `here` out, and takes its lock file away, also when that gc failed; (6) then it puts events back, drains and does the rest, as without the option: others can be at work by now, so nothing more is done on the person's word, and a gc that it still runs drops nothing. While the lock file is there a writer fails before it makes an object: without locks each one looks for a lock file of Git before `fast-import` (DECISIONS D35) and before a `git fetch` into the store. A command that was killed with the lock file there keeps every capture waiting until it is run again, as a killed writer's lock file does (DECISIONS D35).

*The alternative* is D89's order with the look for `gc.pid` added to its step 2. Then the fault of row 4 stays: a killed Git that left the lock file of the session's ref keeps the purge open for ever.

## The sentences against the model

Rows 1 to 12 and row 24 have a trace or a trial behind them, the others are words. "The text below" is that of decision 2.

| | Where, and what it says | What is wrong | Words |
|---|---|---|---|
| 1 | D89 point 1; §5.6 "`here` then stays in the file while the store has an object that no ref of gitregister reaches", "leaves it only when two things hold, and without locks a third"; FORMATS §6 `purging` | decision 1: 17 and 20 states | §5.6, both places: "Without locks it stays in the file whatever the store answers, the command ends with status 2 and names `repair --nothing-running`, and only that command takes it out (§5.1, "The order of `repair`")." FORMATS: "without locks only `repair --nothing-running` drops it" |
| 2 | §5.1, the order, (2): "when `refs/register/ledger.lock` is there [...] it runs `git gc` first" | the sign of a gc is `gc.pid`. The gc of a killed drain leaves no `ledger.lock`: 18, 9 and 30 states | step 2 of the text below |
| 3 | §5.1 "Leftovers" (D80): "`repair --nothing-running` does not ask" | right with locks, wrong without: the first question in `MODEL-store.md` | "`repair --nothing-running` does not ask; where there are no locks it has made sure before that no `git gc` is at work (below, "The order of `repair`")" |
| 4 | the order, (5): what killed writers left goes "last" | the content of the session stays under the temporary ref of a killed `import`. That is a ref of gitregister, so the store answers "nothing left", and `here` goes: 27 states. And a killed Git that left `<session ref>.lock` makes the transaction of step 3 fail each time, so step 5, which would remove the file, is never reached: a loop | step 3 of the text below |
| 5 | the order, (5): "its drain and the rest of `repair` come last", with the person's word | others come once the lock file is there, and the word is then no longer true: `repair` removes the temporary refs of a live `import`, 39 states (a `sync` 38, a drain 41) | step 6 of the text below |
| 6 | the order: "so no writer changes for this"; D89 point 4, the same; §5.1 "Drain", step 2: Git's refusal "is what a removal without locks rests on" | Git refuses only as long as the file is there. A writer that made its objects under it moves its ref afterwards. What carries the rule is the look of D35 *before* objects are made, and `sync` and `fetch` do not have it: 31 states | "While that lock file is there a writer fails before it makes an object: without locks each looks for a lock file of Git before `fast-import` (DECISIONS D35) and before every `git fetch` into the store." The same sentence in §5.5, before step 1 |
| 7 | §5.6 "What the store is asked": "for every object that no ref of gitregister reaches"; the order, (4) | Git shows no object of an unfinished file, and such a file can have the whole transcript. A person's `git gc` that is killed after a purge has looked for leftovers leaves one, and the purge says "finished": 28 states, with locks. `git gc --prune=now` does not help: 2.56.1 leaves a `.tmp-<pid>-pack-*.pack` where it is (2.34.8 removes it) | §5.6: "What a killed Git left under a temporary name, and a crash report (§5.1, "Leftovers"), keep the removal open as an object does when they are there then, because Git shows nothing of them. The next run removes them first." |
| 8 | the order, (3): "it does the removal here for each file of `purging/` that has `here`" | after a kill between the file and the tombstone the ledger has none, and the ref would go without it: 7 states | step 4 of the text below, and in §5.6, "A purge that was cut short": "every later command goes on from: `purge` of the session, every `sync` and every `fetch`, and without locks `repair --nothing-running`". A scrub's file without its tombstones is the exception (row 19) |
| 9 | §5.1 "Packing": gitregister's own gc has `gc.packRefs=true` | under `ledger.lock` its `pack-refs` fails; 2.34.8 then ends with 128 beside a stale `packed-refs.lock` and removes nothing | "[...] `gc.packRefs=true`, and `false` for the two of `repair --nothing-running` without locks" |
| 10 | the order: "When Git refuses the gc because one is at work, the command ends there with status 2 and the lock file stays" | right for a file that it found, wrong for its own: no gc of its own is under it, and capture would wait for nothing | "[...] ends there with status 2. A lock file that it found stays; one that it made goes" |
| 11 | the order, (4): "takes the lock file away when that has ended, asks the store" | no promise breaks, but what an `import` writes in between has no ref yet and keeps `here` for nothing | ask first, then the lock file goes |
| 12 | the order, (1): "it takes all announcements away, makes its own, and gives way when somebody has come since" | a hook's drain that began a moment before the command is at work, and no person sees it. Its announcement goes, and what it has in the store is taken for leftovers: `OnlyLeftoversAreRemoved` fails after 16 states, and the ledger names what is gone after 30 | step 1 of the text below |
| 13 | §5.1 "Packing": "it prunes nothing, but for `repair --nothing-running`" | only its gc under the lock file may drop something; the one of "the rest of `repair`" runs beside others | "[...] but for the one that `repair --nothing-running` runs under `ledger.lock`" |
| 14 | D89 point 3: "It holds with locks too, by the same reasoning" | it holds, for another reason: with locks a gc that outlived its command still has the lock, so the command would not get it. There removing `gc.pid` on the word breaks nothing (14,210 states), and leaving it costs up to 12 hours without packing | either keep it and say that, or let the word remove it where there are locks. I would keep it: one rule |
| 15 | §5.1: "A removal does not give way at once", and `repair` "ends as one that meets a busy lock" | part A | "A removal and `repair` do not give way at once: each keeps its directory and waits [...]" |
| 16 | §5.6: "first those in `events/` and then those in `events/failed/` (a drain that lost its directory can still move one into the second while the removal is in the first)" | the right way round for a drain (43 states the other way). `repair` moves events the other way; the order cannot help there, decision 1 does | add: "(`repair` moves them the other way: that is one reason why only `repair --nothing-running` ends a removal)" |
| 17 | §5.1: "The directory, the rename out of it and the announcement of `repair` and `purge` are to be built by packet `M3-22`" | that of a removal is in M4-8, or nowhere with decision 1 | "[...] the announcement of `repair` are to be built by packet `M3-22`" |
| 18 | §5.1 "Packing": "`purge` and `scrub` prune on their own (§5.6)" | only with locks | "with locks" |
| 19 | §5.6: "The same holds for every `sync` and `fetch` that does the removal here, and for a scrub" | right for `sync` and `fetch`. For a scrub it is right about objects and says too little: `repair` cannot finish a scrub's file whose tombstones are missing (D89 says so, step 3 does not), and no sentence says which state files a scrub removes | "[...] and for a scrub once its tombstones are written; before that `repair` leaves its file alone and names it" |
| 20 | D89 "Not closed": "or an `import` that begins before the lock file is there" | the same holds for `link`, `sync` and `fetch` | "or any command" |
| 21 | M2-9 design 1: "`repair --nothing-running` removes the file" (`gc.pid`) | D89 point 3 took it back | strike it; and design 1 of the round after D80, "does not ask": row 3 |
| 22 | M4-8 design 1: "`purging/<session id>` is read again right before `here` is taken out" | enough for the trace that I saw (a `sync` notes a remote while the removal is at work). Two replacements that cross after that read still lose one, a smaller window. With decision 1 it moves to `repair --nothing-running`, which nobody is beside | |
| 23 | nothing says it | when somebody kills the `git gc` process alone, its `git repack` goes on, with both Gits, and `gc.pid` then names an ended process. No look sees that. With locks the child still has the lock | D89 "Not closed", one sentence |
| 24 | §5.5, step 4: a purge tombstone "gets its file before any ref moves, unless this clone has nothing of the session"; §5.6, "A clone needs no file" | without locks an `import` of that very session (or a hook's drain that captures it here for the first time) can be at work, and nobody sees it. Its objects stay, and no file says so: 17 states, no kill. It takes a clone that hears of the session and of its purge in the same merge, at that moment | I would accept it and say it in M7-5: a file for every purge that a new clone hears of costs more |

Right as they stand: D89 points 2 (that the file is needed), 5, 6, 7 and 8, D87 point 2, D90, and in §5.6 "whoever writes to it holds its lock or keeps what it writes under a ref of its own", because the paragraph says at its end that it does not hold without locks.

## For packet M4-8

Its "Model" section, to replace the one that is there (it has decision 1 and the new order in it):

> The files: `verification/models/drain/Announce.tla` (`Announce.purge.cfg`, `Announce.ends.cfg`, `Announce.purge.full.cfg`). Steps: `Buries`, `RemovesState`, `RemovesEvents` for every command that does the removal here; `Announces`, `LooksAround`, `Waits`, `TakesTheRestAway`, `LooksAtItsOwn` and `SaysFinished` for `repair --nothing-running` alone. The objects: `verification/models/store/Store.tla` (`Store.purge.cfg`, `Store.ends.cfg`, `Store.purge.full.cfg`). Steps, in the order of the code: `Probes`, `Look`, `Remove`, `Read` and `Forgets` once for each file with `here`, `MakesItsLock`, `StartGc` to `GcEnds`, `AsksStore`, `TakesItsLockAway`; and the look for a lock file of Git in `StartImport` (that of `transcript --fetch` too, world `NoLocksFetch`) and `StartFetch`. Each promise below has a property test marked `// model: <Module>.<Promise>`, which `verification/models/README.md` names. If the code needs a step that is in neither model, stop and report.

What each test carries. Three stand-ins do for all of them: the file system without locks of M3-22; a `git` on the `PATH` that stops at a chosen call until the test lets it go; the clock of `drain/announce.rs`. "Everywhere" is each call of Git and each file that the command replaces or removes.

| Promise | The case that needs it | The test |
|---|---|---|
| `Store.RefsNameWhatIsThere` | a writer comes while `repair --nothing-running` is at work | `a_writer_beside_the_end_of_a_removal_loses_nothing`: an `import`, a `link`, a `sync` that has something to fetch and a hook's drain, each begun everywhere in that command, in a store that has the writer's content with no ref to it (an earlier run that was cut short). Each ends with its record there and `git fsck --connectivity-only` clean, or with status 2 and no new object, and then works when it is run again |
| the same, `Store.NoTwoGcAtOnce` | a `git gc` outlived its command: that of a drain, of a plain `repair`, of a killed `repair --nothing-running` | `nothing_is_removed_beside_a_gc_that_outlived_its_command`: the command is killed while its gc is held. `repair --nothing-running` ends with status 2, and every file of the store is as before, a pack without its index and `gc.pid` too. The gc goes on and ends. The next run ends with 0 |
| `Store.OnlyLeftoversAreRemoved` | others work once the lock file is there | `the_word_ends_with_the_lock_file`: an `import` that begins after `repair` has taken its lock file away and is held between its objects and its ref keeps its temporary ref and its unfinished files |
| the same | a hook's drain began before the command | `the_word_waits_for_a_drain_that_began_before`: the drain is held between its objects and its ref when `repair --nothing-running` begins, and goes on within the 10 seconds. Its record is there, and nothing of it was removed |
| `Store.FinishedHereIsGone` | what a killed writer or a killed gc left has the content | `what_ends_a_removal_left_nothing_of_the_session`: a temporary ref, an unfinished pack, a crash report, a pack without its index and single objects, each with a known word of the transcript. When `here` is gone, no file of the store has that word, packs read with Git. With locks too (M4-4a): an unfinished pack that is put there after the purge has looked for leftovers keeps `here` |
| the same, if `transcript --fetch` fetches there (D93, point 4) | it asked the ledger before the purge began | `a_fetch_that_a_purge_overtakes_is_not_forgotten`: `--fetch` held after its question, the whole purge, then the fetch, which goes on or is killed. `here` is still in the file, and after `repair --nothing-running` no file of the store has the word |
| `Store.APurgeIsFinished`, `Announce.ARemovalIsFinished` | everything that a kill leaves | the end of each run of the generated test below, and a kill everywhere in `repair --nothing-running`: one more run of it, with nobody else at work, ends with 0, and no file has `here`. One case by hand: a killed Git left the lock file of the session's ref |
| `Store.WhatIsNeededIsNeverDeleted` | D90 | `a_pack_that_a_ref_needs_stays` : the only pack without its index, and a limit on the size of a file in place of a full disk. The pack stays and is named, status 2; without the limit the next run gives it its index |
| `Announce.FinishedHereIsGoneHere` | a drain, a plain `repair` and a late event beside the removal | `a_removal_that_was_ended_left_no_file_of_the_session`: generated runs of `purge`, `sync`, `fetch`, a hook's drain and `repair`, one inside the other everywhere, with kills and with hours that pass, and `repair --nothing-running` at last. No state file and no event of the session is there but what came with an event after the tombstone |
| the same, by hand | the trace of decision 1 | `an_event_that_repair_moves_back_does_not_outlive_a_purge`: a plain `repair` held before its rename, a clock an hour on, the whole `purge`, then the rename. `here` is still in the file |
| the same, by hand | the look at its own directory | `the_end_of_a_removal_that_lost_its_directory_leaves_here` |
| `Announce.WhoGivesWayTouchesNothing` | the wait ends | `repair` beside a drain that is held for longer than the wait: status 2, nothing written, its directory gone. Beside one that ends in time: it goes on |
| (`import` without locks) | D89 point 5 | acceptance 4 as it is |

With decision 1, design 1 of the packet becomes: "The removal here (`purge`, `scrub`, `sync`, `fetch`) without locks deletes refs, state files and events, runs no `git gc`, leaves `here` in the file, ends with status 2 and names `repair --nothing-running`. It announces nothing." The wait goes to `repair`, whose announcement is in M3-22. The look at its own directory and the second read of `purging/<session id>` go to `repair --nothing-running`. Acceptance 2 and 3 stay. In acceptance 3, "finds `ledger.lock`, runs `git gc` first" becomes "finds a `gc.pid`". The section "From the audit of M4-5a" becomes: with decision 1 `transcript --fetch` fetches without locks too (`MODEL-store.md`, the third question, way 1).

## Not done / known gaps

- **Two copies were refused.** The guard hook refused to let me copy `docs/spec/` and `docs/plan/tasks/M4-8-removal-without-locks.md` into my copy ("This command would change a protected path (scope and quality files belong to the architect)"). I read them in the main tree instead, and my copy still has the older ones. `verification/models` is up to date.
- For some minutes two TLC of mine ran at the same time, against the rule. A lock keeps that from happening since.
- Two writers of `purging/<session id>` are still in no model, as you said, and neither are a scrub's own steps and the state files that a scrub removes.
- Two cases that no rule closes: an hour that passes for `repair --nothing-running` before its lock file is there, and a hook's drain that is still at work after the 10 seconds. A drain then works beside that command in the store. The state files are safe (this model has both); `Store.tla` names the two under "What no rule closes".
- The model is bounded: one session that is purged, one event of each kind, one kill and one hour in `Announce.purge.full.cfg`.

## Out-of-scope observations

- `crates/cli/src/doctor/checks.rs` says that two commands at once "are safe but do some work twice" where there are no locks. M4-8 has it already.
- Nobody wrote down which state files a scrub removes here (row 19).

---

The report of round 6, as it was. Its decisions are taken as D89.

MODEL: announce

STATUS: done (round 6: a purge on a file system without locks). Decision 1 has to come before a purge is built for such a file system (M4-4a, and the removal half of M3-22).
REQS: REQ-CAPTURE-009, REQ-STORE-007, REQ-PRIV-002

**In short**

- **D87 point 2 holds.** `Announce.tla` now has the removal here of §5.6 as steps. "Finished" is said only when no state file and no event of the session is left, but what a later event brings (D87 point 1; such events are in the model). Without the look at the end this fails, and without the announcement too: the two traces of round 5.
- **A `sync` or `fetch` that gives way and leaves `here` is enough for that promise.** A removal can wait for ever, but only beside commands that never pause (decision 3).
- **The objects: §5.6 as it stands can damage the register where nobody holds a lock.** An `import` beside the purge's `git gc --prune=now` says "captured", status 0, and then the ledger names a commit that is gone. The built program does it in 20 of 20 rounds.
- **The smallest rule I found:** without locks a removal deletes no object, and `repair --nothing-running` finishes it while it holds Git's lock file of the ledger. It costs the user one command for each purge, on such a file system only (decision 1).
- **Two smaller faults:** `import` can put a state file back after a purge said "finished" (decision 2), and a purge has to go through `events/` before `events/failed/`, which M4-4a does the other way round (row 9 of the last table).

The text that I read is that of commit cf601dd. The model names dfbb3f3; nothing that it quotes has changed since.

## What changed

In the working tree of `/Users/tomas/experiments/gitregister/.work/model-store`. Take the five files from there: the index of that copy has older versions, and the two new `.cfg` files are untracked.

- `verification/models/drain/Announce.tla`: the removal, in the same module. The state space allows it, and a module beside it would have to repeat every step of a drain, because drains are what a removal meets. The worlds without a removal have as many states as before.
- New: `verification/models/drain/Announce.purge.cfg` (fast gate) and `Announce.purge.full.cfg` (full gate).
- `verification/models/README.md`: the main tree's of today, with two new rows and one changed.
- `docs/plan/reports/MODEL-announce.md`: this report on top of the earlier ones.
- `Store.tla` is unchanged; its trials ran on a copy.

Lines for `verification/models.txt` (28 and 29 stay as they are):

```
fast verification/models/drain/Announce.tla Announce.purge.cfg 18600 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain FinishedHereIsGoneHere WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour EveryEventIsTaken ADrainEnds ARemovalIsFinished
full verification/models/drain/Announce.tla Announce.purge.full.cfg 2470000 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain FinishedHereIsGoneHere WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour
```

## Evidence

On the final bytes, no error in any:

| Configuration | Distinct states | Depth | Time |
|---|---|---|---|
| `Announce.cfg` | 26,845 (as before) | 28 | 26 s |
| `Announce.purge.cfg`, all promises | 18,688 | 32 | 24 s |
| `Announce.purge.full.cfg`, all but the three about time | 2,472,183 | 48 | 65 s |
| `Announce.full.cfg` | 367,578 | 35 | 12 min, on a busy machine |

Every quotation in the file is in the text. I measured the whole table of the header again on the new steps. Its rows about the removal:

| Taken back | Fails |
|---|---|
| a removal announces nothing | `FinishedHereIsGoneHere`, 14 states |
| it does not look at its own directory at the end | the same, 17 |
| it goes on although somebody is there | `NoTwoFoldAtOnce` 7, `FinishedHereIsGoneHere` 16 |
| it forgets `events/failed/`, or goes through it first | `FinishedHereIsGoneHere`, 18 |
| the tombstone comes last | the same, 11 |
| nobody types the command again; no luck | `ARemovalIsFinished`, 16; 16 |

The 14 and 17 are your 12 and 15. The model removes the events in two steps now, and in the changed copies the look stays as a step that decides nothing. Without the two they were 12 and 15.

## Needs a decision

### 1. What may a removal do to the objects without locks?

The fault, as steps of the product:

1. The store has content that no ref names, for example from an `import` that was cut short.
2. Somebody types `purge`. It starts `git gc --prune=now`, and Git lists what no ref names.
3. An `import` of that transcript finds the content in the store, does not write it again, moves the refs and says "captured".
4. Git deletes what it had listed. The ledger names a commit that is gone. `sessions` says that the register is damaged.

It takes no kill and no hour (15 states). A drain, which announces itself, needs one of the two (19 and 18 states).

**The rule I propose:**

- **a.** Without locks a removal deletes refs, state files and events, and no object. `here` stays while the store has an object that no ref of gitregister reaches. The command ends with status 2 and names `repair --nothing-running`.
- **b.** `repair --nothing-running` finishes it, in this order:
  1. It takes all announcements away, makes its own, and gives way when somebody has come since.
  2. If `refs/register/ledger.lock` is there, a killed run may have left it, with a gc that is still at work. It then runs `git gc` first, and takes the file away when that has ended.
  3. It does the removal here for each file that has `here`.
  4. It makes the lock file and runs `git gc --prune=now`. When that has ended it takes the lock file away, asks the store, and takes `here` out.
  5. Its drain and the rest of `repair` come last.
- **c.** When Git refuses its gc because one is at work, the command ends there with status 2. The lock file stays, and so does `gc.pid`, which §5.1 has it remove today. A `git gc` goes on when its command is killed, and the person cannot see that.
- **d.** Every transaction that gives a ref a commit names the ledger, at least as a check. The code on `dev` does that (`Written::decide`). M2-10's first transaction and the one for the copy of a remote's ledger have to keep it.

No writer changes: Git itself refuses every transaction that names the ledger while that file is there.

**What it costs a user.** One command for each purge and each clone on such a file system, typed when nothing else runs there. Until then the content stays in that store, no ref leads to it, and each `purge`, `sync` and `fetch` ends with status 2 and says so. When that one command is killed with SIGKILL, capture waits until it is run again. D35 accepts the same for a killed writer.

**What it does not close:** a wrong word. Whoever is at work when the command is typed, or an `import` that begins before the lock file is there, can still lose its content (24 to 26 states). An agent's hook that fires meanwhile does no harm: its drain sees the announcement and gives way, unless it also stands still for an hour (27).

*Tried in a small model* of one purge and one writer, with kills and hours. The promise is that no writer's ref ends on missing content. The rule holds: 716,642 states, with three kills, two hours, and what a killed `repair` leaves. It finishes from every state that a purge can leave (12,751 states, two kills). Each part taken back:

| Without | Result |
|---|---|
| the lock file | fails, 24 states, one kill: the gc of the killed `repair` is still at work |
| b2, and it goes on with the file that it finds | never finishes a purge that was typed after such a kill: Git refuses its tombstone |
| b2, and it takes the file away at once | fails, 26, two kills |
| b5, its drain comes first as today | fails, 30, one kill |
| c, it removes `gc.pid` as today | fails, 41, one kill: two gc at once |
| d | fails for a `sync`, 24, one kill |

*The other candidates*, tried in the same way:

| Rule | Result | Why not |
|---|---|---|
| §5.6 as it is | fails, 15 | |
| every writer of the store announces itself | fails, 19 with a kill, 18 with an hour | |
| the same, and no announcement goes by its age | holds, 90,812 | capture stops after every kill until a person acts |
| only what is older than an hour goes | fails, 15 | |
| a writer looks again after it moved its refs | fails, 18 | |
| a writer waits while a file has `here` | holds with d, 421,323; else fails, 16 | no person is needed, but capture stands still as long as any purge is open, also for an object that is not gitregister's |
| a writer keeps a pack with all of its objects | holds, 376,451 | every writer writes all of its content again each time |
| the purge itself holds the lock file, and moves the ledger by renaming it when its gc has ended | holds with d, 833,446; else fails, 16 | see below |

The last one is the way to go if a purge has to finish by itself there. A person is then needed only after a kill. But gitregister would move a ref without Git, and it needs a ledger commit after the gc: the tombstone, which then comes after the refs are gone (§5.6 has it before), or one that says nothing. **I lean to a to d**, because such file systems are rare and no writer changes.

**Whatever you decide about purges, the lock file and c are worth having.** Today's `repair --nothing-running` prunes after two weeks, and there a killed one does the same harm (23 states in a copy of `Store.tla`, two kills; with the lock file it holds, 24,190).

*In a copy of `Store.tla`*, with a program that purges, writers that come late and one kill, the lock file and d hold beside an `import` (7,116), a hook (66,728) and a `sync` (11,844). Without the lock file they fail after 28 to 30 states. The person can see an old gc there, so the order in b and point c were tried in the small model only.

*With real Git 2.56.1*: while `ledger.lock` is there, `git gc --prune=now` works and every transaction that names the ledger fails, a check too. A gc goes on after its command got SIGKILL, and Git refuses a second one (128).

*With the built program* (`bin-m59`, every lock request answered "not supported", an `import` beside a held `git gc --prune=now`), 20 rounds each:

| | `import` | The store after it |
|---|---|---|
| as §5.6 has it | status 0, "captured" | damaged, 20 of 20 |
| with `ledger.lock` there | status 2, names `repair --nothing-running` | whole, 20 of 20; the same `import` then works |

### 2. `import` writes a state file and announces nothing

An `import` that read the ledger before the tombstone writes `state/captured/<id>` after the purge said "finished" (12 states, no kill, no hour). In round 5 I called that file harmless. For drains it is; for a purge it is not.

- *Without locks `import` writes no `state/captured/`.* **I lean to this.** The file only saves work: the next `import` or drain reads the transcript again. Holds (56,064).
- *`import` announces itself like a drain.* Then it ends with status 2 whenever a drain is at work.

### 3. Does a removal give way at once, or after ten seconds?

§5.1 says "ends as one that meets a busy lock", and a busy lock is asked for 10 seconds. The model gives way at once. Then a removal beside an agent whose hooks come one after another can lose every time (28 states), and so can one of three commands that keep coming together (31).

- *It keeps its directory and waits, 10 seconds at most, until those are gone that it saw at its first look.* Who comes later sees it and gives way. All promises hold (3,634,956 states), and it needs no luck (342,463), also beside such an agent. **I lean to this.**
- *At once.* Less code. The person types `purge` again.

Beside two agents that never pause at the same time the first can fail too, and ends with status 2.

## The sentences against the model

| | Where, and what it says | What is wrong | Words |
|---|---|---|---|
| 1 | §5.6: `here` leaves the file "only when two things hold"; FORMATS §6, `purging`, the same | without locks there is a third, which only §5.1 has | "and, without locks, the command's own directory in `state/drains/` is still there (§5.1)" |
| 2 | §5.6: "remove the objects [...] before the command ends"; "its own `git gc --prune=now` then takes the content away in the same run" | §5.1 has our gc prune nothing without locks | decision 1, a |
| 3 | §5.6, "What the store is asked": "whoever writes to it holds its lock", "what nothing refers to has just been removed", so what is left "is kept by something that is not gitregister's" | none of it holds without locks. The command would name a cause that is not there | "Without locks this is not so: an object that is left can be the session's own. The command names `repair --nothing-running` and no cause." |
| 4 | §5.1: `repair --nothing-running` removes `gc.pid` when Git refuses, and its drain comes first | decision 1, b and c | the five steps of b, and c |
| 5 | §5.1, drain, step 2; §5.5, step 4 ("in a transaction of its own") | neither says that this transaction names the ledger. Rule d rests on it | "It names `refs/register/ledger` with the value that the plan was made from, also when it does not move it." |
| 6 | §5.1, D85, D87: who announces himself | `import` is missing | decision 2 |
| 7 | §5.6, "In order": nothing on when the announcement comes | it has to come before the first removal. Before or after the file and the tombstone makes no difference (both tried) | "Without locks it announces itself before it deletes anything (§5.1)" |
| 8 | §5.1: `repair`'s own announcement "goes before its drain makes one" | `purge` begins with a drain too, and would give way to itself | "and `purge` makes its own after its drain has ended" |
| 9 | §5.6: "the session's state files and its events that wait" | those in `events/failed/` are not named. M4-4a removes them, but before those that wait. A drain that lost its directory can move one behind it | "its events, first those that wait and then those that were set aside" |
| 10 | §5.1: "ends as one that meets a busy lock" | at once, or after 10 seconds? | decision 3 |
| 11 | D87 point 3: a `sync` that gives way "goes on" | right, and enough. §5.6 has it end with the purge's status | "goes on, and ends with status 2" |
| 12 | §5.6: the file that a later event brings "goes as the state of any session goes" | nothing on `dev` ever removes a file of `state/sessions/`; only another `purge` does | "it stays until the session is purged again or the register is deleted" |
| 13 | D87 point 2: "in a trial that is not in the gate" | it is now | "`Announce.purge.cfg`" |
| 14 | M3-22, points 4 and 6, Model, Files | point 4 still has `purge`. The steps `Buries`, `RemovesState`, `RemovesEvents`, `LooksAtItsOwn` and `SaysFinished` and two promises are missing, and so are `sync/leaving.rs`, `purge/events.rs` and `import.rs` | a packet of its own for the removal; the README has the names of its tests |
| 15 | §5.1, D35: `status` and `doctor` show a Git lock file that stays | `bin-m59` does not: with `ledger.lock` there `doctor` calls the ledger readable and ends with status 0. Only `repair` names the file. `doctor` also says there that "two commands at once are safe", which is not true beside a purge as §5.6 has it | the code should follow; with decision 1 the first matters more, and the second is true again |
| 16 | `repair --help`: "It never deletes a record or a transcript" | not true with decision 1 | "but for a purge that was begun" |

**What the model has differently, and nothing breaks:** the file and the tombstone are one step; `sync` writes them before it announces itself, `purge` when it has found nobody.

## Not done / known gaps

- **Two writers of `purging/<session id>`.** Without locks two commands can replace that file at once, and no model has it; `Purge.tla` speaks only of refs there. By reading M4-4a: `remove` in `sync/leaving.rs` writes the file from memory after its gc. A `sync` that meanwhile noted a late push to a remote loses its note. When it then cannot delete that ref itself, nothing says that the remote has the transcript. Reading the file again right before `here` goes makes the window small.
- No file system that really has no locks: a stand-in on macOS. The lock file was tried with Git 2.56.1 only, because 2.34.8 is no longer in the Nix store here. M4-4a's own `purge` was not run; the gc beside the `import` was mine.
- The small models of decision 1 are in no gate (`rule.tla` and `prune.tla` in `/Users/tomas/experiments/gitregister/.work/_scratch/model-store/round6/`). After the decision `Store.tla` needs a program that purges and writers that come late. Today each writer there runs once from the start, so none meets a gc that outlived its command.
- `ARemovalIsFinished` with a kill and an hour in one world holds (`purge` 110,168 states, `sync` 157,640), but takes minutes and is in no gate.
- `scrub` "removes the unreferenced objects as purge does", so rule a holds for it too. A scrub's file without its tombstones cannot be finished by `repair`. Not modelled.
- The property tests are not written. I ran no gate and no cargo.

## Out-of-scope observations

- `Store::pack` on `dev` passes `--prune=2.weeks.ago` without locks too (`crates/host/src/store_io/pack.rs`). §5.1 says nothing is pruned there; M2-9 has it.

---

The report of round 5, as it was. Its decisions are taken as D87.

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
