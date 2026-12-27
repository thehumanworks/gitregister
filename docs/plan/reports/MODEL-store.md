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
