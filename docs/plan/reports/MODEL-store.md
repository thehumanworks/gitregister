MODEL: store

STATUS: done (round 7, part B: a purge, writers that come late, the ledger's lock file and `repair --nothing-running` without locks). The gated text has eight proposed rules. They are decisions 1 and 2 in `MODEL-announce.md`, and M4-8 needs both.
REQS: REQ-STORE-007, REQ-LEDGER-001, REQ-CAPTURE-008, REQ-PRIV-002

**In short**

- **The design of D89 holds with eight changes, most of them words.** With them every promise holds in 28 worlds with a purge or that command, with one kill and with two.
- **D80 and D89 point 3 do not fit where there are no locks** (your first question). An index that `repair --nothing-running` gives beside a `git gc` that outlived its command can cost a record: 18 states. The smallest rule: when there is a `gc.pid`, the command first runs a `git gc` that drops nothing, and goes on only when no `gc.pid` is left. With locks the two fit.
- **The rule of D90 holds** (your second question). The model now has that removal. Beside such a gc it needs the same rule as above: without it the whole store can go, 9 states.
- **The purge cannot end itself without locks**, whatever the store answers: 20 states, and the program that M4-4a has built does it. That is decision 1 in `MODEL-announce.md`.
- **Decision 1 also closes the case of `transcript --fetch`** (your third question). The purge's own file is the note, and the refusal of D93 can go when decision 1 is taken. A note that every later command finishes does not hold.

The sentences to change, the text for §5.1 and what M4-8 needs are in `MODEL-announce.md`, on top.

## What changed

- `verification/models/store/Store.tla`: the program `purge` (it stands for every command that does the removal here), `repair --nothing-running` without locks as a part of its own, a `git gc` that nobody sees (`stray`), `git gc --prune=now` with its `git prune`, D90, `transcript --fetch`, and 28 new worlds. Four new promises: `FinishedHereIsGone`, `NoTwoGcAtOnce`, `WhatIsNeededIsNeverDeleted`, `APurgeIsFinished`. The old worlds have as many states as before, but for those in which a `gc` can now go on without its command.
- Two old promises are said in another way, because the person's word now ends in the middle of the command (P4). `RepairSaysInOrderOnlyWhenItIs` is claimed without locks until somebody else has begun; before, it was claimed for the whole command. `RepairOfAnOrderedStoreWritesNothing` is claimed everywhere now, but for a plan that is out of date by then (Git's check of the old values stops that write).
- New: `Store.purge.cfg` (fast) and `Store.purge.full.cfg` (full). `Store.ends.cfg` and `Store.ends.full.cfg` have two and nineteen more worlds.
- `verification/models/README.md`: rows for the new promises.

## The first question: an index beside a gc that nobody sees

With locks D80 and D89 point 3 fit. A gc of ours that outlived its command still has the lock, so `repair --nothing-running` does not get it, and a person's gc is what the word excludes.

Without locks, as steps of the product (18 states):

1. A `git gc` was cut short long ago and left a pack without its index. It holds content that no ref names, for example of an `import` that was killed.
2. A hook's drain runs its `git gc`, of an older Git (2.34.8). That lists the packs, this one too, to delete them at its end.
3. The drain is killed. Its gc goes on. The person sees nothing at work and types `repair --nothing-running`, which gives the pack its index.
4. The person runs the `import` again. It finds the content in the pack and does not write it again.
5. The gc deletes the pack. The `import` moves the ledger, says "written", and the ledger names what is gone.

There is no `refs/register/ledger.lock` in this trace, so step (2) of D89 does not look for a gc. The step with real Git, from round 3: a pack that gets its index while a gc of 2.34.8 is at work is deleted with what an `import` found in it, in 20 of 20 rounds.

The same look saves more than a record. When the disk is full, a pack that such a gc has just named looks like one that can get no index. `repair --nothing-running` removes it by its name, while the gc deletes the old packs: 9 states (30 from a store in order), and nothing is left of the store.

**The rule (P2 in the model).** Where there are no locks, `repair --nothing-running` does this after its announcement and before it removes anything:

- A `gc.pid.lock` goes on the person's word, as today.
- When there is a `gc.pid`, it runs `git -c gc.packRefs=false -c gc.pruneExpire=never gc`. Git takes over the file of a process that has ended and refuses beside one that lives.
- When a `gc.pid` is there afterwards, it ends with status 2 and has removed nothing. The exit status of that gc says nothing: in a store in which a needed pack has lost its index it is 128 too.

I tried it with both Gits in seven states of a store (the process ended, alive, on another machine, older than 12 hours; a needed pack without its index; a spare one). Whether `gc.pid` is gone was the right answer each time, and nothing that a ref needs was lost. It costs one more `git gc`, and only when there is a `gc.pid`.

