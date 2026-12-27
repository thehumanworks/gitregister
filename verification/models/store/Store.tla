------------------------------- MODULE Store -------------------------------
\* The private store: how the programs of gitregister write it beside each other, what a crash of any of them leaves there,
\* and what `repair` makes of it.
\*
\* WHAT IT MODELS. ARCHITECTURE 4.1 to 4.5 (the store, its refs, the ledger as a chain of commits, the ref of a session as a
\* set of snapshots, the state files), 5.1 (hooks that queue, the three steps of a write, crashes, "The lock covers Git",
\* "Leftovers", "Packing", "The order of `repair`", the wait for the lock), 5.3, steps 6 and 8 (a session that is captured
\* again), 5.5 as far as `sync` writes the store, 5.6 for a pack without its index, 5.9 as far as `init` and `uninstall`
\* change hooks under the lock, 7.1 (the reader, how a ref moves). DECISIONS D22, D26, D27, D29, D30, D31, D35, D39, D72, D76,
\* D80, of D70 that the copy of a remote's ledger moves first, and of D78 and D83 who ends a merge that was cut short. Packet
\* M2-9 for the last look of `repair`, M7-5, item 67, for that of `init`. REQ-STORE-007, REQ-LEDGER-001, REQ-CAPTURE-008,
\* REQ-INST-001, REQ-INST-004, REQ-INST-006, REQ-NFR-004. All of it as of commit ee6428b.
\*
\* The rules of D72, D76 and D80 come from this model. "Why the rules are there", below, has what fails without each. What the
\* text before them did not keep, world by world, and the steps of the six traces beside a person's `git gc`:
\* docs/plan/reports/MODEL-store.md.
\*
\* WHERE IT MEETS THE OTHER MODELS.
\*   - `drain` decides what becomes of an event, in which rounds, what `state/tried` says, and in which order the state files
\*     are written. Here a drain is one round, an event asks for one capture, and one state file stands for all of them.
\*   - `drain/Announce.tla` has how two drains without locks keep apart (D41). Here two can be at work at once there, that of
\*     a hook and that of `repair`, and every promise holds. What D41 protects is the state of a session that both would fold.
\*   - `sharing` decides which records go to a remote, how a push is tried again, and `trusted`. Here a `sync` fetches one
\*     ledger, moves the store's copy of it and merges it, all under the lock. The push needs no lock and is not here. A merge
\*     that was cut short is ended here from the store alone (D78). What a `sync` or `fetch` does with it when the remote has
\*     changed or lost its ledger since is there, and what a tombstone in it asks for is in `purge`.
\*   - `purge` removes content. It writes the store as the writers here do, but its own `git gc` drops at once what nothing
\*     reaches. What is said here of a pack without its index, of `gc.pid` and of the `index-pack` that has no lock is about
\*     it too (5.6). That the copy of a remote's ledger moves before the local ledger is a rule of `purge` (D70); here is what
\*     a crash between the two leaves.
\*
\* LEFT OUT, AND WHY THAT IS SAFE.
\*   - How a register comes to be and goes (4.1, 5.9: a lock file that went with its register has rules of its own there),
\*     `pause`, and the hook files of Git and of the agents. Here the register is there.
\*   - Power cuts, full disks, damaged objects. A crash here is a program or a Git that is killed: what it had written before
\*     is there. D39 says what a power cut takes. Of damage there is one case, for the rule about it (5.1): a pack from which
\*     no index can be made, and which has nothing that a ref reaches (`Spoilt`).
\*   - Bytes, hashes, two observations that are one record: the proofs of the kernel and the tests have those.
\*   - What else can happen to the store's own `config`. It is "replaced whole by a rename" (5.1), so a writer that is killed
\*     leaves it as it was. The `config.lock` of a killed `git config` is in the way of no program of gitregister; `repair
\*     --nothing-running` removes it. `init` writes the two keys as well; here `repair` and the drain do.
\*   - That a `.keep` file holds a new pack of `fast-import` together until its refs are there. Without it a `gc` can pack
\*     those objects again, which is the harder case. A `fast-import` that is killed between the names of its pack and its
\*     index leaves the same file as a `gc` that is killed there.
\*   - The files `.gitregister.tmp*` of a killed program, which nobody reads and, by the text, nobody removes (M7-5, item 69).
\*   - More than one ref of a kind. The ledger here stands for each ref that `git pack-refs` packs.
\*
\* WHAT THE LOCK RELIES ON (4.1, 5.1, D26, D31).
\*   - It belongs to an open file, and the system frees it when the last copy of that open file is closed, however its owners
\*     ended. So there is no age and no process number to judge, and no step here takes the lock over: `Ask` needs a lock that
\*     is free.
\*   - Every Git that writes is lent a copy, so the lock lasts until the program and its Git have both ended (`IsLent`,
\*     `GitLetsGo`). One is not: the `index-pack` that a `git fetch` starts. When that `git fetch` alone is killed,
\*     `index-pack` works on for a moment without the lock (D51).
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
\* TIME is order only. Whoever finds the lock busy can give up at any moment (the product: after 10 seconds). "An hour passes"
\* is a step: what a dead program left gets old, and on a machine that slept (`w.slept`) also what a writer at work has. With
\* locks only the age of a `gc.pid` counts: Git asks for it, and so does the rule of D80. That of a `gc` at work does not get
\* old here; "What no rule closes" says what happens when it does. The hour, and the 12 hours of a `gc.pid`, are one step. With
\* the hour alone as a step too the promises about states and steps hold as well (tried).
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
\*     strange temporary ref, one pack that gets no index: one of each kind.
\*   - A store without the two keys has a world with a person in it only where the person comes after a drain that was about
\*     to pack (`w.late`): before that nothing is promised ("What no rule closes").
\* No state constraint cuts anything off: every world is finite and is searched to its end.
\*
\* THE CONFIGURATIONS. The promises over time cost TLC about twenty times as much for a state as the others, so they are
\* apart.
\*   Store.cfg            fast   the promises about states and steps, `SmallWorlds`
\*   Store.ends.cfg       fast   those over time, `SmallestWorlds`
\*   Store.full.cfg       full   as Store.cfg, `LargeWorlds`
\*   Store.ends.full.cfg  full   as Store.ends.cfg, `LongWorlds`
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
\*
\* WHY THE RULES ARE THERE. Each rule of D72, D76 and D80 taken back, and the others as they are: the promises that fail, and
\* after each the length of the trace, in states.
\*   rule    what is done in its place                 what fails then
\*   D72 1   a pack without its index goes at once     APersonsGc: RefsNameWhatIsThere 18, OnlyLeftoversAreRemoved 16,
\*                                                     APackWithoutItsIndexStays 16, RepairOfAnOrderedStoreWritesNothing 26
\*                                                     NoLocksRepair: RefsNameWhatIsThere 15, OnlyLeftoversAreRemoved 13,
\*                                                     APackWithoutItsIndexStays 5
\*           it goes when it is an hour old            APersonsGc: RefsNameWhatIsThere 38, OnlyLeftoversAreRemoved 36,
\*                                                     APackWithoutItsIndexStays 26, RepairOfAnOrderedStoreWritesNothing 48
\*                                                     NoLocksRepair: RefsNameWhatIsThere 15, OnlyLeftoversAreRemoved 13,
\*                                                     APackWithoutItsIndexStays 5
\*   D72 2   whoever has the lock removes `gc.pid`     APersonsGc: RefsNameWhatIsThere 25, OnlyLeftoversAreRemoved 6,
\*                                                     APackWithoutItsIndexStays 24
\*   D72 3   a `gc` beside a writer drops what is old  APersonsGc: RefsNameWhatIsThere 14
\*                                                     NoLocksRepair: RefsNameWhatIsThere 18
\*   D72 4   the person's `gc` packs the refs          APersonsGc: TheLedgerOnlyMovesForwards 17, ReportedIsThere 20,
\*                                                     OnlyLeftoversAreRemoved 8, TheStateSaysNoMoreThanTheStore 19
\*   D72 5   one transaction for both halves           Crashes: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 26
\*                                                     SetAside: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 44
\*                                                     Sharing: AnEntryHasItsSnapshot 11
\*                                                     Again: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 26
\*                                                     NoLocks: AnEntryHasItsSnapshot 12
\*   D72 6   `repair` drains last                      SetAside: RepairSaysInOrderOnlyWhenItIs 39,
\*                                                     RepairOfAnOrderedStoreWritesNothing 17
\*                                                     Crashes: RepairSaysInOrderOnlyWhenItIs 29,
\*                                                     RepairOfAnOrderedStoreWritesNothing 14
\*   D76 1   `gc.pid.lock` goes when it is an hour old APersonsGc: RefsNameWhatIsThere 26, OnlyLeftoversAreRemoved 7,
\*                                                     APackWithoutItsIndexStays 25
\*   D76 2   a drain gives no pack its index           AnOldStore: ADrainCanPack 19
\*           it packs beside one that gets none        Strangers: APackWithoutItsIndexStays 25
\*           `repair` packs beside one that gets none  Strangers: APackWithoutItsIndexStays 12
\*   D76 3   a drain does not write the two keys       AnOldStore: RefsNameWhatIsThere 35, TheLedgerOnlyMovesForwards 36,
\*                                                     ReportedIsThere 39, OnlyLeftoversAreRemoved 27,
\*                                                     TheStateSaysNoMoreThanTheStore 38
\*   D80     an index is given beside a `gc`           RepairRevives: RefsNameWhatIsThere 20
\*                                                     DrainRevives: RefsNameWhatIsThere 34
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
\*   - Without rule 5 of D72 AnEntryHasItsSnapshot fails already between the two refs, before any crash. What a crash there
\*     costs is that the half stays: NoLeftoverStays, 33 states (an `import` and `repair`).
\*   - Beside a hook and a drain in place of the `import`, rule 4 of D72 taken back costs an event too: QueuedIsNeverLost, 21
\*     states.
\*
\* EACH PROMISE BITES. One change to the model, one world (for RefsNameWhatIsThere and AnEntryHasItsSnapshot see the table
\* above). For an invariant the trace is about the shortest one; for a promise over time (from `AHookEnds` on) it is some
\* trace, and its length is that of one run.
\*   the change                                                   the promise that fails               trace  world
\*   a program that is killed stays the owner of the lock         TypeOK                                   3  Crashes
\*   the copy of a remote's ledger moves with the ledger          TheRemoteOfARecordIsKnown               13  Sharing
\*   a command says "written" when the refs begin to move         ReportedIsThere                         10  Crashes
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
\*   nothing makes a hook go on                                   AHookEnds                               17  ADrain
\*   nothing makes a Git end                                      TheLockComesFree                        18  ADrain
\*   nothing makes a child get to its exec                        TheLockComesFree                        25  ADrain
\*   nothing makes a Git end                                      RepairEnds                              24  ADrain
\*   a writer removes only its own temporary refs                 NothingTemporaryStays                   52  ADrain
\*   nobody runs `repair` again                                   NothingTemporaryStays                   19  ADrain
\*   `repair` gives no pack its index                             NoLeftoverStays                         36  ADrain
\*   nobody runs `repair` again                                   NoLeftoverStays                         18  ADrain
\*   the person never says that nothing else is running           NoLeftoverStays                         10  AGc
\*   no time passes                                               NoLeftoverStays                         14  AGc
\*   `repair` does not write the two keys                         NoLeftoverStays                         19  ASync
\*   `repair` does not end a merge that was cut short             TheLedgerCatchesUp                      34  ASync
\*   a drain does not look at the sign                            AWaitingCommandGetsItsTurn               5  Turn
\*   the last request of a drain heeds the sign too               AStoppedCommandKeepsNobodyAway           2  Stopped
\*   `init` does not read its section back                        AnEventKeyIsNotLeftAlone                 9  KeysNoLocks
\*
\* WHAT NO RULE CLOSES. No configuration has these.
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
\*
\* WHAT IT DOES NOT SHOW. It is bounded, and it is about the design: nothing here says that the code does what the text says.
\* It knows nothing of Git but what is said above, nothing of bytes, and of time only the order.

