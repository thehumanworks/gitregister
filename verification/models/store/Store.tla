------------------------------- MODULE Store -------------------------------
\* The private store: how the programs of gitregister write it beside each other, what a crash of any of them leaves there,
\* and what `repair` makes of it.
\*
\* WHAT IT MODELS. ARCHITECTURE 4.1 to 4.5 (the store, its refs, the ledger as a chain of commits, the ref of a session as a
\* set of snapshots, the state files), 5.1 (hooks that queue, the three steps of a write, crashes, "The lock covers Git",
\* "Leftovers", "Packing", "The order of `repair`", the wait for the lock), 5.3, steps 6 and 8 (a session that is captured
\* again), 5.5 as far as `sync` and `transcript --fetch` write the store, 5.6 as far as the removal here is about the store
\* (the tombstone, the ref, the objects, the question to the store, and who ends it where there are no locks; a pack without
\* its index), 5.9 as far as `init` and `uninstall` change hooks under the lock, 7.1 (the reader, how a ref moves). DECISIONS
\* D22, D26, D27, D29, D30, D31, D35, D39, D72, D76, D80, D89, D90, D93 (point 4), of D70 that the copy of a remote's ledger
\* moves first, and of D78 and D83 who ends a merge that was cut short. Packet M2-9 for the last look of `repair`, M4-8 for a
\* purge without locks, M7-5, item 67, for the last look of `init`. REQ-STORE-007, REQ-LEDGER-001, REQ-CAPTURE-008,
\* REQ-PRIV-002, REQ-INST-001, REQ-INST-004, REQ-INST-006, REQ-NFR-004. All of it as of commit 1ba8914.
\*
\* The rules of D72, D76 and D80 come from this model, and those of D89 and D90 were checked with it. "Why the rules are
\* there", below, has what fails without each. What the text before them did not keep, world by world, and the steps of the
\* traces: docs/plan/reports/MODEL-store.md.
\*
\* EIGHT RULES ARE PROPOSED and are not in the text yet. Each is marked where it is a step, and without each a promise fails
\* (P1 to P8 in the table). When the text has them, or something better, this paragraph goes. All but P6 are about a file
\* system without locks.
\*   - P1. Only `repair --nothing-running` takes `here` out, whatever the store answers (`Forgets`, `AsksStore`). With it
\*     `transcript --fetch` can fetch there too (`Fetches`; today it fetches nothing, D93, point 4).
\*   - P2. It first makes sure that no `git gc` is at work, whenever there is a `gc.pid`, and not only when there is a
\*     `ledger.lock` (`Probes`).
\*   - P3. It takes away what killed writers left before it does the removal here, and not last (`Look` and `Remove` in its
\*     part 0).
\*   - P4. Once its own lock file is there, it does nothing more on the person's word (`MakesItsLock`).
\*   - P5. A writer looks for a lock file of Git also before it fetches, and not only before it writes objects (`StartFetch`).
\*   - P6. An unfinished file keeps a purge open, as an object does that nothing reaches (`IsClean`). With locks too.
\*   - P7. A purge whose tombstone is missing gets that first, also when it is `repair` that finishes it (`Read`).
\*   - P8. `repair --nothing-running` waits like every other command for the drains that have announced themselves, and takes
\*     announcements away only after that (`Ask`).
\*
\* WHERE IT MEETS THE OTHER MODELS.
\*   - `drain` decides what becomes of an event, in which rounds, what `state/tried` says, and in which order the state files
\*     are written. Here a drain is one round, an event asks for one capture, and one state file stands for all of them.
\*   - `drain/Announce.tla` has how commands without locks keep apart (D41, D87), and what a purge does there to the state
\*     files and the events. Here two drains can be at work at once, that of a hook and that of a plain `repair`, and every
\*     promise holds: what D41 protects is the state of a session that both would fold. Of the announcements the store needs
\*     one: a drain ends when it sees that `repair --nothing-running` is at work (`Ask`).
\*   - `sharing` decides which records go to a remote, how a push is tried again, and `trusted`. Here a `sync` fetches one
\*     ledger, moves the store's copy of it and merges it, all under the lock. The push needs no lock and is not here. A merge
\*     that was cut short is ended here from the store alone (D78). What a `sync` or `fetch` does with it when the remote has
\*     changed or lost its ledger since is there, and what a tombstone in it asks for is in `purge`.
\*   - `purge` has the removal here as one step under the lock, and the remotes. Here it has its steps, with a kill between
\*     any two of them, and where there are no locks also with writers beside it. That the copy of a remote's ledger moves
\*     before the local ledger is a rule of `purge` (D70); here is what a crash between the two leaves.
\*
\* LEFT OUT, AND WHY THAT IS SAFE.
\*   - How a register comes to be and goes (4.1, 5.9: a lock file that went with its register has rules of its own there),
\*     `pause`, and the hook files of Git and of the agents. Here the register is there.
\*   - Power cuts, full disks, damaged objects. A crash here is a program or a Git that is killed: what it had written before
\*     is there. D39 says what a power cut takes. Of damage there are two cases, for the rules about them (5.1): a pack from
\*     which no index can be made and which has nothing that a ref reaches (`Spoilt`), and one that has lost its index and has
\*     all that the refs reach (`Lost`), also beside a disk that is full, so that no index can be made of any pack.
\*   - Bytes, hashes, two observations that are one record: the proofs of the kernel and the tests have those.
\*   - What else can happen to the store's own `config`. It is "replaced whole by a rename" (5.1), so a writer that is killed
\*     leaves it as it was. The `config.lock` of a killed `git config` is in the way of no program of gitregister; `repair
\*     --nothing-running` removes it. `init` writes the two keys as well; here `repair` and the drain do.
\*   - That a `.keep` file holds a new pack of `fast-import` together until its refs are there. Without it a `gc` can pack
\*     those objects again, which is the harder case. A `fast-import` that is killed between the names of its pack and its
\*     index leaves the same file as a `gc` that is killed there.
\*   - The files `.gitregister.tmp*` of a killed program, which nobody reads and, by the text, nobody removes (M7-5, item 69).
\*   - More than one ref of a kind. The ledger here stands for each ref that `git pack-refs` packs, and the ref of the session
\*     that is purged for the store's refs of it under `refs/register/remotes/` too.
\*   - Two commands that replace `purging/<session id>` at once, which is in no model (D89). A scrub: for the store it is a
\*     writer that brings new snapshots and then does the same removal.
\*   - What `transcript --fetch` refuses. Here a tree that it brings is always good. With locks it removes what it refuses in
\*     the same hold (D93), and a kill before that leaves objects without a ref, as any other kill does.
\*
\* WHAT THE LOCK RELIES ON (4.1, 5.1, D26, D31).
\*   - It belongs to an open file, and the system frees it when the last copy of that open file is closed, however its owners
\*     ended. So there is no age and no process number to judge, and no step here takes the lock over: `Ask` needs a lock that
\*     is free.
\*   - Every Git that writes is lent a copy, so the lock lasts until the program and its Git have both ended (`IsLent`,
\*     `GitLetsGo`). One is not: the `index-pack` that a `git fetch` starts. When that `git fetch` alone is killed,
\*     `index-pack` works on for a moment without the lock (D51). What it brings can be the content of a session that is
\*     purged meanwhile: the purge then finds its unfinished file and takes it away, or finds what has come (PurgeFetch).
\*   - The file `lock` stays where it is, and whoever sees it sees the same lock. The text does not speak of a network file
\*     system that grants locks within one machine only. There each machine has a lock of its own and nobody knows it.
\*   - Only gitregister asks for it. A `git gc` that a person runs in the store does not: rules 1 to 4 of D72 and rules 1 and
\*     3 of D76 are there for that.
\*   - Every Git ends. Nothing in the product makes sure of it (docs/plan/tasks/M7-5-hardening.md, items 1, 11 and 16).
\*   - It can stay for a moment after its owner let go (`copy`, `CopyGoes`): a child that is being started has every open file
\*     of its parent until its exec. Every promise here holds with it: whoever finds the lock busy asks again, and nobody
\*     waits for ever as long as a child gets to its exec. "`host` starts programs from one thread only" (7.1), so the product
\*     does not do it to itself; the tests on Linux did. A Git that was lent the lock is a child with a copy too. That copy is
\*     meant, and it goes when that Git ends.
\*
\* WITHOUT LOCKS (`w.locks` is FALSE: the system answers "not supported", 5.1, D26, D35, D41) nobody knows whether a writer
\* lives. Then three things carry the promises: a ref moves only from the value that the plan was made from; what has a name
\* of its own goes when it is an hour old; what has a fixed name goes only when a person says that nothing else is running. A
\* live writer that is older than an hour can lose its unfinished files or its temporary refs. It fails then, and nothing that
\* was stored is lost (`OnlyLeftoversAreRemoved`).
\*
\* Nobody drops an object there but `repair --nothing-running` (D89). It can, because the person says that nobody else is at
\* work, and because the ledger's lock file, which it makes itself, then keeps everybody out for as long as its `git gc`
\* works. What nobody can see is a `git gc` whose command was killed: it is "stray" here. Its `gc.pid` is there as long as it
\* works, and Git keeps a second one out by it.
\*
\* TIME is order only. Whoever finds the lock busy can give up at any moment (the product: after 10 seconds). "An hour passes"
\* is a step: what a dead program left gets old, and on a machine that slept (`w.slept`) also what a writer at work has. With
\* locks only the age of a `gc.pid` counts: Git asks for it, and so does the rule of D80. That of a `gc` at work does not get
\* old here; "What no rule closes" says what happens when it does. The hour, and the 12 hours of a `gc.pid`, are one step.
\* With the hour alone as a step too the promises about states and steps hold as well (tried).
\*
\* STEPS THAT ARE ONE HERE.
\*   - The reads of a plan. With the lock nobody else writes; without it the transaction checks each value that was read
\*     (D31).
\*   - The removal of several leftovers. When it is cut short some are left, as when they were never found.
\*   - All locks of a ref transaction: "Git takes all of the locks of a transaction before it changes any ref". The refs move
\*     one after another.
\*   - `git gc` makes its lock file, looks at `gc.pid` and decides. No second one looks while the lock file is there.
\*   - The two packs that a `gc` makes get their names in one step and their indexes in the next, and it deletes in two steps.
\*   - `repair` or a drain gives a pack its index: it writes the index under a temporary name, looks whether a `gc` can be at
\*     work, and renames it. A `gc` can start between the look and the rename, but `git repack`, which lists the packs, began
\*     28 ms or more after `gc.pid.lock` was made (60 runs of each Git, on a busy machine). With the look as a step of its own
\*     RefsNameWhatIsThere fails, 20 states. When that is cut short, a file with a temporary name is left, and the pack is as
\*     it was. When a person's `gc` has deleted the pack in the meantime, an index without a pack is left. Git does not look
\*     at it, and the next `gc` deletes it (tried with both Gits).
\*   - The look for a pack without its index and the start of our own `gc`. Only another `gc` can put one there in between.
\*     Beside one that is at work ours is refused, and what a killed one left there is in other packs too.
\*   - `repair` learns that no event waits and takes the lock. An event that comes in between is one that came later.
\*   - A writer without locks looks for a lock file of Git and starts its Git. `repair --nothing-running` cannot make its lock
\*     file in between: a command that is at work then contradicts the person's word, and a drain at work has announced
\*     itself, so that `repair` waits for it. (A `repair` that waits has not announced itself yet here, so more drains can
\*     come before it than in the product.)
\*   - The ref of a purged session goes: one transaction with one change.
\*   - Two writes are not one here: `repair` ends a merge first and completes captures then. The other order holds as well
\*     (tried).
\*
\* THE WORLDS (end of the file). A world says which programs there are, how many kills, whether there are locks, and what lies
\* in the store at the start; `Worlds` is a set of them, and one run of TLC takes all. Why small ones are enough:
\*   - One record for each event and command. Every promise is about one record: is it there, both halves, and reported? Two
\*     of one program would go the same way together.
\*   - Two or three writers and `repair`. With the lock one works at a time, so a third only waits. Without it, what one does
\*     to another is a matter of two. `Store.full.cfg` has five programs.
\*   - One kill. It leaves every state that a crash leaves, between any two steps. With two (the larger worlds) the second
\*     comes while the first is being cleaned up.
\*   - One old object that nothing reaches (`unreached`), one event that was set aside, one older capture of the session, one
\*     strange temporary ref, one pack that gets no index: one of each kind. One session that is purged; it is another one
\*     than that of the captures, and all that the store has of it is one object, because a purge takes it as a whole. In one
\*     world an `import` records that very session (`w.same`), and in one `transcript --fetch` brings its content
\*     (`w.fetches`).
\*   - Where `repair --nothing-running` is at work without locks, everybody else comes later (`w.later`): that is what the
\*     person's word means. A hook comes at any time.
\*   - A store without the two keys has a world with a person in it only where the person comes after a drain that was about
\*     to pack (`w.late`): before that nothing is promised ("What no rule closes").
\* No state constraint cuts anything off: every world is finite and is searched to its end.
\*
\* THE CONFIGURATIONS. The promises over time cost TLC about twenty times as much for a state as the others, so they are
\* apart.
\*   Store.cfg             fast   the promises about states and steps, `SmallWorlds`
\*   Store.purge.cfg       fast   the same for a purge, and for `repair --nothing-running` without locks: `SmallRemovals`
\*   Store.ends.cfg        fast   the promises over time, `SmallestOfAll`
\*   Store.full.cfg        full   as Store.cfg, `LargeWorlds`
\*   Store.purge.full.cfg  full   as Store.purge.cfg, `LargeRemovals`
\*   Store.ends.full.cfg   full   as Store.ends.cfg, `LongOfAll`
\*
\* WHAT GIVES THE FAIRNESS.
\*   - `AHookEnds`: the system runs the hook. It needs no step of anybody else.
\*   - `TheLockComesFree`, `RepairEnds`: the programs go on, a child gets to its exec, and every Git ends. Nothing in the
\*     product gives the last: a Git that hangs keeps the lock for ever (D31 names it as the cost).
\*   - `NothingTemporaryStays`, `NoLeftoverStays`: the same, and somebody writes later or runs `repair` (the next hook starts
\*     a drain; a person). Where an age decides, time passes. For what only the word of a person removes, a `gc.pid.lock` for
\*     one, that person runs `repair --nothing-running` at last, while nothing else runs. "A command that finds nothing to
\*     write takes no lock, so it also cleans nothing": without a later write and without `repair` a leftover stays.
\*   - `TheLedgerCatchesUp`: the same; it is `repair` that ends the merge. The next `sync` or `fetch` with that remote does it
\*     too (tried without a `repair`), but nobody has to run one.
\*   - `AWaitingCommandGetsItsTurn`: the waiting command goes on asking, and the drain comes to the end of its round.
\*   - `AStoppedCommandKeepsNobodyAway`: the drain goes on asking.
\*   - `AnEventKeyIsNotLeftAlone`: `init` goes on.
\*   - `APurgeIsFinished`: with locks somebody runs the purge again, because it ended with status 2 (a person, or the next
\*     `sync` or `fetch`); without them the person runs `repair --nothing-running` at last. And a command that waits for the
\*     lock gives up after 10 seconds.
\*
\* WHY THE RULES ARE THERE. Each rule taken back, and the others as they are: the promises that fail, and after each the
\* length of the trace, in states. (Where RefsNameWhatIsThere fails, WhatIsNeededIsNeverDeleted does too, at the same length
\* or a little later. NoLocksBefore is NoLocksImport with `Before` in the store.)
\*   rule    what is done in its place                 what fails then
\*   D72 1   a pack without its index goes at once     APersonsGc: RefsNameWhatIsThere 18, OnlyLeftoversAreRemoved 16,
\*                                                     APackWithoutItsIndexStays 16, RepairOfAnOrderedStoreWritesNothing 26
\*                                                     NoLocksRepair: RefsNameWhatIsThere 15, OnlyLeftoversAreRemoved 13,
\*                                                     APackWithoutItsIndexStays 5
\*           it goes when it is an hour old            APersonsGc: RefsNameWhatIsThere 38, OnlyLeftoversAreRemoved 36,
\*                                                     APackWithoutItsIndexStays 26, RepairOfAnOrderedStoreWritesNothing 48
\*                                                     NoLocksRepair: RefsNameWhatIsThere 15, OnlyLeftoversAreRemoved 13,
\*                                                     APackWithoutItsIndexStays 5, RepairSaysInOrderOnlyWhenItIs 43
\*   D72 2   whoever has the lock removes `gc.pid`     APersonsGc: RefsNameWhatIsThere 25, OnlyLeftoversAreRemoved 7,
\*                                                     NoTwoGcAtOnce 16, APackWithoutItsIndexStays 24
\*   D72 3   a `gc` beside a writer drops what is old  APersonsGc: RefsNameWhatIsThere 14
\*                                                     NoLocksRepair: RefsNameWhatIsThere 18
\*   D72 4   the person's `gc` packs the refs          APersonsGc: TheLedgerOnlyMovesForwards 17, ReportedIsThere 20,
\*                                                     OnlyLeftoversAreRemoved 7, TheStateSaysNoMoreThanTheStore 19
\*   D72 5   one transaction for both halves           Crashes: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 26
\*                                                     SetAside: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 44
\*                                                     Sharing: AnEntryHasItsSnapshot 11
\*                                                     Again: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 26
\*                                                     NoLocks: AnEntryHasItsSnapshot 12
\*   D72 6   `repair` drains last                      SetAside: RepairOfAnOrderedStoreWritesNothing 17,
\*                                                     RepairSaysInOrderOnlyWhenItIs 39
\*                                                     Crashes: RepairOfAnOrderedStoreWritesNothing 14,
\*                                                     RepairSaysInOrderOnlyWhenItIs 29
\*   D76 1   `gc.pid.lock` goes when it is an hour old APersonsGc: RefsNameWhatIsThere 26, OnlyLeftoversAreRemoved 7,
\*                                                     NoTwoGcAtOnce 16, APackWithoutItsIndexStays 25
\*   D76 2   a drain gives no pack its index           AnOldStore: ADrainCanPack 19
\*           it packs beside one that gets none        Strangers: APackWithoutItsIndexStays 25
\*           `repair` packs beside one that gets none  Strangers: APackWithoutItsIndexStays 12
\*   D76 3   a drain does not write the two keys       AnOldStore: RefsNameWhatIsThere 35, TheLedgerOnlyMovesForwards 36,
\*                                                     ReportedIsThere 39, OnlyLeftoversAreRemoved 27,
\*                                                     TheStateSaysNoMoreThanTheStore 38
\*   D80     an index is given beside a `gc`           RepairRevives: RefsNameWhatIsThere 20
\*                                                     DrainRevives: RefsNameWhatIsThere 34
\*   D85     a drain does not heed `repair`            WordHook: RefsNameWhatIsThere 30, TheLedgerOnlyMovesForwards 26,
\*                                                     OnlyLeftoversAreRemoved 16, TheStateSaysNoMoreThanTheStore 28,
\*                                                     AnEntryHasItsSnapshot 28, QueuedIsNeverLost 29, NoTwoGcAtOnce 34,
\*                                                     RepairSaysInOrderOnlyWhenItIs 54, RepairOfAnOrderedStoreWritesNothing 60
\*   D89 1   a purge without locks runs its `gc`       NoLocksSame: RefsNameWhatIsThere 29, FinishedHereIsGone 30
\*   D89 2   `repair` runs its `gc` with no lock file  WordImport: RefsNameWhatIsThere 28
\*                                                     WordHook: RefsNameWhatIsThere 30
\*                                                     WordSync: RefsNameWhatIsThere 29
\*   D89 3   the person's word removes `gc.pid`        UnseenOld: RefsNameWhatIsThere 19, NoTwoGcAtOnce 21,
\*                                                     RepairSaysInOrderOnlyWhenItIs 18, APackWithoutItsIndexStays 30,
\*                                                     RepairOfAnOrderedStoreWritesNothing 31
\*                                                     UnseenHere: RefsNameWhatIsThere 17, NoTwoGcAtOnce 16,
\*                                                     APackWithoutItsIndexStays 27, RepairSaysInOrderOnlyWhenItIs 37,
\*                                                     RepairOfAnOrderedStoreWritesNothing 60
\*                                                     UnseenFull: RefsNameWhatIsThere 10, OnlyLeftoversAreRemoved 8,
\*                                                     NoTwoGcAtOnce 10, RepairOfAnOrderedStoreWritesNothing 12,
\*                                                     RepairSaysInOrderOnlyWhenItIs 21
\*   D90     a pack goes on the word alone             LostPackFull: WhatIsNeededIsNeverDeleted 9
\*                                                     PurgeLost: WhatIsNeededIsNeverDeleted 8
\*   P1      the store's answer ends a removal         NoLocksSame: FinishedHereIsGone 20
\*                                                     NoLocksLeft: FinishedHereIsGone 14
\*                                                     NoLocksFetch: FinishedHereIsGone 20
\*   P2      it asks only beside a `ledger.lock`       UnseenHalf: RefsNameWhatIsThere 18,
\*                                                     RepairOfAnOrderedStoreWritesNothing 10, RepairSaysInOrderOnlyWhenItIs 28
\*                                                     UnseenFull: RefsNameWhatIsThere 9, OnlyLeftoversAreRemoved 7,
\*                                                     RepairOfAnOrderedStoreWritesNothing 11, RepairSaysInOrderOnlyWhenItIs 28
\*                                                     NoLocksFull: RefsNameWhatIsThere 30, OnlyLeftoversAreRemoved 28,
\*                                                     RepairOfAnOrderedStoreWritesNothing 32
\*           it does not ask whether a `gc` is at work UnseenOld: RefsNameWhatIsThere 17,
\*                                                     RepairOfAnOrderedStoreWritesNothing 9, RepairSaysInOrderOnlyWhenItIs 27
\*                                                     UnseenHere: RefsNameWhatIsThere 15, RepairSaysInOrderOnlyWhenItIs 35,
\*                                                     RepairOfAnOrderedStoreWritesNothing 67
\*                                                     WordImport: RefsNameWhatIsThere 37,
\*                                                     RepairOfAnOrderedStoreWritesNothing 65
\*   P3      leftovers go last                         NoLocksLeft: FinishedHereIsGone 27, RepairSaysInOrderOnlyWhenItIs 16
\*   P4      the word holds until `repair` ends        WordImport: OnlyLeftoversAreRemoved 39
\*                                                     WordHook: OnlyLeftoversAreRemoved 41, NoTwoGcAtOnce 51
\*                                                     WordSync: OnlyLeftoversAreRemoved 38
\*   P5      `sync` fetches without that look          WordSync: RefsNameWhatIsThere 31
\*   P6      an unfinished file does not count         PurgePerson: FinishedHereIsGone 28
\*   P7      the ref goes without a tombstone          WordImport: AnEntryHasItsSnapshot 7
\*   P8      it takes announcements away at once       WordHook: RefsNameWhatIsThere 30, TheLedgerOnlyMovesForwards 26,
\*                                                     OnlyLeftoversAreRemoved 16, TheStateSaysNoMoreThanTheStore 28,
\*                                                     AnEntryHasItsSnapshot 28, QueuedIsNeverLost 29, NoTwoGcAtOnce 34,
\*                                                     RepairSaysInOrderOnlyWhenItIs 54, RepairOfAnOrderedStoreWritesNothing 60
\*   - What a removal of a pack without its index costs is the whole store: a pack is named after its content, so what goes
\*     can be the new pack of a `gc` at work. Without locks (NoLocksRepair) no Git of a person is needed for it: two writers
\*     see the same old pack, `repair` removes it and packs, and then the other one removes the new pack by its name.
\*   - That nobody packs beside a pack that could get no index saves one that lost its index through damage from an older Git.
\*     No other promise needs it.
\*   - That a drain gives a pack its index is there so that packing goes on without a person. Nothing is lost without it.
\*   - D80 (`AGcCanBeAtWork`): a pack without its index can hold what a `gc` of ours had dropped. A `git gc` of an older Git
\*     that a person typed has it on its list and deletes it at its end. When it gets an index in between, a writer finds old
\*     objects in it, does not write them again, and moves its refs to what is gone then. The rule costs time and nothing
\*     else: what a killed `gc` left waits for its index until its `gc.pid` is 12 hours old or a person gives the word, and
\*     nobody packs until then (`ADrainCanPack`).
\*   - D89, points 1, 2 and 4, and P5: a `git gc` decides at its beginning what it drops, and deletes it at its end. A writer
\*     that comes in between finds such an object, does not write it again, and names it. With locks nobody comes in between.
\*     Without them the ledger's lock file keeps everybody out, and what does it is that a writer looks for that file before
\*     it makes an object. That Git refuses a transaction that names the ledger while the file is there is not enough: without
\*     that look RefsNameWhatIsThere fails all the same, 28 states (WordImport), 30 states (WordHook), 31 states (WordSync),
\*     31 states (WordLink). And with the look the names are not needed: without them every promise holds in WordImport,
\*     WordHook, WordSync and WordLink.
\*   - D89, point 3, and P2: a `git gc` goes on when its command is killed. One that drops something runs under the lock file
\*     of a `repair`, and that file is still there: D89 goes by it. One of a drain drops nothing and leaves no such file. When
\*     `repair --nothing-running` gives a pack its index beside it, that is the fault of D80 again (UnseenHalf). And a pack
\*     that this `gc` has named, and not yet its index, looks like one that gets none when the disk is full: `repair` removes
\*     it by its name while the `gc` deletes the old ones. That is the whole store (UnseenFull, NoLocksFull). So it asks for a
\*     `gc.pid`, and lets Git say whether its process lives.
\*   - P1: an `import` of the purged session that has read the ledger before the tombstone and writes its objects when the
\*     store has been asked. Its transaction is refused, and nobody hears of the objects.
\*   - P3: what a killed `import` left has the content too, under a temporary ref, and the question to the store counts that
\*     as reached. So leftovers go first. With the order of D89 a purge can also stay open for ever: a killed Git left the
\*     lock file of the session's ref, the transaction that deletes the ref fails each time, and `repair` never gets to the
\*     step that would remove the file (APurgeIsFinished, 27 states).
\*   - P6: a person's `git gc` that is killed after the purge has looked for leftovers leaves an unfinished file. It can have
\*     all of the session, and Git shows no object of it. The next writer removes it, but the purge has said "finished" by
\*     then.
\*   - P4: from its lock file on others can come, so the word is no longer true. What `repair` finds after that can be a live
\*     writer's.
\*   - P8: a hook's drain that began a moment earlier is at work, and the person does not know of it. `repair
\*     --nothing-running` takes its announcement for that of a killed one, and what it has in the store for leftovers.
\*   - D90 alone is not enough beside such a `gc`: that the refs can be walked is true at the look, and the pack goes a moment
\*     later. With P2 it is.
\*   - Without rule 5 of D72 AnEntryHasItsSnapshot fails already between the two refs, before any crash. What a crash there
\*     costs is that the half stays: NoLeftoverStays, 41 states (an `import` and `repair`).
\*   - Beside a hook and a drain in place of the `import`, rule 4 of D72 taken back costs an event too: QueuedIsNeverLost, 21
\*     states.
\*
\* EACH PROMISE BITES. One change to the model, one world (for RefsNameWhatIsThere, WhatIsNeededIsNeverDeleted,
\* AnEntryHasItsSnapshot, FinishedHereIsGone and NoTwoGcAtOnce see the table above). For an invariant the trace is about the
\* shortest one; for a promise over time (from `AHookEnds` on) it is some trace, and its length is that of one run.
\*   the change                                                   the promise that fails               trace  world
\*   a program that is killed stays the owner of the lock         TypeOK                                   3  Crashes
\*   the copy of a remote's ledger moves with the ledger          TheRemoteOfARecordIsKnown               12  Sharing
\*   a command says "written" when the refs begin to move         ReportedIsThere                          9  Crashes
\*   the transaction does not check the old values                ReportedIsThere                         27  NoLocks
\*   the transaction does not check the old values                TheLedgerOnlyMovesForwards              25  NoLocks
\*   a command gives up also after its write                      WhoGaveUpWroteNothing                   16  Crashes
\*   a hook begins only when the lock is free                     AHookNeverWaits                          2  Crashes
\*   a drain deletes its events when the objects are there        QueuedIsNeverLost                        8  Crashes
\*   the state file is written when the objects are there         TheStateSaysNoMoreThanTheStore           7  Crashes
\*   a Git is not lent the lock                                   TheHolderIsAlone                         8  Crashes
\*   a Git is not lent the lock                                   OnlyLeftoversAreRemoved                 10  Crashes
\*   the lock is taken from whoever has it                        TheHolderIsAlone                         3  Crashes
\*   without locks, the lock file of a ref goes when it is seen   OnlyLeftoversAreRemoved                 12  NoLocksRepair
\*   the reader is not ended before `fast-import`                 NoReaderBesideItsWriter                  6  Crashes
\*   `repair` ends a merge only when the copy is strictly ahead   RepairSaysInOrderOnlyWhenItIs           42  Sharing
\*   `repair` does not say that a pack has no index               RepairSaysInOrderOnlyWhenItIs            8  Strangers
\*   `init` sets the event key first                              NoEventKeyWithoutItsCommand              3  Keys
\*   a drain gives no pack its index                              ADrainCanPack                           19  AnOldStore
\*   a strange temporary ref goes like any other                  AStrangeRefStaysWithoutTheWord           4  Strangers
\*   a pack that gets no index goes without the word              APackWithoutItsIndexStays                4  Strangers
\*   `repair` packs whether there is something to pack or not     RepairOfAnOrderedStoreWritesNothing      6  Crashes
\*   `repair` writes the two keys each time                       RepairOfAnOrderedStoreWritesNothing      5  Crashes
\*   nothing makes a hook go on                                   AHookEnds                                5  ADrain
\*   nothing makes a Git end                                      TheLockComesFree                        14  ADrain
\*   nothing makes a child get to its exec                        TheLockComesFree                        22  ADrain
\*   nothing makes a Git end                                      RepairEnds                              31  ADrain
\*   a writer removes only its own temporary refs                 NothingTemporaryStays                   55  ADrain
\*   nobody runs `repair` again                                   NothingTemporaryStays                   19  ADrain
\*   `repair` gives no pack its index                             NoLeftoverStays                         48  ADrain
\*   nobody runs `repair` again                                   NoLeftoverStays                         18  ADrain
\*   the person never says that nothing else is running           NoLeftoverStays                         11  AGc
\*   no time passes                                               NoLeftoverStays                         20  AGc
\*   `repair` does not write the two keys                         NoLeftoverStays                         19  ASync
\*   `repair` does not end a merge that was cut short             TheLedgerCatchesUp                      43  ASync
\*   a drain does not look at the sign                            AWaitingCommandGetsItsTurn               5  Turn
\*   the last request of a drain heeds the sign too               AStoppedCommandKeepsNobodyAway           2  Stopped
\*   `init` does not read its section back                        AnEventKeyIsNotLeftAlone                 9  KeysNoLocks
\*   nobody runs the purge again                                  APurgeIsFinished                        12  PurgeLeft
\*   nobody says that nothing else is running                     APurgeIsFinished                        25  NoLocksPurge
\*   without locks, `repair` removes leftovers last (D89)         APurgeIsFinished                        27  NoLocksImport
\*
\* WHAT NO RULE CLOSES. No configuration has these.
\*   - A wrong word. Whoever is at work when `repair --nothing-running` is typed without locks can lose what it writes: an
\*     `import` loses its temporary ref (OnlyLeftoversAreRemoved, 13 states) and what it has reported (ReportedIsThere, 26),
\*     and the ledger names what is gone (RefsNameWhatIsThere, 27).
\*   - A clone that has never heard of a session gets its entry and its tombstone with one merge, and by 5.6 it needs no file
\*     then. Without locks an `import` of that very session can be at work. What it has written stays, and no file says so:
\*     FinishedHereIsGone, 17 states, without a kill (NoLocksSame, with that rule in `Marks`).
\*   - Somebody kills the `git gc` alone, neither its command nor its `git repack`. The `repack` goes on (tried with both
\*     Gits), `gc.pid` names a process that has ended, and nobody sees the one that works. With locks it still has the lock.
\*     Without them it is as with a `gc` that nobody looks for (P2).
\*   - A `repair --nothing-running` that stands still for an hour before its lock file is there: a drain takes its
\*     announcement away then, and works beside it (the row of D85). The same when a hook's drain is still at work after the
\*     10 seconds for which that command waits (the row of P8).
\*   - A person types `git repack -a -d` in the store. It looks at no `gc.pid`, so our own packing can run beside it, and each
\*     can delete the pack that the other relies on: RefsNameWhatIsThere, 24 states (APersonsGc). Tried: lost in 20 of 20
\*     rounds with each Git. `git pack-refs` does what rule 4 of D72 keeps `git gc` from doing, and `git gc --prune=now` what
\*     rule 3 does. 5.1 names all three as not to be typed there.
\*   - Two `gc` of which each believes that it is alone. Git takes a `gc.pid` over that is older than 12 hours, also when its
\*     process lives: RefsNameWhatIsThere, 26 states. It needs a `gc` that stands still for that long: Ctrl-Z, a machine that
\*     slept. The rule of D80 goes by the same 12 hours. A known limit (M7-5, item 88): D80 has why our own `gc` does not set
\*     the time of a `gc.pid` to now first.
\*   - A store that an older version made, until `init`, `repair` or a drain that is about to pack has written the two keys.
\*     Without a Git of a person it keeps every promise (tried in all other small worlds). Beside a `git gc` that a person
\*     types before that it fails as without rules 3 and 4 of D72: take APersonsGc with `guarded` FALSE. No configuration has
\*     that world, so none takes the steps `GcPacksRef` and `GcPrunesRef`.
\*   - `init` beside `uninstall` without locks. Until `init` has read its section back the event can be there without its
\*     command: NoEventKeyWithoutItsCommand without its first condition, 6 states. When `init` is killed there, it stays so
\*     until the next `init` or `uninstall`: AnEventKeyIsNotLeftAlone, 9 states.
\*
\* WHAT THE STEPS OF GIT REST ON was tried with 2.56.1 and 2.34.8, in temporary stores (numbers: 2.56.1, then 2.34.8).
\*   - A ref transaction that is killed in the middle has moved the first refs of its input: 6 of 6 and 7 of 7 kills. No rule
\*     here relies on it, because Git does not promise it (5.1).
\*   - Two `gc` over the same objects give their pack the same name. When its pack is removed before the index has its name, a
\*     `gc` still deletes the old packs, and the store is lost: 64 of 64 and 70 of 70 removals.
\*   - A pack without its index that lies there when a `gc` of 2.34.8 lists the packs, and gets one while that `gc` works: it
\*     deletes the pack at its end, and what an `import` found in it is gone, in 20 of 20 rounds. With no index as long as
\*     `gc.pid` is there, in none of 20. A `gc` of 2.56.1 leaves that pack alone.
\*   - Of a pack that it does not need any more 2.56.1 deletes the index first and 2.34.8 the pack. So the pack that is left
\*     in the point above comes from the newer Git, and the `gc` that deletes it is one of the older. A version between the
\*     two may do both.
\*   - A `gc` whose file with a temporary name is removed fails, and the store is whole.
\*   - At its end a `git gc` deletes every index that has no pack of its name beside it, also one with a temporary name. So a
\*     name for an index that gitregister makes must not end in `.idx`. For such a name 2.56.1 wants `--no-rev-index`; without
\*     it `git index-pack -o` ends with status 128.
\*   - 2.34.8 lists a pack without its index and deletes it when it packs; 2.56.1 leaves it alone. In the forms of
\*     gitregister: the `gc --auto` of the drain when there are too many packs (not when there are too many single objects),
\*     and the `gc` of `repair` always. When it was the pack that another `gc` had just named, the store was whole: 40 of 40
\*     rounds each. (The other `gc` was made by hand, step by step.)
\*   - A `gc.pid` of a process of this machine that has ended is taken over at once. One of a living process, or with the name
\*     of another machine, is respected for 12 hours.
\*   - A `gc` that finds a `gc.pid.lock` stops with status 128. One whose own is removed before it becomes `gc.pid` goes on
\*     without a word, and a second `gc` is then not refused (held at that place by a FIFO at `gc.pid`; both Gits).
\*   - Two `gc` at once, one of them stopped between its names and its deletions: lost in 27 of 80 and in 80 of 80 rounds.
\*     With the `gc.pid` left to Git the second one is refused, in 40 of 40 each.
\*   - `fast-import` does not write an object again that is in a pack, and does not make it younger. A `gc` beside it drops it
\*     when nothing has reached it for two weeks, and the ledger then moves to a commit that cannot be read.
\*   - `gc.packRefs=false` and `gc.pruneExpire=never` in the store's own `config` hold for a `git gc` that is typed there, and
\*     what the command line says goes before them.
\*   - `git index-pack` gives a pack its index back, the same bytes; beside a `gc` at work too: 37 of 40 rounds each had a
\*     pack to give one to, nothing was lost and no `gc` failed.
\*   - Our own `gc` packs the refs too, which is no step here (`StartGc`). With that step every promise holds as well.
\*   - A `git gc --prune=now` while `refs/register/ledger.lock` is there ends with 0 and drops what nothing reaches, and Git
\*     refuses every transaction that names the ledger meanwhile, also as a check. Its `pack-refs` fails there. Beside a
\*     `packed-refs.lock` that somebody left, 2.34.8 then ends with 128 and removes nothing; with `gc.packRefs=false` both
\*     work.
\*   - A `git gc` that drops nothing says whether another one lives (`Probes`): afterwards there is no `gc.pid`, or there is
\*     still the one of a living process or of another machine. Its status says nothing: it is 128 too in a store in which a
\*     ref needs a pack that has lost its index. Nothing that a ref needs was gone after it, in any of the cases.
\*   - A fetch into the store while a `git prune --expire=now` is at work, and then the transaction: in 6 of 13 rounds the
\*     ledger named what was gone, and in 7 Git refused, because the commit itself was gone (each Git). It looks whether that
\*     commit is there, and not at what the commit needs.
\*   - A `git gc`, or a `git repack` below it, goes on when its parent gets SIGKILL.
\*   - A `git gc --prune=now` leaves a `.tmp-<pid>-pack-*.pack` of a killed `git gc` where it is with 2.56.1, and removes it
\*     with 2.34.8. Both remove a `tmp_pack_*`. No Git reads an object from either.
\*
\* WHAT IT DOES NOT SHOW. It is bounded, and it is about the design: nothing here says that the code does what the text says.
\* It knows nothing of Git but what is said above, nothing of bytes, and of time only the order.
EXTENDS Naturals, FiniteSets

CONSTANT
  Worlds      \* the worlds of this run: one of the sets at the end of the file, for each configuration

-----------------------------------------------------------------------------
\* Names and values.

Programs == {"hook", "drain", "import", "link", "sync", "repair", "person", "init", "uninstall", "purge", "stray"}
Commands == {"import", "link", "sync"}          \* a person types them, and each records one thing

Nobody == "nobody"      \* has the lock
Gone   == "gone"        \* made a leftover: the program that made it has ended
Newer  == "newer"       \* made a temporary ref with a name that this version gives to none (5.1)
\* "purge" stands for every command that does the removal here (5.6): `purge`, and a `sync` or `fetch` that does it again.
\* "stray" is no program. It is the `git gc` of a `repair` that was killed, where no lock says that it is still at work (D89).

\* What is recorded. "e": what the event of the hook asks for. "a": the same for an event that was set aside before.
\* "i": what `import` records. "l": what `link` records. "r", "q": what only the remote has. "o": what the store had of the
\* session before that (`w.older`). "p": the entry of the session that is purged, and "t": its tombstone.
\* These have two halves here: an entry in the ledger (4.3) and a snapshot in the tree of the session ref (4.4).
WithSnapshot == {"o", "e", "a", "i"}
\* "The new snapshot replaces each current snapshot that it continues" (5.3, step 6): its entry names them in `replaces`, and
\* the new tree has "the current snapshots after this capture" (step 8). Here each capture continues "o", and none another one.
Replaced(S) == IF S \cap {"e", "a", "i"} # {} THEN {"o"} ELSE {}
Current(S)  == (S \cap WithSnapshot) \ Replaced(S)

\* A commit of the ledger: the records in its tree, and the trees of all commits before it (4.3).
First       == [recs |-> {}, hist |-> {}]
Child(c, x) == [recs |-> c.recs \cup x, hist |-> c.hist \cup {c.recs}]
Merge(c, d) == [recs |-> c.recs \cup d.recs, hist |-> c.hist \cup d.hist \cup {c.recs, d.recs}]
IsIn(c, d)  == c = d \/ (c.recs \in d.hist /\ c.hist \subseteq d.hist)      \* c is d or an ancestor of d

\* A commit of the session ref is the set of its snapshots. It has no parent (4.4).

\* A commit in the object store: of the ledger, named by its records, or of the session ref, named by its snapshots. A commit
\* of the ledger needs all commits before it.
OfLedger(c)  == {[of |-> "ledger", set |-> x] : x \in {c.recs} \cup c.hist}
OfSession(x) == {[of |-> "session", set |-> x]}
\* All that the store has of the session that is purged. It is another one than that of the captures, with a ref of its own, and
\* one object stands for all of it.
OfOther == {[of |-> "other", set |-> {}]}
\* A pack is the set of what it holds. One for what nothing reaches has a file with the times of its objects (`.mtimes`).
Times   == [of |-> "times", set |-> {}]
Rest(x) == Times \in x

\* The files that a killed writer or Git leaves beside its temporary refs and its lock files of refs (5.1, "Leftovers").
\*   "unfinished"             what has a temporary name (`tmp_*`, `.tmp-*`, the `.keep` of a `fast-import`), one element for all
\*                            that one run has
\*   "pack"                   a pack that has its name and no index. One that holds nothing is one that gets no index: `git
\*                            index-pack` cannot read it
\*   "gc.pid", "gc.pid.lock"  how one `git gc` keeps a second one out
Kinds == {"unfinished", "pack", "gc.pid", "gc.pid.lock"}

-----------------------------------------------------------------------------
VARIABLES
  w,          \* the world of this behaviour; it never changes
  \* Programs
  pc,         \* where each program is
  plan,       \* what it read, and what it wants to add
  job,        \* what the Git that it started is doing
  reader,     \* the programs whose reading Git is open (7.1)
  run,        \* of `repair`: its part, whether it has the person's word ("no", "yes", or "was" when its own lock file has
              \* been there and nobody has begun since), whether something is not in order
  said,       \* what each program has told its caller
  \* The lock of the store, and the sign beside it
  lock,       \* the program that has the open file, itself or through a Git that it lent it to, or Nobody
  copy,       \* a child that is being started still has a copy of the open file, and its program has let go
  sign,       \* who has the lock on `lock.wait`, or Nobody
  \* The store
  refs,       \* ledger, session, remote: what each ref names. packed: what packed-refs has for the ledger. other: what the ref
              \* of the session that is purged reaches
  single,     \* the commits that lie there as single objects
  packs,      \* the packs that have their index. A pack is what it holds, and that is also its name
  temps,      \* the temporary refs, one element for all of one attempt
  reflocks,   \* the lock files of refs (`*.lock` under refs/register, `packed-refs.lock`, `packed-refs.new`)
  files,      \* what else a writer has while it works: see `Kinds`
  guarded,    \* the store's own `config` has the two keys for a Git that gitregister does not start (5.1, "Packing")
  \* Beside the store
  queue, aside,   \* the events that wait, and those in `events/failed/`
  captured,       \* the snapshots of which `state/captured/` says that the store has them
  keys,           \* the keys of our hook in the configuration
  here,           \* a file `purging/<session id>` says that the removal here is not finished (5.6)
  \* What only the model knows
  kills, noted, robbed, mistaken

vars == <<w, pc, plan, job, reader, run, said, lock, copy, sign, refs, single, packs, temps, reflocks, files, guarded,
          queue, aside, captured, keys, here, kills, noted, robbed, mistaken>>

progs  == <<pc, plan, job, reader, run, said>>
locks  == <<lock, copy, sign>>
store  == <<refs, single, packs>>
rest   == <<temps, reflocks, files>>             \* what a crash can leave
events == <<queue, aside, captured, noted>>
others == <<guarded, keys, here, kills>>
ghosts == <<robbed, mistaken>>

NoneSeen == [files |-> {}, locks |-> {}, walks |-> FALSE]
NoPlan == [ledger |-> First, session |-> {}, remote |-> First, other |-> {}, adds |-> {}, seen |-> NoneSeen]
\* left: the refs that a transaction still has to move. found: what a `fast-import` found and does not write again. old, new:
\* the packs that a `gc` found, and those that it makes. drops: what it drops of that which nothing reaches: "nothing", what
\* is "old" (two weeks), or "all" (`--prune=now`).
NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing"]
Job(does, at, left) == [NoJob EXCEPT !.does = does, !.at = at, !.left = left]
File(what, of, p) == [what |-> what, of |-> of, by |-> p, old |-> FALSE]

Init ==
  /\ w \in Worlds
  /\ refs = LET older == w.older \cup (IF w.other = {} /\ ~w.fetches THEN {} ELSE {"p"})
                begin == IF older = {} THEN First ELSE Child(First, older)
            IN [ledger |-> begin, session |-> w.older, remote |-> First, packed |-> begin, other |-> w.other]
  /\ pc = [p \in Programs |->
             CASE p \notin w.cast                      -> "off"
               [] p = "drain" /\ "hook" \in w.cast     -> "off"      \* the hook starts it
               [] p = "person" /\ w.late               -> "off"      \* `PersonComes`
               [] p = "repair" /\ p \in w.later        -> "over"     \* `RepairAgain`
               [] p \in w.later \cup {"stray"}          -> "off"      \* `Comes`
               [] p \in {"hook", "person"}             -> "begin"
               [] OTHER                                -> "ask"]
  /\ plan = [p \in Programs |-> NoPlan]
  /\ job = [p \in Programs |-> IF p = "stray" /\ w.unseen # ""
                               THEN [NoJob EXCEPT !.does = "gc", !.at = "list", !.drops = w.unseen] ELSE NoJob]
  /\ reader = {}
  /\ run = [part |-> IF w.alone /\ ~w.locks THEN 0 ELSE 1, word |-> IF w.alone THEN "yes" ELSE "no", bad |-> FALSE]
  /\ said = [p \in Programs |-> ""]
  /\ lock = Nobody /\ copy = FALSE
  /\ sign = IF w.stopped = {} THEN Nobody ELSE CHOOSE p \in w.stopped : TRUE
  /\ packs = ({OfLedger(refs.ledger) \cup (IF w.packed THEN OfSession(refs.session) ELSE {}) \cup refs.other}
               \cup (IF w.unreached = {} THEN {} ELSE {w.unreached \cup {Times}})) \ {x.of : x \in w.files}
  /\ single = IF w.packed THEN {} ELSE OfSession(refs.session)
  /\ temps = w.temps /\ guarded = w.guarded
  \* A `git gc` of ours that drops something runs under a lock file that `repair` made (D89).
  /\ reflocks = IF w.unseen \in {"old", "all"} THEN {[ref |-> "ledger", by |-> Gone]} ELSE {}
  /\ files = w.files \cup (IF w.unseen = "" THEN {} ELSE {File("gc.pid", {}, "stray")})
  /\ queue = {} /\ aside = w.aside /\ captured = {}
  /\ keys = {} /\ here = w.here
  /\ kills = w.kills
  /\ noted = w.aside
  /\ robbed = {} /\ mistaken = FALSE

-----------------------------------------------------------------------------
\* Small helpers.

Cast == w.cast \cup {"stray"}
IsAlive(p)  == pc[p] \notin {"off", "over", "dead"}
Runs(p)     == IsAlive(p) /\ p \notin w.stopped
IsAtWork(p) == job[p].does # "none"                       \* its Git is
IsLent(p)   == job[p].does \notin {"none", "index"} /\ p # "person"      \* that Git has the open file of the lock

Mine(S, p) == {x \in S : x.by = p}
Not(S, p)  == {x \in S : x.by # p}
Left(S, p) == Not(S, p) \cup {[x EXCEPT !.by = Gone] : x \in Mine(S, p)}    \* what p made is a leftover now

\* The next step of p. When a Git ends and its program is dead, nobody goes on.
Goto(p, step) == pc' = [pc EXCEPT ![p] = step]
Return(p, step) == pc' = IF IsAlive(p) THEN [pc EXCEPT ![p] = step] ELSE pc
\* The system keeps the lock until the last copy of the open file is closed (D26, D31).
GitLetsGo(p) == lock' = IF lock = p /\ ~IsAlive(p) /\ ~copy THEN Nobody ELSE lock

\* 5.1, "The order of `repair`": 1. it "puts events back"; 2. it "drains, as a reader does"; 3. the rest, "in one hold of
\* `lock`". A part with nothing to do is passed over: "a queue with nothing to do is learned from the file system alone".
\* Where there are no locks, `repair --nothing-running` has a part 0 before these: what only the person's word allows, and the
\* removal here of a purge (D89). After it nothing is done any more on that word (PROPOSED: from there on others can come).
Part == IF run.part = 0 THEN 0 ELSE IF run.part = 1 /\ aside # {} THEN 1 ELSE IF run.part # 3 /\ queue # {} THEN 2 ELSE 3
IsDraining(p)  == p = "drain" \/ (p = "repair" /\ run.part = 2)
IsRepairing(p) == p = "repair" /\ run.part = 3
IsAlone(p)     == p = "repair" /\ run.part = 0
IsRemoving(p)  == p = "purge" \/ IsAlone(p)
Fetches(p)     == p = "import" /\ w.fetches                     \* it is `transcript --fetch`

\* The remote's ledger. In one world it has two commits of its own, and a `sync` that was killed has brought the older one.
OfRemote == IF w.ahead THEN Child(Child(First, {"r"}), {"q"}) ELSE Child(First, {"r"})

There == (single \cup UNION packs) \ {Times}         \* every object that can be read
Reached == OfLedger(refs.ledger) \cup OfLedger(refs.remote) \cup OfSession(refs.session) \cup refs.other
           \cup UNION {t.names : t \in temps}                 \* what the refs reach, the temporary ones too

\* `repair --nothing-running`: "with that option the person says that no other gitregister or Git command is at work". With
\* locks that holds for its drain too, so that a stale lock file of Git is gone before that drain writes (packet M2-9).
\* Without them it holds until its own lock file is there (`Part`).
HasWord(p) == p = "repair" /\ run.word = "yes"
\* Where there are no locks "a `git gc` goes on when the command that started it is killed, the person cannot see that" (D89).
\* (Not in the instant in which it has its `gc.pid.lock`; and the other Gits end at once when their program is gone.)
IsUnseen(p) == ~w.locks /\ p # "person" /\ job[p].does = "gc" /\ job[p].at # "locked"
\* Whoever has the lock knows that no earlier writer that gitregister started is at work (D31), and with the person's word
\* nobody is.
IsSure(p) == w.locks \/ HasWord(p)
\* 5.1, "Leftovers": what p takes away when it finds it. With locks nearly everything goes at once. Without them "what has a
\* name of its own" goes when it is an hour old, and "what has a fixed name [...] is never removed by a writer". Three things
\* are not removed with locks either, because the `git gc` of a person can have them (D72, D76): a pack without its index, to
\* which `repair` gives one, and `gc.pid` and `gc.pid.lock`, which are Git's: "only `repair --nothing-running` removes it".
Takes(p, x) == CASE x.what = "unfinished"  -> IsSure(p) \/ x.old
                 [] x.what = "pack"        -> IsRepairing(p) \/ IsAlone(p) \/ (p = "purge" /\ w.locks)
                 [] x.what = "gc.pid.lock" -> HasWord(p)
                 [] x.what = "gc.pid"      -> FALSE                      \* "nobody removes `gc.pid`" (D89, point 3)
\* "The index cannot be made" (5.1): there is nothing in the pack that Git can read, or the reason lies elsewhere, "a full disk
\* for one" (D90, `w.full`).
GetsNoIndex(x) == x.of = {} \/ w.full
\* What stays until somebody runs `repair --nothing-running`, with locks too. (A `gc.pid` goes with the next `git gc`.)
OnlyTheWordRemoves(x) == x.what = "gc.pid.lock" \/ (x.what = "pack" /\ GetsNoIndex(x))
\* "A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours (as long as Git
\* respects one)" (5.1, D80). Nobody asks here whether its process still lives, so what a killed `gc` left waits for as long.
AGcCanBeAtWork == \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ ~x.old)

\* 5.5, step 4: "The copy of the remote's ledger moves first, in a transaction of its own [...], and the local ledger after it"
\* (D70).
\* So a `sync` plans twice: the copy alone, and when that is there, the merge. `repair` ends a merge that was cut short "from
\* the store alone" in the same way (D78), before it completes captures: two plans here too.
IsMerge(p, pl) == (p = "sync" \/ IsRepairing(p)) /\ ~IsIn(pl.remote, pl.ledger)
NewLedger(p, pl) ==
  IF IsMerge(p, pl) THEN Merge(pl.ledger, pl.remote)
  ELSE IF pl.adds \subseteq pl.ledger.recs THEN pl.ledger ELSE Child(pl.ledger, pl.adds \ pl.ledger.recs)
NewSession(p, pl) == (pl.session \ Replaced(pl.adds)) \cup (pl.adds \cap WithSnapshot)
NewRemote(p, pl)  == IF p = "sync" THEN OfRemote ELSE pl.remote
New(p, ref) == CASE ref = "ledger"  -> NewLedger(p, plan[p])
                 [] ref = "session" -> NewSession(p, plan[p])
                 [] ref = "remote"  -> NewRemote(p, plan[p])
                 [] ref = "other"   -> IF "p" \in plan[p].adds THEN OfOther ELSE plan[p].other

\* The refs that the transaction of p names, as a change or as a check (D31: "every ref that a plan depends on").
Named(p) == CASE p = "link" \/ IsRemoving(p) -> {"ledger"}
              [] p = "import" /\ w.same -> {"ledger", "other"}
              [] p = "sync" -> IF plan[p].remote # OfRemote THEN {"remote"} ELSE {"ledger", "remote"}
              [] OTHER      -> IF IsMerge(p, plan[p]) THEN {"ledger", "remote"} ELSE {"ledger", "session"}
Changed(p) == {ref \in Named(p) : New(p, ref) # plan[p][ref]}
\* The commits that p has to make for that. The copy of a remote's ledger needs none: the fetch brought it.
Made(p) == (IF "ledger" \in Changed(p) THEN OfLedger(New(p, "ledger")) \ OfLedger(plan[p].ledger) ELSE {})
           \cup (IF "session" \in Changed(p) THEN OfSession(New(p, "session")) ELSE {})
           \cup (IF "other" \in Changed(p) THEN OfOther ELSE {})

IsRecorded(x) == x \in refs.ledger.recs /\ (x \in WithSnapshot => x \in refs.session)

\* 4.3: "it is a superset of every remote ledger it has seen, once that merge has ended". One that was cut short is there when
\* the copy has "a record that the ledger lacks". Not when it is ahead in Git's sense: a drain can have added to the ledger
\* since.
IsMerged == IsIn(refs.remote, refs.ledger)
\* What `repair` puts in order (5.1, 5.5, 5.6; REQ-INST-006): nothing is left of a killed writer, no capture has one half only,
\* no merge was cut short, and the store's `config` has the two keys. What a program or a Git at work has is no leftover.
IsMended ==
  /\ \A x \in files \cup reflocks : x.by # Gone
  /\ \A x \in temps : x.by # Gone /\ (run.word # "no" => x.by # Newer)
  /\ refs.session = Current(refs.ledger.recs)
  /\ refs.other = {} \/ refs.ledger.recs \cap {"p", "t"} # {}
  /\ IsMerged /\ guarded

-----------------------------------------------------------------------------
\* Hooks. 5.1: "Hooks do one thing: write an event file and start `gitregister drain` detached". "A hook writes its event
\* file completely and under a name that nothing else has", so that is one step. A hook never looks at the lock.

QueueEvent ==
  /\ pc["hook"] = "begin"
  /\ queue' = queue \cup {"e"} /\ noted' = noted \cup {"e"}
  /\ Goto("hook", "queued")
  /\ UNCHANGED <<plan, job, reader, run, said, aside, captured, locks, store, rest, others, ghosts>>

StartDrain ==
  /\ pc["hook"] = "queued"
  /\ pc' = [pc EXCEPT !["hook"] = "over", !["drain"] = "ask"]
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

HookStep == QueueEvent \/ StartDrain

-----------------------------------------------------------------------------
\* The lock. 4.1: "locked by the one process that is changing the store (an advisory lock of the operating system
\* on this file [...])".

\* The first step of p when it has the lock.
FirstStep(p) ==
  CASE w.endless             -> "free"           \* a world about the lock alone
    [] p = "sync"            -> IF IsMerged THEN "fetch" ELSE "read"      \* "end it before anything else" (5.5, step 4)
    [] p = "init"            -> "set command"
    [] p = "uninstall"       -> "unset"
    [] p = "repair"          -> IF Part = 0 THEN "probe" ELSE <<"put back", "read", "look">>[Part]
    [] p = "purge"           -> "mark"
    [] OTHER                 -> "read"

\* Without locks the system answers "not supported" and the program goes on (D35). A drain asks for its turn only while no
\* command waits, but its last request does not look at the sign. That one comes after 10 seconds. A waiting command that is
\* not stopped has asked 200 times by then, so here it is the request beside one that is stopped. Where there are no locks a
\* drain "ends without touching anything" when it sees the announcement of `repair` (`Announce.tla` has that, and the hour
\* after which it does not hold any more). PROPOSED: `repair --nothing-running` waits for a drain that has announced itself
\* before it did. The text takes all announcements away at once. But a person does not see a drain, which a hook started, and
\* a hook comes at any time. (Here the wait ends when that drain does; in the product after 10 seconds at the latest: header,
\* "What no rule closes".)
HasAnnounced == IsAlone("repair") /\ IsAlive("repair") /\ pc["repair"] # "ask" /\ run.word = "yes"
NoDrainIsAtWork == (IsAlive("drain") => pc["drain"] = "ask") /\ (IsAtWork("drain") => IsUnseen("drain"))

Ask(p) ==
  /\ pc[p] = "ask" /\ Runs(p) /\ (IsAlone(p) => NoDrainIsAtWork)
  /\ IF w.locks
       THEN /\ lock = Nobody
            /\ p = "drain" => sign \in {Nobody} \cup w.stopped
            /\ lock' = p
       ELSE UNCHANGED lock
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ run' = IF p = "repair" THEN [run EXCEPT !.part = Part] ELSE IF run.word = "was" THEN [run EXCEPT !.word = "no"] ELSE run
  /\ Goto(p, IF p = "drain" /\ HasAnnounced THEN "over" ELSE FirstStep(p))
  /\ UNCHANGED <<plan, job, reader, said, copy, store, rest, events, others, ghosts>>

\* "Every command but `drain` that finds `lock` busy takes a lock of the operating system on the empty file
\* `register/lock.wait` and keeps it until it has `lock` or gives up."
GiveSign(p) ==
  /\ w.signs /\ p # "drain"
  /\ pc[p] = "ask" /\ Runs(p) /\ lock # Nobody /\ sign = Nobody
  /\ sign' = p
  /\ UNCHANGED <<progs, lock, copy, store, rest, events, others, ghosts>>

\* "Waits up to 10 seconds for `lock` and then ends with status 2 and `another gitregister command is running; try again`:
\* nothing was written". The model has no clock: whoever finds the lock busy can give up at any time. "`repair` is the one
\* command that can have written when its wait for `lock` ends: it says what it did before that." When it is its drain that
\* gives up, the events wait and `repair` goes on, as a reader does.
GiveUp(p) ==
  /\ pc[p] = "ask" /\ Runs(p) /\ w.locks /\ lock # Nobody /\ ~w.endless
  /\ IF p = "repair" /\ Part = 2
       THEN /\ run' = [run EXCEPT !.part = 3, !.bad = TRUE]
            /\ UNCHANGED <<pc, said>>
       ELSE /\ said' = [said EXCEPT ![p] = IF p = "repair" /\ run.part # 1 THEN "something remains" ELSE "busy"]
            /\ Goto(p, "over") /\ UNCHANGED run
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ UNCHANGED <<plan, job, reader, lock, copy, store, rest, events, others, ghosts>>

\* `repair` speaks of all that is there. Without the person's word, and when others have begun since, it speaks only of what is
\* older than an hour, as of the moment of its look.
SeesAll == w.locks \/ run.word # "no"

Release(p) ==
  /\ pc[p] = "free" /\ Runs(p)
  \* A child that another thread is starting has every open file until its exec, so the lock can stay for a moment.
  /\ IF w.locks
       THEN \/ lock' = Nobody /\ UNCHANGED copy
            \/ w.copies /\ copy' = TRUE /\ UNCHANGED lock
       ELSE UNCHANGED <<lock, copy>>
  /\ plan' = [plan EXCEPT ![p] = NoPlan]
  /\ reader' = reader \ {p}
  /\ IF p = "drain" /\ w.endless
       THEN Goto(p, "ask") /\ UNCHANGED <<run, said, mistaken>>      \* hooks go on, and with them the drains
     ELSE IF p = "repair" /\ run.part # 3 /\ (run.part = 0 => ~run.bad)
       THEN /\ run' = [run EXCEPT !.part = @ + 1]                    \* the next part takes the lock itself
            /\ Goto(p, "ask") /\ UNCHANGED <<said, mistaken>>
     ELSE /\ Goto(p, "over") /\ UNCHANGED run
          /\ IF p = "repair"
               THEN /\ said' = [said EXCEPT ![p] = IF run.bad THEN "something remains" ELSE "in order"]
                    \* Without locks it speaks only of what is older than an hour. Beside a Git of the person it speaks of
                    \* what it saw: that Git holds nothing, and can be killed after the look.
                    /\ mistaken' = (mistaken \/ (~run.bad /\ SeesAll /\ "person" \notin w.cast /\ ~IsMended))
               ELSE UNCHANGED <<said, mistaken>>
  /\ reflocks' = IF IsAlone(p) THEN Not(reflocks, p) ELSE reflocks           \* its own lock file, when its `gc` failed
  /\ UNCHANGED <<job, sign, store, temps, files, events, others, robbed>>

CopyGoes ==
  /\ copy /\ copy' = FALSE /\ lock' = Nobody
  /\ UNCHANGED <<progs, sign, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* A write (5.1, "Drain"): read, plan, remove what killed writers left, objects, refs, state and events. The third part of
\* `repair` looks for leftovers first and plans then.

Read(p) ==
  /\ pc[p] = "read" /\ Runs(p)
  /\ LET halves == (refs.session \ refs.ledger.recs)                        \* the snapshots without their entry
                   \cup (IF refs.other # {} /\ refs.ledger.recs \cap {"p", "t"} = {} THEN {"p"} ELSE {})
         new == [ledger |-> refs.ledger, session |-> refs.session, remote |-> refs.remote, other |-> refs.other,
                 seen |-> NoneSeen,
                 adds |-> CASE IsDraining(p)  -> queue
                            [] IsRepairing(p) -> IF IsMerged THEN halves ELSE {}
                            [] p = "import"   -> IF ~w.same THEN {"i"} ELSE IF "t" \in refs.ledger.recs THEN {} ELSE {"p"}
                            [] p = "link"     -> {"l"}
                            [] IsRemoving(p)  -> IF here THEN {"t"} ELSE {}
                            [] OTHER          -> {}]
         writes == NewLedger(p, new) # new.ledger \/ NewSession(p, new) # new.session \/ NewRemote(p, new) # new.remote
                   \/ ("p" \in new.adds /\ new.other = {})
     IN /\ plan' = [plan EXCEPT ![p] = new]
        /\ Goto(p, IF IsRepairing(p) THEN IF writes THEN "make" ELSE "pack"
                   ELSE IF IsRemoving(p) THEN IF writes THEN "make" ELSE "forget"
                   ELSE IF writes THEN "look" ELSE "state")
  /\ reader' = reader \cup {p}
  /\ UNCHANGED <<job, run, said, locks, store, rest, events, others, ghosts>>

\* 5.1, "Leftovers". The look and the removal are two steps: "the age of a file says nothing about the file that is removed a
\* moment later" (D35). The look decides and notes names, and what then goes is what has the name. What has a temporary name
\* has one of its own. `gc.pid`, `gc.pid.lock` and the lock file of a ref always have the same name. "A pack is named after
\* its content", so a later `gc` over the same objects gives its pack the same name again (tried with both Gits). walks:
\* "every ref of gitregister can be walked without" the packs that have no index (5.1, D90).
Name(x) == [what |-> x.what, of |-> x.of, by |-> IF x.what = "unfinished" THEN x.by ELSE ""]

Look(p) ==
  /\ pc[p] = "look" /\ Runs(p)
  /\ plan' = [plan EXCEPT ![p].seen = [files |-> {Name(x) : x \in {y \in files : Takes(p, y)}},
                                       locks |-> IF IsSure(p) THEN {x.ref : x \in reflocks} ELSE {},
                                       walks |-> Reached \subseteq There]]
  /\ Goto(p, "remove")
  /\ UNCHANGED <<job, reader, run, said, locks, store, rest, events, others, ghosts>>

Remove(p) ==
  /\ pc[p] = "remove" /\ Runs(p)
  /\ LET named   == {x \in files : Name(x) \in plan[p].seen.files}
         whole   == {x \in named : x.what = "pack" /\ ~GetsNoIndex(x)}
         indexed == IF HasWord(p) \/ ~AGcCanBeAtWork THEN whole ELSE {}
         \* "When the index cannot be made, the pack stays and is named, and only `repair --nothing-running` removes it, and
         \* only when every ref of gitregister can be walked without it." It goes by its name, whether it has an index by now
         \* or not.
         spoilt  == {x \in named : x.what = "pack" /\ GetsNoIndex(x)}
         thrown  == {x.of : x \in {y \in plan[p].seen.files : y.what = "pack" /\ GetsNoIndex(y)}}
         isGiven == HasWord(p) /\ plan[p].seen.walks
         gone    == named \ (whole \cup (IF isGiven THEN {} ELSE spoilt))
         locked  == {x \in reflocks : x.ref \in plan[p].seen.locks}
         \* The temporary refs go last, each with the value that it was found with, so by the name of one attempt only.
         \* "One with any other name [...]: no writer removes it", but `repair --nothing-running` does.
         tmp     == {t \in temps : IF t.by = Newer THEN HasWord(p) ELSE IsSure(p) \/ t.old}
         taken   == {[from |-> x.by, what |-> x.what] : x \in gone}
                    \cup {[from |-> x.by, what |-> "ref lock"] : x \in locked}
                    \cup {[from |-> x.by, what |-> "temporary ref"] : x \in tmp}
     IN /\ files' = files \ (gone \cup indexed)
        /\ packs' = (packs \cup {x.of : x \in indexed}) \ (IF isGiven THEN thrown ELSE {})
        /\ reflocks' = reflocks \ locked
        /\ temps' = temps \ tmp
        \* The one Git that can be at work without the lock is the `index-pack` of a `git fetch` that was killed alone (D51).
        /\ robbed' = robbed \cup {x \in taken : x.from \in Programs /\ job[x.from].does # "index"}
  /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\ Goto(p, IF IsRepairing(p) THEN IF guarded THEN "read" ELSE "keys" ELSE IF IsRemoving(p) THEN "read"
             ELSE IF Made(p) = {} THEN "move" ELSE "make")
  /\ UNCHANGED <<job, reader, run, said, locks, refs, single, events, others, mistaken>>

\* "`init`, `repair` and a drain that is about to pack write them into a store that lacks them" (5.1, "Packing"): both keys in
\* one step, because "the `config` file is read, changed and replaced whole by a rename".
WriteKeys(p) ==
  /\ pc[p] = "keys" /\ Runs(p)
  /\ guarded' = TRUE
  /\ Goto(p, IF p = "repair" THEN "read" ELSE "pack")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, keys, here, kills, ghosts>>

\* p did not get through. Its events stay; a command says so; `repair` goes on to its answer.
Fail(p) ==
  /\ Goto(p, "free")
  /\ said' = IF p \in Commands THEN [said EXCEPT ![p] = "failed"] ELSE said
  /\ run' = IF p = "repair" THEN [run EXCEPT !.bad = TRUE] ELSE run

\* Step 1 of a write: "One `git fast-import` run creates every blob, tree and commit of the plan. Its commits go to refs
\* under `refs/register/tmp/`". Without locks a writer first looks for a lock file of Git (D35, "Added with M2-2c").
\* `transcript --fetch` goes the same way (`Fetches`): it "asks the ledger for the purge tombstone again in the hold of the lock
\* in which that one ref is fetched into the store, and before anything of it is written there" (5.5). Its Git is a `git fetch`
\* (`FetchEnds`), what that brings is under no ref, and the last step moves the one ref. Without locks the text has it fetch
\* nothing (D93, point 4). Here it fetches there too (PROPOSED: with P1 that holds).
StartImport(p) ==
  /\ pc[p] = "make" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, reader, files>>
       ELSE \* An object that is there is not written again, and is not made younger (tried with both Gits, for one in a pack).
            /\ job' = [job EXCEPT ![p] = IF Fetches(p) THEN Job("fetch", "", {})
                                         ELSE [NoJob EXCEPT !.does = "import", !.found = Made(p) \cap There]]
            /\ files' = files \cup {File("unfinished", {}, p)}
            /\ reader' = reader \ {p}                    \* 7.1: "It ends that reader before it starts any program that writes"
            /\ Goto(p, "making") /\ UNCHANGED <<run, said>>
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* The objects are there, and nothing names them yet.
ImportWrites(p) ==
  /\ job[p].does = "import" /\ job[p].at = "" /\ Mine(files, p) # {}
  /\ single' = single \cup (Made(p) \ (job[p].found \cup There))
  /\ job' = [job EXCEPT ![p].at = "written"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, rest, events, others, ghosts>>

\* It makes the temporary refs and ends. Or it fails, because somebody removed what it had under a temporary name.
ImportEnds(p) ==
  /\ job[p].does = "import"
  /\ \/ /\ job[p].at = "written"
        /\ temps' = temps \cup {[by |-> IF IsAlive(p) THEN p ELSE Gone, old |-> FALSE, names |-> Made(p)]}
        /\ Return(p, "move") /\ UNCHANGED <<run, said>>
     \/ /\ job[p].at = "" /\ Mine(files, p) = {}
        /\ IF IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
        /\ UNCHANGED temps
  /\ files' = Not(files, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ plan' = IF IsAlive(p) THEN plan ELSE [plan EXCEPT ![p] = NoPlan]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, store, reflocks, events, others, ghosts>>

\* Step 2: "Two `git update-ref --stdin` transactions, in this order: the first moves each session ref to its new commit; the
\* second moves `refs/register/ledger` and deletes the temporary refs. [...] Each ref has the old value the plan was computed
\* from. A write that has only one of the halves (`link`) has one transaction. Git takes all of the locks of a transaction
\* before it changes any ref." It waits a second for a lock file of somebody else and then fails. Every transaction "names the
\* ledger, at least as a check" (D89, point 4). And Git writes no name into a ref when that commit is not there; it does not
\* look at what the commit needs (tried with both Gits). The next transaction of p is the first of two.
IsOfSessions(p) == Changed(p) \in {{"session", "ledger"}, {"other", "ledger"}}
Tip(p, ref) == CASE ref \in {"ledger", "remote"} -> {[of |-> "ledger", set |-> New(p, ref).recs]}
                 [] ref = "session"              -> OfSession(New(p, ref))
                 [] ref = "other"                -> New(p, ref)

StartMove(p) ==
  /\ pc[p] = "move" /\ Runs(p)
  /\ LET moves   == IF IsOfSessions(p) THEN Changed(p) \ {"ledger"} ELSE Changed(p)
         part    == (IF IsOfSessions(p) THEN moves ELSE Named(p)) \cup {"ledger"}
         deletes == Made(p) # {} /\ ~IsOfSessions(p) /\ ~Fetches(p)     \* temporary refs: for that Git locks packed-refs too
         needs   == part \cup (IF deletes THEN {"packed-refs"} ELSE {})
         locked  == \E x \in reflocks : x.ref \in needs
         isGone  == deletes /\ Mine(temps, p) = {}
         current == \A ref \in part : refs[ref] = plan[p][ref]
         isThere == \A ref \in moves : Tip(p, ref) \subseteq There
     IN \/ /\ locked \/ isGone \/ (current /\ ~isThere)            \* isGone: a temporary ref that it would delete
           /\ Fail(p)
           /\ temps' \in {Not(temps, p), Left(temps, p)}          \* it tries to delete them, once
           /\ UNCHANGED <<job, reader, reflocks>>
        \/ /\ ~locked /\ ~isGone /\ ~current
           /\ Goto(p, "read")                                     \* somebody was faster: read and plan again
           /\ temps' \in {Not(temps, p), Left(temps, p)}
           /\ UNCHANGED <<job, reader, reflocks, run, said>>
        \/ /\ ~locked /\ ~isGone /\ current /\ isThere
           /\ job' = [job EXCEPT ![p] = Job("move", "", moves)]
           /\ reflocks' = reflocks \cup {[ref |-> ref, by |-> p] : ref \in needs}
           /\ reader' = reader \ {p}
           /\ Goto(p, "moving") /\ UNCHANGED <<temps, run, said>>
  /\ UNCHANGED <<plan, locks, store, files, events, others, ghosts>>

\* "A Git that is killed while it carries a transaction out [...] moves the refs one after another", and "Git does not promise
\* the order".
MoveRef(p) ==
  /\ job[p].does = "move" /\ job[p].left # {}
  /\ \E ref \in job[p].left :
       /\ refs' = [refs EXCEPT ![ref] = New(p, ref)]
       /\ reflocks' = {x \in reflocks : ~(x.by = p /\ x.ref = ref)}       \* the lock file becomes the ref
       /\ job' = [job EXCEPT ![p].left = @ \ {ref}]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, temps, files, events, others, ghosts>>

MoveEnds(p) ==
  /\ job[p].does = "move" /\ job[p].left = {}
  /\ IF IsOfSessions(p)
       THEN /\ temps' = IF IsAlive(p) THEN temps ELSE Left(temps, p)       \* the next transaction deletes them
            /\ plan' = [plan EXCEPT ![p] = IF ~IsAlive(p) THEN NoPlan
                                           ELSE [@ EXCEPT !.session = New(p, "session"), !.other = New(p, "other")]]
            /\ Return(p, "move")
       ELSE /\ temps' = Not(temps, p)
            /\ plan' = [plan EXCEPT ![p] = IF IsAlive(p) THEN @ ELSE NoPlan]
            /\ Return(p, IF IsRemoving(p) THEN "forget"
                         ELSE IF Made(p) = {} \/ (IsRepairing(p) /\ IsMerge(p, plan[p])) THEN "read"      \* for the second plan
                         ELSE IF IsRepairing(p) THEN "pack" ELSE "state")
  /\ reflocks' = Not(reflocks, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, run, said, copy, sign, store, files, events, others, ghosts>>

\* Step 3: "State files are replaced atomically, in this order: [...] and the events last". Here one file stands for all of
\* them; the model `drain` has each. Whoever had nothing to write to the store may still have this file to write. "`import`
\* announces nothing, so without locks it writes no `state/captured/<id>`" (D89, point 5).
WriteState(p) ==
  /\ pc[p] = "state" /\ Runs(p)
  /\ captured' = captured \cup
       (IF (p = "import" /\ w.locks) \/ IsDraining(p) THEN {x \in plan[p].adds \cap WithSnapshot : IsRecorded(x)} ELSE {})
  /\ Goto(p, "settle")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, queue, aside, noted, others, ghosts>>

\* "An event is deleted only when what it asked for is true of the store". A command says what it wrote. The drain that a hook
\* started packs then, and writes the two keys before that; "a drain that a command runs before it reads does not". Nor does
\* one that gives way: "after a round it gives `lock` back, does not pack".
Settle(p) ==
  /\ pc[p] = "settle" /\ Runs(p)
  /\ queue' = IF IsDraining(p) THEN {x \in queue : x \notin plan[p].adds \/ ~IsRecorded(x)} ELSE queue
  /\ said' = IF p \in Commands THEN [said EXCEPT ![p] = "written"] ELSE said
  /\ \/ Goto(p, "free")
     \/ p = "drain" /\ Goto(p, IF guarded THEN "pack" ELSE "keys")
  /\ UNCHANGED <<plan, job, reader, run, locks, store, rest, aside, captured, noted, others, ghosts>>

\* The first part of `repair`: it moves the events of `events/failed/` back into the queue.
PutBack ==
  /\ pc["repair"] = "put back" /\ Runs("repair")
  /\ queue' = queue \cup aside /\ aside' = {}
  /\ Goto("repair", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, captured, noted, others, ghosts>>

\* The end of the third part: it "looks at the store and answers. What it says is in order was looked at after everything it
\* did". That look "is a listing of the leftovers and of such remotes" whose merge was cut short, "not a second check of the
\* store" (packet M2-9): what it could not complete it knows from its own steps (`Fail`), and since D78 a merge is one of these.
\* It sees names, and not who has them.
\* Without locks it speaks only of what is an hour old. A temporary ref with a strange name is no disorder; it mentions it.
LookLast ==
  /\ pc["repair"] = "last look" /\ Runs("repair")
  /\ LET finds == \/ \E x \in files : IsSure("repair") \/ x.old
                  \/ reflocks # {}
                  \/ \E x \in temps : x.by # Newer /\ (IsSure("repair") \/ x.old)
                  \/ ~IsMerged
     IN run' = [run EXCEPT !.bad = @ \/ finds]
  /\ Goto("repair", "free")
  /\ UNCHANGED <<plan, job, reader, said, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* Packing (D30), one step for each thing that `git gc` does to the files of the store. The drain does it with Git's
\* thresholds, so it may do it or not. `repair` does it when there is something to pack. Both have the lock. A `git gc` that
\* a person runs in the store has none.

\* There is something to pack (crates/host/src/store_io/pack.rs). "`repair` runs its `gc` also when a `gc.pid` is all that is
\* there."
IsPacked == single = {} /\ Cardinality({x \in packs : ~Rest(x)}) <= 1 /\ Cardinality({x \in packs : Rest(x)}) <= 1
HasWork  == ~IsPacked \/ \E x \in files : x.what = "gc.pid"
\* "Nobody packs while one is there that could get no index, `repair` neither (the older Git deletes such a pack when it packs,
\* and it may be one that lost its index through damage)". The others have their index by now, came a moment ago, or wait for
\* theirs because a `gc` can be at work.
MayPack == \A x \in files : x.what # "pack"

\* "A drain that is about to pack, which is before every `git gc --auto` of the detached drain, gives it its index first in
\* the same way, so that a `gc` which was killed between its two names is healed without a person" (5.1, D76). `repair` has
\* done it when it removed leftovers.
GiveIndexes ==
  /\ pc["drain"] = "pack" /\ Runs("drain") /\ ~AGcCanBeAtWork
  /\ LET found == {x \in files : x.what = "pack" /\ x.of # {}}
     IN /\ found # {}
        /\ packs' = packs \cup {x.of : x \in found}
        /\ files' = files \ found
  /\ reader' = reader \ {"drain"}                    \* 7.1: `git index-pack` writes
  /\ UNCHANGED <<pc, plan, job, run, said, locks, refs, single, temps, reflocks, events, others, ghosts>>

\* In one world a person comes only when a drain is about to pack, so when it has written the two keys (`AnOldStore`).
PersonComes ==
  /\ w.late /\ pc["person"] = "off" /\ pc["drain"] = "pack"
  /\ Goto("person", "begin")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

IsAt(p, step) == job[p].does = "gc" /\ job[p].at = step

\* It makes `gc.pid.lock`, and dies when there is one. With that in its hand it looks at `gc.pid`, and refuses when that is of a
\* process that lives. One of a process that has ended it takes over (tried with both Gits), but not when that number belongs to
\* another process again or the file names another machine: then after 12 hours.
\*
\* What it does with old objects and with refs is settled here. "gitregister's own `gc` gives its values on the command line":
\* it drops what nothing has reached for two weeks, and "on a file system without locks it prunes nothing, but for `repair
\* --nothing-running`". A person's one reads the store's `config`: without the two keys it drops such objects and packs the
\* refs. (Our own packs the refs too, which is no step here. With the lock nobody else moves a ref, and without locks nobody
\* removes a lock file of Git, so Git's own rules hold: header, last part.)
Drops(p) == CASE p = "person"               -> IF guarded THEN "nothing" ELSE "old"
              [] pc[p] = "probe"            -> "nothing"
              [] IsRemoving(p) /\ here      -> "all"                                 \* `--prune=now` (5.6)
              [] IsSure(p) \/ IsRemoving(p) -> "old"
              [] OTHER                      -> "nothing"

\* The store has a `gc.pid` that Git still respects.
MustProbe == /\ \E x \in files : x.what = "gc.pid" /\ ~x.old
             /\ \A x \in files : x.what # "gc.pid.lock"

StartGc(p) ==
  /\ \/ p = "person" /\ pc[p] = "begin"
     \/ p # "person" /\ pc[p] = "pack" /\ Runs(p) /\ MayPack /\ (IsRepairing(p) => HasWork)
     \/ pc[p] = "probe" /\ Runs(p) /\ MustProbe                                                      \* `Probes`
  /\ \/ /\ \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ (x.by # Gone \/ ~x.old))
        /\ IF p = "person" THEN Goto(p, "over") /\ UNCHANGED <<run, said>> ELSE Fail(p)
        /\ UNCHANGED <<job, files>>
     \/ /\ \A x \in files : x.what # "gc.pid.lock" /\ (x.what = "gc.pid" => x.by = Gone)
        /\ job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p)]]
        /\ files' = files \cup {File("gc.pid.lock", {}, p)}
        /\ Goto(p, "packing") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

SkipGc(p) ==
  /\ pc[p] = "pack" /\ Runs(p) /\ (IsRepairing(p) => ~HasWork \/ ~MayPack) /\ (IsRemoving(p) => ~MayPack)
  /\ IF IsAlone(p) THEN Fail(p)
     ELSE Goto(p, IF p = "repair" THEN "last look" ELSE IF p = "purge" THEN "ask store" ELSE "free") /\ UNCHANGED <<run, said>>
  /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, ghosts>>

\* It writes its number into the lock file and renames that to `gc.pid`. When somebody has removed the lock file, the rename
\* fails, Git does not look, and it goes on without a `gc.pid` (tried with both Gits).
GcTakesPid(p) ==
  /\ IsAt(p, "locked")
  /\ LET its == {x \in files : x.what = "gc.pid.lock"}
     IN files' = IF its = {} THEN files
                 ELSE {x \in files \ its : x.what # "gc.pid"} \cup {[x EXCEPT !.what = "gc.pid", !.old = FALSE] : x \in its}
  /\ job' = [job EXCEPT ![p].at = IF p = "person" /\ job[p].drops = "old" THEN "refs" ELSE "list"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, temps, reflocks, events, others, ghosts>>

\* `git pack-refs --all --prune`: packed-refs has the value of each ref now. Then it takes the lock of a ref and sees that the
\* ref still has that value.
GcPacksRef(p) ==
  /\ IsAt(p, "refs")
  /\ IF \E x \in reflocks : x.ref \in {"ledger", "packed-refs"}
       THEN job' = [job EXCEPT ![p].at = "list"] /\ UNCHANGED <<refs, reflocks>>
       ELSE /\ job' = [job EXCEPT ![p].at = "prune"]
            /\ refs' = [refs EXCEPT !.packed = refs.ledger]
            /\ reflocks' = reflocks \cup {[ref |-> "ledger", by |-> p]}
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, temps, files, events, others, ghosts>>

\* It deletes the file of the ref. From then on the ref has the value that packed-refs has.
GcPrunesRef(p) ==
  /\ IsAt(p, "prune")
  /\ refs' = [refs EXCEPT !.ledger = refs.packed]
  /\ reflocks' = Not(reflocks, p)
  /\ job' = [job EXCEPT ![p].at = "list"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, temps, files, events, others, ghosts>>

\* Where a ref names what cannot be read it fails (`GcFails`; tried with both Gits). It lists the packs that are there: Git
\* 2.34 also those without an index, which it will delete with the others; a newer one does not see them (tried with both).
\* Then it writes a pack of all that the refs reach and one of the rest, and their indexes, all under temporary names. (Git
\* 2.34 leaves the rest as single objects: there as well.) What the world calls `unreached` is older than two weeks.
GcWrites(p) ==
  /\ IsAt(p, "list") /\ Reached \subseteq There
  /\ \E listed \in {packs, packs \cup {x.of : x \in {y \in files : y.what = "pack"}}} :
       LET stays == There \ (CASE job[p].drops = "old" -> w.unreached \ Reached
                               [] job[p].drops = "all" -> There \ Reached
                               [] OTHER                -> {})
           other == stays \ Reached
       IN /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed,
                       !.new = {stays \cap Reached} \cup (IF other = {} THEN {} ELSE {other \cup {Times}})]]
          /\ files' = files \cup {File("unfinished", stays \cap OfOther, p)}
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, temps, reflocks, events, others, ghosts>>

IsUnfinished(p) == \E x \in files : x.what = "unfinished" /\ x.by = p

\* It gives the packs their names, over those that have the same.
GcNamesPacks(p) ==
  /\ IsAt(p, "written") /\ IsUnfinished(p)
  /\ files' = {x \in files : ~(x.what = "pack" /\ x.of \in job[p].new)} \cup {File("pack", x, p) : x \in job[p].new \ packs}
  /\ job' = [job EXCEPT ![p].at = "named"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, temps, reflocks, events, others, ghosts>>

\* It gives the indexes their names, whether their packs are still there or not.
GcNamesIndexes(p) ==
  /\ IsAt(p, "named") /\ IsUnfinished(p)
  /\ LET whole == {x \in files : x.what = "pack" /\ x.of \in job[p].new}
     IN /\ packs' = packs \cup {x.of : x \in whole}
        /\ files' = {x \in files \ whole : ~(x.what = "unfinished" /\ x.by = p)}
  /\ job' = [job EXCEPT ![p].at = "indexed"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, temps, reflocks, events, others, ghosts>>

\* It deletes the packs that it found at the beginning, but for one with the name of a new one. 2.56.1 deletes of each the index
\* first, as here; 2.34.8 the pack first, and an index without its pack harms nothing (tried). It does not look whether its own
\* packs can be read (tried with both Gits: the store is lost). A single object goes when it is in a pack that can be read.
GcDropsIndexes(p) ==
  /\ IsAt(p, "indexed")
  /\ LET gone == (job[p].old \ job[p].new) \cap packs
     IN /\ packs' = packs \ gone
        /\ files' = files \cup {File("pack", x, p) : x \in gone}
        /\ single' = single \ UNION (job[p].new \cap packs)
  /\ job' = [job EXCEPT ![p].at = "dropping"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, temps, reflocks, events, others, ghosts>>

GcDropsPacks(p) ==
  /\ IsAt(p, "dropping")
  /\ LET gone == job[p].old \ job[p].new
     IN /\ packs' = packs \ gone
        /\ files' = {x \in files : ~(x.what = "pack" /\ x.of \in gone)}
  /\ job' = [job EXCEPT ![p].at = IF job[p].drops = "all" THEN "prune now" ELSE "deleted"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, temps, reflocks, events, others, ghosts>>

\* With `--prune=now` a `git prune` follows. It finds out what is reachable, and then deletes every other single object, one
\* after the other. Of what somebody writes meanwhile it can take some and leave the rest, also when a ref names it by now.
\* (Tried with both Gits: a `git fetch` beside it, and the ref that moved afterwards named what was gone in 6 of 13 rounds
\* each.) What is older than two weeks is in packs here, so a `gc` that drops only that has no such step.
GcLooks(p) ==
  /\ IsAt(p, "prune now")
  /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "pruning", !.found = single \ Reached,
                                          !.old = {single \cup Reached}, !.new = {}]]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, rest, events, others, ghosts>>

GcPrunes(p) ==
  /\ IsAt(p, "pruning")
  /\ \E lost \in SUBSET (single \ UNION job[p].old) : single' = single \ (job[p].found \cup lost)
  /\ job' = [job EXCEPT ![p].at = "deleted"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, rest, events, others, ghosts>>

\* At last a `git gc` deletes every index that has no pack of its name beside it, also under a temporary name: so that of
\* another `gc` that has named its pack and not yet its index (tried with both Gits). The other one then fails. And it deletes
\* what is at `gc.pid`.
GcEnds(p) ==
  /\ IsAt(p, "deleted")
  /\ files' = {x \in Not(files, p) : x.what # "gc.pid" /\ ~(x.what = "unfinished" /\ x.by \in Programs /\ IsAt(x.by, "named"))}
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ Return(p, CASE p = "person"  -> "over"
                   [] IsAlone(p)    -> IF job[p].drops = "nothing" THEN "look" ELSE "ask store"
                   [] p = "repair"  -> "last look"
                   [] p = "purge"   -> "ask store"
                   [] OTHER         -> "free")
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, run, said, copy, sign, store, temps, reflocks, events, others, ghosts>>

\* Somebody removed what it had under a temporary name. It cannot give it its name, and stops there. (For the one in `Probes`
\* that is an answer too: it had the `gc.pid`, so no other one is at work.)
GcFails(p) ==
  /\ \/ (IsAt(p, "written") \/ IsAt(p, "named")) /\ ~IsUnfinished(p)
     \/ IsAt(p, "list") /\ ~(Reached \subseteq There)
  /\ files' = Left({x \in files : x.what # "gc.pid"}, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ IF IsAlone(p) /\ job[p].drops = "nothing" THEN Goto(p, "look") /\ UNCHANGED <<run, said>>
     ELSE IF IsAlive(p) /\ p # "person" THEN Fail(p) ELSE Return(p, "over") /\ UNCHANGED <<run, said>>
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, copy, sign, store, temps, reflocks, events, others, ghosts>>

-----------------------------------------------------------------------------
\* The removal here of a purge (5.6), as far as it is about the store. `Announce.tla` has the state files and the events, and
\* `purge/Purge.tla` the remotes. With locks it is one hold of `lock`: the file, what killed writers left, the tombstone, the
\* ref, `git gc --prune=now`, the question to the store. Without locks a removal "deletes refs, state files and events, and no
\* object" (D89, point 1), and only `repair --nothing-running` ends it. PROPOSED: whatever the store answers. An `import` that
\* had read the ledger before the tombstone can still bring the objects of the session after the question was asked, and nobody
\* sees such an `import`; with the person's word there is none.

\* "Write `purging/<session id>` with [...] the mark that the removal here is not finished (`here`)", and then the tombstone.
Marks ==
  /\ pc["purge"] = "mark" /\ Runs("purge")
  /\ here' = TRUE
  /\ Goto("purge", "look")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, keys, kills, ghosts>>

\* `repair --nothing-running` without locks first makes sure that no `git gc` is at work, before it removes anything or gives
\* a pack its index: one can have outlived its command, and "the person cannot see that". PROPOSED. (D89 does it when it finds
\* `refs/register/ledger.lock`. But the sign of a `git gc` is `gc.pid`: that of a killed drain leaves no such lock file.) With
\* the word it removes a `gc.pid.lock`. When a `gc.pid` is there, it runs a `git gc` that drops nothing: Git takes the file of
\* an ended process over by itself, and refuses beside a live one. So when there is no `gc.pid` afterwards, no `gc` is at
\* work, however that one ended (tried with both Gits), and otherwise the command ends and has removed nothing.
Probes ==
  /\ pc["repair"] = "probe" /\ Runs("repair") /\ ~MustProbe
  /\ LET its == {x \in files : x.what = "gc.pid.lock"}
     IN IF its # {} THEN files' = files \ its /\ UNCHANGED <<pc, run, said>>
        ELSE /\ IF \E x \in files : x.what = "gc.pid" /\ ~x.old THEN Fail("repair")
                ELSE Goto("repair", "look") /\ UNCHANGED <<run, said>>
             /\ UNCHANGED files
  /\ UNCHANGED <<plan, job, reader, locks, store, temps, reflocks, events, others, ghosts>>

\* "Delete the local session ref". Here the transaction names the ledger too (`dev` does it for every one), so Git refuses it
\* while a lock file is there. It has one ref to change and is one step. `repair` goes on to its lock file when there is
\* something that its `git gc` could remove, and gives the word back otherwise.
Forgets(p) ==
  /\ pc[p] = "forget" /\ Runs(p)
  /\ IF here /\ refs.other # {} /\ (\E x \in reflocks : x.ref \in {"ledger", "packed-refs"})
       THEN Fail(p) /\ UNCHANGED refs
       ELSE /\ refs' = IF here THEN [refs EXCEPT !.other = {}] ELSE refs
            /\ UNCHANGED said
            /\ IF p = "purge" THEN Goto(p, IF w.locks THEN "pack" ELSE "free") /\ UNCHANGED run
               ELSE IF here \/ HasWork THEN Goto(p, "own lock") /\ UNCHANGED run
               ELSE Goto(p, "free") /\ run' = [run EXCEPT !.word = "was"]
  /\ UNCHANGED <<plan, job, reader, locks, single, packs, rest, events, others, ghosts>>

\* "It makes `refs/register/ledger.lock`". From here on Git refuses every transaction that names the ledger, so others may come.
MakesItsLock ==
  /\ pc["repair"] = "own lock" /\ Runs("repair")
  /\ IF \E x \in reflocks : x.ref = "ledger"
       THEN Fail("repair") /\ UNCHANGED reflocks
       ELSE /\ reflocks' = reflocks \cup {[ref |-> "ledger", by |-> "repair"]}
            /\ run' = [run EXCEPT !.word = "was"]
            /\ Goto("repair", "pack") /\ UNCHANGED said
  /\ UNCHANGED <<plan, job, reader, locks, store, temps, files, events, others, ghosts>>

\* The store "has no object that no ref of gitregister reaches", and no pack is left "whose index could not be made" (5.6). A
\* temporary ref is one of gitregister's, so what a killed writer left under one counts as reached: that is why leftovers go
\* first (`Look`). PROPOSED: an unfinished file keeps `here` too. That of a person's `git gc` which was killed while the
\* removal was at work can have all of the session, and Git shows no object of it.
\* `repair` asks while its lock file is still there. PROPOSED (D89 has it after that: what an `import` that comes in between has
\* written, and no ref reaches yet, would keep `here` for nothing).
IsClean == There \subseteq Reached /\ \A x \in files : x.what \notin {"pack", "unfinished"}
AsksStore(p) ==
  /\ pc[p] = "ask store" /\ Runs(p)
  /\ here' = (here /\ ~IsClean)
  /\ Goto(p, IF p = "repair" THEN "unlock" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, keys, kills, ghosts>>

\* "Takes the lock file away when that has ended". When its `git gc` was refused or failed, `Release` does it.
TakesItsLockAway ==
  /\ pc["repair"] = "unlock" /\ Runs("repair")
  /\ reflocks' = Not(reflocks, "repair")
  /\ Goto("repair", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, temps, files, events, others, ghosts>>

-----------------------------------------------------------------------------
\* `sync` as far as the store sees it: it fetches the remote's ledger and merges it, with the lock from the fetch to the end
\* of the merge (5.5: "held while a fetch writes and while a merge is written, never during the first look or a push").

\* Without locks it looks for a lock file of Git first, like every writer that makes objects. (PROPOSED: D35 has the look for
\* `fast-import` only.)
StartFetch(p) ==
  /\ pc[p] = "fetch" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, files>>
       ELSE /\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
            /\ files' = files \cup {File("unfinished", {}, p)}
            /\ Goto(p, "fetching") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* "The objects go to the store and no ref is written." Of an `index-pack` that goes on alone nobody hears.
FetchEnds(p) ==
  /\ job[p].does \in {"fetch", "index"}
  /\ IF Mine(files, p) # {}
       THEN /\ single' = single \cup ((IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther) \ There)
            /\ IF job[p].does = "fetch" THEN Return(p, IF p = "sync" THEN "read" ELSE "move") ELSE UNCHANGED pc
            /\ UNCHANGED <<run, said>>
       ELSE \* Its unfinished pack was removed: Git fails.
            /\ IF job[p].does = "fetch" /\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
            /\ UNCHANGED single
  /\ files' = Not(files, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ plan' = IF IsAlive(p) THEN plan ELSE [plan EXCEPT ![p] = NoPlan]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, refs, packs, temps, reflocks, events, others, ghosts>>

\* A person has said that nothing else is at work, and `repair` has not made its lock file yet. Nobody else types a command
\* then.
WordHolds == IsAlive("repair") /\ run.word = "yes"

\* A program that comes when the world has gone on for a while. A hook comes at any time.
Comes ==
  /\ \E p \in w.later :
       /\ pc[p] = "off" /\ (p # "hook" => ~WordHolds)
       /\ Goto(p, IF p = "hook" THEN "begin" ELSE "ask")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* "The next `purge` of the session, every `sync` and every `fetch` do the removal here again before anything else" (5.6).
PurgeAgain ==
  /\ "purge" \in w.cast /\ pc["purge"] \in {"over", "dead"} /\ job["purge"] = NoJob
  /\ here /\ ~WordHolds
  /\ Goto("purge", "ask")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* "The next `sync`, `fetch` or `transcript --fetch` with that remote, or the next `repair`, ends it before anything else, each
\* time that a run starts" (4.3). A person types it, or a push starts it where `register.<remote>.auto` is true. Not while a
\* person's `repair --nothing-running` is at work. And where a lock file of a killed Git is in the way without locks, `repair`
\* comes first: a write that meets one "fails with a message that names that command" (5.1).
SyncAgain ==
  /\ "sync" \in w.cast /\ pc["sync"] \in {"over", "dead"} /\ job["sync"] = NoJob
  /\ ~IsMerged
  /\ ~WordHolds /\ (w.locks \/ reflocks = {})
  /\ said' = [said EXCEPT !["sync"] = ""]
  /\ Goto("sync", "ask")
  /\ UNCHANGED <<plan, job, reader, run, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* The hooks in the configuration (5.9, way 2): "`init` sets the command before the event, and `uninstall` removes each
\* hook's section in one step. For the same reason `init` and `uninstall` change the hooks while they hold `lock`".

SetCommand ==
  /\ pc["init"] = "set command"
  /\ keys' = keys \cup {"command"} /\ Goto("init", "set event")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

SetEvent ==
  /\ pc["init"] = "set event"
  /\ keys' = keys \cup {"event"} /\ Goto("init", "read back")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

\* "`init` reads its section back after its last write" (D76): without locks an `uninstall` can have come between its two
\* writes.
ReadBack ==
  /\ pc["init"] = "read back"
  /\ Goto("init", IF "event" \in keys /\ "command" \notin keys THEN "set again" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

SetAgain ==
  /\ pc["init"] = "set again"
  /\ keys' = keys \cup {"command"} /\ Goto("init", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

Unset ==
  /\ pc["uninstall"] = "unset"
  /\ keys' = {} /\ Goto("uninstall", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

-----------------------------------------------------------------------------
\* What can go wrong. A program is killed, or the Git that it started, or both, between any two steps.

\* The program alone. Its Git lives on, and with it the lock. Where there are no locks nobody sees that a `git gc` of `repair`
\* is still at work, and the next `repair` can come: that `gc` is "stray" then. A lock file of the ledger that `repair` made
\* stays.
KillProgram(p) ==
  /\ IsAlive(p) /\ p # "person" /\ pc[p] # "begin"
  /\ pc[p] = "ask" => sign = p \/ (p = "repair" /\ run.part \notin {0, 1})  \* before that it is as if it had never run
  /\ Goto(p, "dead")
  /\ reader' = reader \ {p}
  /\ lock' = IF lock = p /\ ~IsLent(p) /\ ~copy THEN Nobody ELSE lock
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ IF p = "repair" /\ ~w.locks /\ job[p].does = "gc"
       THEN /\ job["stray"] = NoJob
            /\ job' = [job EXCEPT !["stray"] = job[p], ![p] = NoJob]
            /\ files' = Not(files, p) \cup {[x EXCEPT !.by = "stray"] : x \in Mine(files, p)}
            /\ reflocks' = Left(reflocks, p)
            /\ plan' = [plan EXCEPT ![p] = NoPlan] /\ UNCHANGED temps
     ELSE IF IsAtWork(p) THEN UNCHANGED <<temps, plan, job, files, reflocks>>
     ELSE /\ temps' = Left(temps, p) /\ plan' = [plan EXCEPT ![p] = NoPlan]
          /\ reflocks' = Left(reflocks, p) /\ UNCHANGED <<job, files>>
  /\ UNCHANGED <<run, said, copy, store, events, guarded, keys, here, ghosts>>

\* The Git alone. What it had there stays. Its program sees that it failed, if there still is one.
KillGit(p) ==
  /\ IsAtWork(p) /\ job[p].does # "index"
  /\ temps' = Left(temps, p)
  /\ reflocks' = IF IsAlone(p) /\ job[p].does = "gc" THEN reflocks ELSE Left(reflocks, p)      \* the lock file is of `repair`
  \* A `git fetch` starts an `index-pack`, which has all of its input at the end, and does not have the lock.
  /\ \/ job' = [job EXCEPT ![p] = NoJob] /\ files' = Left(files, p)
     \/ job[p].does = "fetch" /\ job' = [job EXCEPT ![p] = Job("index", "", {})] /\ UNCHANGED files
  /\ IF p = "person" THEN Goto(p, "dead") /\ UNCHANGED <<run, said>>
     ELSE IF IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
  /\ plan' = [plan EXCEPT ![p] = NoPlan]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, store, events, guarded, keys, here, ghosts>>

Kill ==
  /\ kills > 0 /\ kills' = kills - 1
  /\ \E p \in Cast : KillProgram(p) \/ KillGit(p)

\* An hour passes, and the 12 hours after which Git distrusts a `gc.pid`. What a dead program left gets old, whatever others do
\* meanwhile. On a machine that slept (`w.slept`) what a writer at work has gets old too. Only what has an age that somebody
\* asks for is counted: with locks that is `gc.pid` alone (Git asks, and `AGcCanBeAtWork`). Here it gets old only when its `gc`
\* has ended (header, "What no rule closes").
AnHourPasses ==
  LET oldFiles == {x \in files : ~x.old /\ IF x.what = "gc.pid" THEN x.by = Gone ELSE ~w.locks /\ (w.slept \/ x.by = Gone)}
      oldTemps == {x \in temps : ~x.old /\ ~w.locks /\ (w.slept \/ x.by = Gone)}
      Aged(S, old) == (S \ old) \cup {[x EXCEPT !.old = TRUE] : x \in old}
  IN /\ oldFiles \cup oldTemps # {}
     /\ files' = Aged(files, oldFiles) /\ temps' = Aged(temps, oldTemps)
     /\ UNCHANGED <<progs, locks, store, reflocks, events, others, ghosts>>

\* The person runs `repair` again for as long as something is left that it can put in order (in some worlds at any time,
\* because nobody sees whether something is left), and with `--nothing-running` or not. Without locks, for a strange temporary
\* ref, for a pack that gets no index and for a `gc.pid.lock` only that helps, as `repair` says itself. "With that option the
\* person says that no other gitregister or Git command is at work", and that is true as far as the person can see
\* (`IsUnseen`).
RepairAgain ==
  LET strange == \E x \in temps : x.by = Newer
      needed  == ~w.locks \/ strange \/ \E x \in files : OnlyTheWordRemoves(x)
  IN /\ "repair" \in w.cast /\ pc["repair"] \in {"over", "dead"} /\ job["repair"] = NoJob
     /\ ~IsMended \/ aside # {} \/ strange \/ (here /\ ~w.locks) \/ "repair" \in w.later
     /\ \E word \in {TRUE, needed} :
          /\ word => \A p \in Cast : ~IsAlive(p) /\ (IsAtWork(p) => IsUnseen(p))
          /\ run' = [part |-> IF word /\ ~w.locks THEN 0 ELSE 1, word |-> IF word THEN "yes" ELSE "no", bad |-> FALSE]
     /\ said' = [said EXCEPT !["repair"] = ""]
     /\ Goto("repair", "ask")
     /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
ProgramStep(p) ==
  \/ Ask(p) \/ GiveSign(p) \/ Release(p)
  \/ Read(p) \/ Look(p) \/ Remove(p) \/ StartImport(p) \/ StartMove(p) \/ WriteState(p) \/ Settle(p)
  \/ WriteKeys(p) \/ StartGc(p) \/ SkipGc(p) \/ StartFetch(p)
  \/ p = "drain" /\ GiveIndexes
  \/ p = "repair" /\ (PutBack \/ LookLast \/ Probes \/ MakesItsLock \/ TakesItsLockAway)
  \/ p = "purge" /\ Marks
  \/ Forgets(p) \/ AsksStore(p)
  \/ p = "init" /\ (SetCommand \/ SetEvent \/ ReadBack \/ SetAgain)
  \/ p = "uninstall" /\ Unset

GitStep(p) ==
  \/ ImportWrites(p) \/ ImportEnds(p) \/ MoveRef(p) \/ MoveEnds(p) \/ FetchEnds(p)
  \/ GcTakesPid(p) \/ GcPacksRef(p) \/ GcPrunesRef(p) \/ GcWrites(p) \/ GcNamesPacks(p) \/ GcNamesIndexes(p)
  \/ GcDropsIndexes(p) \/ GcDropsPacks(p) \/ GcLooks(p) \/ GcPrunes(p) \/ GcEnds(p) \/ GcFails(p)

IsOver == \A p \in Cast : ~Runs(p) /\ ~IsAtWork(p)
Finished == IsOver /\ lock = Nobody /\ UNCHANGED vars

Next ==
  /\ w' = w
  /\ \/ HookStep
     \/ \E p \in Cast : ProgramStep(p) \/ GitStep(p) \/ GiveUp(p)
     \/ CopyGoes \/ Kill \/ AnHourPasses \/ RepairAgain \/ SyncAgain \/ PurgeAgain \/ PersonComes \/ Comes
     \/ Finished

\* A program that runs goes on; a Git ends (nothing in the product makes sure of that: see the header); a child that is being
\* started gets to its exec; time passes; a person runs `repair` while something is left, and with locks somebody runs a purge
\* again that said that it is not finished. Nobody has to run `sync` again.
Fairness ==
  /\ WF_vars(HookStep /\ w' = w)
  /\ \A p \in Programs : /\ WF_vars(p \in w.cast /\ (ProgramStep(p) \/ GiveUp(p)) /\ w' = w)
                         /\ WF_vars(p \in Cast /\ GitStep(p) /\ w' = w)
  /\ WF_vars(CopyGoes /\ w' = w) /\ WF_vars(AnHourPasses /\ w' = w)
  /\ SF_vars(RepairAgain /\ w' = w) /\ WF_vars(PurgeAgain /\ w.locks /\ w' = w)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* The promises.

Steps == {"off", "begin", "queued", "ask", "put back", "read", "look", "remove", "keys", "make", "making", "move", "moving",
          "state", "settle", "pack", "packing", "last look", "fetch", "fetching", "mark", "forget", "ask store", "probe",
          "own lock", "unlock", "set command", "set event", "read back", "set again", "unset", "free", "over", "dead"}

TypeOK ==
  /\ pc \in [Programs -> Steps]
  /\ \A p \in Programs : job[p].does \in {"none", "import", "move", "gc", "fetch", "index"}
                         /\ job[p].drops \in {"nothing", "old", "all"}
  /\ reader \subseteq Programs
  /\ run.part \in 0..3 /\ run.word \in {"no", "yes", "was"} /\ run.bad \in BOOLEAN
  /\ here \in BOOLEAN /\ refs.other \subseteq OfOther
  /\ \A p \in Programs : said[p] \in {"", "written", "failed", "busy", "in order", "something remains"}
  /\ lock \in Programs \cup {Nobody} /\ copy \in BOOLEAN /\ sign \in Programs \cup {Nobody}
  /\ \A x \in files : x.what \in Kinds
  /\ \A x \in temps \cup files : x.by \in Programs \cup {Gone, Newer} /\ x.old \in BOOLEAN
  /\ \A x \in reflocks : x.by \in Programs \cup {Gone} /\ x.ref \in {"ledger", "session", "remote", "other", "packed-refs"}
  /\ queue \subseteq {"e", "a"} /\ aside \subseteq {"a"} /\ captured \subseteq WithSnapshot
  /\ guarded \in BOOLEAN /\ keys \subseteq {"command", "event"} /\ kills \in 0..2

\* 1. A ref of gitregister, a temporary one too, never names what is not there, and all commits before it are there.
RefsNameWhatIsThere ==
  w.lost \/ (/\ OfLedger(refs.ledger) \subseteq There /\ OfLedger(refs.remote) \subseteq There
             /\ OfSession(refs.session) \subseteq There /\ refs.other \subseteq There
             /\ \A t \in temps : t.names \subseteq There)

\* 5. In a store whose pack has lost its index (`w.lost`) the refs name what no Git can read. The pack still has it, and "the
\* pack can then be the one that holds the ledger" (D90): nobody deletes it.
WhatIsNeededIsNeverDeleted == Reached \subseteq There \cup UNION {x.of : x \in {y \in files : y.what = "pack"}}

\* 1. "Only gitregister moves `refs/register/ledger` in the store, and only forwards" (4.2). So no commit of it is lost, and
\* of two writers that extend the same commit one does not get through.
TheLedgerOnlyMovesForwards == [][IsIn(refs.ledger, refs'.ledger)]_vars

\* 5.5, step 4: a merge that was killed with the local ledger moved and the copy not "left records whose remote the store did
\* not know, so that a purge found no remote to go to" (D70).
TheRemoteOfARecordIsKnown == \A x \in OfRemote.recs : x \in refs.ledger.recs => x \in refs.remote.recs

\* 2. What a command reported as written is there, whatever happens to anybody afterwards.
ReportedIsThere ==
  /\ said["import"] = "written" => IF w.same THEN refs.other # {} \/ "t" \in refs.ledger.recs ELSE IsRecorded("i")
  /\ said["link"] = "written" /\ ~w.endless => IsRecorded("l")
  /\ said["sync"] = "written" => IsIn(OfRemote, refs.ledger) /\ refs.remote = OfRemote

WhoGaveUpWroteNothing ==
  /\ said["import"] = "busy" => ~IsRecorded("i")
  /\ said["link"] = "busy" => ~IsRecorded("l")

\* 3. A hook's next step is there to be taken in every state of the world (REQ-CAPTURE-008, REQ-NFR-004).
AHookNeverWaits == pc["hook"] \in {"begin", "queued"} => ENABLED HookStep

\* 3. An event waits, or is set aside, or what it asked for is in the store, both halves of it.
QueuedIsNeverLost == \A x \in noted : x \in queue \cup aside \/ IsRecorded(x)

\* 4. "Whoever holds `lock` therefore knows that no earlier writer that gitregister started is still at work, with one
\* exception" (5.1): that `index-pack`, which makes objects that no ref names. So the lock was never taken from one that is
\* alive.
HasTheStore(p) == w.locks /\ IsAlive(p) /\ pc[p] \notin {"begin", "queued", "ask"} /\ p \notin {"hook", "person"}
TheHolderIsAlone ==
  \A p \in w.cast : HasTheStore(p) =>
    /\ lock = p
    /\ \A q \in w.cast \ {p} : ~HasTheStore(q) /\ (IsAtWork(q) => q = "person" \/ job[q].does = "index")

\* 7.1: "a write never runs beside the host's own reader".
NoReaderBesideItsWriter == \A p \in reader : ~IsAtWork(p)

\* 5. With locks, nothing that a program or a Git of gitregister is using is ever removed by another, and of a Git of the person
\* only what has a temporary name: that Git then fails. Without locks a writer that is older than an hour can lose what has a
\* name of its own, and then it fails; what has a fixed name it never loses (D35).
OnlyLeftoversAreRemoved ==
  \A x \in robbed : IF x.from = "person" THEN x.what = "unfinished"
                                         ELSE ~w.locks /\ x.what \in {"unfinished", "temporary ref"}

\* 5. "No writer removes it [...] and `repair --nothing-running` removes it".
AStrangeRefStaysWithoutTheWord == [][{t \in temps : t.by = Newer} = {t \in temps' : t.by = Newer} \/ HasWord("repair")]_vars

\* 5. A pack without its index "is never removed by a writer": it gets its index, or stays, or a `gc` that makes the same pack
\* again names it anew. An older Git that a person starts can delete it. "Only `repair --nothing-running` removes" one that
\* gets no index.
APackWithoutItsIndexStays ==
  [][\A x \in files : x.what = "pack" /\ x.by \in {Gone, "person"} =>
       \/ x.of \in packs' \/ \E y \in files' : y.what = "pack" /\ y.of = x.of
       \/ run.word # "no" \/ job'["person"] # job["person"]]_vars

\* 5. "A `gc` which was killed between its two names is healed without a person" (5.1): when a drain is about to pack and no
\* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`).
ADrainCanPack ==
  /\ pc["drain"] = "pack" /\ \A q \in Cast \ {"drain"} : ~IsAtWork(q)
  /\ \A x \in files : ~OnlyTheWordRemoves(x)
  /\ MayPack \/ ~AGcCanBeAtWork
  => ENABLED (GiveIndexes \/ (StartGc("drain") /\ job' # job))

\* 2. Objects, then refs, then state (5.1): so a state file never says more than the store has.
TheStateSaysNoMoreThanTheStore == \A x \in captured : IsRecorded(x)

\* 5. When `repair` answers that all is in order, it is. Where a person can have a Git at work in the store, that is said of the
\* moment of the look only, and not claimed here (`Release`).
RepairSaysInOrderOnlyWhenItIs == ~mistaken

\* 5. A `repair` of a store that is in order and packed changes nothing in it and starts no Git that writes. So the second of
\* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Where others can be
\* at work, it can have planned to complete what one of them has completed since. The old values stop that write, so it is not
\* counted here: `PlanHolds`.)
IsQuietAround(p) == \A q \in Cast \ {p} : ~IsAtWork(q)
PlanHolds(p) == plan[p].ledger = refs.ledger /\ plan[p].session = refs.session /\ plan[p].remote = refs.remote
RepairOfAnOrderedStoreWritesNothing ==
  [][(/\ pc'["repair"] # pc["repair"] /\ ~IsAtWork("repair") /\ run.part # 2 /\ aside = {}
      /\ IsMended /\ IsPacked /\ ~here /\ IsQuietAround("repair") /\ Mine(reflocks, "repair") = {}
      /\ (pc["repair"] \in {"make", "move"} => PlanHolds("repair")))
     => UNCHANGED <<store, rest, guarded, events, job>>]_vars

\* 5. "Never an entry without its snapshot, which nobody can make from an entry": the half that a crash leaves is the one that
\* can be completed from the store. When a session is captured again, its older entry is the current one until the ledger has
\* the new one, and the snapshot of that is no longer in the tree. The new one is there, which continues it and names it.
AnEntryHasItsSnapshot ==
  /\ (refs.ledger.recs \cap WithSnapshot) \subseteq refs.session \cup Replaced(refs.session)
  /\ "p" \in refs.ledger.recs /\ "t" \notin refs.ledger.recs => refs.other # {} \/ w.fetches

\* 5.6: `here` leaves the file only when the removal here is finished, and then nothing of the purged session is in this store,
\* also not in a pack without its index, in an unfinished one or under the temporary ref of a killed writer.
FinishedHereIsGone ==
  "t" \in refs.ledger.recs /\ ~here =>
    OfOther \cap (There \cup UNION {x.of : x \in files} \cup UNION {t.names : t \in temps}) = {}

\* D89, point 3: "two run at once" when somebody removes `gc.pid`. (A person's one too.)
NoTwoGcAtOnce == \A p, q \in Programs : job[p].does = "gc" /\ job[q].does = "gc" => p = q

\* 5.9: "An event key without its command key stops every commit". With locks there is never one.
NoEventKeyWithoutItsCommand == w.locks /\ "event" \in keys => "command" \in keys

\* 3. Needs only that the hook itself runs.
AHookEnds == pc["hook"] \in {"begin", "queued"} ~> pc["hook"] \in {"over", "dead"}

\* 4. Needs that every program that has the lock goes on or ends, and that every Git ends.
TheLockComesFree == lock # Nobody ~> lock = Nobody

\* 5.
RepairEnds == IsAlive("repair") ~> ~IsAlive("repair")

\* 5, 6. Need that somebody writes later or runs `repair`, and without locks that nothing else runs any more and a person
\* says so.
NothingTemporaryStays == (temps # {} /\ "repair" \in w.cast) ~> temps = {}
NoLeftoverStays       == (~IsMended /\ "repair" \in w.cast) ~> IsMended

\* 4.3: "a superset of every remote ledger it has seen, once that merge has ended". Needs what the two above need. A next `sync`
\* or `fetch` with that remote ends it too, but nobody has to run one.
TheLedgerCatchesUp == (~IsMerged /\ "repair" \in w.cast) ~> IsMerged

\* 5.9; M7-5, item 67. Without locks `init` puts such a key right, which an `uninstall` beside it has left. Needs that `init`
\* goes on: one that is killed before it has read its section back leaves the key until the next `init` or `uninstall`.
AnEventKeyIsNotLeftAlone == ("event" \in keys /\ "command" \notin keys) ~> ("event" \in keys => "command" \in keys)

\* 5.6. A purge that was begun is finished here. Needs that somebody runs it again or, without locks, `repair
\* --nothing-running`.
APurgeIsFinished == here ~> ~here

\* 4. Under drains without an end a waiting command gets the lock. Needs no more than that it goes on asking.
AWaitingCommandGetsItsTurn == (w.endless /\ sign = "link") ~> (lock = "link" \/ pc["link"] = "dead")
\* 4. A command that is stopped while it waits does not keep the drains away.
AStoppedCommandKeepsNobodyAway == (w.endless /\ w.stopped # {} /\ pc["drain"] = "ask") ~> lock = "drain"

-----------------------------------------------------------------------------
\* The worlds. What the fields say whose names do not. packed: one pack has all that the refs reach. unreached: one more pack,
\* with what no ref reaches. guarded: the store has the two keys. late: `PersonComes`. later: who comes in the middle
\* (`Comes`). alone: the first `repair` has the person's word. other, here: what the store has of the session that is purged,
\* and whether the file of the purge has its mark. same: the `import` records that very session. fetches: it is `transcript
\* --fetch`, and the clone knows the entry of the session and has not its content. ahead: see `OfRemote`. full, lost: the damage
\* that D90 is about. unseen: a `git gc` whose command was killed before is still at work, and what it drops.

World(cast) == [cast |-> cast, locks |-> TRUE, slept |-> FALSE, kills |-> 0, older |-> {}, aside |-> {}, temps |-> {},
                files |-> {}, packed |-> TRUE, unreached |-> {}, guarded |-> TRUE, late |-> FALSE, copies |-> FALSE,
                signs |-> FALSE, endless |-> FALSE, stopped |-> {}, later |-> {}, alone |-> FALSE, other |-> {}, here |-> FALSE,
                same |-> FALSE, fetches |-> FALSE, ahead |-> FALSE, full |-> FALSE, lost |-> FALSE, unseen |-> ""]

Crashes   == [World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE]
\* This store was made before the two keys were (D72).
SetAside  == [World({"import", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE, !.aside = {"a"}, !.guarded = FALSE]
Sharing   == [World({"hook", "drain", "sync", "repair"}) EXCEPT !.kills = 1]
\* The session was captured before, and each capture here continues that one.
Again     == [World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.older = {"o"}]
\* The same `import` was killed more than two weeks ago. What it had written is in a pack, and nothing reaches it.
Before    == OfSession({"i"})
APersonsGc == [World({"import", "person", "repair"}) EXCEPT !.kills = 1, !.unreached = Before]
\* A `gc` of ours dropped that pack, and was killed when it had deleted the index and not yet the pack. `repair` or a drain
\* gives it an index again. (Of "e" in the second world: see `AnOldStore`.)
HalfGone(x) == [what |-> "pack", of |-> x \cup {Times}, by |-> Gone, old |-> TRUE]
RepairRevives == [World({"import", "person", "repair"}) EXCEPT !.unreached = Before, !.files = {HalfGone(Before)}]
DrainRevives == [World({"hook", "drain", "import", "person"}) EXCEPT !.unreached = OfSession({"e", "i"}),
                   !.files = {HalfGone(OfSession({"e", "i"}))}]
\* What a `gc` over the store of the beginning leaves when it is killed between the names of its pack and of the index.
HalfAPack == [what |-> "pack", of |-> OfLedger(First) \cup OfSession({}), by |-> Gone, old |-> TRUE]
\* An older version made this store, so it does not have the two keys, and a `gc` was killed in it. A person's one comes when a
\* drain is about to pack. That drain has recorded "e", so with the one session ref of the model this is what the same `import`
\* left there before.
AnOldStore == [World({"hook", "drain", "import", "person"}) EXCEPT !.kills = 1, !.guarded = FALSE, !.late = TRUE,
                 !.packed = FALSE, !.files = {HalfAPack}, !.unreached = OfSession({"e", "i"})]
NoLocks   == [World({"hook", "drain", "link"}) EXCEPT !.locks = FALSE, !.kills = 1]
\* What nobody but a person's word removes: a temporary ref with a strange name, and a pack that gets no index.
Strange   == [by |-> Newer, old |-> TRUE, names |-> {}]
Spoilt    == [what |-> "pack", of |-> {}, by |-> Gone, old |-> TRUE]
Strangers == [World({"hook", "drain", "repair"}) EXCEPT !.temps = {Strange}, !.files = {Spoilt}, !.packed = FALSE]
NoLocksRepair == [World({"import", "repair"}) EXCEPT !.locks = FALSE, !.slept = TRUE, !.kills = 1,
                    !.packed = FALSE, !.temps = {Strange}, !.files = {HalfAPack}, !.unreached = Before]
Keys      == [World({"init", "uninstall"}) EXCEPT !.kills = 1]
KeysNoLocks == [World({"init", "uninstall"}) EXCEPT !.locks = FALSE]
Turn      == [World({"drain", "link"}) EXCEPT !.kills = 1, !.signs = TRUE, !.endless = TRUE]
Stopped   == [World({"drain", "import"}) EXCEPT !.signs = TRUE, !.endless = TRUE, !.stopped = {"import"}]

SmallWorlds == {Crashes, SetAside, Sharing, Again, APersonsGc, RepairRevives, DrainRevives, AnOldStore, NoLocks, Strangers,
                Keys, Turn, Stopped}
\* For the promises over time, which cost TLC much more.
ADrain    == [World({"hook", "drain", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE]
ASync     == [World({"sync", "repair"}) EXCEPT !.kills = 1, !.guarded = FALSE]
ASyncNoLocks == [World({"sync", "repair"}) EXCEPT !.locks = FALSE, !.kills = 1]
AGc       == [World({"person", "repair"}) EXCEPT !.kills = 1, !.unreached = Before, !.files = {HalfGone(Before)}]
SmallestWorlds == {ADrain, ASync, ASyncNoLocks, AGc, Strangers, KeysNoLocks, Turn, Stopped}

\* For the full gate: two kills, five programs, a person's `gc` beside a hook and its drain, and without locks more pairs, a
\* person's `gc` and a machine that slept.
LargeWorlds ==
  {[x EXCEPT !.kills = 2] : x \in {Crashes, Sharing, Again, APersonsGc, AnOldStore, NoLocksRepair}} \cup
  {[x EXCEPT !.kills = 1] : x \in {RepairRevives, DrainRevives}} \cup
  {Strangers, Keys, Turn, Stopped, [AnOldStore EXCEPT !.cast = @ \cup {"repair"}]} \cup
  {[World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.aside = {"a"}, !.guarded = FALSE],
   [World({"hook", "drain", "import", "link", "repair"}) EXCEPT !.kills = 1],
   [World({"hook", "drain", "person", "repair"}) EXCEPT !.kills = 1, !.unreached = OfSession({"e"})],
   [World({"hook", "drain", "person", "repair"}) EXCEPT !.kills = 1, !.unreached = OfSession({"e"}),
      !.files = {HalfGone(OfSession({"e"}))}],
   [APersonsGc EXCEPT !.locks = FALSE],
   [NoLocks EXCEPT !.slept = TRUE],
   [World({"hook", "drain", "repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.guarded = FALSE, !.packed = FALSE,
      !.files = {HalfAPack}]} \cup
  {[World(x) EXCEPT !.locks = FALSE, !.kills = 1] :
     x \in {{"hook", "drain", "import"}, {"import", "sync"}, {"sync", "repair"}}}

\* The removal here of a purge (5.6), and `repair --nothing-running` without locks (D89, D90).
Removal(cast) == [World(cast) EXCEPT !.kills = 1, !.other = OfOther]
\* A writer had written the session and was killed before its refs moved: its temporary ref reaches the object. Or a `gc` had
\* dropped it, and was killed when the index was gone and the pack not; one that was killed earlier left an unfinished file.
WriterLeft(x) == [x EXCEPT !.other = {}, !.unreached = OfOther, !.temps = {[by |-> Gone, old |-> FALSE, names |-> OfOther]}]
GcLeft(x)     == [x EXCEPT !.other = {}, !.unreached = OfOther,
                           !.files = {HalfGone(OfOther), File("unfinished", OfOther, Gone)}]

\* With locks: one hold of the lock, and the purge comes again until it is finished.
PurgeImport == [Removal({"import", "purge", "repair"}) EXCEPT !.unreached = Before]
PurgeSame   == [Removal({"import", "purge", "repair"}) EXCEPT !.other = {}, !.same = TRUE]
PurgeFetch  == [PurgeSame EXCEPT !.fetches = TRUE]
PurgeHook   == [Removal({"hook", "drain", "purge"}) EXCEPT !.unreached = OfSession({"e"})]
PurgePerson == Removal({"person", "purge", "repair"})
PurgeFull   == [Removal({"hook", "drain", "purge", "repair"}) EXCEPT !.packed = FALSE, !.full = TRUE]
PurgeLeft   == WriterLeft(Removal({"purge", "repair"}))
PurgeHalf   == GcLeft(Removal({"purge", "repair"}))
PurgeLost   == [World({"purge", "repair"}) EXCEPT !.kills = 1, !.lost = TRUE, !.full = TRUE, !.files = {HalfAPack}]

\* Without locks: the purge without the person's word, others beside it, and `repair --nothing-running` at last.
Unlocked(x)    == [x EXCEPT !.locks = FALSE, !.later = {"repair"}]
NoLocksPurge   == [Unlocked(Removal({"purge", "repair"})) EXCEPT !.unreached = Before]
NoLocksImport  == Unlocked(Removal({"import", "purge", "repair"}))
NoLocksSame    == Unlocked(PurgeSame)
NoLocksFetch   == Unlocked(PurgeFetch)
NoLocksLeft    == Unlocked(PurgeLeft)
NoLocksHalf    == Unlocked(PurgeHalf)
\* No purge here: the `gc` of a drain whose command was killed, and that `repair`.
NoLocksFull    == [Unlocked(World({"hook", "drain", "repair"})) EXCEPT !.kills = 1, !.packed = FALSE, !.full = TRUE]
NoLocksDrainGc == [World({"hook", "drain", "import", "repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.packed = FALSE,
                     !.unreached = Before, !.later = {"import", "repair"}]

\* `repair --nothing-running` from the beginning, after a purge that left `here`. Another program comes while it works, or
\* later.
Word(cast, later) == [Removal(cast \cup {"repair"}) EXCEPT !.locks = FALSE, !.alone = TRUE, !.here = TRUE, !.later = later]
WordImport == [Word({"import"}, {"import"}) EXCEPT !.unreached = Before]
WordHook   == [Word({"hook", "drain"}, {"hook"}) EXCEPT !.unreached = OfSession({"e"})]
WordSync   == [Word({"sync"}, {"sync"}) EXCEPT !.unreached = {[of |-> "ledger", set |-> {"r"}]}, !.ahead = TRUE]
WordLink   == [Word({"link"}, {"link"}) EXCEPT !.unreached = Before]
\* The same beside a `git gc` that nobody sees. That of a killed drain drops nothing; that of a killed `repair` drops what is
\* old, or with `here` everything.
UnseenHere    == [WordImport EXCEPT !.unseen = "all"]
UnseenOld     == [WordImport EXCEPT !.unseen = "old", !.here = FALSE, !.other = {}]
UnseenNothing == [UnseenOld EXCEPT !.unseen = "nothing"]
UnseenHalf    == [UnseenNothing EXCEPT !.files = {HalfGone(Before)}]
UnseenFull    == [World({"repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.alone = TRUE, !.packed = FALSE, !.full = TRUE,
                    !.unseen = "nothing"]
\* The one pack of the store has lost its index.
LostPack      == [World({"repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.lost = TRUE, !.files = {HalfAPack}]
LostPackFull  == [LostPack EXCEPT !.full = TRUE, !.files = @ \cup {File("gc.pid", {}, Gone)}]

SmallRemovals == {PurgeImport, PurgeSame, PurgeFetch, PurgeLeft, PurgeLost, NoLocksSame, NoLocksFetch, NoLocksLeft, NoLocksFull,
                  WordImport, WordSync, UnseenHere, UnseenHalf, UnseenFull, LostPackFull}
LargeRemovals ==
  {[x EXCEPT !.kills = 2] : x \in SmallRemovals \cup {PurgeHook, PurgePerson, PurgeFull, PurgeHalf, NoLocksPurge, NoLocksImport,
                              NoLocksHalf, WordHook, WordLink, UnseenOld, UnseenNothing, LostPack}} \cup {NoLocksDrainGc}
\* Over time. Not where a pack gets no index and is needed: it stays, and `repair` says so.
SmallestRemovals == {PurgeLeft, NoLocksPurge}
LongRemovals == SmallestRemovals \cup {PurgeImport, PurgeSame, PurgeHalf, NoLocksImport, NoLocksSame, NoLocksFetch, NoLocksLeft,
                  NoLocksHalf, NoLocksFull, WordImport, WordSync, WordLink, UnseenHere, UnseenOld, UnseenHalf, UnseenFull,
                  LostPack}

LongWorlds == SmallWorlds \cup {NoLocksRepair, ASyncNoLocks} \cup {[x EXCEPT !.kills = 2] : x \in {ADrain, ASync, AGc}}

\* Those of the two configurations for the promises over time.
SmallestOfAll == SmallestWorlds \cup SmallestRemovals
LongOfAll     == LongWorlds \cup LongRemovals

=============================================================================