## The second question: D90

The model has a step for it (`Remove`): the look asks whether every ref can be walked without the pack, and the pack goes a moment later by its name. Three worlds have a pack that has lost its index, two of them with a full disk. The rule holds. Taken back, `WhatIsNeededIsNeverDeleted` fails after 9 states, and with locks after 8. Beside a gc that nobody sees it is not enough by itself, because the look and the removal are two steps; with P2 it is.

## The third question: `transcript --fetch` without locks (D93, point 4)

**There is a rule, and it is decision 1. No note is needed.** It was cheap. For the store `--fetch` is a writer like `import`: it asks the ledger, brings objects with a `git fetch`, and moves one ref in a transaction that names the ledger. The model has it now, with locks (`PurgeFetch`) and without (`NoLocksFetch`).

- *With the text of D89* the case of the audit fails after 20 states, and it needs no kill: Git refuses the transaction of the late `--fetch`, and what it has brought stays.
- *With decision 1* every promise holds, with two kills too (74,876 states). The purge's own file is the note. `here` stays in it whatever the store answers at the moment of the purge, no `sync` can take it out, and `repair --nothing-running` removes the transcript. The same holds for a tombstone that arrives: a clone in which somebody can type `--fetch` has the entry of the session, so the file is written (§5.6, "A clone needs no file when it has nothing of the session at all").
- *With locks* it holds as it is (154,742 states with two kills), also when `git fetch` alone is killed and its `index-pack` goes on. The purge then finds the unfinished file and takes it away, or finds what has come.

**The candidate, a note that every later command finishes, does not hold.** When a later command removes what no ref reaches, under the ledger's lock file but without the person's word, a writer beside it loses a record: an `import` finds content there that an earlier run had left, does not write it again, and the gc drops it (`RefsNameWhatIsThere`, 27 states). So a note too could only be finished by `repair --nothing-running`, and it would say what the purge's file says already.

**So it holds only with `repair --nothing-running`.** You wrote that the refusal is then probably the better product. With decision 1 I see it the other way: a clone without locks needs that command after each purge anyway, so `--fetch` asks for nothing new. What is left is a tree that the command brings and refuses. Without locks it may delete no object, and D93 has it removed before the command ends. Three ways:

1. *Lift the refusal, with decision 1.* The command says that what it refused stays in the store until `repair --nothing-running`. That command then has to drop what no ref reaches at once (`--prune=now`) also when no file has `here`, in place of after two weeks (step 5 of the text for §5.1 then has `--prune=now` alone). The model holds with that (all worlds with a purge or that command but one, one kill, 587,582 states; not in the gate). **I lean to this.**
2. *Keep the refusal.* Right without decision 1.
3. *Fetch into a directory of its own*, with the store and the code repository as alternates, read from there, and remove it at the end. The store never has an object of it, and any later command may remove an old one, so no person is needed. But the transcript is not kept. I tried it with both Gits: nothing reached the store or the code repository. It is in no model.

## The eight proposed rules

| | Rule | Without it |
|---|---|---|
| P1 | Only `repair --nothing-running` takes `here` out, whatever the store answers | `NoLocksSame`: `FinishedHereIsGone` 20; `NoLocksLeft`: `FinishedHereIsGone` 14; `NoLocksFetch`: `FinishedHereIsGone` 20 |
| P2 | It first makes sure that no `git gc` is at work, whenever there is a `gc.pid` | `UnseenHalf`: `RefsNameWhatIsThere` 18, `RepairOfAnOrderedStoreWritesNothing` 10, `RepairSaysInOrderOnlyWhenItIs` 28; `UnseenFull`: `RefsNameWhatIsThere` 9, `OnlyLeftoversAreRemoved` 7, `RepairOfAnOrderedStoreWritesNothing` 11, 1 more; `NoLocksFull`: `RefsNameWhatIsThere` 30, `OnlyLeftoversAreRemoved` 28, `RepairOfAnOrderedStoreWritesNothing` 32 |
| P3 | It takes away what killed writers left before it does the removal, and not last | `NoLocksLeft`: `FinishedHereIsGone` 27, `RepairSaysInOrderOnlyWhenItIs` 16 |
| P4 | Once its own lock file is there, it does nothing more on the person's word | `WordImport`: `OnlyLeftoversAreRemoved` 39; `WordSync`: `OnlyLeftoversAreRemoved` 38; `WordHook`: `OnlyLeftoversAreRemoved` 41, `NoTwoGcAtOnce` 51 |
| P5 | `sync` and `fetch` look for a lock file of Git before they fetch | `WordSync`: `RefsNameWhatIsThere` 31 |
| P6 | An unfinished file of Git keeps a purge open, with locks too | `PurgePerson`: `FinishedHereIsGone` 28 |
| P7 | A missing tombstone is written first, also when it is `repair` that finishes the purge | `WordImport`: `AnEntryHasItsSnapshot` 7 |
| P8 | It waits for the drains that it sees, and takes announcements away after that | `WordHook`: `RefsNameWhatIsThere` 30, `TheLedgerOnlyMovesForwards` 26, `OnlyLeftoversAreRemoved` 16, 6 more |