EXTENDS Naturals, FiniteSets

CONSTANT
  Worlds      \* the worlds of this run: `SmallWorlds`, `SmallestWorlds`, `LargeWorlds` or `LongWorlds` (end of the file)

-----------------------------------------------------------------------------
\* Names and values.

Programs == {"hook", "drain", "import", "link", "sync", "repair", "person", "init", "uninstall"}
Commands == {"import", "link", "sync"}          \* a person types them, and each records one thing

Nobody == "nobody"      \* has the lock
Gone   == "gone"        \* made a leftover: the program that made it has ended
Newer  == "newer"       \* made a temporary ref with a name that this version gives to none (5.1)

\* What is recorded. "e": what the event of the hook asks for. "a": the same for an event that was set aside before.
\* "i": what `import` records. "l": what `link` records. "r": what only the remote has. "o": what the store had of the session
\* before that (`w.older`).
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
OfRemote    == Child(First, {"r"})

\* A commit of the session ref is the set of its snapshots. It has no parent (4.4).

\* A commit in the object store: of the ledger, named by its records, or of the session ref, named by its snapshots. A commit
\* of the ledger needs all commits before it.
OfLedger(c)  == {[of |-> "ledger", set |-> x] : x \in {c.recs} \cup c.hist}
OfSession(x) == {[of |-> "session", set |-> x]}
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
  run,        \* of `repair`: its part, whether it has the person's word, whether something is not in order
  said,       \* what each program has told its caller
  \* The lock of the store, and the sign beside it
  lock,       \* the program that has the open file, itself or through a Git that it lent it to, or Nobody
  copy,       \* a child that is being started still has a copy of the open file, and its program has let go
  sign,       \* who has the lock on `lock.wait`, or Nobody
  \* The store
  refs,       \* ledger, session, remote: what each ref names. packed: what packed-refs has for the ledger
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
  \* What only the model knows
  kills, noted, robbed, mistaken