P1, P2, P4 and P8 change what the command does. P3 is an order. P5 is one look more in `sync` and `fetch`. P6 and P7 are words that an implementer could miss.

## Evidence

On the final bytes, no error in any (two workers, beside the work of other agents):

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Store.cfg` | fast | 189,826 | 83 | 13 s |
| `Store.purge.cfg` | fast | 186,330 | 95 | 12 s |
| `Store.ends.cfg` | fast | 25,236 | 77 | 32 s |
| `Store.full.cfg` | full | 2,747,663 | 101 | 153 s |
| `Store.purge.full.cfg` | full | 4,732,838 | 118 | 254 s |
| `Store.ends.full.cfg` | full | 521,289 | 112 | 885 s |

The lines for `verification/models.txt` are in `MODEL-announce.md`, together with those of `Announce.tla`.

**Each part bites.** I measured both tables of the header again: every rule of D72, D76, D80, D85, D89, D90 and P1 to P8 taken back alone, with all promises that fail, and one change for each other promise. What is new in this round, besides the table above:

| Taken back | What fails, in states |
|---|---|
| D85: a drain does not heed the announcement of `repair --nothing-running` | `WordHook`: `RefsNameWhatIsThere` 30, `TheLedgerOnlyMovesForwards` 26, `OnlyLeftoversAreRemoved` 16, 6 more |
| D89, point 1: a purge without locks runs its `git gc --prune=now` itself | `NoLocksSame`: `RefsNameWhatIsThere` 29, `FinishedHereIsGone` 30 |
| D89, point 2: that gc runs without `ledger.lock` | `WordImport`: `RefsNameWhatIsThere` 28; `WordHook`: `RefsNameWhatIsThere` 30; `WordSync`: `RefsNameWhatIsThere` 29 |
| D89, point 3: the person's word removes `gc.pid` | `UnseenOld`: `RefsNameWhatIsThere` 19, `NoTwoGcAtOnce` 21, `RepairSaysInOrderOnlyWhenItIs` 18, 2 more; `UnseenHere`: `RefsNameWhatIsThere` 17, `NoTwoGcAtOnce` 16, `APackWithoutItsIndexStays` 27, 2 more; `UnseenFull`: `RefsNameWhatIsThere` 10, `OnlyLeftoversAreRemoved` 8, `NoTwoGcAtOnce` 10, 2 more |
| D90: a pack goes on the word alone | `LostPackFull`: `WhatIsNeededIsNeverDeleted` 9; `PurgeLost`: `WhatIsNeededIsNeverDeleted` 8 |
| nobody runs the purge again | `PurgeLeft`: `APurgeIsFinished` 12 |
| nobody says that nothing else is running | `NoLocksPurge`: `APurgeIsFinished` 25 |
| without locks, `repair` removes leftovers last (D89) | `NoLocksImport`: `APurgeIsFinished` 27 |

**With the real thing**, in temporary stores, each with Git 2.56.1 and 2.34.8:

- `git gc --prune=now` under a `ledger.lock` ends with 0 and drops what nothing reaches. Git refuses every transaction that names the ledger meanwhile, also as a check. The `pack-refs` of that gc fails there; 2.34.8 then ends with 128 beside a stale `packed-refs.lock` and removes nothing. With `gc.packRefs=false` both work.
- A `git fetch` into the store while `git prune --expire=now` is at work, and then the transaction: in 6 of 13 rounds the ledger named what was gone, in 7 Git refused. So the rule that Git refuses is not enough by itself (P5).
- SIGKILL to the `git gc` alone: its `git repack` goes on, and `gc.pid` stays with the number of an ended process.
- The program of M4-4a, for decision 1: `MODEL-announce.md`.

## Needs a decision

The two in `MODEL-announce.md`, and with the first one what becomes of the refusal of `transcript --fetch` (above, the third question: three ways, I lean to the first).

## The sentences against the model

In `MODEL-announce.md`, one table for both models.

## Not done / known gaps

- A scrub is only what it is for the store: a writer, and the same removal. Its own steps and two writers of `purging/<session id>` are in no model.
- The model has one ref for the purged session and one object for all that the store has of it.
- "What no rule closes" in the header has the cases that no rule closes. New there: a wrong word; a `git gc` whose process alone is killed; a `repair --nothing-running` that stands still for an hour before its lock file is there, and a hook's drain that is still at work after the 10 seconds.
- `Store.purge.full.cfg` has two kills in all worlds but one (`NoLocksDrainGc`: one).
- It is bounded, as before.

## Out-of-scope observations

- The purge of M4-4a (`.work/accept-m44a`) ends with status 0 and no file where there are no locks and the session is not here: `without_locks_a_purge_of_what_is_not_here_is_finished` (`crates/cli/tests/cli/purge/lockless.rs`) expects that. With decision 1 that expectation changes.
- `a_killed_drain_is_not_in_the_way_when_nothing_is_running` (M2-9): with P8 one run is still enough, and it takes the 10 seconds of the wait. The test needs the clock of `drain/announce.rs`.
- `scrub` and `check --policy transcripts --fetch` fetch a transcript in the same way (§5.6, §5.7). D93, point 4, says what `transcript --fetch` does without locks, and nothing about those two.

---

The report of round 3, as it was. Its decision is taken as D80.

MODEL: store

STATUS: done (round 3: D76, and point 7 of D78, are the model's text)
REQS: REQ-STORE-007, REQ-LEDGER-001, REQ-CAPTURE-008, REQ-INST-001, REQ-INST-004, REQ-INST-006, REQ-NFR-004, REQ-VER-007

**In short**

- **The text needs one more rule, or the store can still be lost.** The full configuration found this after D76 was in. `repair`, or a drain, gives a pack its index back while a person's `git gc` of an older Git is at work. An `import` that runs for the second time then finds its old objects in that pack and does not write them again. The `git gc` deletes the pack at its end, because it had the pack on its list, and a ref names a commit that is gone. No kill is needed. With a real Git 2.34.8, held at the right place by a wrapper, it happened in 20 of 20 rounds.
- **The rule that closes it** is decision 1: a pack gets its index only when there is no `gc.pid.lock` and no `gc.pid` younger than 12 hours. The model has it, marked as proposed. M4-4a (`give_index`) and M2-9 need the answer.
- With that rule TLC finds no error in any of the four configurations. They check 28 promises.
- Your points 1 to 4 are in. The keys that a drain writes were cheap to add, and so was `init` reading its section back. The assumption about `gc.pid.lock` is gone from the header.
- D78 landed while I worked, so `repair` now ends a merge that was cut short. That holds, and it may end the merge before or after it completes captures.
- The `sharing` report was right about my model: "never an entry without its snapshot" is false for a session that is captured again. The model now has such a session, and the promise has the wording of M2-10.

"The text" below is ARCHITECTURE and DECISIONS on `dev` at ddbc0e3, with the packets as they are there.

## What changed

Since round 2, in `verification/models/store/Store.tla`:

- Only `repair --nothing-running` removes `gc.pid.lock`. That file of a `gc` at work can now get any age.
- A drain that is about to pack writes the two keys if they are missing, then gives each pack without an index its index. Nobody packs while a pack without one is left, `repair` neither.
- A pack gets its index only when no `git gc` can be at work (the proposed rule, `AGcCanBeAtWork`).
- `repair` ends a merge that was cut short, and a `sync` ends it before it asks the remote (D78). `repair` does it here before it completes captures; the other order holds too (a trial, 6,847,905 states). No promise needs a next `sync` any more.
- A session can have been captured before, and a new capture then replaces the older snapshot (§5.3, steps 6 and 8).
- A drain can also end without packing, as when it gives way.
- The last look of `repair` is the listing that M2-9, point 4, asks for. The model had also looked for half a capture and for a missing key. No promise needs those two, nor the listing of remotes: `repair` knows whether it ended the merge.
- `init` reads its section back.
- Two new promises. `ADrainCanPack`: when a drain is about to pack and no other Git is at work, only two things keep it from packing: what the person's word removes, and for 12 hours the `gc.pid` of a killed `gc` that left a pack without its index. `AnEventKeyIsNotLeftAlone`: without locks, `init` mends an event key that has lost its command.

The files, in `/Users/tomas/experiments/gitregister/.work/model-store`:

- Four configurations, with the same names as in round 2, and new worlds in all of them.
- `verification/models/README.md`: 27 rows of `store`, one for each promise but one row for the two about hooks. The rest is the file of `dev` at ddbc0e3.

## Evidence

| Configuration | Gate | What it checks | Distinct states | Depth | Time |
|---|---|---|---|---|---|
| `Store.cfg` | fast | the 19 promises about states and steps, 13 small worlds | 184,885 | 81 | 10 s |
| `Store.ends.cfg` | fast | the 9 over time, 8 smaller worlds | 17,269 | 54 | 19 s |
| `Store.full.cfg` | full | the 19, 23 larger worlds: two kills, five programs, no locks after sleep | 2,605,553 | 101 | 4 min 8 s |
| `Store.ends.full.cfg` | full | the 9, 18 worlds: all small ones, two more without locks, three with two kills | 246,702 | 81 | 7 min 57 s |

No error in any. Two workers, beside the work of other agents (load 85 to 230).

Lines for `verification/models.txt`:

```
fast verification/models/store/Store.tla Store.cfg 184000 TypeOK RefsNameWhatIsThere TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.ends.cfg 17200 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.full.cfg 2600000 TypeOK RefsNameWhatIsThere TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.ends.full.cfg 246000 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
```

**The new fault.** The two traces, for tests by name (M2-9). In both, an earlier `gc` of ours dropped a pack that nothing had reached for two weeks, and was killed when it had deleted the index and not yet the pack.

1. *With `repair`* (20 states). A person's `git gc` of 2.34.8 lists the packs, this one too, **and stops before it deletes them**. `repair` gives the pack its index. An `import` of the same session finds its objects there, writes nothing, and moves its refs. The `git gc` goes on and deletes the pack.
2. *With a drain* (34 states). The same, and it is the drain of a hook that gives the pack its index, because it is about to pack.

A `sync` in place of the `import` fails in the same way (21 states), when an earlier fetch of the same ledger was dropped like that.

With real Git, whose `git gc` a wrapper holds after it has written its packs and before it deletes the old ones, so that every round hits that place (scripts `revived.py`, `deletes.py` and `delay.py`, logs beside them, in `.work/_scratch/model-store/round3`):

| The person's `git gc` | An index at once | No index while there is a `gc.pid` |
|---|---|---|
| 2.34.8 | a ref names what is gone in 20 of 20 rounds, also when our own Git is 2.56.1 | 0 of 20 |
| 2.56.1 | 0 of 20: it does not list such a pack | not needed |

2.56.1 deletes the index of a pack first, and 2.34.8 the pack. So with these two versions the fault needs both on one machine, as when an IDE brings its own Git. I did not check the versions between them: one that lists such packs and deletes the index first could do it alone.

**The rules taken back**, each alone (the header of `Store.tla` has this for D72 too):

| Rule | In its place | What fails, and after how many states |
|---|---|---|
| D76, 1 | `gc.pid.lock` goes when it is an hour old | `RefsNameWhatIsThere` 26, `OnlyLeftoversAreRemoved` 7, `APackWithoutItsIndexStays` 25 |
| D76, 2 | a drain gives no pack its index | `ADrainCanPack` 19 |
| D76, 2 | a drain packs beside a pack that gets no index | `APackWithoutItsIndexStays` 25 |
| D76, 2 | `repair` packs beside one | `APackWithoutItsIndexStays` 12 |
| D76, 3 | a drain does not write the two keys | `RefsNameWhatIsThere` 35, `TheLedgerOnlyMovesForwards` 36, `ReportedIsThere` 39, `OnlyLeftoversAreRemoved` 27, `TheStateSaysNoMoreThanTheStore` 38 |
| D76, 4 | `init` does not read its section back | `AnEventKeyIsNotLeftAlone` 9 |
| D78, 7 | `repair` does not end the merge | `TheLedgerCatchesUp`, `NoLeftoverStays` (over time) |
| proposed | an index is given beside a `gc` | `RefsNameWhatIsThere` 20 (`repair`), `RefsNameWhatIsThere` 34 (a drain) |

**One run of `repair --nothing-running` is enough** (M2-9, point 5; a trial, not in the model): when nothing is killed during that run, it leaves no leftover, no event that waits or is set aside, no half of a capture and no merge that was cut short. It holds without locks (650,366 states) and with them (174,252; there no child keeps a copy of the lock for a moment, because the model has no clock and `repair` could give up at once). When its drain does not have the person's word yet, it fails after 41 states.

**The six promises of the task.** All hold in these configurations. The header says what gives each fairness.

| | In the model | Fairness it needs |
|---|---|---|
| 1. A ref names what is there; no ledger commit is lost | `RefsNameWhatIsThere`, `TheLedgerOnlyMovesForwards`; for a remote's records `TheRemoteOfARecordIsKnown`, `TheLedgerCatchesUp` | only the last: as `NoLeftoverStays` in 5 |
| 2. What was reported stays | `ReportedIsThere`, `WhoGaveUpWroteNothing`, `TheStateSaysNoMoreThanTheStore` | none |
| 3. No hook waits; nothing queued is lost | `AHookNeverWaits`, `QueuedIsNeverLost`, `AHookEnds` | only the last: the system runs the hook |
| 4. A dead program's lock comes free, a live one's is never taken | `TheHolderIsAlone`, `NoReaderBesideItsWriter`; `TheLockComesFree`, `AWaitingCommandGetsItsTurn`, `AStoppedCommandKeepsNobodyAway` | the last three: programs go on, and **every Git ends**, which nothing in the product makes sure of |
| 5. `repair` | `OnlyLeftoversAreRemoved`, `APackWithoutItsIndexStays`, `ADrainCanPack`, `AnEntryHasItsSnapshot`, `AStrangeRefStaysWithoutTheWord`, `RepairSaysInOrderOnlyWhenItIs`, `RepairOfAnOrderedStoreWritesNothing`; `RepairEnds`, `NoLeftoverStays` | the last two: as in 4. `NoLeftoverStays` also needs that a person runs `repair` again while something is left, at last with `--nothing-running`, and that time passes where an age decides |
| 6. Nothing under `refs/register/tmp` stays | `NothingTemporaryStays` | as in 4, and a later write or `repair`. Without locks also time, and at last `--nothing-running` |

`NoEventKeyWithoutItsCommand` and `AnEventKeyIsNotLeftAlone` are about `init` and `uninstall` (the second needs that `init` goes on), `TypeOK` about the model.

**What the text before D72 did not keep** (round 1; `-` holds). Each number is the length of a trace, in states:

| Promise | Crashes | SetAside | Sharing | APersonsGc | NoLocks | NoLocksRepair |
|---|---|---|---|---|---|---|
| `RefsNameWhatIsThere` | - | - | - | 15 | - | 16 |
| `TheLedgerOnlyMovesForwards` | - | - | - | 13 | - | - |
| `ReportedIsThere` | - | - | - | 17 | - | - |
| `OnlyLeftoversAreRemoved` | - | - | - | - | - | 14 |
| `TheStateSaysNoMoreThanTheStore` | - | - | - | 16 | - | - |
| `AnEntryHasItsSnapshot` | 11 | 10 | 12 | 10 | 12 | 10 |
| `RepairSaysInOrderOnlyWhenItIs` | 26 | 38 | 28 | - | - | 35 |
| `RepairOfAnOrderedStoreWritesNothing` | - | - | - | 44 | - | - |
| `NoLeftoverStays` | 37 | 47 | 57 | 48 | - | 44 |

With a hook and a drain in place of the `import`, `QueuedIsNeverLost` failed beside a person's gc too (19).

**The four older traces beside a person's `git gc`**, for the tests of M2-9. In each, the stand-in for that gc has to stop at the place in bold. The rounds with real Git are those of round 1 (scripts and logs in `.work/_scratch/model-store`: `person.py`, `pack.py`, `back.py`, `order.py`, `waits.py`).

1. *A pack without its index* (D72 rule 1, 18 states). The gc has given its new pack its name **and stops before it names the index**. A writer of ours finds a pack without an index. The gc names the index, the writer removes what has the name, and the gc deletes the old packs. Every ref names objects that are gone. An hour does not help: when an earlier gc over the same objects was killed at that place, the writer finds the old pack and then removes the new one, which has the same name. *Real Git:* the store was lost in 64 of 64 removals with 2.56.1 and in 70 of 70 with 2.34.8.
2. *`gc.pid`* (rule 2, 25 states). The store is one pack. An `import` has made its temporary refs and is killed. The gc writes one new pack, with the draft in it, **and stops before it deletes the packs that it had listed**. `repair` deletes the temporary refs, removes `gc.pid` and packs: without the draft its pack is the first one again, with the same name, so it deletes the other. The gc goes on and deletes the first one. *Real Git:* lost in 27 of 80 rounds with 2.56.1 and in 80 of 80 with 2.34.8.
3. *Old objects* (rule 3, 14 states). An `import` was killed more than two weeks ago, and its objects lie in a pack that nothing reaches. The same import runs again: `fast-import` finds the objects and does not write them. The gc looks at what the refs reach before that import has its temporary refs, **and stops before it deletes the old pack**. The import moves its refs. The gc goes on, and the ledger names a commit that cannot be read. *Real Git:* so with both.
4. *Refs* (rule 4, 20 states). The gc packs the refs: it has the lock file of the ledger's ref **and stops before it deletes the loose ref**. A writer of ours removes that lock file as a leftover, moves the ledger and says "written". The gc deletes the loose ref, and the ledger is back at its old value. *Real Git:* in 5 of 300 rounds with 2.34.8, in none of 300 with 2.56.1. So this test needs the older Git or a stand-in.

**It bites.** The header has two tables: each rule of D72 and D76 and the proposed one taken back, and 37 more changes, each with the promise that then fails and the length of its trace. Between them every promise fails at least once. By TLC's coverage every step of the model is taken in the fast or the full gate, but for the two that need a store without the keys beside a person's gc (`GcPacksRef`, `GcPrunesRef`).

**More of real Git in this round** (2.56.1 and 2.34.8, temporary stores)

- `git index-pack -o <name>` with a name that does not end in `.idx`: 2.56.1 ends with status 128 ("does not end with '.idx'"). With `--no-rev-index` it works, and so does 2.34.8. The index has the same bytes as the lost one.
- An index whose pack is gone: Git reads the store as before, and the next `git gc` deletes it (both).
- A `gc.pid` that is 13 hours old, of a process that lives: a second `git gc` takes it over and runs. With the time of that file set to now, it refuses (both).
- From `gc.pid.lock` to the start of `git repack`, which lists the packs, a `git gc` took 28 ms or more (60 runs of each Git, busy machine).

## Needs a decision

**1. A pack gets its index only when no `git gc` can be at work.** I recommend it, before M4-4a and M2-9 land. For §5.1, "Leftovers":

> A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours (as long as Git respects it), looked at just before the index gets its name; `repair --nothing-running` does not ask. Until then the pack stays, nobody packs, and `repair` and `doctor` name it.

- What it costs: when a `gc` was killed in one of the short moments in which a pack has no index (between its two names, or while it deletes an old pack), nothing packs for up to 12 hours, and a purge stays open for as long. `repair --nothing-running` ends the wait at once.
- What is left: a `git gc` that starts between the look and the rename. Before it lists the packs it has to start another program, which took 28 ms or more here, and the look and the rename are two calls one after the other.
- What to change: `give_index` of M4-4a (`crates/host/src/store_io/index.rs` in `.work/m44a`), which has no such look now; one sentence in D76 or a decision of its own; M2-9, new point 2, and its tests of acceptance (the two traces above). The test `a_gc_that_was_killed_is_made_good` (`crates/cli/tests/cli/repair.rs`) kills a real `gc` at seven moments and expects that one `repair` is enough. When a kill hits one of those short moments, `repair` will then end with status 2, and `--nothing-running` finishes it.
- In the model only words change if you take the rule as it stands: "proposed" goes in the header of `Store.tla` and "NOT IN THE TEXT YET" at `AGcCanBeAtWork`, and the same in the README row of `APackWithoutItsIndexStays`.
- Other ways. *Let a pack wait only when it is not younger than the `gc.pid`*, because only such a pack can be on that `git gc`'s list: holds too (576,056 states in larger worlds). It saves the wait after a `gc` that was killed between its two names, but not after one that was killed between two deletions, and of those moments there is one for each old pack. *Ask whether the process in `gc.pid` lives*: holds too, and heals at once, but `std` cannot ask that, and the file can name another machine. *Pack first and give the index afterwards*: Git then judges the `gc.pid`, but the older Git deletes the pack, against §5.1. *Take Git's own `gc.pid.lock` meanwhile*: exact, but a kill leaves a file that only the person's word removes.

**2. Close Git's 12 hours for our own `gc`?** I recommend it, in M2-9. It is less urgent.

- Git respects the `gc.pid` of a living process for 12 hours only. A machine sleeps for longer than that while a person's `git gc` runs in the store. It wakes up, and a drain or `repair` starts a `gc` beside the first one. Each can then delete the pack that the other relies on: `RefsNameWhatIsThere` fails after 26 states.
- That is the danger of `gc.pid.lock` again. The sleep must be longer, but it can begin at any moment of the `git gc` and not in one instant only.
- The step: before gitregister starts a `gc`, it sets the time of a `gc.pid` that is there to now (`File::set_modified`). Git then asks whether the process lives, however old the file was. Every promise holds with it when a person's `gc` slept (139,341 states), but for the two cases below.
- What it costs: a `gc.pid` whose number belongs to another program by now, or that names another machine, is no longer taken over by us after 12 hours. Then nothing packs until `repair --nothing-running`.
- What it leaves, both only after a sleep of more than 12 hours: the fault of decision 1, whose rule goes by the same 12 hours (21 states); and a person who types `git gc` beside one of ours that slept. The second deletes a pack that has its name and not yet its index (`APackWithoutItsIndexStays`, 25 states). No ref loses anything by that, because while ours is at work nobody else moves a ref.
- Neither D76 nor the model has it. In `Store.tla` it is three lines, in `StartGc` and `AnHourPasses`.

## Where the text still says something else

The first six can become faults of the program. The others are small.

| Where | It says | The model has, or Git wants |
|---|---|---|
| §4.3; §5.5, step 4; D78, point 7; M2-9, new point 4 | a merge was cut short when the copy "is ahead of the local ledger" | ... when the copy has a record that the local ledger lacks (D78's "comparison of two trees"). `repair` drains first, so its own drain can have moved the ledger, and then the copy is not ahead in Git's sense. A `repair` that asks Git for "ahead" leaves the merge and says "in order" (42 states) |
| M2-9, new point 5 | `repair` "removes a stale `lock` file before its drain" | Git's lock files: `*.lock` under `refs/register/`, `packed-refs.lock`, `packed-refs.new`. Never `register/lock`: it "stays in place" (D26), or two programs can each have "the lock" |
| §5.1, "Leftovers" | the index gets "a temporary name beside it that does not end in `.idx`" | Add `--no-rev-index`, or Git 2.56.1 refuses the name. And the name must be one that a later writer removes as unfinished (`tmp_*`). M4-4a does both |
| §5.6; M2-9, design 5 | a purge stays open when Git refuses its `gc` because of a `gc.pid` | Also because of a `gc.pid.lock`. If a killed `gc` left that one, only `repair --nothing-running` helps, so the purge has to name that command |
| D76, "What it costs" | "One `index-pack` in a drain after a `gc` that was killed" | For a pack that gets no index it is one in every drain that comes to its packing, each reading the whole pack, until a person runs `repair --nothing-running`. A note of the pack that failed would save them |
| §5.1, "The order of `repair`" | nothing about the person's word | "With `--nothing-running` its drain already removes Git's lock files." Otherwise a reader builds the word into the last part only |
| §5.1, "Leftovers" | "Two things that a killed `git gc` leaves are not removed" | Three: the pack, `gc.pid`, `gc.pid.lock` |
| §5.1, "a drain that is about to pack" | not when that is | Before every `git gc --auto` of the detached drain. Only Git knows whether its thresholds are reached |
| M2-9, acceptance 2 | "`host` test `after_a_killed_gc_the_store_is_packed_again`" | It is in `crates/cli/tests/cli/repair.rs`. It plants a `gc.pid.lock` too, which plain `repair` now leaves and names, with locks as well |
| M2-9, acceptance 3 and new point 6 | keys "from `init` and from `repair`"; three more promises | Also from a drain, also when its `gc --auto` then has nothing to do. And two more promises: `Store.ADrainCanPack`, `Store.TheLedgerCatchesUp` |
| M7-5, items 63 and 67 | 63: the drain packs nothing while such a pack is there | It gives the index first (D76). Item 67 can name `Store.AnEventKeyIsNotLeftAlone` |

One question of words is open: `doctor` names a `config.lock`, and nothing says that `repair` does. The file is in nobody's way but that of a person's `git config`, so either is right. The model does not have it.

## Not done / known gaps

- `scripts/gate fast` was not run: this session was to start no cargo builds. The four `.cfg` files need their lines in `verification/models.txt`, or the gate refuses them.
- The model is bounded and is about the design, not the code. It knows of Git what its header says, nothing of bytes, and of time only the order.
- What Git versions between 2.34.8 and 2.56.1 do with a pack without its index was not tried.
- **No model has D41**, how two drains without locks keep apart. The header of `drain` leaves file systems without locks to `store`, and mine left D41 to `drain`; mine says so now. Every promise of `store` holds with two drains at work at once there. What D41 protects is the state of a session that both fold. It is a small protocol of its own (announce, look, give way), if you want it modelled.
- Not in the model: how a register is made and deleted, power cuts, `git maintenance` with other tasks than `gc`, the push and a remote that changes (`sharing`), the removal of content and what a tombstone in a merge asks for (`purge`).
- No configuration has what is known to fail: what 5.1 says a person must not type (`git repack -a -d`: store lost after 24 states), Git's 12 hours, a person's `git gc` in a store that does not have the two keys yet, and an `init` that is killed without locks before it has read its section back.
- That `repair` says "in order" only when it is so is not claimed beside a live Git of a person: that one can leave something after the look.
- An entry without its snapshot that an older version left cannot be found: it looks like the entry of a session whose content is elsewhere (D29). D72 rule 5 keeps new ones out.
- The tests that the README rows name were found by name and comment. I did not read each body, and ran none. Four of them are in `.work/m44a`, not on `dev`.
- The index of my copy still has round 2, staged by you. Round 3 is in the working tree. Stage again before you make a patch.

## Out-of-scope observations

None in this round.