vars == <<w, pc, plan, job, reader, run, said, lock, copy, sign, refs, single, packs, temps, reflocks, files, guarded,
          queue, aside, captured, keys, kills, noted, robbed, mistaken>>

progs  == <<pc, plan, job, reader, run, said>>
locks  == <<lock, copy, sign>>
store  == <<refs, single, packs>>
rest   == <<temps, reflocks, files>>             \* what a crash can leave
events == <<queue, aside, captured, noted>>
others == <<guarded, keys, kills>>
ghosts == <<robbed, mistaken>>

NoneSeen == [files |-> {}, locks |-> {}]
NoPlan == [ledger |-> First, session |-> {}, remote |-> First, adds |-> {}, seen |-> NoneSeen]
\* left: the refs that a transaction still has to move. found: what a `fast-import` found and does not write again.
\* old, new: the packs that a `gc` found, and those that it makes. drops: it drops what nothing has reached for two weeks.
NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> FALSE]
Job(does, at, left) == [NoJob EXCEPT !.does = does, !.at = at, !.left = left]
File(what, of, p) == [what |-> what, of |-> of, by |-> p, old |-> FALSE]

Init ==
  /\ w \in Worlds
  /\ refs = LET begin == IF w.older = {} THEN First ELSE Child(First, w.older)
            IN [ledger |-> begin, session |-> w.older, remote |-> First, packed |-> begin]
  /\ pc = [p \in Programs |->
             CASE p \notin w.cast                      -> "off"
               [] p = "drain" /\ "hook" \in w.cast     -> "off"      \* the hook starts it
               [] p = "person" /\ w.late               -> "off"      \* `PersonComes`
               [] p \in {"hook", "person"}             -> "begin"
               [] OTHER                                -> "ask"]
  /\ plan = [p \in Programs |-> NoPlan]
  /\ job = [p \in Programs |-> NoJob]
  /\ reader = {}
  /\ run = [part |-> 1, word |-> FALSE, bad |-> FALSE]
  /\ said = [p \in Programs |-> ""]
  /\ lock = Nobody /\ copy = FALSE
  /\ sign = IF w.stopped = {} THEN Nobody ELSE CHOOSE p \in w.stopped : TRUE
  /\ packs = ({OfLedger(refs.ledger) \cup (IF w.packed THEN OfSession(refs.session) ELSE {})}
               \cup (IF w.unreached = {} THEN {} ELSE {w.unreached \cup {Times}})) \ {x.of : x \in w.files}
  /\ single = IF w.packed THEN {} ELSE OfSession(refs.session)
  /\ temps = w.temps /\ reflocks = {} /\ files = w.files /\ guarded = w.guarded
  /\ queue = {} /\ aside = w.aside /\ captured = {}
  /\ keys = {}
  /\ kills = w.kills
  /\ noted = w.aside
  /\ robbed = {} /\ mistaken = FALSE

-----------------------------------------------------------------------------
\* Small helpers.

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
Part == IF run.part = 1 /\ aside # {} THEN 1 ELSE IF run.part # 3 /\ queue # {} THEN 2 ELSE 3
IsDraining(p)  == p = "drain" \/ (p = "repair" /\ run.part = 2)
IsRepairing(p) == p = "repair" /\ run.part = 3

There == (single \cup UNION packs) \ {Times}         \* every object that can be read
Reached == OfLedger(refs.ledger) \cup OfLedger(refs.remote) \cup OfSession(refs.session) \cup UNION {t.names : t \in temps}

\* `repair --nothing-running`: "with that option the person says that no other gitregister or Git command is at work". It holds
\* for its drain too, so that a stale lock file of Git is gone before that drain writes (packet M2-9).
HasWord(p) == p = "repair" /\ run.word
\* Whoever has the lock knows that no earlier writer that gitregister started is at work (D31), and with the person's word
\* nobody is.
IsSure(p) == w.locks \/ HasWord(p)
\* 5.1, "Leftovers": what p takes away when it finds it. With locks nearly everything goes at once. Without them "what has a
\* name of its own" goes when it is an hour old, and "what has a fixed name [...] is never removed by a writer". Three things
\* are not removed with locks either, because the `git gc` of a person can have them (D72, D76): a pack without its index, to
\* which `repair` gives one, and `gc.pid` and `gc.pid.lock`, which are Git's: "only `repair --nothing-running` removes it".
Takes(p, x) == CASE x.what = "unfinished"                 -> IsSure(p) \/ x.old
                 [] x.what = "pack"                       -> IsRepairing(p)
                 [] x.what \in {"gc.pid", "gc.pid.lock"} -> HasWord(p)
\* What stays until somebody runs `repair --nothing-running`, with locks too. (A `gc.pid` goes with the next `git gc`.)
OnlyTheWordRemoves(x) == x.what = "gc.pid.lock" \/ (x.what = "pack" /\ x.of = {})
\* "A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours (as long as Git
\* respects one)" (5.1, D80). Nobody asks here whether its process still lives, so what a killed `gc` left waits for as long.
AGcCanBeAtWork == \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ ~x.old)

\* 5.5, step 4: "The copy of the remote's ledger moves first, in a transaction of its own, and the local ledger after it" (D70).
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

\* The refs that the transaction of p names, as a change or as a check (D31: "every ref that a plan depends on").
Named(p) == CASE p = "link" -> {"ledger"}
              [] p = "sync" -> IF plan[p].remote # OfRemote THEN {"remote"} ELSE {"ledger", "remote"}
              [] OTHER      -> IF IsMerge(p, plan[p]) THEN {"ledger", "remote"} ELSE {"ledger", "session"}
Changed(p) == {ref \in Named(p) : New(p, ref) # plan[p][ref]}
\* The commits that p has to make for that. The copy of a remote's ledger needs none: the fetch brought it.
Made(p) == (IF "ledger" \in Changed(p) THEN OfLedger(New(p, "ledger")) \ OfLedger(plan[p].ledger) ELSE {})
           \cup (IF "session" \in Changed(p) THEN OfSession(New(p, "session")) ELSE {})

IsRecorded(x) == x \in refs.ledger.recs /\ (x \in WithSnapshot => x \in refs.session)

\* 4.3: "it is a superset of every remote ledger it has seen, once that merge has ended". One that was cut short is there when
\* the copy has "a record that the ledger lacks". Not when it is ahead in Git's sense: a drain can have added to the ledger
\* since.
IsMerged == IsIn(refs.remote, refs.ledger)
\* What `repair` puts in order (5.1, 5.5, 5.6; REQ-INST-006): nothing is left of a killed writer, no capture has one half only,
\* no merge was cut short, and the store's `config` has the two keys. What a program or a Git at work has is no leftover.
IsMended ==
  /\ \A x \in files \cup reflocks : x.by # Gone
  /\ \A x \in temps : x.by # Gone /\ (run.word => x.by # Newer)
  /\ refs.session = Current(refs.ledger.recs)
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
    [] p = "repair"          -> <<"put back", "read", "look">>[Part]
    [] OTHER                 -> "read"

\* Without locks the system answers "not supported" and the program goes on (D35). A drain asks for its turn only while no
\* command waits, but its last request does not look at the sign. That one comes after 10 seconds. A waiting command that
\* is not stopped has asked 200 times by then, so here it is the request beside one that is stopped.
Ask(p) ==
  /\ pc[p] = "ask" /\ Runs(p)
  /\ IF w.locks
       THEN /\ lock = Nobody
            /\ p = "drain" => sign \in {Nobody} \cup w.stopped
            /\ lock' = p
       ELSE UNCHANGED lock
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ run' = IF p = "repair" THEN [run EXCEPT !.part = Part] ELSE run
  /\ Goto(p, FirstStep(p))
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
     ELSE IF p = "repair" /\ run.part # 3
       THEN /\ run' = [run EXCEPT !.part = @ + 1]                    \* the next part takes the lock itself
            /\ Goto(p, "ask") /\ UNCHANGED <<said, mistaken>>
     ELSE /\ Goto(p, "over") /\ UNCHANGED run
          /\ IF p = "repair"
               THEN /\ said' = [said EXCEPT ![p] = IF run.bad THEN "something remains" ELSE "in order"]
                    \* Without locks it speaks only of what is older than an hour. Beside a Git of the person it speaks of
                    \* what it saw: that Git holds nothing, and can be killed after the look.
                    /\ mistaken' = (mistaken \/ (~run.bad /\ IsSure(p) /\ "person" \notin w.cast /\ ~IsMended))
               ELSE UNCHANGED <<said, mistaken>>
  /\ UNCHANGED <<job, sign, store, rest, events, others, robbed>>

CopyGoes ==
  /\ copy /\ copy' = FALSE /\ lock' = Nobody
  /\ UNCHANGED <<progs, sign, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* A write (5.1, "Drain"): read, plan, remove what killed writers left, objects, refs, state and events. The third part of
\* `repair` looks for leftovers first and plans then.

Read(p) ==
  /\ pc[p] = "read" /\ Runs(p)
  /\ LET halves == refs.session \ refs.ledger.recs                          \* the snapshots without their entry
         new == [ledger |-> refs.ledger, session |-> refs.session, remote |-> refs.remote, seen |-> NoneSeen,
                 adds |-> CASE IsDraining(p)  -> queue
                            [] IsRepairing(p) -> IF IsMerged THEN halves ELSE {}
                            [] p = "import"   -> {"i"}
                            [] p = "link"     -> {"l"}
                            [] OTHER          -> {}]
         writes == NewLedger(p, new) # new.ledger \/ NewSession(p, new) # new.session \/ NewRemote(p, new) # new.remote
     IN /\ plan' = [plan EXCEPT ![p] = new]
        /\ Goto(p, IF IsRepairing(p) THEN IF writes THEN "make" ELSE "pack" ELSE IF writes THEN "look" ELSE "state")
  /\ reader' = reader \cup {p}
  /\ UNCHANGED <<job, run, said, locks, store, rest, events, others, ghosts>>

\* 5.1, "Leftovers". The look and the removal are two steps: "the age of a file says nothing about the file that is removed a
\* moment later" (D35). The look decides and notes names, and what then goes is what has the name. What has a temporary name
\* has one of its own. `gc.pid`, `gc.pid.lock` and the lock file of a ref always have the same name. "A pack is named after its
\* content", so a later `gc` over the same objects gives its pack the same name again (tried with both Gits).
Name(x) == [what |-> x.what, of |-> x.of, by |-> IF x.what = "unfinished" THEN x.by ELSE ""]

Look(p) ==
  /\ pc[p] = "look" /\ Runs(p)
  /\ plan' = [plan EXCEPT ![p].seen = [files |-> {Name(x) : x \in {y \in files : Takes(p, y)}},
                                       locks |-> IF IsSure(p) THEN {x.ref : x \in reflocks} ELSE {}]]
  /\ Goto(p, "remove")
  /\ UNCHANGED <<job, reader, run, said, locks, store, rest, events, others, ghosts>>

Remove(p) ==
  /\ pc[p] = "remove" /\ Runs(p)
  /\ LET named   == {x \in files : Name(x) \in plan[p].seen.files}
         whole   == {x \in named : x.what = "pack" /\ x.of # {}}
         indexed == IF HasWord(p) \/ ~AGcCanBeAtWork THEN whole ELSE {}
         \* "When the index cannot be made, the pack stays and is named, and only `repair --nothing-running` removes it."
         spoilt  == {x \in named : x.what = "pack" /\ x.of = {}}
         gone    == named \ (whole \cup (IF HasWord(p) THEN {} ELSE spoilt))
         locked  == {x \in reflocks : x.ref \in plan[p].seen.locks}
         \* The temporary refs go last, each with the value that it was found with, so by the name of one attempt only.
         \* "One with any other name [...]: no writer removes it", but `repair --nothing-running` does.
         tmp     == {t \in temps : IF t.by = Newer THEN HasWord(p) ELSE IsSure(p) \/ t.old}
         taken   == {[from |-> x.by, what |-> x.what] : x \in gone}
                    \cup {[from |-> x.by, what |-> "ref lock"] : x \in locked}
                    \cup {[from |-> x.by, what |-> "temporary ref"] : x \in tmp}
     IN /\ files' = files \ (gone \cup indexed)
        /\ packs' = packs \cup {x.of : x \in indexed}
        /\ reflocks' = reflocks \ locked
        /\ temps' = temps \ tmp
        \* The one Git that can be at work without the lock is the `index-pack` of a `git fetch` that was killed alone (D51).
        /\ robbed' = robbed \cup {x \in taken : x.from \in Programs /\ job[x.from].does # "index"}
  /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\ Goto(p, IF IsRepairing(p) THEN IF guarded THEN "read" ELSE "keys" ELSE IF Made(p) = {} THEN "move" ELSE "make")
  /\ UNCHANGED <<job, reader, run, said, locks, refs, single, events, others, mistaken>>

\* "`init`, `repair` and a drain that is about to pack write them into a store that lacks them" (5.1, "Packing"): both keys in
\* one step, because "the `config` file is read, changed and replaced whole by a rename".
WriteKeys(p) ==
  /\ pc[p] = "keys" /\ Runs(p)
  /\ guarded' = TRUE
  /\ Goto(p, IF p = "repair" THEN "read" ELSE "pack")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, keys, kills, ghosts>>

\* p did not get through. Its events stay; a command says so; `repair` goes on to its answer.
Fail(p) ==
  /\ Goto(p, "free")
  /\ said' = IF p \in Commands THEN [said EXCEPT ![p] = "failed"] ELSE said
  /\ run' = IF p = "repair" THEN [run EXCEPT !.bad = TRUE] ELSE run

\* Step 1 of a write: "One `git fast-import` run creates every blob, tree and commit of the plan. Its commits go to refs
\* under `refs/register/tmp/`". Without locks a writer first looks for a lock file of Git (D35, "Added with M2-2c").
StartImport(p) ==
  /\ pc[p] = "make" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, reader, files>>
       ELSE \* An object that is there is not written again, and is not made younger (tried with both Gits, for one in a pack).
            /\ job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "import", !.found = Made(p) \cap There]]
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
\* second moves `refs/register/ledger` and deletes the temporary refs. Each ref has the old value the plan was computed from. A
\* write that has only one of the halves (`link`) has one transaction. Git takes all of the locks of a transaction before it
\* changes any ref." It waits a second for a lock file of somebody else and then fails.
IsOfSessions(p) == Changed(p) = {"session", "ledger"}        \* the next transaction of p is the first of two

StartMove(p) ==
  /\ pc[p] = "move" /\ Runs(p)
  /\ LET part    == IF IsOfSessions(p) THEN {"session"} ELSE Named(p)
         deletes == Made(p) # {} /\ ~IsOfSessions(p)              \* its temporary refs: for that Git locks packed-refs too
         needs   == part \cup (IF deletes THEN {"packed-refs"} ELSE {})
         locked  == \E x \in reflocks : x.ref \in needs
         isGone  == deletes /\ Mine(temps, p) = {}
         current == \A ref \in part : refs[ref] = plan[p][ref]
     IN \/ /\ locked \/ isGone                                    \* a temporary ref that it would delete
           /\ Fail(p)
           /\ temps' \in {Not(temps, p), Left(temps, p)}          \* it tries to delete them, once
           /\ UNCHANGED <<job, reader, reflocks>>
        \/ /\ ~locked /\ ~isGone /\ ~current
           /\ Goto(p, "read")                                     \* somebody was faster: read and plan again
           /\ temps' \in {Not(temps, p), Left(temps, p)}
           /\ UNCHANGED <<job, reader, reflocks, run, said>>
        \/ /\ ~locked /\ ~isGone /\ current
           /\ job' = [job EXCEPT ![p] = Job("move", "", Changed(p) \cap part)]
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
            /\ plan' = [plan EXCEPT ![p] = IF IsAlive(p) THEN [@ EXCEPT !.session = New(p, "session")] ELSE NoPlan]
            /\ Return(p, "move")
       ELSE /\ temps' = Not(temps, p)
            /\ plan' = [plan EXCEPT ![p] = IF IsAlive(p) THEN @ ELSE NoPlan]
            /\ Return(p, IF Made(p) = {} \/ (IsRepairing(p) /\ IsMerge(p, plan[p])) THEN "read"      \* for the second plan
                         ELSE IF IsRepairing(p) THEN "pack" ELSE "state")
  /\ reflocks' = Not(reflocks, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, run, said, copy, sign, store, files, events, others, ghosts>>

\* Step 3: "State files are replaced atomically, in this order: [...] and the events last". Here one file stands for all of
\* them; the model `drain` has each. Whoever had nothing to write to the store may still have this file to write.
WriteState(p) ==
  /\ pc[p] = "state" /\ Runs(p)
  /\ captured' = captured \cup
       (IF p = "import" \/ IsDraining(p) THEN {x \in plan[p].adds \cap WithSnapshot : IsRecorded(x)} ELSE {})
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
StartGc(p) ==
  /\ \/ p = "person" /\ pc[p] = "begin"
     \/ p # "person" /\ pc[p] = "pack" /\ Runs(p) /\ MayPack /\ (p = "repair" => HasWork)
  /\ \/ /\ \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ (x.by # Gone \/ ~x.old))
        /\ IF p = "person" THEN Goto(p, "over") /\ UNCHANGED <<run, said>> ELSE Fail(p)
        /\ UNCHANGED <<job, files>>
     \/ /\ \A x \in files : x.what # "gc.pid.lock" /\ (x.what = "gc.pid" => x.by = Gone)
        /\ job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked",
                                                   !.drops = IF p = "person" THEN ~guarded ELSE IsSure(p)]]
        /\ files' = files \cup {File("gc.pid.lock", {}, p)}
        /\ Goto(p, "packing") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

SkipGc(p) ==
  /\ pc[p] = "pack" /\ Runs(p) /\ (p = "repair" => ~HasWork \/ ~MayPack)
  /\ Goto(p, IF p = "repair" THEN "last look" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* It writes its number into the lock file and renames that to `gc.pid`. When somebody has removed the lock file, the rename
\* fails, Git does not look, and it goes on without a `gc.pid` (tried with both Gits).
GcTakesPid(p) ==
  /\ IsAt(p, "locked")
  /\ LET its == {x \in files : x.what = "gc.pid.lock"}
     IN files' = IF its = {} THEN files
                 ELSE {x \in files \ its : x.what # "gc.pid"} \cup {[x EXCEPT !.what = "gc.pid", !.old = FALSE] : x \in its}
  /\ job' = [job EXCEPT ![p].at = IF p = "person" /\ job[p].drops THEN "refs" ELSE "list"]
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

\* It lists the packs that are there: Git 2.34 also those without an index, which it will delete with the others; a newer one
\* does not see them (tried with both). Then it writes a pack of all that the refs reach and one of the rest, and their
\* indexes, all under temporary names. (Git 2.34 leaves the rest as single objects: there as well.) What the world calls
\* `unreached` is older than two weeks.
GcWrites(p) ==
  /\ IsAt(p, "list")
  /\ files' = files \cup {File("unfinished", {}, p)}
  /\ \E listed \in {packs, packs \cup {x.of : x \in {y \in files : y.what = "pack"}}} :
       LET stays == There \ (IF job[p].drops THEN w.unreached \ Reached ELSE {})
           other == stays \ Reached
       IN job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed,
                    !.new = {stays \cap Reached} \cup (IF other = {} THEN {} ELSE {other \cup {Times}})]]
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
  /\ job' = [job EXCEPT ![p].at = "deleted"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, temps, reflocks, events, others, ghosts>>

\* At last a `git gc` deletes every index that has no pack of its name beside it, also under a temporary name: so that of
\* another `gc` that has named its pack and not yet its index (tried with both Gits). The other one then fails. And it deletes
\* what is at `gc.pid`.
GcEnds(p) ==
  /\ IsAt(p, "deleted")
  /\ files' = {x \in Not(files, p) : x.what # "gc.pid" /\ ~(x.what = "unfinished" /\ x.by \in Programs /\ IsAt(x.by, "named"))}
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ Return(p, IF p = "person" THEN "over" ELSE IF p = "repair" THEN "last look" ELSE "free")
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, run, said, copy, sign, store, temps, reflocks, events, others, ghosts>>

\* Somebody removed what it had under a temporary name. It cannot give it its name, and stops there.
GcFails(p) ==
  /\ (IsAt(p, "written") \/ IsAt(p, "named")) /\ ~IsUnfinished(p)
  /\ files' = Left({x \in files : x.what # "gc.pid"}, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ IF IsAlive(p) /\ p # "person" THEN Fail(p) ELSE Return(p, "over") /\ UNCHANGED <<run, said>>
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, copy, sign, store, temps, reflocks, events, others, ghosts>>

-----------------------------------------------------------------------------
\* `sync` as far as the store sees it: it fetches the remote's ledger and merges it, with the lock from the fetch to the end
\* of the merge (5.5: "held while a fetch writes and while a merge is written, never during the first look or a push").

StartFetch(p) ==
  /\ pc[p] = "fetch" /\ Runs(p)
  /\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
  /\ files' = files \cup {File("unfinished", {}, p)}
  /\ reader' = reader \ {p}
  /\ Goto(p, "fetching")
  /\ UNCHANGED <<plan, run, said, locks, store, temps, reflocks, events, others, ghosts>>

\* "The objects go to the store and no ref is written." Of an `index-pack` that goes on alone nobody hears.
FetchEnds(p) ==
  /\ job[p].does \in {"fetch", "index"}
  /\ IF Mine(files, p) # {}
       THEN /\ single' = single \cup (OfLedger(OfRemote) \ There)
            /\ IF job[p].does = "fetch" THEN Return(p, "read") ELSE UNCHANGED pc
            /\ UNCHANGED <<run, said>>
       ELSE \* Its unfinished pack was removed: Git fails.
            /\ IF job[p].does = "fetch" /\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
            /\ UNCHANGED single
  /\ files' = Not(files, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, copy, sign, refs, packs, temps, reflocks, events, others, ghosts>>

\* "The next `sync`, `fetch` or `transcript --fetch` with that remote, or the next `repair`, ends it before anything else, each
\* time that a run starts" (4.3). A person types it, or a push starts it where `register.<remote>.auto` is true. Not while a
\* person's `repair --nothing-running` is at work. And where a lock file of a killed Git is in the way without locks, `repair`
\* comes first: a write that meets one "fails with a message that names that command" (5.1).
SyncAgain ==
  /\ "sync" \in w.cast /\ pc["sync"] \in {"over", "dead"} /\ job["sync"] = NoJob
  /\ ~IsMerged
  /\ ~(run.word /\ IsAlive("repair")) /\ (w.locks \/ reflocks = {})
  /\ said' = [said EXCEPT !["sync"] = ""]
  /\ Goto("sync", "ask")
  /\ UNCHANGED <<plan, job, reader, run, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* The hooks in the configuration (5.9, way 2): "`init` sets the command before the event, and `uninstall` removes each
\* hook's section in one step. For the same reason `init` and `uninstall` change the hooks while they hold `lock`".

SetCommand ==
  /\ pc["init"] = "set command"
  /\ keys' = keys \cup {"command"} /\ Goto("init", "set event")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, kills, ghosts>>

SetEvent ==
  /\ pc["init"] = "set event"
  /\ keys' = keys \cup {"event"} /\ Goto("init", "read back")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, kills, ghosts>>

\* "`init` reads its section back after its last write" (D76): without locks an `uninstall` can have come between its two
\* writes.
ReadBack ==
  /\ pc["init"] = "read back"
  /\ Goto("init", IF "event" \in keys /\ "command" \notin keys THEN "set again" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

SetAgain ==
  /\ pc["init"] = "set again"
  /\ keys' = keys \cup {"command"} /\ Goto("init", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, kills, ghosts>>

Unset ==
  /\ pc["uninstall"] = "unset"
  /\ keys' = {} /\ Goto("uninstall", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, kills, ghosts>>

-----------------------------------------------------------------------------
\* What can go wrong. A program is killed, or the Git that it started, or both, between any two steps.

\* The program alone. Its Git lives on, and with it the lock.
KillProgram(p) ==
  /\ IsAlive(p) /\ p # "person" /\ pc[p] # "begin"
  /\ pc[p] = "ask" => sign = p \/ (p = "repair" /\ run.part # 1)            \* before that it is as if it had never run
  /\ Goto(p, "dead")
  /\ reader' = reader \ {p}
  /\ lock' = IF lock = p /\ ~IsLent(p) /\ ~copy THEN Nobody ELSE lock
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ IF IsAtWork(p) THEN UNCHANGED <<temps, plan>>
                    ELSE temps' = Left(temps, p) /\ plan' = [plan EXCEPT ![p] = NoPlan]
  /\ UNCHANGED <<job, run, said, copy, store, reflocks, files, events, guarded, keys, ghosts>>

\* The Git alone. What it had there stays. Its program sees that it failed, if there still is one.
KillGit(p) ==
  /\ IsAtWork(p) /\ job[p].does # "index"
  /\ temps' = Left(temps, p) /\ reflocks' = Left(reflocks, p)
  \* A `git fetch` starts an `index-pack`, which has all of its input at the end, and does not have the lock.
  /\ \/ job' = [job EXCEPT ![p] = NoJob] /\ files' = Left(files, p)
     \/ job[p].does = "fetch" /\ job' = [job EXCEPT ![p] = Job("index", "", {})] /\ UNCHANGED files
  /\ IF p = "person" THEN Goto(p, "dead") /\ UNCHANGED <<run, said>>
     ELSE IF IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
  /\ plan' = [plan EXCEPT ![p] = NoPlan]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, store, events, guarded, keys, ghosts>>

Kill ==
  /\ kills > 0 /\ kills' = kills - 1
  /\ \E p \in w.cast : KillProgram(p) \/ KillGit(p)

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

\* The person runs `repair` again for as long as something is left that it can put in order, and with `--nothing-running` or
\* not. Without locks, for a strange temporary ref, for a pack that gets no index and for a `gc.pid.lock` only that helps, as
\* `repair` says itself.
\* "With that option the person says that no other gitregister or Git command is at work", and that is true.
RepairAgain ==
  LET strange == \E x \in temps : x.by = Newer
      needed  == ~w.locks \/ strange \/ \E x \in files : OnlyTheWordRemoves(x)
  IN /\ "repair" \in w.cast /\ pc["repair"] \in {"over", "dead"} /\ job["repair"] = NoJob
     /\ ~IsMended \/ aside # {} \/ strange
     /\ \E word \in {TRUE, needed} :
          /\ word => \A p \in w.cast : ~IsAlive(p) /\ ~IsAtWork(p)
          /\ run' = [part |-> 1, word |-> word, bad |-> FALSE]
     /\ said' = [said EXCEPT !["repair"] = ""]
     /\ Goto("repair", "ask")
     /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
ProgramStep(p) ==
  \/ Ask(p) \/ GiveSign(p) \/ Release(p)
  \/ Read(p) \/ Look(p) \/ Remove(p) \/ StartImport(p) \/ StartMove(p) \/ WriteState(p) \/ Settle(p)
  \/ WriteKeys(p) \/ StartGc(p) \/ SkipGc(p) \/ StartFetch(p)
  \/ p = "drain" /\ GiveIndexes
  \/ p = "repair" /\ (PutBack \/ LookLast)
  \/ p = "init" /\ (SetCommand \/ SetEvent \/ ReadBack \/ SetAgain)
  \/ p = "uninstall" /\ Unset

GitStep(p) ==
  \/ ImportWrites(p) \/ ImportEnds(p) \/ MoveRef(p) \/ MoveEnds(p) \/ FetchEnds(p)
  \/ GcTakesPid(p) \/ GcPacksRef(p) \/ GcPrunesRef(p) \/ GcWrites(p) \/ GcNamesPacks(p) \/ GcNamesIndexes(p)
  \/ GcDropsIndexes(p) \/ GcDropsPacks(p) \/ GcEnds(p) \/ GcFails(p)

IsOver == \A p \in w.cast : ~Runs(p) /\ ~IsAtWork(p)
Finished == IsOver /\ lock = Nobody /\ UNCHANGED vars

Next ==
  /\ w' = w
  /\ \/ HookStep
     \/ \E p \in w.cast : ProgramStep(p) \/ GitStep(p) \/ GiveUp(p)
     \/ CopyGoes \/ Kill \/ AnHourPasses \/ RepairAgain \/ SyncAgain \/ PersonComes
     \/ Finished

\* A program that runs goes on; a Git ends (nothing in the product makes sure of that: see the header); a child that is being
\* started gets to its exec; time passes; a person runs `repair` while something is left. Nobody has to run `sync` again.
Fairness ==
  /\ WF_vars(HookStep /\ w' = w)
  /\ \A p \in Programs : WF_vars(p \in w.cast /\ ProgramStep(p) /\ w' = w) /\ WF_vars(p \in w.cast /\ GitStep(p) /\ w' = w)
  /\ WF_vars(CopyGoes /\ w' = w) /\ WF_vars(AnHourPasses /\ w' = w)
  /\ WF_vars(RepairAgain /\ w' = w)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* The promises.

Steps == {"off", "begin", "queued", "ask", "put back", "read", "look", "remove", "keys", "make", "making", "move", "moving",
          "state", "settle", "pack", "packing", "last look", "fetch", "fetching", "set command", "set event", "read back",
          "set again", "unset", "free", "over", "dead"}

TypeOK ==
  /\ pc \in [Programs -> Steps]
  /\ \A p \in Programs : job[p].does \in {"none", "import", "move", "gc", "fetch", "index"} /\ job[p].drops \in BOOLEAN
  /\ reader \subseteq Programs
  /\ run.part \in 1..3 /\ run.word \in BOOLEAN /\ run.bad \in BOOLEAN
  /\ \A p \in Programs : said[p] \in {"", "written", "failed", "busy", "in order", "something remains"}
  /\ lock \in Programs \cup {Nobody} /\ copy \in BOOLEAN /\ sign \in Programs \cup {Nobody}
  /\ \A x \in files : x.what \in Kinds
  /\ \A x \in temps \cup files : x.by \in Programs \cup {Gone, Newer} /\ x.old \in BOOLEAN
  /\ \A x \in reflocks : x.by \in Programs \cup {Gone} /\ x.ref \in {"ledger", "session", "remote", "packed-refs"}
  /\ queue \subseteq {"e", "a"} /\ aside \subseteq {"a"} /\ captured \subseteq WithSnapshot
  /\ guarded \in BOOLEAN /\ keys \subseteq {"command", "event"} /\ kills \in 0..2

\* 1. A ref of gitregister, a temporary one too, never names what is not there, and all commits before it are there.
RefsNameWhatIsThere ==
  /\ OfLedger(refs.ledger) \subseteq There /\ OfLedger(refs.remote) \subseteq There /\ OfSession(refs.session) \subseteq There
  /\ \A t \in temps : t.names \subseteq There

\* 1. "Only gitregister moves `refs/register/ledger` in the store, and only forwards" (4.2). So no commit of it is lost, and
\* of two writers that extend the same commit one does not get through.
TheLedgerOnlyMovesForwards == [][IsIn(refs.ledger, refs'.ledger)]_vars

\* 5.5, step 4: a merge that was killed with the local ledger moved and the copy not "left records whose remote the store did
\* not know, so that a purge found no remote to go to" (D70).
TheRemoteOfARecordIsKnown == \A x \in OfRemote.recs : x \in refs.ledger.recs => x \in refs.remote.recs

\* 2. What a command reported as written is there, whatever happens to anybody afterwards.
ReportedIsThere ==
  /\ said["import"] = "written" => IsRecorded("i")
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
AStrangeRefStaysWithoutTheWord == [][{t \in temps : t.by = Newer} = {t \in temps' : t.by = Newer} \/ run.word]_vars

\* 5. A pack without its index "is never removed by a writer": it gets its index, or stays, or a `gc` that makes the same pack
\* again names it anew. An older Git that a person starts can delete it. "Only `repair --nothing-running` removes" one that
\* gets no index.
APackWithoutItsIndexStays ==
  [][\A x \in files : x.what = "pack" /\ x.by \in {Gone, "person"} =>
       \/ x.of \in packs' \/ \E y \in files' : y.what = "pack" /\ y.of = x.of
       \/ run.word \/ job'["person"] # job["person"]]_vars

\* 5. "A `gc` which was killed between its two names is healed without a person" (5.1): when a drain is about to pack and no
\* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`).
ADrainCanPack ==
  /\ pc["drain"] = "pack" /\ \A q \in w.cast \ {"drain"} : ~IsAtWork(q)
  /\ \A x \in files : ~OnlyTheWordRemoves(x)
  /\ MayPack \/ ~AGcCanBeAtWork
  => ENABLED (GiveIndexes \/ (StartGc("drain") /\ job' # job))

\* 2. Objects, then refs, then state (5.1): so a state file never says more than the store has.
TheStateSaysNoMoreThanTheStore == \A x \in captured : IsRecorded(x)

\* 5. When `repair` answers that all is in order, it is. Where a person can have a Git at work in the store, that is said of the
\* moment of the look only, and not claimed here (`Release`).
RepairSaysInOrderOnlyWhenItIs == ~mistaken

\* 5. A `repair` of a store that is in order and packed changes nothing in it and starts no Git that writes. So the second of
\* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Without locks and
\* without the person's word it can have planned to complete a half that a drain at work then completed: the old values stop
\* that write.)
IsQuietAround(p) == \A q \in w.cast \ {p} : ~IsAtWork(q)
RepairOfAnOrderedStoreWritesNothing ==
  [][(/\ pc'["repair"] # pc["repair"] /\ ~IsAtWork("repair") /\ run.part # 2 /\ aside = {}
      /\ IsMended /\ IsPacked /\ IsSure("repair") /\ IsQuietAround("repair"))
     => UNCHANGED <<store, rest, guarded, events, job>>]_vars

\* 5. "Never an entry without its snapshot, which nobody can make from an entry": the half that a crash leaves is the one that
\* can be completed from the store. When a session is captured again, its older entry is the current one until the ledger has
\* the new one, and the snapshot of that is no longer in the tree. The new one is there, which continues it and names it.
AnEntryHasItsSnapshot == (refs.ledger.recs \cap WithSnapshot) \subseteq refs.session \cup Replaced(refs.session)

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

\* 4. Under drains without an end a waiting command gets the lock. Needs no more than that it goes on asking.
AWaitingCommandGetsItsTurn == (w.endless /\ sign = "link") ~> (lock = "link" \/ pc["link"] = "dead")
\* 4. A command that is stopped while it waits does not keep the drains away.
AStoppedCommandKeepsNobodyAway == (w.endless /\ w.stopped # {} /\ pc["drain"] = "ask") ~> lock = "drain"

-----------------------------------------------------------------------------
\* The worlds.

World(cast) == [cast |-> cast, locks |-> TRUE, slept |-> FALSE, kills |-> 0, older |-> {}, aside |-> {}, temps |-> {},
                files |-> {}, packed |-> TRUE, unreached |-> {}, guarded |-> TRUE, late |-> FALSE, copies |-> FALSE,
                signs |-> FALSE, endless |-> FALSE, stopped |-> {}]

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
LongWorlds == SmallWorlds \cup {NoLocksRepair, ASyncNoLocks} \cup {[x EXCEPT !.kills = 2] : x \in {ADrain, ASync, AGc}}

=============================================================================
