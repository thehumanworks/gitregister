------------------------------- MODULE Store -------------------------------
\* The private store: how the programs of gitregister write it beside each other, what a crash of any of them leaves there,
\* and what `repair` makes of it.
\*
\* WHAT IT MODELS. ARCHITECTURE 4.1 to 4.5 (the store, its refs, the ledger as a chain of commits, the ref of a session as a set
\* of snapshots, the state files), 5.1 (hooks that queue, the three steps of a write, crashes, "The lock covers Git",
\* "Leftovers", "Packing", "The order of `repair`", the wait for the lock), 5.3, steps 6 and 8 (a session that is captured
\* again), 5.5 as far as `sync` and `transcript --fetch` write the store, 5.6 as far as the removal here is about the store (the
\* tombstone, the ref, the objects, the question to the store, who ends it where there are no locks; a pack without its index),
\* 5.9 as far as `init` and `uninstall` change hooks under the lock, 7.1 (the reader, how a ref moves). DECISIONS D22, D26, D27,
\* D29, D30, D31, D35, D39, D72, D76, D80, D89, D90, D94, D96, D101, D102, of D93 what becomes of a tree that is refused, of D70
\* that the copy of a remote's ledger moves first, and of D78 and D83 who ends a merge that was cut short. Packet M2-9 for the
\* last look of `repair` and for the keys of the store, M4-8 for a purge and for `transcript --fetch` without locks, M4-4a,
\* point 14, for a ref that is in the way, M7-5, item 67, for the last look of `init`. REQ-STORE-007, REQ-LEDGER-001,
\* REQ-CAPTURE-008, REQ-PRIV-002, REQ-INST-001, REQ-INST-004, REQ-INST-006, REQ-NFR-004. All of it as of commit b6bbdba, but for
\* steps 3 and 5 of "The order of `repair`", the `.keep` files in 5.6, and what 5.5 says of `transcript --fetch` without locks:
\* these as the report of round 7b has them. What `repair` and a removal do about a damaged object was decided after that, as it
\* is here (D96, point 7). What is done about a ref that gitregister did not make is as round 7c, part 1, proposes it for D101,
\* and not as 5.1 and D35 had it. How the store is packed, what goes before that, what a writer does about an empty file, and
\* which keys the store's `config` has, is as part 2 proposes it (D96, points 9 and 10; D102).
\*
\* The rules of D72, D76, D80, D94, D101 and D102 come from this model, and those of D89, D90 and D96 were checked with it. "Why
\* the rules are there", below, has what fails without each. What the text before them did not keep, world by world, and the
\* steps of the traces: docs/plan/reports/MODEL-store.md.
\*
\* WHERE IT MEETS THE OTHER MODELS.
\*   - `Due.tla`, beside this one, decides when the drain of a hook packs the store (D102). Here it can do so whenever it has
\*     written, so what holds here holds whatever that rule is.
\*   - `drain` decides what becomes of an event, in which rounds, what `state/tried` says, and in which order the state files
\*     are written. Here a drain is one round, an event asks for one capture, and one state file stands for all of them.
\*   - `drain/Announce.tla` has how commands without locks keep apart (D41, D85, D94), and what a purge does there to the
\*     state files and the events. Here two drains can be at work at once, that of a hook and that of a plain `repair`, and
\*     every promise holds: what D41 protects is the state of a session that both would fold. Of the announcements the store
\*     needs one: a drain ends when it sees that `repair --nothing-running` is at work (`Ask`).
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
\*   - Power cuts, full disks, damaged objects. A crash here is a program or a Git that is killed: what it had written before is
\*     there. D39 says what a power cut takes. Of damage there is what the rules about it need (5.1; D90, D96): a pack of which
\*     Git can read nothing (`Spoilt`); one that has lost its index and has what a ref needs (`LostPack`, `SomebodysPack`,
\*     `WritersPack`), also beside a full disk, so that no index can be made of any pack; that pack beside a damaged single copy
\*     of what it has (`DamagedCopy`); and, where each pack has its index, a file that has the name of a single object and is
\*     none, one that was cut, and a damaged copy in the pack, each beside a whole copy and without one (`DamagedWorlds`). Of an
\*     index that Git cannot read there is one kind of world, about a ref that is not gitregister's. All of it is there from the
\*     beginning, and nothing is damaged later. An empty file can have the name of what anybody writes next (`EmptyWorlds`).
\*     Over a damaged file that is not empty in no configuration anybody but `repair` writes (ZerosHalf; "What no rule closes").
\*     Here `repair` notices each object that a ref needs and that it cannot read. The product reads what it plans with, and of
\*     a transcript no more than the size; `verify` reads all. What `repair` says that a person should do is advice, and no step
\*     here (D96, point 8), but for what only a ref needs that is not gitregister's. There the person moves the pack, its index
\*     or the damaged file out, can put the pack back, and deletes the ref (`MovesOut`, `PutsBack`, `DeletesTheirRef`).
\*   - Bytes, hashes, two observations that are one record: the proofs of the kernel and the tests have those.
\*   - What else can happen to the store's own `config`. It is "replaced whole by a rename" (5.1), so a writer that is killed
\*     leaves it as it was. The `config.lock` of a killed `git config` is in the way of no program of gitregister; `repair
\*     --nothing-running` removes it. `init` writes the keys as well; here `repair` and the drain do.
\*   - That a `.keep` file holds a new pack of `fast-import` together until its refs are there. Without it a `gc` can pack
\*     those objects again, which is the harder case. A `fast-import` that is killed between the names of its pack and its
\*     index leaves the same file as a `gc` that is killed there.
\*   - The files `.gitregister.tmp*` of a killed program, which nobody reads and, by the text, nobody removes (M7-5, item 69).
\*   - More than one ref of a kind. The ledger here stands for each ref that `git pack-refs` packs, and the ref of the session
\*     that is purged for the store's refs of it under `refs/register/remotes/` too.
\*   - Two commands that replace `purging/<session id>` at once, which is in no model (D89). A scrub: for the store it is a
\*     writer that brings new snapshots and then does the same removal.
\*   - How a tree from outside is judged (7.2), and how `transcript --fetch` knows what it has brought: it asks for one commit
\*     by its ID, looks at the remote again in the same hold of the lock, takes the remote's ledger in when that has moved,
\*     and tries up to five times (D93, point 5; `sharing/OnDemand.tla`, which has no file system without locks). For the
\*     store each try that brings what is not kept is like a tree that is refused. Here the world says whether the checks
\*     refuse what it brings (`w.refused`).
\*   - Of what is not gitregister's and can keep an object (5.6, "What the store is asked") there are refs (`w.theirs`), which
\*     stand for the `HEAD` of the store too. A reflog that somebody made and a `.promisor` file keep an object in the same
\*     way. Such a ref is there from the beginning, and nobody moves it. It leads to one object. Where a commit is missing
\*     nobody can list what lies behind it, so `repair` says that this goes too, whatever it is. A symbolic ref that leads
\*     nowhere can be in the way as well. Git goes on beside it, and nothing is lost with it (tried), so it is like a ref that
\*     leads to nothing.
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
\* Nobody drops an object there but `repair --nothing-running` (D89, D94): that of a purge, and what `transcript --fetch` has
\* brought and the checks refuse. It can, because the person says that nobody else is at work, and because the ledger's lock
\* file, which it makes itself, then keeps everybody out for as long as its `git gc` works. What nobody can see is a `git gc`
\* whose command was killed: it is "stray" here. Its `gc.pid` is there as long as it works, and Git keeps a second one out by
\* it.
\*
\* TIME is order only. Whoever finds the lock busy can give up at any moment, or go on asking. So nothing here depends on
\* how long the product waits (10 seconds, and by D102, point 7, longer beside a `git gc`), but for one request of a drain
\* (`Ask`). And no promise fails when a drain ends its own `git gc` for a command that waits, or runs it without the lock as
\* a person does (both tried; in the second `ADrainCanPack` says nothing). "An hour passes" is a step: what a dead program
\* left gets old, and on a machine that slept (`w.slept`) also what a writer at work has. With locks only the age of a
\* `gc.pid` counts: Git asks for it, and so does the rule of D80. That of a `gc` at work does not get old here; "What no
\* rule closes" says what happens when it does. The hour, and the 12 hours of a `gc.pid`, are one step. With the hour alone
\* as a step too the promises about states and steps hold as well (tried).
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
\*     work, and renames it. When Git has refused, `repair` writes it a second time, "beside nothing" (D96, points 1 and 6).
\*     Nothing in the store changes between the two tries, and the look has to come after the last one. A `gc` can start
\*     between the look and the rename, but `git repack`, which lists the packs, began 28 ms or more after `gc.pid.lock` was
\*     made (60 runs of each Git, on a busy machine). With the look as a step of its own RefsNameWhatIsThere fails, 20 states.
\*     When that is cut short, a file with a temporary name is left, and the pack is as it was. When a person's `gc` has
\*     deleted the pack in the meantime, an index without a pack is left. Git does not look at it, and the next `gc` deletes
\*     it (tried with both Gits).
\*   - Which files with the name of a single object are none, whether a pack has their objects whole, and what the refs need,
\*     is asked in one step. The files go by their names in the next one. What Git writes in between never has the name of
\*     such a file: Git takes it for the object (last part of this header). And a `git gc` of a person takes no object away
\*     that a ref needs.
\*   - The look for a pack without its index and the start of our own `gc`. Only another `gc` can put one there in between.
\*     Beside one that is at work ours is refused, and what a killed one left there is in other packs too.
\*   - `repair` learns that no event waits and takes the lock. An event that comes in between is one that came later.
\*   - A writer without locks looks for a lock file of Git and starts its Git. `repair --nothing-running` cannot make its lock
\*     file in between: a command that is at work then contradicts the person's word, and a drain at work has announced
\*     itself, so that `repair` waits for it. (A `repair` that waits has not announced itself yet here, so more drains can
\*     come before it than in the product.)
\*   - The ref of a purged session goes: one transaction with one change.
\*   - A person deletes a ref that is not gitregister's. The command names the ID that the ref held when `repair` spoke of it,
\*     and Git refuses when it holds another one by then (tried), so what goes is what was said. What such a ref leads to
\*     `repair` reads in the step in which it says it. The product reads it after its `gc` and when it has given the lock back.
\*     With that as a step of its own, and the look for packs, indexes and damaged files still from under the lock, every
\*     promise holds as well: tried beside a purge, a person's `gc` and a pack that comes back, with two kills. That look
\*     has to be one of this very run: one that ended before it does not know, and that counts as if there were a pack.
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
\*     ref that is not gitregister's (two in `OthersBoth`), one pack that gets no index: one of each kind. One session that is
\*     purged; it is another one than that of the captures, and all that the store has of it is two objects, the commit that
\*     its ref names and what that commit needs, because a purge takes it as a whole. In some worlds an `import` records that
\*     very session (`w.same`), and in some of these it is `transcript --fetch` that brings its content (`w.fetches`), which
\*     the checks can refuse (`w.refused`). The ref that is not gitregister's leads to one object that nothing else has, or to
\*     that session.
\*   - Where `repair --nothing-running` is at work without locks, everybody else comes later (`w.later`): that is what the
\*     person's word means. A hook comes at any time. In the worlds about a ref that is not gitregister's `repair` comes at any
\*     time, as often as it likes, with that word and without it (`w.anyhow`).
\*   - One object that lies whole as a single file and damaged in a pack with a `.keep`, beside each kind of program that
\*     packs or fetches (`RottenWorlds`). One empty file with the name of what is written next, for each kind of write
\*     (`EmptyWorlds`).
\*   - A store without the keys has a world with a person in it only where the person comes after a drain that was about to
\*     pack (`w.late`): before that nothing is promised ("What no rule closes").
\* No state constraint cuts anything off: every world is finite and is searched to its end.
\*
\* THE CONFIGURATIONS. The promises over time cost TLC about twenty times as much for a state as the others, so they are
\* apart.
\*   Store.cfg             fast   the promises about states and steps, `SmallWorlds`
\*   Store.purge.cfg       fast   the same for a purge, for what `transcript --fetch` refuses, for `repair
\*                                --nothing-running` without locks, for damage, and for refs that are not gitregister's:
\*                                `SmallRemovals`
\*   Store.ends.cfg        fast   the promises over time, `SmallestOfAll`
\*   Store.full.cfg        full   as Store.cfg, `LargeWorlds`
\*   Store.purge.full.cfg  full   as Store.purge.cfg, `LargeRemovals`
\*   Store.ends.full.cfg   full   as Store.ends.cfg, `LongWorlds`
\*   Store.ends.purge.full.cfg   full   as Store.ends.cfg, `LongRemovals`
\*   Store.ends.damage.full.cfg  full   as Store.ends.cfg, `LongDamage`
\*   Due.cfg               fast   when a drain packs: Due.tla
\*
\* WHAT GIVES THE FAIRNESS.
\*   - `AHookEnds`: the system runs the hook. It needs no step of anybody else.
\*   - `TheLockComesFree`, `RepairEnds`: the programs go on, a child gets to its exec, and every Git ends. Nothing in the
\*     product gives the last: a Git that hangs keeps the lock for ever (D31 names it as the cost).
\*   - `NothingTemporaryStays`, `NoLeftoverStays`: the same, and somebody writes later or runs `repair` (the next hook starts
\*     a drain; a person). Where an object that a ref needs has no whole copy, nothing ends that but a purge, which takes the
\*     ref away. Over time such a world has the purge alone and no kill (PurgeRuined): a `gc.pid.lock` that a killed `gc`
\*     leaves needs the word of a person, and `repair` never comes to an end there. Where an age decides, time passes. For
\*     what only the word of a person removes, a `gc.pid.lock` for one, that person runs `repair --nothing-running` at last,
\*     while nothing else runs. "A command that finds nothing to write takes no lock, so it also cleans nothing": without a
\*     later write and without `repair` a leftover stays. A tree that `transcript --fetch` has refused without locks waits for
\*     the same person: the command ends with status 2 and names `repair --nothing-running`. And a ref that is in the way, or
\*     that Git cannot walk, goes when a person at last does what `repair` has said: deletes the ref (`DeletesTheirRef`, weak
\*     fairness), and before that moves the pack or the file out (`MovesOut`, strong fairness, because the same person can type
\*     `repair` again each time in its place, and that says the same again).
\*   - `TheLedgerCatchesUp`: the same; it is `repair` that ends the merge. The next `sync` or `fetch` with that remote does it
\*     too (tried without a `repair`), but nobody has to run one.
\*   - `AWaitingCommandGetsItsTurn`: the waiting command goes on asking, and the drain comes to the end of its round.
\*   - `AStoppedCommandKeepsNobodyAway`: the drain goes on asking.
\*   - `AnEventKeyIsNotLeftAlone`: `init` goes on.
\*   - `APurgeIsFinished`: with locks somebody runs the purge again, because it ended with status 2 (a person, or the next
\*     `sync` or `fetch`); without them the person runs `repair --nothing-running` at last. Where Git has refused a pack
\*     beside a damaged copy the purge says `repair`, and that comes first (D96, point 6; PurgeNeedsRepair). And a command
\*     that waits for the lock gives up after 10 seconds. Beside a `repair` that is run again for ever, because nothing whole
\*     is left, somebody has to run the purge at last while nobody has the lock. Then it ends there too, with two kills as
\*     well (tried). Where a ref that is not gitregister's has what is purged, the removal says how a person deletes that ref,
\*     and somebody has to do it (SomebodyKeeps).
\*
\* WHY THE RULES ARE THERE. Each rule taken back, and the others as they are: the promises that fail, and after each the
\* length of the trace, in states. TLC has two workers here, so that can be one to three more than the shortest. (Where
\* RefsNameWhatIsThere fails, WhatIsNeededIsNeverDeleted does too, at the same length or a little later. NoLocksBefore is
\* NoLocksImport with `Before` in the store. The rows of D101 are about `OthersAlone` and worlds like it, with locks unless a
\* row says something else: in brackets, where the ref is, and where what it leads to lies.)
\*   rule    what is done in its place                 what fails then
\*   D72 1   a pack without its index goes at once     APersonsGc: RefsNameWhatIsThere 18, OnlyLeftoversAreRemoved 16,
\*                                                     APackWithoutItsIndexStays 16, RepairOfAnOrderedStoreWritesNothing 26
\*                                                     NoLocksRepair: RefsNameWhatIsThere 15, APackWithoutItsIndexStays 5,
\*                                                     OnlyLeftoversAreRemoved 13
\*           it goes when it is an hour old            APersonsGc: RefsNameWhatIsThere 38, APackWithoutItsIndexStays 26,
\*                                                     OnlyLeftoversAreRemoved 36, RepairOfAnOrderedStoreWritesNothing 48
\*                                                     NoLocksRepair: RefsNameWhatIsThere 15, APackWithoutItsIndexStays 4,
\*                                                     OnlyLeftoversAreRemoved 13, RepairSaysInOrderOnlyWhenItIs 71
\*   D72 2   whoever has the lock removes `gc.pid`     APersonsGc: RefsNameWhatIsThere 25, OnlyLeftoversAreRemoved 7,
\*                                                     NoTwoGcAtOnce 16, APackWithoutItsIndexStays 24
\*   D72 3   a `gc` beside a writer drops what is old  APersonsGc: RefsNameWhatIsThere 14
\*                                                     NoLocksRepair: RefsNameWhatIsThere 18
\*   D72 4   the person's `gc` packs the refs          APersonsGc: TheLedgerOnlyMovesForwards 17, ReportedIsThere 20,
\*                                                     OnlyLeftoversAreRemoved 7, TheStateSaysNoMoreThanTheStore 19
\*   D72 5   one transaction for both halves           Crashes: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 26
\*                                                     SetAside: AnEntryHasItsSnapshot 10, RepairSaysInOrderOnlyWhenItIs 44
\*                                                     Sharing: AnEntryHasItsSnapshot 12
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
\*   D76 3   a drain does not write the keys           AnOldStore: RefsNameWhatIsThere 35, TheLedgerOnlyMovesForwards 36,
\*                                                     ReportedIsThere 39, OnlyLeftoversAreRemoved 27,
\*                                                     TheStateSaysNoMoreThanTheStore 38
\*   D80     an index is given beside a `gc`           RepairRevives: RefsNameWhatIsThere 20
\*                                                     DrainRevives: RefsNameWhatIsThere 34
\*   D85     a drain does not heed `repair`            WordHook: RefsNameWhatIsThere 30, TheLedgerOnlyMovesForwards 26,
\*                                                     OnlyLeftoversAreRemoved 16, TheStateSaysNoMoreThanTheStore 28,
\*                                                     AnEntryHasItsSnapshot 28, QueuedIsNeverLost 29, NoTwoGcAtOnce 34,
\*                                                     RepairSaysInOrderOnlyWhenItIs 54
\*   D89 1   a purge without locks runs its `gc`       NoLocksSame: RefsNameWhatIsThere 29, FinishedHereIsGone 29
\*   D89 2   `repair` runs its `gc` with no lock file  WordImport: RefsNameWhatIsThere 28
\*                                                     WordHook: RefsNameWhatIsThere 30
\*                                                     WordSync: RefsNameWhatIsThere 31, RepairOfAnOrderedStoreWritesNothing 74
\*   D89 3   the word takes `gc.pid`, Git is not asked UnseenAll: RefsNameWhatIsThere 19, NoTwoGcAtOnce 10,
\*                                                     RepairOfAnOrderedStoreWritesNothing 15, APackWithoutItsIndexStays 23,
\*                                                     RepairSaysInOrderOnlyWhenItIs 31
\*                                                     UnseenHere: RefsNameWhatIsThere 17, NoTwoGcAtOnce 16,
\*                                                     APackWithoutItsIndexStays 27, RepairSaysInOrderOnlyWhenItIs 37,
\*                                                     RepairOfAnOrderedStoreWritesNothing 60
\*                                                     UnseenFull: RefsNameWhatIsThere 10, OnlyLeftoversAreRemoved 8,
\*                                                     NoTwoGcAtOnce 10, RepairOfAnOrderedStoreWritesNothing 12,
\*                                                     RepairSaysInOrderOnlyWhenItIs 21
\*   D90     a pack goes on the word alone             LostPackFull: WhatIsNeededIsNeverDeleted 9
\*                                                     PurgeLost: WhatIsNeededIsNeverDeleted 8
\*   D93     with locks only what is old goes          PurgeRefused: WhatIsRefusedIsGone 18
\*           "refused" is said without a question      PersonRefused: WhatIsRefusedIsGone 15
\*   D94 1   the store's answer ends a removal         NoLocksSame: FinishedHereIsGone 19
\*                                                     NoLocksLeft: FinishedHereIsGone 14
\*                                                     NoLocksFetch: FinishedHereIsGone 19
\*   D94 2   step 1 takes announcements away at once   WordHook: RefsNameWhatIsThere 30, TheLedgerOnlyMovesForwards 26,
\*                                                     OnlyLeftoversAreRemoved 16, TheStateSaysNoMoreThanTheStore 28,
\*                                                     AnEntryHasItsSnapshot 28, QueuedIsNeverLost 29, NoTwoGcAtOnce 34,
\*                                                     RepairSaysInOrderOnlyWhenItIs 54
\*           step 2 asks only beside a `ledger.lock`   UnseenHalf: RefsNameWhatIsThere 18,
\*                                                     RepairOfAnOrderedStoreWritesNothing 14
\*                                                     UnseenFull: RefsNameWhatIsThere 9, OnlyLeftoversAreRemoved 7,
\*                                                     RepairOfAnOrderedStoreWritesNothing 11
\*                                                     NoLocksFull: RefsNameWhatIsThere 30, OnlyLeftoversAreRemoved 28
\*           there is no step 2                        UnseenAll: RefsNameWhatIsThere 17,
\*                                                     RepairOfAnOrderedStoreWritesNothing 15
\*                                                     UnseenHere: RefsNameWhatIsThere 15,
\*                                                     RepairOfAnOrderedStoreWritesNothing 79
\*                                                     WordImport: RefsNameWhatIsThere 37,
\*                                                     RepairOfAnOrderedStoreWritesNothing 77
\*           step 3 comes last                         NoLocksLeft: FinishedHereIsGone 27, RepairSaysInOrderOnlyWhenItIs 16
\*           step 4 needs no tombstone                 WordImport: AnEntryHasItsSnapshot 7
\*           step 5 does not ask what is left          SomebodyKeeps: FinishedHereIsGone 25, OneRepairIsEnough 27
\*           in step 6 the word still holds            WordImport: OnlyLeftoversAreRemoved 39
\*                                                     WordHook: OnlyLeftoversAreRemoved 41, NoTwoGcAtOnce 51
\*                                                     WordSync: OnlyLeftoversAreRemoved 40
\*   D94 4   `sync` fetches without that look          WordSync: RefsNameWhatIsThere 33
\*           `transcript --fetch` does                 WordFetch: RefsNameWhatIsThere 28
\*   D94 5   an unfinished file does not count         PurgePerson: FinishedHereIsGone 28
\*                                                     PersonRefused: WhatIsRefusedIsGone 24
\*   D94 6   step 5 goes by `here` and what is to pack NoLocksRefused: RepairSaysInOrderOnlyWhenItIs 36, WhatIsRefusedIsGone 36
\*                                                     WordFetch: RepairSaysInOrderOnlyWhenItIs 15
\*           it goes by a pack of what is unreached    WordFetch: RepairOfAnOrderedStoreWritesNothing 33
\*           it always runs its `gc`                   NoLocksRefused: RepairOfAnOrderedStoreWritesNothing 23
\*                                                     WordFetch: RepairOfAnOrderedStoreWritesNothing 27
\*   D96 1 2 D90 as it was: one try, "is it there?"    DamagedCopy: WhatIsNeededIsNeverDeleted 7, OneRepairIsEnough 8
\*   D96 2   the walk asks only whether each is there  DamagedCopyFull: WhatIsNeededIsNeverDeleted 7
\*   D96 3   only the refs of gitregister are walked   SomebodysPack: WhatIsNeededIsNeverDeleted 7
\*           the refs of killed writers go later       WritersPack: WhatIsNeededIsNeverDeleted 7
\*   D96 6   nobody has the second try                 DamagedCopy: OneRepairIsEnough 8
\*   D96 7   files that are no object stay             EmptyCopy: OneRepairIsEnough 9
\*                                                     RefusedDamaged: WhatIsRefusedIsGone 17
\*           only `repair` removes them                RefusedDamaged: WhatIsRefusedIsGone 17
\*           all go, what a ref needs too              LostBytes: TheLastTraceStays 6
\*           it asks before the packs have an index    DamagedBytes: OneRepairIsEnough 9
\*           `repair` asks when it has written         ZerosHalf: RefsNameWhatIsThere 8, OneRepairIsEnough 10
\*           `repair` skips its `gc` beside one cut    CutCopy: OneRepairIsEnough 8
\*           it answers from its look before the `gc`  CutCopy: OneRepairIsEnough 15
\*           it looks again and completes nothing      CutCopy: RepairSaysInOrderOnlyWhenItIs 15
\*           what its failed `gc` left stays           LostCopy: RepairLeavesNothingUnfinished 9
\*           `git prune-packed` in place of the rule   RottenPack: RefsNameWhatIsThere 4, OneRepairIsEnough 8
\*                                                     without locks: RefsNameWhatIsThere 4, OneRepairIsEnough 8
\*                                                     OlderGit: RefsNameWhatIsThere 20
\*           that, only when no `gc` can be at work    RottenPack: RefsNameWhatIsThere 4, OneRepairIsEnough 8
\*           a second `gc` with `--prune=never`        RefusedDamaged: WhatIsRefusedIsGone 17
\*           that, and it ends a removal               PurgeDamaged: FinishedHereIsGone 22
\*   D96 9   a `gc` of ours has no `packKeptObjects`   RottenDrain, RottenSync, RottenPurge, RottenPerson:
\*                                                     RefsNameWhatIsThere 11
\*           a drain packs with `--auto`               RottenDrain: RefsNameWhatIsThere 24
\*           a drain leaves files that are no object   DrainDamaged: ADrainCanPack 20
\*   D96 10  empty files stay when a writer cleans     EmptyImport: RefsNameWhatIsThere 8, ACommandFailsForAReason 9
\*                                                     EmptyDrain, EmptyPurge, EmptyWord: RefsNameWhatIsThere 9
\*                                                     EmptyAside: RefsNameWhatIsThere 11, OneRepairIsEnough 29
\*                                                     EmptySync: ACommandFailsForAReason 6
\*           `sync` fetches before it cleans           EmptySync: ACommandFailsForAReason 4
\*   D96 10  `config` has no `packKeptObjects`         RottenPerson: RefsNameWhatIsThere 7
\*   D102    it has no `gc.bigPackThreshold`           RottenPerson: RefsNameWhatIsThere 7
\*           it has no `gc.auto`                       RottenPerson: RefsNameWhatIsThere 7
\*           it has no `maintenance.strategy`          RottenPerson: RefsNameWhatIsThere 9, OnlyLeftoversAreRemoved 7
\*   D101 1  a ref in the way goes with the word       (session, refused): WhatOthersNamedIsNeverDeleted 10
\*                                                     (session, packed): WhatOthersNamedIsNeverDeleted 13,
\*                                                     ARefOfOthersIsLeftToThem 5
\*           a strange one goes with the word (D35)    (tmp, packed): WhatOthersNamedIsNeverDeleted 13,
\*                                                     ARefOfOthersIsLeftToThem 5, RepairOfAnOrderedStoreWritesNothing 19
\*   D101 2  one in the way is no disorder             (session, packed): RepairSaysInOrderOnlyWhenItIs 16
\*           nor one that Git cannot walk              OthersLost (tmp): RepairSaysInOrderOnlyWhenItIs 9
\*   D101 3  what goes with it is not said             (session, packed): WhatOthersNamedIsNeverDeleted 22
\*           the same of a removal that names it       SomebodyKeeps: WhatOthersNamedIsNeverDeleted 42
\*           nor that what is missing goes too         OthersMoved (session, refused): WhatOthersNamedIsNeverDeleted 24
\*           nor that what is damaged in a pack does   OthersMoved (session, ruined refused): the same promise, 24
\*           "nothing is lost" with one without an ID  NoId (session, packed): WhatOthersNamedIsNeverDeleted 22
\*   D101 4  a command beside a pack without an index  (session, refused): WhatOthersNamedIsNeverDeleted 14
\*           the same of a ref without an ID           NoId (tmp, refused): WhatOthersNamedIsNeverDeleted 14
\*           one beside an index that Git cannot read  OthersPurge (session, index): WhatOthersNamedIsNeverDeleted 29
\*           a run that did not look takes it for none OthersMoved (session, refused), no locks: the same promise, 29
\*           a command beside a damaged file           (session, cut), no locks: WhatOthersNamedIsNeverDeleted 23
\*                                                     OthersPerson (session): WhatOthersNamedIsNeverDeleted 25
\*                                                     OthersTwo (session): WhatOthersNamedIsNeverDeleted 29
\*           the pack of an older answer goes out      OthersMoved (session, refused), no locks, two kills:
\*                                                     RefsNameWhatIsThere 59
\*   D101 5  step 5 counts what these refs lead to     (tmp, packed), no locks: OneRepairIsEnough 22,
\*                                                     RepairOfAnOrderedStoreWritesNothing 23
\*   D101 6  no second purge when a pack comes back    MovedPurge: FinishedHereIsGone 25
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
\*   - D89, points 1, 2 and 4, and D94, point 4: a `git gc` decides at its beginning what it drops, and deletes it at its end.
\*     A writer that comes in between finds such an object, does not write it again, and names it. With locks nobody comes in
\*     between. Without them the ledger's lock file keeps everybody out, and what does it is that a writer looks for that file
\*     before it makes an object. That Git refuses a transaction that names the ledger while the file is there is not enough:
\*     without that look RefsNameWhatIsThere fails all the same, 28 states (WordImport), 30 states (WordHook), 33 states
\*     (WordSync), 31 states (WordLink). And with the look the names are not needed: without them every promise holds in
\*     WordImport, WordHook, WordSync and WordLink.
\*   - D89, point 3, and step 2: a `git gc` goes on when its command is killed. One that drops something runs under the lock
\*     file of a `repair`, and that file is still there: D89 went by it. One of a drain drops nothing and leaves no such file.
\*     When `repair --nothing-running` gives a pack its index beside it, that is the fault of D80 again (UnseenHalf). And a
\*     pack that this `gc` has named, and not yet its index, looks like one that gets none when the disk is full: `repair`
\*     removes it by its name while the `gc` deletes the old ones. That is the whole store (UnseenFull, NoLocksFull). So it
\*     asks for a `gc.pid`, and lets Git say whether its process lives. That nobody takes the file away is a promise of its
\*     own (`GcPidIsLeftToGit`), because no other one notices it where Git has been asked before: with the file among the
\*     leftovers of step 3, and with locks among those that go on the person's word, all others hold (tried in the worlds of
\*     the two fast configurations without the promises over time).
\*   - D94, point 1: an `import` of the purged session that has read the ledger before the tombstone and writes its objects
\*     when the store has been asked. Its transaction is refused, and nobody hears of the objects.
\*   - Step 3: what a killed `import` left has the content too, under a temporary ref, and the question to the store counts
\*     that as reached. So leftovers go first. With the order of D89 a purge can also stay open for ever: a killed Git left
\*     the lock file of the session's ref, the transaction that deletes the ref fails each time, and `repair` never gets to
\*     the step that would remove the file (APurgeIsFinished, 26 states).
\*   - D94, point 5: a person's `git gc` that is killed after the purge has looked for leftovers leaves an unfinished file. It
\*     can have all of the session, and Git shows no object of it. The next writer removes it, but the purge has said
\*     "finished" by then.
\*   - Step 6: from its lock file on others can come, so the word is no longer true. What `repair` finds after that can be a
\*     live writer's.
\*   - Step 1: a hook's drain that began a moment earlier is at work, and the person does not know of it. `repair
\*     --nothing-running` takes its announcement for that of a killed one, and what it has in the store for leftovers.
\*   - D94, point 6, and step 5: a tree that `transcript --fetch` has refused has no ref, and no file says that it is there,
\*     so the store has to be asked. A plain `repair` puts it into the pack of what nothing reaches and drops nothing. After
\*     that there is nothing to pack, and a step 5 that goes by that and by `here` does nothing: the command says that all is
\*     in order. That such a pack is there is no better sign, because it can hold what a ref reaches again (WordFetch, when
\*     the next `transcript --fetch` has brought the same tree and kept it). With the two weeks in place of `now` the command
\*     says each time that something remains, until the two weeks are over (the next table).
\*   - Step 5 and the `.keep` files: a `git fetch` that is killed can leave one beside its pack, and every `git gc` leaves
\*     that pack whole. So each removal that takes objects away removes such files first, with locks too. Without that a purge
\*     never ends, and without locks neither does what `repair --nothing-running` has to say of such a tree (the next table).
\*   - D90 alone is not enough beside such a `gc`: that the refs can be walked is true at the look, and the pack goes a moment
\*     later. With step 2 it is.
\*   - D96, points 1 to 3: Git compares each object of a pack with the copy that the store has, and refuses a good pack beside
\*     a damaged copy. D90 took that for a pack that gets no index, and its walk asked only whether each object is there: the
\*     last good copy went (DamagedCopy, found by the audit of M4-4a). When Git's first refusal counts and the walk reads,
\*     nothing is lost and the pack stays for good (the next table); so both points are needed. Every ref counts, because the
\*     store can have one that somebody else made; Git keeps what it reaches, and so does the removal here of a purge
\*     (SomebodyKeeps: `here` stays). What a killed writer left under `refs/register/tmp/` does not count, because it goes
\*     with the pack; when it counts, all promises hold too, and the pack stays for one more run.
\*   - D96, point 7: Git puts damage right by itself. A `git gc` that packs everything reads the copy that is whole, single or
\*     in a pack, and deletes the others afterwards. (Not where it goes by names: point 9, below.) Two things kept it from that.
\*     A file that is no object: Git 2.56 stops beside one, whatever it has the name of, so it has to go first. And a `repair`
\*     that leaves its `gc` out because it could not read an object. A removal needs the first as much as `repair` does: without
\*     it a refused tree stays, and a purge never ends. What `repair` could not read it could not complete either, so after its
\*     `gc` it takes that step again, and does not only look. Where an object that it cannot read has no single file that Git
\*     takes for it, it may leave its `gc` out, because Git stops there (`CannotHelp`; LostEmpty, LostBytes, LostRotten).
\*   - Not every such file goes. Where no copy is whole, the file is all that is left of what a ref needs, and it stays
\*     (LostBytes). The packs get their indexes first, because Git sees what is in a pack only through its index
\*     (DamagedBytes). And `repair` asks before it writes anything: Git does not write a blob or a tree again whose name a
\*     damaged file has, and says nothing, so the commit that `repair` makes would name that file (ZerosHalf). A removal asks
\*     later, right before its `gc`: its ref is gone by then, and no damaged file of the purged session is needed any more
\*     (PurgeRuined).
\*   - `git prune-packed` in its place, as D96 had it for a few hours, deletes the whole copy. It goes by names and does not
\*     look which copy is the damaged one, so it is wrong where that is the one in the pack (RottenPack). And it is wrong
\*     beside a person's `git gc` with the older Git, which writes what nothing reaches as single objects before it deletes
\*     the pack that has them (OlderGit). To look for a `gc` first is enough for the second and not for the first.
\*   - Nor does a second `git gc` with `--prune=never` do, after one that failed. It gets through beside such a file and takes
\*     nothing away, so a removal goes on failing. And when it counts as the `gc` of the removal, the purge has ended and the
\*     whole session is there (PurgeDamaged). So a removal has one form of its `gc`, and the question to the store ends it.
\*   - Where an object that a ref needs has no whole copy, each `gc` stops there and drops nothing, in each of its forms, so
\*     to run it costs nothing that the store has. Where that object is a blob, each one leaves an unfinished pack, which can
\*     be nearly as large as the store: `repair` removes that before it answers (LostCopy).
\*   - D96, point 9: a `git gc` goes by names where some pack stays as it is (`Forms`). It leaves out what such a pack has,
\*     and at its end it deletes every single file whose object any pack has. Where the copy in that pack is the damaged one,
\*     this was the last whole copy. So each `git gc` of gitregister has one form, in which no pack stays as it is, and the
\*     keys give that form to those of a person. (`git gc --auto` for a drain as long as `git count-objects -v` says
\*     `prune-packable: 0` holds every promise as well, tried in `SmallWorlds` and in the worlds of damage. It would be a
\*     second form to keep right. So would this one, which holds every promise too, also without a `gc.pid`: a drain packs
\*     only the single objects, and then deletes just the files that it has packed. Its time goes with what came and not with
\*     the store.)
\*   - That a drain removes the files that are no object, as a removal does, saves no object. Without it a `git gc` stops at
\*     such a file each time, and where nobody runs `repair` the store is never packed again (`Due.tla`,
\*     AStoreThatGrowsIsPacked).
\*   - D96, point 10: the size alone tells an empty file, so it costs no question to Git. Without that rule a capture that is
\*     written over one is called written, and its ref cannot be read. A `git fetch` compares what it brings with the file and
\*     ends with an error, each time again until somebody else writes.
\*   - D96, point 6: that `repair` alone has the second try costs a purge something. When its `gc` was killed between a pack
\*     and its index, beside a file that was cut, no later purge can give that pack its index, and only a `repair` in between
\*     ends it (PurgeNeedsRepair). When a removal has the second try as well, every promise holds, and it needs no `repair`
\*     (tried).
\*   - Without rule 5 of D72 AnEntryHasItsSnapshot fails already between the two refs, before any crash. What a crash there
\*     costs is that the half stays: NoLeftoverStays, 35 states (an `import` and `repair`).
\*   - Beside a hook and a drain in place of the `import`, rule 4 of D72 taken back costs an event too: QueuedIsNeverLost, 21
\*     states.
\*   - D101, point 1: with the word of a person `repair` deleted a ref that it had not made (D35), and nobody looked at what
\*     that ref led to. That was lost in two ways. Where Git has refused the pack that has it, the ref goes and the pack stays,
\*     because the refs were walked before that; the next run finds that nothing needs the pack. Where the pack has its index,
\*     or the objects are single, the `gc` of the same run drops them, or that of a removal. That no such ref goes while a
\*     refused pack stays, that none goes that leads into a pack without an index, or that the pack is remembered: each closes
\*     the first way and not the second (tried, 13 states). To let one go when a ref of gitregister leads to the same is not
\*     enough either, because that ref goes with a purge (tried in OthersKeep, 32 states). When the ref gets another name in
\*     place of being deleted, nothing is lost (tried). But that name is a format, and the ref is taken from where its owner
\*     looks for it.
\*   - D101, points 3 and 4: then it matters what `repair` says, because a person deletes what it names. Where it cannot read
\*     what the ref leads to it gives no command while something in the store can have that whole: a pack without its index or
\*     with a damaged one, a file that hides a whole copy. What is damaged in a pack counts as missing. Were it to hold the
\*     command back too, a person without a backup would have no way on, and no purge would end. And a pack can be out of the
\*     store, where a person has put it because `repair` said so. So of all that it cannot read it says that this goes too,
\*     also when such a pack comes back. What the person moves out is the pack that the newest answer names: a pack is named
\*     after its content, and by the path of an older answer that person can take the pack that a `git gc` at work is making,
\*     which nobody sees without locks.
\*   - D101, point 2: a ref that Git cannot walk has to be named wherever it is. Beside it every `gc` fails, so `repair` never
\*     gets to its last look, and a purge never ends (OthersLost, `NoId`). Before, `repair` healed some of them by deleting
\*     them.
\*   - D101, point 5: otherwise `repair --nothing-running` without locks says beside each ref of others that something remains,
\*     and runs its `gc` each time.
\*   - D101, point 6: a purge does not reach a pack that a person has moved out of the store, and when it comes back nobody
\*     knows what is in it. A second purge does all of the removal again, so the person runs it. It would not be enough that
\*     `repair` takes away what nothing reaches whenever it has given a pack its index after a purge: that `gc` is killed, and
\*     the next `repair` knows nothing of it (MovedPurge: FinishedHereIsGone, 50 states).
\* (D94 and the report of round 7 call them P1 to P8: P1 is point 1; P8, P2, P3, P7 and P4 are the steps 1, 2, 3, 4 and 6 of
\* point 2; P5 is point 4, P6 point 5.)
\*
\* EACH PROMISE BITES. One change to the model, one world (for RefsNameWhatIsThere, WhatIsNeededIsNeverDeleted,
\* AnEntryHasItsSnapshot, FinishedHereIsGone, WhatIsRefusedIsGone and NoTwoGcAtOnce see the table above). For an invariant the
\* trace is about the shortest one; for a promise over time (from `AHookEnds` on) it is some trace, and its length is that of
\* one run.
\*   the change                                                   the promise that fails               trace  world
\*   a program that is killed stays the owner of the lock         TypeOK                                   4  Crashes
\*   the copy of a remote's ledger moves with the ledger          TheRemoteOfARecordIsKnown               14  Sharing
\*   a command says "written" when the refs begin to move         ReportedIsThere                          9  Crashes
\*   the transaction does not check the old values                ReportedIsThere                         27  NoLocks
\*   the transaction does not check the old values                TheLedgerOnlyMovesForwards              25  NoLocks
\*   a command gives up also after its write                      WhoGaveUpWroteNothing                   17  Crashes
\*   a hook begins only when the lock is free                     AHookNeverWaits                          2  Crashes
\*   a drain deletes its events when the objects are there        QueuedIsNeverLost                        8  Crashes
\*   the state file is written when the objects are there         TheStateSaysNoMoreThanTheStore           7  Crashes
\*   a Git is not lent the lock                                   TheHolderIsAlone                         8  Crashes
\*   a Git is not lent the lock                                   OnlyLeftoversAreRemoved                 10  Crashes
\*   the lock is taken from whoever has it                        TheHolderIsAlone                         3  Crashes
\*   without locks, the lock file of a ref goes when it is seen   OnlyLeftoversAreRemoved                 12  NoLocksRepair
\*   the reader is not ended before `fast-import`                 NoReaderBesideItsWriter                  6  Crashes
\*   `repair` ends a merge only when the copy is strictly ahead   RepairSaysInOrderOnlyWhenItIs           44  Sharing
\*   `repair` does not say that a pack has no index               RepairSaysInOrderOnlyWhenItIs            8  Strangers
\*   `init` sets the event key first                              NoEventKeyWithoutItsCommand              3  Keys
\*   a drain gives no pack its index                              ADrainCanPack                           19  AnOldStore
\*   a strange ref goes like the temporary refs of gitregister    ARefOfOthersIsLeftToThem                 4  Strangers
\*   a pack that gets no index goes without the word              APackWithoutItsIndexStays                4  Strangers
\*   `repair` packs whether there is something to pack or not     RepairOfAnOrderedStoreWritesNothing      6  Crashes
\*   `repair` writes the keys each time                           RepairOfAnOrderedStoreWritesNothing      5  Crashes
\*   `sync` fetches before it removes what was left               ACommandFailsForAReason                  4  EmptySync
\*   a drain leaves files that are no object                      ADrainCanPack                           20  DrainDamaged
\*   nothing makes a hook go on                                   AHookEnds                                5  ADrain
\*   nothing makes a Git end                                      TheLockComesFree                        16  ADrain
\*   nothing makes a child get to its exec                        TheLockComesFree                        21  ADrain
\*   nothing makes a Git end                                      RepairEnds                              33  ADrain
\*   a writer removes only its own temporary refs                 NothingTemporaryStays                   56  ADrain
\*   nobody runs `repair` again                                   NothingTemporaryStays                   19  ADrain
\*   `repair` gives no pack its index                             NoLeftoverStays                         38  ADrain
\*   nobody runs `repair` again                                   NoLeftoverStays                         13  ADrain
\*   the person never says that nothing else is running           NoLeftoverStays                         12  AGc
\*   no time passes                                               NoLeftoverStays                         20  AGc
\*   `repair` does not write the keys                             NoLeftoverStays                         28  ASync
\*   `repair` does not end a merge that was cut short             TheLedgerCatchesUp                      38  ASync
\*   a drain does not look at the sign                            AWaitingCommandGetsItsTurn               5  Turn
\*   the last request of a drain heeds the sign too               AStoppedCommandKeepsNobodyAway           2  Stopped
\*   `init` does not read its section back                        AnEventKeyIsNotLeftAlone                 9  KeysNoLocks
\*   the person's word takes `gc.pid` like any other leftover     GcPidIsLeftToGit                        15  APersonsGc
\*   nobody runs the purge again                                  APurgeIsFinished                        14  PurgeLeft
\*   nobody says that nothing else is running                     APurgeIsFinished                        19  NoLocksPurge
\*   without locks, `repair` removes leftovers last (D89)         APurgeIsFinished                        26  NoLocksImport
\*   a removal leaves the `.keep` files where they are            APurgeIsFinished                        58  PurgeFetch
\*   a removal leaves the `.keep` files where they are            NoLeftoverStays                         37  NoLocksRefused
\*   without locks, step 5 drops only what is old                 NoLeftoverStays                         44  NoLocksRefused
\*   without locks, step 5 does not ask the store first           NoLeftoverStays                         50  NoLocksRefused
\*   a pack that Git refuses is not tried beside nothing (D96)    NoLeftoverStays                         19  DamagedCopy
\*   files that are no object stay where they are                 NoLeftoverStays                         37  EmptyCopy
\*   a removal leaves files that are no object to `repair`        APurgeIsFinished                        42  WordDamaged
\*   every file that is no object goes, whatever needs it         TheLastTraceStays                        6  LostBytes
\*   `repair` asks for such files when it has written             RefsNameWhatIsThere                      8  ZerosHalf
\*   a second `gc` with `--prune=never` in their place            APurgeIsFinished                        65  PurgeDamaged
\*   `repair` leaves its `gc` out when it could not read all      NoLeftoverStays                         19  CutCopy
\*   the same                                                     OneRepairIsEnough                        8  CutCopy
\*   `repair` answers from its look before its `gc`               OneRepairIsEnough                       15  CutCopy
\*   `repair` looks again after its `gc` and completes nothing    RepairSaysInOrderOnlyWhenItIs           15  CutCopy
\*   what a `gc` of `repair` that failed has left stays           RepairLeavesNothingUnfinished            9  LostCopy
\*   (The next ones are about a ref that is not gitregister's, with `AtLast`; the brackets as in the rows of D101.)
\*   `repair` does not name a ref that is in the way              NoLeftoverStays                         34  (session, packed)
\*   it names one with the word of a person only                  NoLeftoverStays                         26  (session, packed)
\*   it names only those that are in the way                      NoLeftoverStays                         20  NoId (tmp, packed)
\*   it names them only when it has come to its last look         NoLeftoverStays                         22  NoId (tmp, packed)
\*   nobody deletes the ref that it has named                     NoLeftoverStays                         34  (session, packed)
\*   nobody moves the pack out that it has named                  NoLeftoverStays                         22  OthersMoved
\*   the same of the index that Git cannot read                   NoLeftoverStays                         20  OthersMoved
\*   it does not name such an index of a pack that nobody needs   NoLeftoverStays                         22  (no ref)
\*   no command beside the only copy, damaged in a pack           NoLeftoverStays                         20  (tmp, ruined)
\*   the same                                                     APurgeIsFinished                        38  OthersPurge
\*   a removal does not say which ref keeps what is purged        APurgeIsFinished                        50  SomebodyKeeps
\*
\* WHAT NO RULE CLOSES. No configuration has these.
\*   - A wrong word. Whoever is at work when `repair --nothing-running` is typed without locks can lose what it writes: an
\*     `import` loses its temporary ref (OnlyLeftoversAreRemoved, 13 states) and what it has reported (ReportedIsThere, 26),
\*     and the ledger names what is gone (RefsNameWhatIsThere, 27).
\*   - A clone that has never heard of a session gets its entry and its tombstone with one merge, and by 5.6 it needs no file
\*     then. Without locks an `import` of that very session can be at work. What it has written stays, and no file says so:
\*     FinishedHereIsGone, 16 states, without a kill (NoLocksSame, with that rule in `Marks`).
\*   - Somebody kills the `git gc` alone, neither its command nor its `git repack`. The `repack` goes on (tried with both
\*     Gits), `gc.pid` names a process that has ended, and nobody sees the one that works. With locks it still has the lock.
\*     Without them it is as with a `gc` that nobody looks for (step 2).
\*   - A `repair --nothing-running` that stands still for an hour before its lock file is there: a drain takes its
\*     announcement away then, and works beside it (the row of D85). The same when a hook's drain is still at work after the
\*     10 seconds for which that command waits (the row of step 1).
\*   - A `transcript --fetch` that is killed before it has judged what it brought: nobody says that it is there (D93, "Not
\*     closed"). Without locks the next `repair --nothing-running` takes it away. With locks it goes with a `git gc` of ours
\*     after two weeks; and where the `git fetch` was killed and left its `.keep`, not before the next removal that takes
\*     objects away (M7-5, item 5). `IsMended` does not count it there.
\*   - Somebody writes an object again of which there is only a damaged file, and that is not empty. Git takes the file for the
\*     object, writes nothing and ends with 0 when it is a blob or a tree, and the ref names what nobody can read:
\*     RefsNameWhatIsThere, 8 states (an `import`). (At a commit `fast-import` ends with 128, and nothing moves.) The drain of
\*     `repair` does the same for an event that waits, because it comes before the question: 11 states. So does a plain
\*     `repair` without locks, which does not ask: 8 states (ZerosHalf without locks). Without locks it does so beside an
\*     empty file too, because there nobody but the person's word may take a file away that has a fixed name. When every writer
\*     with the lock asks Git first, the promise holds beside every file that is no object (tried); that costs 30 ms and more
\*     for each write. It does not hold beside one that was cut.
\*   - An object that nothing reaches, with a damaged file that Git still takes for the object. Until it is two weeks old a
\*     `git gc` that does not drop everything can stop at it: 2.56.1 when there is no whole copy, 2.34.8 also when there is
\*     one in a pack, which it has deleted by then. `repair` says each time that the store could not be packed:
\*     OneRepairIsEnough, 9 states (RepairAlone with `Before` cut). Nothing is lost that a ref needs, and a removal takes it
\*     away. The same with both Gits where the only copy is damaged in a pack, until that pack is two weeks old. So it is after
\*     a person has deleted the ref that led there.
\*   - A single file whose first bytes name a kind of object that there is not. Shown it, Git does not say `missing` but ends
\*     with 128, as it does at other faults too. That is no proof, so the file stays and `repair` names it. Git 2.56 stops
\*     every `gc` of `repair` beside one, and that of a removal when nothing reaches the object. Until the person has taken
\*     the file away it is as in the table where files that are no object stay.
\*   - Two damages at once. A pack has whole what a ref needs, its single file was cut, and the `gc` stops at another object
\*     that has no whole copy. Git 2.56 goes on stopping at that file, so `repair` cannot read what the store has, and the
\*     capture stays half done: 9 states, with a promise about it (CutCopy with one more object; every other promise holds).
\*     Nothing is lost by that, but what `repair` says then decides. As long as an object that it cannot read has a file of
\*     its own, that file is what a person takes away before `repair` runs again, and not the ref. With a person who does that
\*     at last, what has a whole copy can be read (tried), and what has none can be written again. For `repair` to do it alone
\*     it would have to ask the packs without the single files, and to read every transcript. Then the promise holds too
\*     (tried).
\*   - A person types `git repack -a -d` in the store. It looks at no `gc.pid`, so our own packing can run beside it, and each
\*     can delete the pack that the other relies on: RefsNameWhatIsThere, 24 states (APersonsGc). Tried: lost in 20 of 20
\*     rounds with each Git. `git pack-refs` does what rule 4 of D72 keeps `git gc` from doing, and `git gc --prune=now` what
\*     rule 3 does. 5.1 names all three as not to be typed there.
\*   - Two `gc` of which each believes that it is alone. Git takes a `gc.pid` over that is older than 12 hours, also when its
\*     process lives: RefsNameWhatIsThere, 26 states. It needs a `gc` that stands still for that long: Ctrl-Z, a machine that
\*     slept. The rule of D80 goes by the same 12 hours. A known limit (M7-5, item 88): D80 has why our own `gc` does not set
\*     the time of a `gc.pid` to now first.
\*   - A command that a person types in the store and that goes by names whatever the `config` says: `git repack -d`, `git
\*     repack --geometric`, `git prune-packed`, `git gc --keep-largest-pack`, `git maintenance run` with `--task=loose-objects`
\*     or `--task=geometric-repack`. Beside a damaged copy in a pack each deletes the whole single one (tried with both Gits).
\*     They belong to those that 5.1 names as not to be typed there.
\*   - A store that an older version made, until `init`, `repair` or a drain that is about to pack has written the keys.
\*     Without a Git of a person it keeps every promise (tried in all other small worlds). Beside a `git gc` that a person
\*     types before that it fails as without rules 3 and 4 of D72: take APersonsGc with `guarded` FALSE. No configuration has
\*     that world, so none takes the steps `GcPacksRef` and `GcPrunesRef`.
\*   - As long as a ref is in the way, nothing is written to the ref that it blocks: events wait, and commands fail. One in the
\*     way of the ledger stops every write, also that of the tombstone of a purge. And a person who deletes such a ref without
\*     reading what `repair` says of it loses what only that ref led to.
\*   - Without locks a person puts a pack back into the store beside a `gc` that nobody sees. An older Git deletes it then:
\*     APackWithoutItsIndexStays without `outside.back`, 30 states (OthersMoved). No ref leads into that pack at that time, or
\*     that `gc` would have stopped. A person who copies it back still has it.
\*   - A pack that a person has moved out of the store, as `repair` said, can have what is purged. As long as it is outside no
\*     purge reaches it and nobody says so, but for the words with which `repair` named it (D101, point 6).
\*   - `transcript --fetch` beside a ref of others that leads to something of its own. With locks it says that something
\*     remains when nothing is left of what it brought, because it asks the store as a purge does: WhatIsRefusedIsGone, 20
\*     states (`Refused` with such a ref). When it asks only for what it brought, the promise holds (tried).
\*   - With locks, a purge that fails each time beside such a ref, and a `repair` that comes only while the purge has the lock:
\*     neither ends. When `repair` gets the lock at last, both do (tried, without a kill).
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
\*   - 2.34.8 lists a pack without its index and deletes it when it packs; 2.56.1 leaves it alone. The one form that every
\*     `gc` of gitregister has now does so always (tried as that of `repair`). When it was the pack that another `gc` had just
\*     named, the store was whole: 40 of 40 rounds each. (The other `gc` was made by hand, step by step.)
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
\*   - An object lies whole as a single file, and its copy in a pack is damaged: a blob, a tree, a commit, each with both Gits.
\*     With all keys it can be read after `git gc`, also beside a `.keep` and with a `gc.bigPackThreshold` in the person's own
\*     configuration, after `git gc --auto`, `git maintenance run`, that with `--auto`, and a `git fetch` that a person types.
\*     It is lost, 3 of 3 each: without `repack.packKeptObjects=true` by a `git gc` when the pack has a `.keep`; without
\*     `gc.bigPackThreshold=0` by one of a person who has that threshold; without `gc.auto=0` by `git gc --auto`, `git
\*     maintenance run --auto` and the `gc` that Git starts after a `git fetch`; without `maintenance.strategy=gc` by `git
\*     maintenance run` of 2.56.1, which packs the refs too.
\*   - A `git fetch` into the store beside a damaged single file of what it brings ends with 128 (18 of 18). With the empty
\*     file taken away first it gets through (6 of 6).
\*   - `git index-pack` gives a pack its index back, the same bytes; beside a `gc` at work too: 37 of 40 rounds each had a
\*     pack to give one to, nothing was lost and no `gc` failed.
\*   - `git index-pack` ends with 128 for a good pack when the store has a damaged single copy of one of its objects: an empty
\*     file, bytes that are no object, a file that was cut (each for a blob, a tree and a commit). With an empty object
\*     directory in place of the store's it makes the index and leaves nothing there.
\*   - Of an object with a damaged copy and a whole one both read the whole one, wherever it is, but for a blob whose file was
\*     cut: `git cat-file` of 2.56.1 stops in the middle of that with 128. Of a blob that has only a damaged copy `git
\*     cat-file --batch` says `missing` and ends with 0, or stops in the middle with 128 (cut). `git rev-list --objects --all`
\*     names such a blob and ends with 0, and ends with 128 at a commit or a tree that it cannot read. It walks `HEAD` too.
\*   - A file is no object when Git, shown the single files alone, calls it `missing`: `git cat-file --batch-check` with the
\*     names of all single files, an object directory that has a link to each `objects/xx` and no `pack`, and no alternate.
\*     (Or in a small repository of its own with a copy of the store's `config`, whose `objects` has these links: the same
\*     answers.) So it is with an empty file, one with other bytes, and one that was cut or damaged within the first bytes,
\*     from which Git tells the kind of the object and its size. (The first two bytes alone, which have to begin a zlib
\*     stream, do not say it: they said otherwise in 559 of 1,476 cases.) Git says `missing` too of a whole file that it may
\*     not open, so the program has to have read the file itself. Where the first bytes name no kind of object it stops there,
\*     with 128: 136 of 2,160 cases with one flipped bit, most of them among the first 40 bytes.
\*   - Beside such a file, whatever it has the name of, 2.56.1 ends with 128 ("unable to add cruft objects") in every `git gc`
\*     with a time for `--prune`, and has changed nothing. With `--prune=now` it ends with 128 when nothing reaches that
\*     object: its new pack is there by then, and so is every other single object that nothing reaches. With `--prune=never`
\*     it ends with 0. 2.34.8 ends with 128 only when nothing reaches the object and it is younger than two weeks.
\*   - With such files gone and each pack with its index, both get through in one `git gc` of `repair`, and every object that
\*     had a whole copy still has one: 1,509 cases, with a blob, a tree or a commit damaged that a ref needs or that nothing
\*     reaches. Not so where an object that a ref needs has no whole copy, and in the cases that "What no rule closes" has.
\*   - The whole rule by hand, beside up to five damaged copies at once, of objects with up to three copies each, and here and
\*     there a pack without its index (300 random cases, each with both Gits, with the `gc` of `repair` and with that of a
\*     removal): no object that a ref needs lost its last whole copy, and each damaged file that was all that was left of one
\*     was still there afterwards, byte for byte (68 files in each of the four runs). 2.56.1 could not read 3 such objects
\*     afterwards, because the `gc` had stopped at another one. With their cut files gone it could.
\*   - Of an object that nothing reaches 2.34.8 can delete the last whole copy, in a pack, before it stops at a damaged single
\*     one (30 objects in 350 random cases).
\*   - `git prune-packed` deletes a whole single copy beside a damaged one in a pack (both Gits), and in the middle of a `git
\*     gc` of 2.34.8 all that nothing reaches.
\*   - Where a ref leads nowhere, or an object that it needs is gone or cannot be read, `git gc` ends with 128 in each of its
\*     forms, `--prune=now` too, and every object that was whole still is, also what only that ref had reached: a ref file
\*     that is empty, a ref of gitregister, one of somebody else or `HEAD` that names nothing, a blob that is gone, empty or
\*     cut (42 cases). For a blob each run leaves one more unfinished pack: 12 MB after three, in a store of 5.6 MB (2.56.1)
\*     and of 4.3 MB (2.34.8). `git rev-list --objects --all` ends with 128 for such a ref too. For a reflog that names what
\*     is gone both end with 0.
\*   - A `fast-import` of few objects (it makes single ones of fewer than 100) does not write a blob or a tree again whose
\*     file is damaged. It ends with 0, the transaction of the ref too, and the ref cannot be read. At a commit it ends with
\*     128 and makes no ref. `hash-object` ends with 0. When the file is gone they write it, and it can be read.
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
\*   - A `git fetch` with `fetch.unpackLimit=1` has a `.keep` file beside its new pack until it ends. When it gets SIGKILL
\*     there, the pack, its index and that file stay. `git gc --prune=now` then ends with 0 and leaves the pack; with the file
\*     gone it takes away what nothing reaches.
\*   - A `git gc --prune=now` leaves a `.tmp-<pid>-pack-*.pack` of a killed `git gc` where it is with 2.56.1, and removes it
\*     with 2.34.8. Both remove a `tmp_pack_*`. No Git reads an object from either.
\*   - Beside a ref whose name is a directory for the name of ours, or the other way round, every transaction that names ours
\*     ends with 128, also one that only checks it: beside `refs/register/ledger/x`, `refs/register/sessions/<ss>`, a ref below
\*     that of a session, `refs/register`, `refs/register/sessions` and `refs/register/tmp`. One that does not name it gets
\*     through.
\*   - `git update-ref --no-deref -d <ref> <id>` deletes such a ref, and ours can be written afterwards, in every state that was
\*     tried, at four places: what the ref names is there, is gone, is only in a pack without its index, is cut, empty or no
\*     object; it is a blob, a tree or a tag; the ref is symbolic (the one behind it stays), or in `packed-refs` alone, or in
\*     both. With another ID Git ends with 1, and the ref stays. Only a symbolic ref that leads nowhere wants the command
\*     without an ID.
\*   - Beside a ref whose commit, tree or blob is gone every `git gc` ends with 128 (18 of 18), and with that ref deleted the
\*     next one gets through. The same of `HEAD`, when `git symbolic-ref` has given it another name.
\*   - A ref file that holds no ID (empty, other bytes, 39 digits, zero bytes) stays with that command. Beside one every `git
\*     gc` ends with 128 and changes nothing. With the file taken away it gets through; when `packed-refs` has an older value of
\*     that ref, the ref is there again with it. `git for-each-ref` leaves such a ref out and warns, a temporary one of
\*     gitregister's own too.
\*   - With such a ref all that it leads to is there after two `git gc` of gitregister, in each of 48 cases (single or packed,
\*     young or old, with two weeks and with `now`, three names). With the ref gone it goes with the next one, or after two
\*     weeks.
\*   - Where the only copy of an object is damaged in a pack that has its index, every `git gc` ends with 128 as long as a ref
\*     leads to it. With the ref deleted one with `--prune=now` gets through and drops it. One that keeps what is younger than
\*     two weeks gets through when the pack is older, and ends with 128 when it is not (16 of 16).
\*   - Git finds nothing of a pack whose index is empty, cut, or damaged at its beginning. Beside one a `git gc --prune=now`
\*     ends with 0 when no ref needs what the pack has, and deletes it. Each other form ends with 128, needed or not and
\*     however old, and leaves it; `git gc --auto` ends with 0 and leaves it. `git show-index` takes an index that was cut by
\*     its last 40 bytes, or that has a wrong ID or place in it, for a good one. `git index-pack` beside nothing
\*     (`--git-dir=/dev/null`, `-o` with another place) accepts the pack of each such index, and the one that it makes names
\*     what was not found (7 of 7). It refuses each pack that is damaged itself (3 of 3).
\*   - Beside a `git gc` of gitregister at work the deletion got through in 100 of 100 rounds, the `gc` ended with 0, and
\*     nothing was gone that another ref led to. Beside a `packed-refs.lock` it ends with 1 after a second, and the ref stays.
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
\* All that the store has of the session that is purged. It is another one than that of the captures, with a ref of its own. Two
\* objects stand for all of it: the commit that the ref names, and what that commit needs.
OfOther == {[of |-> "other", set |-> x] : x \in {{"p"}, {}}}
\* A pack is the set of what it holds. One for what nothing reaches has a file with the times of its objects (`.mtimes`).
Times   == [of |-> "times", set |-> {}]
Rest(x) == Times \in x
\* One that has a `.keep` file beside it is left whole by every `git gc`. A `git fetch` has one from the end of its `index-pack`
\* to its own end (gitregister fetches with `fetch.unpackLimit=1`, 5.5), so one that is killed in between leaves it there
\* (tried with both Gits).
Keep    == [of |-> "keep", set |-> {}]
\* Damage (D96). A file can have the name of a single object and be no whole one. "nothing": Git, shown the single files alone,
\* calls that object missing, because its first bytes are damaged or no object's. "empty": the same, and there is nothing in it.
\* "cut": Git takes it for the object and cannot read it to its end. And a copy in a pack can be damaged.
Damaged(S, how) == {[of |-> x, is |-> how] : x \in S}
Bad(x) == [x EXCEPT !.of = [ledger |-> "bad ledger", session |-> "bad session", other |-> "bad other", mine |-> "bad mine"][@]]

\* A ref of the store that is not gitregister's (5.6: "an unknown name is somebody else's, not one of ours"; D101). at: where.
\*   "ledger", "session", "other"  in the way of that ref of gitregister. One of the two names is a directory for the other, so
\*                                 Git refuses every transaction that names ours, also as a check (tried with both Gits)
\*   "tmp"                         a strange one: under `refs/register/tmp/`, with a name that this version gives to none
\*   "refs"                        anywhere else, and the `HEAD` of the store
\* names: what it leads to. holds: its file holds an object ID. Where it holds none, nobody can say what it led to.
Theirs(at, names) == [at |-> at, names |-> names, holds |-> TRUE]
IsInTheWay(x) == x.at \in {"ledger", "session", "other"}

\* The files that a killed writer or Git leaves beside its temporary refs and its lock files of refs (5.1, "Leftovers").
\*   "unfinished"             what has a temporary name (`tmp_*`, `.tmp-*`, the `.keep` of a `fast-import`), one element for all
\*                            that one run has
\*   "pack"                   a pack that has its name and no index. One that holds nothing is one that gets no index: `git
\*                            index-pack` cannot read it
\*   "index"                  a whole pack beside an index that Git cannot read, so Git finds nothing of what it has
\*   "gc.pid", "gc.pid.lock"  how one `git gc` keeps a second one out
Kinds == {"unfinished", "pack", "index", "gc.pid", "gc.pid.lock"}

-----------------------------------------------------------------------------
VARIABLES
  w,          \* the world of this behaviour; it never changes
  \* Programs
  pc,         \* where each program is
  plan,       \* what it read, and what it wants to add
  job,        \* what the Git that it started is doing
  reader,     \* the programs whose reading Git is open (7.1)
  run,        \* of `repair`: its part, whether it has the person's word ("no", "yes", or "was" when its own lock file has
              \* been there and nobody has begun since), whether something is not in order, and whether it met an object that
              \* it could not read
  said,       \* what each program has told its caller
  \* The lock of the store, and the sign beside it
  lock,       \* the program that has the open file, itself or through a Git that it lent it to, or Nobody
  copy,       \* a child that is being started still has a copy of the open file, and its program has let go
  sign,       \* who has the lock on `lock.wait`, or Nobody
  \* The store
  refs,       \* ledger, session, remote: what each ref names. packed: what packed-refs has for the ledger. other: what the ref
              \* of the session that is purged reaches. theirs: the refs that are not gitregister's (`Theirs`)
  single,     \* the commits that lie there as single objects
  packs,      \* the packs that have their index. A pack is what it holds, and that is also its name
  broken,     \* the files with the name of a single object that are no whole one: see `Damaged`
  temps,      \* the temporary refs, one element for all of one attempt
  reflocks,   \* the lock files of refs (`*.lock` under refs/register, `packed-refs.lock`, `packed-refs.new`)
  files,      \* what else a writer has while it works: see `Kinds`
  guarded,    \* the store's own `config` has the keys for a Git that gitregister does not start (5.1, "Packing"; `Forms`)
  \* Beside the store
  queue, aside,   \* the events that wait, and those in `events/failed/`
  captured,       \* the snapshots of which `state/captured/` says that the store has them
  keys,           \* the keys of our hook in the configuration
  here,           \* a file `purging/<session id>` says that the removal here is not finished (5.6)
  told,           \* the refs that are not gitregister's of which a command has said how a person deletes them, and what goes
  outside,        \* named: the packs that Git refused to the last `repair`, which named them. packs: those that a person has
                  \* moved out of the store and keeps. back: those that were put back. passed: so has the reason for which Git
                  \* refused them. again: that was after a purge, and no purge has begun since
  \* What only the model knows
  kills, noted, robbed, mistaken,
  given           \* what the person knew to go with such a ref, and deleted it

vars == <<w, pc, plan, job, reader, run, said, lock, copy, sign, refs, single, packs, broken, temps, reflocks, files,
          guarded, queue, aside, captured, keys, here, told, outside, kills, noted, robbed, mistaken,
          given>>

progs  == <<pc, plan, job, reader, run, said>>
locks  == <<lock, copy, sign>>
store  == <<refs, single, packs, broken>>
rest   == <<temps, reflocks, files>>             \* what a crash can leave
events == <<queue, aside, captured, noted>>
others == <<guarded, keys, here, kills>>
words  == <<told, outside, given>>               \* between `repair` or a removal and the person
ghosts == <<robbed, mistaken, words>>

NoneSeen == [files |-> {}, locks |-> {}, none |-> {}, walks |-> FALSE]
NoPlan == [ledger |-> First, session |-> {}, remote |-> First, other |-> {}, adds |-> {}, seen |-> NoneSeen]
\* left: the refs that a transaction still has to move. found: what a `fast-import` found and does not write again. old, new:
\* the packs that a `gc` found, and those that it makes. drops: what it drops of that which nothing reaches: "nothing", what
\* is "old" (two weeks), or "all" (`--prune=now`). form: how it packs (`Forms`). worded: a `repair` with the person's word has
\* started this `gc`, and was killed. That is told apart only where the next `repair` can come without that word (`w.anyhow`).
NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing",
           form |-> "all", worded |-> FALSE]
Job(does, at, left) == [NoJob EXCEPT !.does = does, !.at = at, !.left = left]
File(what, of, p) == [what |-> what, of |-> of, by |-> p, old |-> FALSE]

Init ==
  /\ w \in Worlds
  /\ refs = LET older == w.older \cup (IF w.other = {} /\ ~w.fetches THEN {} ELSE {"p"})
                begin == IF older = {} THEN First ELSE Child(First, older)
            IN [ledger |-> begin, session |-> w.older \cup w.half, remote |-> First, packed |-> begin, other |-> w.other,
                theirs |-> w.theirs]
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
  /\ run = [part |-> IF w.alone /\ ~w.locks THEN 0 ELSE 1, word |-> IF w.alone THEN "yes" ELSE "no", bad |-> FALSE,
            unread |-> FALSE]
  /\ said = [p \in Programs |-> ""]
  /\ lock = Nobody /\ copy = FALSE
  /\ sign = IF w.stopped = {} THEN Nobody ELSE CHOOSE p \in w.stopped : TRUE
  /\ packs = LET bad  == {Bad(x) : x \in w.rotten}
                 pack == (OfLedger(refs.ledger) \ w.rotten) \cup (IF w.packed THEN OfSession(refs.session) ELSE {})
                         \cup (refs.other \ w.nowhere)
             IN ((IF w.kept THEN {pack, bad \cup {Keep}} ELSE {pack \cup bad})
                 \cup (IF w.unreached = {} THEN {} ELSE {w.unreached \cup {Times}})) \ ({x.of : x \in w.files} \cup {{}})
  /\ broken = w.broken
  \* What a ref leads to that is not gitregister's is there: as single objects, when no pack of the world has it. So is what
  \* the pack has damaged of the ledger.
  /\ single = ((IF w.packed THEN {} ELSE OfSession(refs.session)) \cup (w.rotten \cap OfLedger(refs.ledger))
                 \cup (UNION {x.names : x \in w.theirs} \ (UNION packs \cup UNION {x.of : x \in w.files})))
                \ ({x.of : x \in w.broken} \cup w.nowhere)
  /\ temps = w.temps /\ guarded = w.guarded
  \* Without locks a `git gc` of ours that drops something runs under a lock file that `repair` made (5.1).
  /\ reflocks = IF w.unseen = "all" THEN {[ref |-> "ledger", by |-> Gone]} ELSE {}
  /\ files = w.files \cup (IF w.unseen = "" THEN {} ELSE {File("gc.pid", {}, "stray")})
  /\ queue = {} /\ aside = w.aside /\ captured = {}
  /\ keys = {} /\ here = w.here
  /\ kills = w.kills
  /\ noted = w.aside
  /\ robbed = {} /\ mistaken = FALSE /\ told = {} /\ given = {}
  /\ outside = [named |-> {}, packs |-> {}, back |-> {}, passed |-> FALSE, again |-> FALSE]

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
\* Where there are no locks, `repair --nothing-running` has a part 0 before these, the steps 1 to 5 of its order: what only
\* the person's word allows, the removal here of a purge, and the `git gc` that takes objects away (D89, D94). After it, in
\* step 6, "others can be at work by now, so nothing more is done on the person's word".
Part == IF run.part = 0 THEN 0 ELSE IF run.part = 1 /\ aside # {} THEN 1 ELSE IF run.part # 3 /\ queue # {} THEN 2 ELSE 3
IsDraining(p)  == p = "drain" \/ (p = "repair" /\ run.part = 2)
IsRepairing(p) == p = "repair" /\ run.part = 3
IsAlone(p)     == p = "repair" /\ run.part = 0
IsRemoving(p)  == p = "purge" \/ IsAlone(p)
Fetches(p)     == p = "import" /\ w.fetches                     \* it is `transcript --fetch`
\* It has brought a tree that the checks refuse, and wants nothing of it any more (5.5).
HasRefused(p)  == Fetches(p) /\ w.refused /\ plan[p].adds = {}
\* A removal that takes objects away as well: a `git gc --prune=now` is part of it (5.1, 5.5, 5.6).
TakesObjects(p) == IsAlone(p) \/ (w.locks /\ (p = "purge" \/ HasRefused(p)))

\* The remote's ledger. In one world it has two commits of its own, and a `sync` that was killed has brought the older one.
OfRemote == IF w.ahead THEN Child(Child(First, {"r"}), {"q"}) ELSE Child(First, {"r"})

\* Every object of which there is a whole copy. And what a listing of the store names: it does not look whether a copy is whole.
There  == (single \cup UNION packs) \ ({Times, Keep} \cup {Bad(x) : x \in w.rotten})
Listed == There \cup {x.of : x \in broken} \cup {x \in w.rotten : Bad(x) \in UNION packs}
\* What Git reads. 2.56 ends at a single copy of a blob that is cut, also when a pack has the object whole. (It passes over
\* one that is "nothing", and 2.34 over both. Tried.)
Reads  == There \ {x.of : x \in {y \in broken : y.is = "cut"}}
Kept  == {x \in packs : Keep \in x}                    \* the packs that Git keeps whole
\* What the packs of S have, by name. A name does not say whether that copy is whole.
NamesIn(S) == UNION S \cup {x \in w.rotten : Bad(x) \in UNION S}
\* What the refs of gitregister reach, of the temporary ones those in T.
ReachedWith(T) == OfLedger(refs.ledger) \cup OfLedger(refs.remote) \cup OfSession(refs.session) \cup refs.other
                  \cup UNION {t.names : t \in T}
Reached == ReachedWith(temps)
\* What any ref of the store leads to, or its `HEAD`, whoever made it. Git drops nothing of that. It has to walk all of it
\* first: where a ref holds no ID, or an object that one needs has no whole copy, it stops.
OfTheirs == UNION {x.names : x \in {y \in refs.theirs : y.holds}}
Held     == Reached \cup OfTheirs
AllHold  == \A x \in refs.theirs : x.holds
CanBeWalked == Held \subseteq There /\ AllHold
\* A ref that is not gitregister's is a disorder when it is in the way, and when Git cannot walk it: beside such a one no
\* `git gc` gets through, so nothing is packed and no purge ends (D101).
IsDisorder(x) == IsInTheWay(x) \/ ~x.holds \/ ~(x.names \subseteq Reads)
HasUnreached == ~(Listed \subseteq Reached)     \* there is "an object that no ref of gitregister reaches" (5.6)
HasUnheld    == ~(Listed \subseteq Held)        \* there is one that no ref of the store leads to (5.1, step 5; D101)

\* `repair --nothing-running`: "with that option the person says that no other gitregister or Git command is at work". With
\* locks that holds for its drain too, so that a stale lock file of Git is gone before that drain writes (packet M2-9).
\* Without them it holds until its own lock file is there (`Part`).
HasWord(p) == p = "repair" /\ run.word = "yes"
\* Where there are no locks "a `git gc` goes on when the command that started it is killed, the person cannot see that" (D89).
\* (Not in the instant in which it has its `gc.pid.lock`; and the other Gits end at once when their program is gone.)
IsUnseen(p) == ~w.locks /\ p # "person" /\ job[p].does = "gc" /\ job[p].at # "locked"
NobodyIsSeen == \A p \in Cast : ~IsAlive(p) /\ (IsAtWork(p) => IsUnseen(p))
\* Whoever has the lock knows that no earlier writer that gitregister started is at work (D31), and with the person's word
\* nobody is.
IsSure(p) == w.locks \/ HasWord(p)
\* 5.1, "Leftovers": what p takes away when it finds it. With locks nearly everything goes at once. Without them "what has a
\* name of its own" goes when it is an hour old, and "what has a fixed name [...] is never removed by a writer". Three things
\* are not removed with locks either, because the `git gc` of a person can have them (D72, D76): a pack without its index, to
\* which `repair` and each removal that takes objects away give one, and `gc.pid` and `gc.pid.lock`, which are Git's: "only
\* `repair --nothing-running` removes it".
Takes(p, x) == CASE x.what = "unfinished"  -> IsSure(p) \/ x.old
                 [] x.what = "pack"        -> IsRepairing(p) \/ TakesObjects(p)
                 [] x.what = "gc.pid.lock" -> HasWord(p)
                 [] x.what = "index"       -> FALSE                      \* `repair` names it, for a person to move out
                 [] x.what = "gc.pid"      -> FALSE                      \* "nobody removes `gc.pid`" (D89, point 3)
\* The index "cannot be made either way" (5.1): there is nothing in the pack that Git can read, or the reason lies elsewhere, "a
\* full disk for one" (D90, `w.full`), which can have passed when a person puts a pack back (`PutsBack`). A damaged single copy
\* beside the pack is no reason: Git refuses the pack then, and "it is made once more beside nothing" (D96, point 1). "The
\* second try is `repair`'s", and "another writer leaves a pack that Git refuses" (point 6). Both tries are one step, so the
\* look for a `gc` at work is after the last one.
GetsNoIndex(x) == x.of = {} \/ (w.full /\ ~outside.passed)
GetsIndex(p, x, damage) == ~GetsNoIndex(x) /\ (p = "repair" \/ x.of \cap {y.of : y \in damage} = {})
\* D96, points 7 and 9. Git 2.56 stops its `gc` beside a file that has the name of a single object and is none ("empty",
\* "nothing"), and a write of that object leaves the file as it is. So `repair` looks for such files before it reads and writes
\* anything, and each removal that takes objects away, and each drain that packs, right before its `gc` (`AsksFiles`). They have
\* fixed names, so without locks that is for `repair --nothing-running`.
Clears(p) == ((IsRepairing(p) \/ p = "drain") /\ w.locks) \/ TakesObjects(p)
IsNothing(x) == x.is \in {"empty", "nothing"}
\* The size alone tells an empty one, without a question to Git. So "whoever holds the lock removes the empty files under
\* `objects/xx/` before it writes" (D96, point 10), with the other leftovers (`Look`, `Remove`), and before a `git fetch` too:
\* there a `sync` takes these two steps once more than for its merge, as "tidy" and "tidying".
IsEmpty(x) == x.is = "empty"
\* What stays until somebody runs `repair --nothing-running`, with locks too. (A `gc.pid` goes with the next `git gc`.)
OnlyTheWordRemoves(x) == x.what = "gc.pid.lock" \/ (x.what = "pack" /\ GetsNoIndex(x))
\* "Nobody packs while one is there that could get no index, `repair` neither (the older Git deletes such a pack when it packs,
\* and it may be one that lost its index through damage)". When somebody is about to pack, the others have their index, came a
\* moment ago, or wait for theirs because a `gc` can be at work.
MayPack == \A x \in files : x.what # "pack"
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
\* no merge was cut short, and the store's `config` has its keys. What a program or a Git at work has is no leftover. Every
\* object that its refs need can be read, and no file is left that is no object (D96, point 7). Where there are no
\* locks, `repair --nothing-running` also takes away what `transcript --fetch` has brought and no ref has (5.1, step 5). With
\* locks that command does it itself, and what is left when it is killed is no disorder that `repair` knows of (header, "What
\* no rule closes"). That is what is gitregister's own (`OursIsMended`). The store is in order when besides no ref of somebody
\* else is a disorder (`IsDisorder`): `repair` says what a person has to do about such a one (D101).
OursIsMended ==
  /\ \A x \in files \cup reflocks : x.by # Gone
  /\ \A x \in temps : x.by # Gone
  /\ refs.session = Current(refs.ledger.recs)
  /\ refs.other = {} \/ refs.ledger.recs \cap {"p", "t"} # {}
  /\ IsMerged /\ guarded
  /\ Reached \subseteq Reads /\ \A x \in broken : ~IsNothing(x)
  /\ w.locks \/ ~w.fetches \/ OfOther \cap There \subseteq refs.other
IsMended == OursIsMended /\ \A x \in refs.theirs : ~IsDisorder(x)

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
    [] p = "sync"            -> IF IsMerged THEN "tidy" ELSE "read"       \* "end it before anything else" (5.5, step 4)
    [] p = "init"            -> "set command"
    [] p = "uninstall"       -> "unset"
    [] p = "repair"          -> IF Part = 0 THEN "probe" ELSE <<"put back", "read", "look">>[Part]
    [] p = "purge"           -> "mark"
    [] OTHER                 -> "read"

\* Without locks the system answers "not supported" and the program goes on (D35). A drain asks for its turn only while no
\* command waits, but its last request does not look at the sign. That one comes after 10 seconds, so that a command that is
\* stopped keeps nobody away. Here it is only the request beside such a command. It can come beside one that is well, too:
\* one that began to wait later, or that waits longer because a `git gc` is at work (D102, point 7). Then that command waits
\* for one more round, and the drain gives way after it. With that no promise about states or steps fails, and
\* AWaitingCommandGetsItsTurn needs that some request of the command finds the lock free (tried). Where there are no locks a
\* drain "ends without touching anything" when it sees the announcement of `repair` (`Announce.tla` has that, and the hour
\* after which it does not hold any more). And `repair --nothing-running` waits "until those are gone that it saw at its
\* first look, and only then takes away what is left of these: a hook's drain that began a moment before is at work, and the
\* person does not know of it" (5.1, step 1). (Here the wait ends when that drain does; in the product after 10 seconds at
\* the latest: header, "What no rule closes".)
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

\* gitregister deletes no ref that it did not make (D101). It says how a person deletes one, and what goes with it: all that the
\* ref leads to, also what `repair` cannot read now, and also when a pack that has that is put back. Of a ref that holds no ID
\* it says that nobody knows what it led to, and that all goes that no other ref leads to. This does not cover what something
\* in the store can have whole while Git does not show it: a pack that has no index or one that Git cannot read, and a damaged
\* file.
InAPackUnread  == UNION {y.of : y \in {z \in files : z.what \in {"pack", "index"}}} \ Reads
InADamagedFile == {y.of : y \in broken} \ Reads
Said(x) == [ref |-> x, goes |-> x.names \ (InAPackUnread \cup IF x.holds THEN InADamagedFile ELSE {})]
\* So it gives the command when it can read all that the ref leads to. When it cannot, or when the ref holds no ID, such a
\* pack and such a file come first. `repair` names the pack, its index or the file then, and says what to do about it (as D96,
\* points 7.8 and 8, for the refs of gitregister; `MovesOut`). With the ref gone nothing would need that pack any more, and
\* Git may read the object when the file is gone. What is damaged in a pack counts as what is missing: nobody but a person who
\* has a backup of that pack can put it right, and until then every `gc` stops at it. Which of the two is damaged, the pack or
\* its index, `git index-pack` says. Beside nothing it accepts the pack of a damaged index, and refuses a damaged one (tried).
MayBeNamed(x) == \/ x.holds /\ x.names \subseteq Reads
                 \/ /\ \A y \in files : y.what \notin {"pack", "index"}
                    /\ x.holds => x.names \cap InADamagedFile = {}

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
  \* `repair` names each ref that is a disorder and not its own, with the person's word and without it, and whatever ended it:
  \* beside one that Git cannot walk its `gc` always fails.
  /\ told' = IF p = "repair" /\ pc'[p] = "over"
               THEN told \cup {Said(x) : x \in {y \in refs.theirs : IsDisorder(y) /\ MayBeNamed(y)}} ELSE told
  /\ UNCHANGED <<job, sign, store, temps, files, events, others, robbed, outside, given>>

CopyGoes ==
  /\ copy /\ copy' = FALSE /\ lock' = Nobody
  /\ UNCHANGED <<progs, sign, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* A write (5.1, "Drain"): read, plan, remove what killed writers left, objects, refs, state and events. The third part of
\* `repair` looks for leftovers first and plans then. It makes a missing entry from the manifest of the snapshot, so it
\* completes only what it can read.

Read(p) ==
  /\ pc[p] = "read" /\ Runs(p)
  /\ LET halves == (IF OfSession(refs.session) \subseteq Reads THEN refs.session \ refs.ledger.recs ELSE {})     \* no entry yet
                   \cup (IF refs.other # {} /\ refs.other \subseteq Reads /\ refs.ledger.recs \cap {"p", "t"} = {} THEN {"p"}
                         ELSE {})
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
  /\ run' = IF IsRepairing(p) THEN [run EXCEPT !.unread = ~(Reached \subseteq Reads)] ELSE run
  /\ UNCHANGED <<job, said, locks, store, rest, events, others, ghosts>>

\* 5.1, "Leftovers". The look and the removal are two steps: "the age of a file says nothing about the file that is removed a
\* moment later" (D35). The look decides and notes names, and what then goes is what has the name. What has a temporary name
\* has one of its own. `gc.pid`, `gc.pid.lock` and the lock file of a ref always have the same name. "A pack is named after
\* its content", so a later `gc` over the same objects gives its pack the same name again (tried with both Gits). walks:
\* "every ref of the store, those of gitregister and any other, and its `HEAD` can be walked without" the packs that have no
\* index, "and every object of that walk can be read to its end" (5.1; D90, D96). "What a killed writer left under
\* `refs/register/tmp/` goes first" (D96, point 3), so that does not count.
Name(x) == [what |-> x.what, of |-> x.of, by |-> IF x.what = "unfinished" THEN x.by ELSE ""]

Look(p) ==
  /\ pc[p] \in {"look", "tidy"} /\ Runs(p)
  /\ plan' = [plan EXCEPT ![p].seen = [files |-> {Name(x) : x \in {y \in files : Takes(p, y)}},
                                       locks |-> IF IsSure(p) THEN {x.ref : x \in reflocks} ELSE {},
                                       none |-> IF IsSure(p) THEN {x.of : x \in {y \in broken : IsEmpty(y)}} ELSE {},
                                       walks |-> ReachedWith({}) \cup OfTheirs \subseteq Reads /\ AllHold]]
  /\ Goto(p, IF pc[p] = "tidy" THEN "tidying" ELSE "remove")
  /\ UNCHANGED <<job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* Where p goes on when all that is gone.
Cleaned(p) == IF IsRepairing(p) THEN IF guarded THEN "read" ELSE "keys" ELSE IF IsRemoving(p) THEN "read"
              ELSE IF HasRefused(p) THEN "pack" ELSE IF Made(p) = {} THEN "move" ELSE "make"
HasNothing == \E x \in broken : IsNothing(x)

Remove(p) ==
  /\ pc[p] \in {"remove", "tidying"} /\ Runs(p)
  \* The empty files of the look go first, and by their names, too.
  /\ broken' = {x \in broken : x.of \notin plan[p].seen.none} /\ single' = single \ plan[p].seen.none
  /\ LET named   == {x \in files : Name(x) \in plan[p].seen.files}
         whole   == {x \in named : x.what = "pack" /\ GetsIndex(p, x, broken')}
         indexed == IF HasWord(p) \/ ~AGcCanBeAtWork THEN whole ELSE {}
         \* "When the index cannot be made either way, the pack stays and is named, and only `repair --nothing-running` removes
         \* it, and only when every ref" can be walked without it. It goes by its name, whether it has an index by now or not.
         spoilt  == {x \in named : x.what = "pack"} \ whole
         thrown  == {x.of : x \in {y \in plan[p].seen.files : y.what = "pack" /\ GetsNoIndex(y)}}
         isGiven == HasWord(p) /\ plan[p].seen.walks
         \* A removal that takes objects away removes the `.keep` files first. Nobody who needs one is at work then.
         left    == (packs \cup {x.of : x \in indexed}) \ (IF isGiven THEN thrown ELSE {})
         gone    == named \ (whole \cup (IF isGiven THEN {} ELSE spoilt))
         locked  == {x \in reflocks : x.ref \in plan[p].seen.locks}
         \* The temporary refs go last, each with the value that it was found with, so by the name of one attempt only. One
         \* with any other name is somebody else's and stays, whatever the person says (`refs.theirs`; D101).
         tmp     == {t \in temps : IsSure(p) \/ t.old}
         taken   == {[from |-> x.by, what |-> x.what] : x \in gone}
                    \cup {[from |-> x.by, what |-> "ref lock"] : x \in locked}
                    \cup {[from |-> x.by, what |-> "temporary ref"] : x \in tmp}
     IN /\ files' = files \ (gone \cup indexed)
        /\ packs' = IF TakesObjects(p) THEN {x \ {Keep} : x \in left} ELSE left
        /\ reflocks' = reflocks \ locked
        /\ temps' = temps \ tmp
        \* The one Git that can be at work without the lock is the `index-pack` of a `git fetch` that was killed alone (D51).
        /\ robbed' = robbed \cup {x \in taken : x.from \in Programs /\ job[x.from].does # "index"}
        \* `repair` names the packs that Git has just refused to it and that stay, by their paths.
        /\ outside' = IF p = "repair" /\ w.moves /\ ~isGiven /\ (HasWord(p) \/ ~AGcCanBeAtWork)
                        THEN [outside EXCEPT !.named = {x.of : x \in spoilt}] ELSE outside
  /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\ Goto(p, IF pc[p] = "tidying" THEN "fetch"
             ELSE IF IsRepairing(p) /\ Clears(p) /\ (\E x \in broken' : IsNothing(x)) THEN "files" ELSE Cleaned(p))
  /\ UNCHANGED <<job, reader, run, said, locks, refs, events, others, mistaken, told, given>>

\* The files that have the name of a single object and are none (D96, point 7). Git says which they are: shown the
\* single files alone, it calls them missing. Such a file goes when there is nothing in it, when the store by itself has its
\* object whole in a pack, or when no ref needs that object. Any other stays: it is all that there is of what a ref needs, and
\* to take it away is for a person, as with a pack that a ref needs (D90). The packs have their indexes by now, and the refs
\* that a removal deletes are gone. Git says what the refs need, but not always where a part of that has no whole copy
\* (`answers`). The question and the removal are two steps, as with leftovers.
MustAsk(p) == pc[p] = "files" \/ (pc[p] = "pack" /\ ~IsRepairing(p) /\ Clears(p) /\ MayPack /\ HasNothing)
AsksFiles(p) ==
  /\ MustAsk(p) /\ Runs(p)
  /\ \E answers \in IF CanBeWalked THEN {TRUE} ELSE BOOLEAN :
       LET Goes(x) == IsNothing(x) /\ (IsEmpty(x) \/ x.of \in There \/ (answers /\ x.of \notin Held))
       IN plan' = [plan EXCEPT ![p].seen.none = {x.of : x \in {y \in broken : Goes(y)}}]
  /\ Goto(p, "clear")
  /\ UNCHANGED <<job, reader, run, said, locks, store, rest, events, others, ghosts>>

ClearsFiles(p) ==
  /\ pc[p] = "clear" /\ Runs(p)
  /\ LET names == plan[p].seen.none
     IN broken' = {x \in broken : x.of \notin names} /\ single' = single \ names
  /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\ Goto(p, IF IsRepairing(p) THEN Cleaned(p) ELSE "pack now")
  /\ UNCHANGED <<job, reader, run, said, locks, refs, packs, rest, events, others, ghosts>>

\* "`init`, `repair` and a drain that is about to pack write them into a store that lacks them" (5.1, "Packing"): all keys in
\* one step, because "the `config` file is read, changed and replaced whole by a rename". (A drain has written its note before
\* that. The note is in `Due.tla`: nothing in the store goes by it.)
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

\* Step 1 of a write: "One `git fast-import` run creates every blob, tree and commit of the plan. Its commits go to refs under
\* `refs/register/tmp/`". Without locks a writer first looks for a lock file of Git (D35, "Added with M2-2c"). `transcript
\* --fetch` goes the same way (`Fetches`): it "asks the ledger for the purge tombstone again in the hold of the lock in which
\* that one commit is fetched into the store", "and before anything of it is written there" (5.5). Its Git is a `git fetch`
\* (`FetchEnds`), what that brings is under no ref, and the last step moves the one ref. (In between it asks the remote again,
\* D93, point 5, which is no step of the store.) Without locks it looks for a lock file of Git before the fetch, too (D94,
\* points 4 and 6). A purge can run whole there between the question and the fetch. Then Git refuses the transaction of that
\* ref, because the ledger has moved, and what was brought stays until `repair --nothing-running`: the file of that purge
\* still has `here`.
StartImport(p) ==
  /\ pc[p] = "make" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, reader, files>>
       ELSE \* An object that is there is not written again, and is not made younger (tried with both Gits, for one in a pack).
            \* Nor is one whose name a damaged file has. When that is a blob or a tree of the commit, Git says nothing, and
            \* the ref will name what cannot be read. At the commit itself it fails (tried with both Gits).
            /\ job' = [job EXCEPT ![p] = IF Fetches(p) THEN Job("fetch", "", {})
                                         ELSE [NoJob EXCEPT !.does = "import", !.found = Made(p) \cap Listed]]
            /\ files' = files \cup {File("unfinished", Made(p) \cap OfOther, p)}
            /\ reader' = reader \ {p}                    \* 7.1: "It ends that reader before it starts any program that writes"
            /\ Goto(p, "making") /\ UNCHANGED <<run, said>>
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* The objects are there, and nothing names them yet.
ImportWrites(p) ==
  /\ job[p].does = "import" /\ job[p].at = "" /\ Mine(files, p) # {}
  /\ single' = single \cup (Made(p) \ (job[p].found \cup Listed))
  /\ job' = [job EXCEPT ![p].at = "written"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, broken, rest, events, others, ghosts>>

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
\* look at what the commit needs (tried with both Gits). Beside a ref that is in the way of one that it names it fails as well,
\* also when that one is only checked (tried with both). The next transaction of p is the first of two.
IsOfSessions(p) == Changed(p) \in {{"session", "ledger"}, {"other", "ledger"}}
Tip(p, ref) == CASE ref \in {"ledger", "remote"} -> {[of |-> "ledger", set |-> New(p, ref).recs]}
                 [] ref = "session"              -> OfSession(New(p, ref))
                 [] ref = "other"                -> {x \in New(p, ref) : x.set # {}}

StartMove(p) ==
  /\ pc[p] = "move" /\ Runs(p)
  /\ LET moves   == IF IsOfSessions(p) THEN Changed(p) \ {"ledger"} ELSE Changed(p)
         part    == (IF IsOfSessions(p) THEN moves ELSE Named(p)) \cup {"ledger"}
         deletes == Made(p) # {} /\ ~IsOfSessions(p) /\ ~Fetches(p)     \* temporary refs: for that Git locks packed-refs too
         needs   == part \cup (IF deletes THEN {"packed-refs"} ELSE {})
         locked  == (\E x \in reflocks : x.ref \in needs) \/ (\E x \in refs.theirs : x.at \in part)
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
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, broken, temps, files, events, others, ghosts>>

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
\* started packs then, when the store is due, and writes the keys before that; "a drain that a command runs before it reads does
\* not". Nor does one that gives way: "after a round it gives `lock` back, does not pack". When the store is due is the subject
\* of `Due.tla`. Here it can be at any time.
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
\* It sees names, and not who has them. When it met an object that it could not read, and can read it after its `gc`, it takes
\* the step for the captures once more, before it says anything (D96, point 7). Without locks it speaks only of
\* what is an hour old. Of the refs that are not its own it looks for those that are a disorder (`IsDisorder`). It mentions a
\* strange one that is none, and advises nothing.
LookLast ==
  /\ pc["repair"] = "last look" /\ Runs("repair")
  /\ LET finds == \/ \E x \in files : IsSure("repair") \/ x.old
                  \/ reflocks # {}
                  \/ \E x \in temps : IsSure("repair") \/ x.old
                  \/ \E x \in refs.theirs : IsDisorder(x)
                  \/ ~IsMerged
                  \/ ~(Reached \subseteq Reads) \/ (IsSure("repair") /\ \E x \in broken : IsNothing(x))
     IN IF run.unread /\ Reached \subseteq Reads THEN Goto("repair", "read") /\ UNCHANGED run
        ELSE Goto("repair", "free") /\ run' = [run EXCEPT !.bad = @ \/ finds]
  /\ UNCHANGED <<plan, job, reader, said, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* Packing (D30, D102), one step for each thing that `git gc` does to the files of the store. The drain does it when enough has
\* come (`Due.tla`), so it may do it or not. `repair` does it when there is something to pack. Both have the lock. A `git gc`
\* that a person runs in the store has none.

\* There is something to pack (crates/host/src/store_io/pack.rs). "`repair` runs its `gc` also when a `gc.pid` is all that is
\* there."
IsPacked == /\ single = {} /\ broken = {}
            /\ Cardinality({x \in packs \ Kept : ~Rest(x)}) <= 1 /\ Cardinality({x \in packs \ Kept : Rest(x)}) <= 1
HasWork  == ~IsPacked \/ \E x \in files : x.what = "gc.pid"
\* "A drain that is about to pack gives it its index first in the same way, so that a `gc` which was killed between its two
\* names is healed without a person" (5.1, D76). `repair` has done it when it removed leftovers.
GiveIndexes ==
  /\ pc["drain"] = "pack" /\ Runs("drain") /\ ~AGcCanBeAtWork
  /\ LET found == {x \in files : x.what = "pack" /\ GetsIndex("drain", x, broken)}
     IN /\ found # {}
        /\ packs' = packs \cup {x.of : x \in found}
        /\ files' = files \ found
  /\ reader' = reader \ {"drain"}                    \* 7.1: `git index-pack` writes
  /\ UNCHANGED <<pc, plan, job, run, said, locks, refs, single, broken, temps, reflocks, events, others, ghosts>>

\* In one world a person comes only when a drain is about to pack, so when it has written the keys (`AnOldStore`).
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
\* it drops what nothing has reached for two weeks, and "on a file system without locks it prunes nothing, but for the one
\* that `repair --nothing-running` runs under `refs/register/ledger.lock`": that one drops all that nothing reaches. A
\* person's one reads the store's `config`: without the keys it drops such objects and packs the refs. (Our own packs the
\* refs too, which is no step here. With the lock nobody else moves a ref, and without locks nobody removes a lock file of
\* Git, so Git's own rules hold: header, last part.)
Drops(p) == CASE p = "person"               -> IF guarded THEN "nothing" ELSE "old"
              [] pc[p] = "probe"            -> "nothing"
              [] TakesObjects(p)            -> "all"                                 \* `--prune=now`
              [] IsSure(p)                  -> "old"
              [] OTHER                      -> "nothing"

\* How it packs. "all": what the refs reach goes into one new pack, and of each object Git reads the copy that is whole, single
\* or in a pack. In every other form it goes by names: some packs stay as they are, and what they have is left out, without a
\* look whether that copy is whole (all tried with both Gits).
\*   "usual"      `git gc` as it comes: the packs that have a `.keep` stay
\*   "big"        the same, and so does each pack over the `gc.bigPackThreshold` of a person's own configuration
\*   "auto"       `git gc --auto` when there are too many single objects: every pack stays. Git starts one by itself after a
\*                `git fetch` that a person types
\*   "geometric"  `git maintenance run` of a newer Git: any pack can stay. It packs the refs too, whatever `gc.packRefs` says
\* At its end each of them deletes every single object that any pack has, by name again (`GcDropsIndexes`). Where the copy in
\* the pack is the damaged one, that was the last whole copy. So "each `git gc` of gitregister has `repack.packKeptObjects=true`
\* on its command line", and a drain packs everything too (D96, point 9). A person's one reads the store's `config`, which has a
\* key against each of these forms (D96, point 10; D102). With all of them every one is "all", or does nothing.
PackingKeys == {"repack.packKeptObjects=true", "gc.bigPackThreshold=0", "gc.auto=0", "maintenance.strategy=gc"}
Has(key) == guarded /\ key \in PackingKeys
Forms(p) ==
  IF p # "person" THEN {"all"}
  ELSE {IF Has("repack.packKeptObjects=true") THEN "all" ELSE "usual"}
       \cup (IF Has("gc.bigPackThreshold=0") THEN {} ELSE {"big"}) \cup (IF Has("gc.auto=0") THEN {} ELSE {"auto"})
       \cup (IF Has("maintenance.strategy=gc") THEN {} ELSE {"geometric"})
\* The packs that can stay as they are, and what it does not pack because one of these has it.
MayStay(form) == CASE form = "auto"      -> {packs}
                   [] form = "big"       -> {Kept \cup {x \in packs : ~Rest(x)}}
                   [] form = "geometric" -> {Kept \cup x : x \in SUBSET packs}
                   [] OTHER              -> {Kept}
LeftOut(form, stay) == IF form = "all" THEN {} ELSE NamesIn(stay)

\* The store has a `gc.pid` that Git still respects.
MustProbe == /\ \E x \in files : x.what = "gc.pid" /\ ~x.old
             /\ \A x \in files : x.what # "gc.pid.lock"

StartGc(p) ==
  /\ \/ p = "person" /\ pc[p] = "begin"
     \/ /\ p # "person" /\ pc[p] \in {"pack", "pack now"} /\ ~MustAsk(p) /\ Runs(p)
        /\ MayPack /\ (IsRepairing(p) => HasWork)
     \/ pc[p] = "probe" /\ Runs(p) /\ MustProbe                                                      \* `Probes`
  /\ \/ /\ \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ (x.by # Gone \/ ~x.old))
        /\ IF p = "person" THEN Goto(p, "over") /\ UNCHANGED <<run, said>> ELSE Fail(p)
        /\ UNCHANGED <<job, files>>
     \/ /\ \A x \in files : x.what # "gc.pid.lock" /\ (x.what = "gc.pid" => x.by = Gone)
        /\ \E form \in Forms(p) :
             job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p), !.form = form]]
        /\ files' = files \cup {File("gc.pid.lock", {}, p)}
        /\ Goto(p, "packing") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* `repair` can leave its `gc` out when an object of its refs cannot be read and has no single file that Git takes for it: there
\* is no whole copy, and Git would stop at it. But not when there is such a file: Git reads the copy that is whole, wherever it
\* is, and takes the other away (D96, point 7).
CannotHelp == ~AllHold \/ \E x \in Held \ Reads : x \notin {y.of : y \in {z \in broken : ~IsNothing(z)}}
SkipGc(p) ==
  /\ pc[p] \in {"pack", "pack now"} /\ ~MustAsk(p) /\ Runs(p)
  /\ (IsRepairing(p) => ~HasWork \/ ~MayPack \/ CannotHelp) /\ (TakesObjects(p) => ~MayPack)
  /\ IF IsAlone(p) THEN Fail(p)
     ELSE Goto(p, IF p = "repair" THEN "last look" ELSE IF p = "drain" THEN "free" ELSE "ask store") /\ UNCHANGED <<run, said>>
  /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, ghosts>>

\* It writes its number into the lock file and renames that to `gc.pid`. When somebody has removed the lock file, the rename
\* fails, Git does not look, and it goes on without a `gc.pid` (tried with both Gits).
GcTakesPid(p) ==
  /\ IsAt(p, "locked")
  /\ LET its == {x \in files : x.what = "gc.pid.lock"}
     IN files' = IF its = {} THEN files
                 ELSE {x \in files \ its : x.what # "gc.pid"} \cup {[x EXCEPT !.what = "gc.pid", !.old = FALSE] : x \in its}
  /\ LET packsRefs == p = "person" /\ (job[p].drops = "old" \/ job[p].form = "geometric")
     IN job' = [job EXCEPT ![p].at = IF packsRefs THEN "refs" ELSE "list"]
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
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, broken, temps, files, events, others, ghosts>>

\* It deletes the file of the ref. From then on the ref has the value that packed-refs has.
GcPrunesRef(p) ==
  /\ IsAt(p, "prune")
  /\ refs' = [refs EXCEPT !.ledger = refs.packed]
  /\ reflocks' = Not(reflocks, p)
  /\ job' = [job EXCEPT ![p].at = "list"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, broken, temps, files, events, others, ghosts>>

\* Where a ref names what has no whole copy, whoever made that ref, it stops here and drops nothing (`GcFails`; tried with both
\* Gits). It lists the packs that are there: Git 2.34 also those without an index, which it will delete with the others; a
\* newer one does not see them (tried with both). Then it writes a pack of all that the refs reach and one of the rest, and
\* their indexes, all under temporary names, but for what it leaves out (`Forms`). (Git 2.34 leaves the rest as single objects:
\* there as well, and so in one world, `w.loosens`. So does the form "auto".) What the world calls `unreached` is older than two
\* weeks.
\* Beside an index that it cannot read, one that keeps anything of what nothing reaches stops here, needed or not. One that
\* drops everything goes on, and deletes that pack with the others (`GcDropsPacks`; tried with both).
StopsAtAnIndex(p) == job[p].drops # "all" /\ \E x \in files : x.what = "index"
GcWrites(p) ==
  /\ IsAt(p, "list") /\ CanBeWalked /\ ~StopsAtAnIndex(p)
  /\ \E listed \in {packs, packs \cup {x.of : x \in {y \in files : y.what = "pack"}}}, stay \in MayStay(job[p].form) :
       LET stays == (There \ LeftOut(job[p].form, stay)) \ (CASE job[p].drops = "old" -> w.unreached \ Held
                                                               [] job[p].drops = "all" -> There \ Held
                                                               [] OTHER                -> {})
           other == stays \ Held
           spare == IF other = {} \/ w.loosens \/ job[p].form = "auto" THEN {} ELSE {other \cup {Times}}
       IN /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed \ stay,
                                                 !.new = ({stays \cap Held} \ {{}}) \cup spare]]
          /\ single' = IF w.loosens THEN single \cup (other \ {x.of : x \in broken}) ELSE single
          /\ files' = files \cup {File("unfinished", stays \cap OfOther, p)}
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, broken, temps, reflocks, events, others, ghosts>>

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
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, broken, temps, reflocks, events, others, ghosts>>

\* It deletes the packs that it found at the beginning, but for one with the name of a new one. 2.56.1 deletes of each the index
\* first, as here; 2.34.8 the pack first, and an index without its pack harms nothing (tried). It does not look whether its own
\* packs can be read (tried with both Gits: the store is lost). A single object goes when any pack with an index has its name,
\* also one that stays, and whatever the two copies are like (tried). What is dropped because it is old goes in every form that
\* it has (tried).
GcDropsIndexes(p) ==
  /\ IsAt(p, "indexed")
  /\ LET gone  == (job[p].old \ job[p].new) \cap packs
         names == NamesIn(packs \ gone)
     IN /\ packs' = packs \ gone
        /\ files' = files \cup {File("pack", x, p) : x \in gone}
        /\ single' = single \ names
        /\ broken' = {x \in broken : x.of \notin names /\ (job[p].drops = "old" => x.of \notin w.unreached \ Held)}
  /\ job' = [job EXCEPT ![p].at = "dropping"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, temps, reflocks, events, others, ghosts>>

GcDropsPacks(p) ==
  /\ IsAt(p, "dropping")
  /\ LET gone == job[p].old \ job[p].new
     IN /\ packs' = packs \ gone
        /\ files' = {x \in files : ~(x.what = "pack" /\ x.of \in gone) /\ x.what # "index"}
  /\ job' = [job EXCEPT ![p].at = IF job[p].drops = "all" THEN "prune now" ELSE "deleted"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, broken, temps, reflocks, events, others, ghosts>>

\* With `--prune=now` a `git prune` follows. It finds out what is reachable, and then deletes every other single object, one
\* after the other. Of what somebody writes meanwhile it can take some and leave the rest, also when a ref names it by now.
\* (Tried with both Gits: a `git fetch` beside it, and the ref that moved afterwards named what was gone in 6 of 13 rounds
\* each.) What is older than two weeks is in packs here, so a `gc` that drops only that has no such step.
GcLooks(p) ==
  /\ IsAt(p, "prune now")
  /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "pruning", !.found = single \ Held,
                                          !.old = {single \cup Held}, !.new = {}]]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, rest, events, others, ghosts>>

GcPrunes(p) ==
  /\ IsAt(p, "pruning")
  /\ \E lost \in SUBSET (single \ UNION job[p].old) : single' = single \ (job[p].found \cup lost)
  /\ broken' = {x \in broken : x.of \in UNION job[p].old}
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
                   [] p = "drain"   -> "free"
                   [] OTHER         -> "ask store")
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, run, said, copy, sign, store, temps, reflocks, events, others, ghosts>>

\* Beside damage a `git gc` stops, and each time in the same way (tried with both Gits; some of it is so with one of them only).
\* `LacksOne`: an object that it has to put into a pack has no whole copy, or a ref holds no ID. (That object can be one that
\* nothing reaches, in a file or in a pack, as long as it is not two weeks old.) Where it is a blob, an
\* unfinished pack stays there, which can be nearly as large as the store. (Here one stays each time.) `IsBeside`: there is a
\* file that is no object, for Git 2.56. One that drops what is old stops before it changes anything, whatever that file is a
\* copy of. The `git prune` of a `--prune=now` stops when nothing reaches it: the packs are done then, and every single object
\* is still there. One that drops nothing goes on.
LacksOne(p) == /\ IsAt(p, "list")
               /\ \/ ~CanBeWalked \/ StopsAtAnIndex(p)
                  \/ job[p].drops # "all" /\ (\/ \E x \in broken : ~IsNothing(x) /\ x.of \notin There
                                              \/ \E x \in w.rotten : Bad(x) \in UNION packs /\ x \notin There)
IsBeside(p) == \E x \in broken : /\ IsNothing(x)
                                 /\ \/ IsAt(p, "list") /\ job[p].drops = "old"
                                    \/ IsAt(p, "prune now") /\ x.of \notin Held
\* Or somebody removed what it had under a temporary name. It cannot give it its name, and stops there. (For the one in `Probes`
\* that is an answer too: it had the `gc.pid`, so no other one is at work.) What a `gc` of its own that stopped has left,
\* `repair` removes before it answers, when it has the lock (D96, point 7).
GcFails(p) ==
  /\ \/ (IsAt(p, "written") \/ IsAt(p, "named")) /\ ~IsUnfinished(p)
     \/ LacksOne(p) \/ IsBeside(p)
  /\ files' = Left({x \in files : x.what # "gc.pid"}, p) \cup
       (IF LacksOne(p) /\ ~(p = "repair" /\ IsAlive(p) /\ IsSure(p)) THEN {File("unfinished", {}, Gone)} ELSE {})
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ IF IsAlone(p) /\ job[p].drops = "nothing" THEN Goto(p, "look") /\ UNCHANGED <<run, said>>
     ELSE IF IsAlive(p) /\ p # "person" THEN Fail(p) ELSE Return(p, "over") /\ UNCHANGED <<run, said>>
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, copy, sign, store, temps, reflocks, events, others, ghosts>>

-----------------------------------------------------------------------------
\* The removal here of a purge (5.6), as far as it is about the store. `Announce.tla` has the state files and the events, and
\* `purge/Purge.tla` the remotes. With locks it is one hold of `lock`: the file, what killed writers left, the tombstone, the
\* ref, `git gc --prune=now`, the question to the store. "Without locks only `repair --nothing-running` takes `here` out,
\* whatever the store answers" (D94, point 1). An `import` that had read the ledger before the tombstone can still bring the
\* objects of the session after the question was asked, and nobody sees such an `import`; with the person's word there is
\* none.

\* "Write `purging/<session id>` with [...] the mark that the removal here is not finished (`here`)", and then the tombstone.
Marks ==
  /\ pc["purge"] = "mark" /\ Runs("purge")
  /\ here' = TRUE /\ outside' = [outside EXCEPT !.again = FALSE]
  /\ Goto("purge", "look")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, keys, kills, robbed, mistaken, told,
                  given>>

\* `repair --nothing-running` without locks "makes sure that no `git gc` is at work, because one goes on when its command is
\* killed" (5.1, step 2), before it removes anything or gives a pack its index. Its sign is `gc.pid`, and not the lock file of
\* the ledger: the `git gc` of a killed drain leaves no such file. "A `gc.pid.lock` goes on the person's word", and when there
\* is a `gc.pid` it runs a `git gc` that drops nothing. "Git takes over the file of a process that has ended and refuses
\* beside one that lives". So when there is no `gc.pid` afterwards, no `gc` is at work, however that one ended (tried with
\* both Gits), and otherwise the command ends and has removed nothing of the store.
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
\* something that its `git gc` could pack or take away, and gives the word back otherwise. It asks the store for that, whether
\* a file has `here` or not (5.1, step 5): what `transcript --fetch` has refused can lie in a pack, and nothing else says that
\* it is there. What a ref leads to that is not gitregister's does not count: no `gc` takes it away (D101).
Forgets(p) ==
  /\ pc[p] = "forget" /\ Runs(p)
  /\ IF here /\ refs.other # {} /\ (\/ \E x \in reflocks : x.ref \in {"ledger", "packed-refs"}
                                   \/ \E x \in refs.theirs : x.at \in {"ledger", "other"})
       THEN Fail(p) /\ UNCHANGED refs
       ELSE /\ refs' = IF here THEN [refs EXCEPT !.other = {}] ELSE refs
            /\ UNCHANGED said
            /\ IF p = "purge" THEN Goto(p, IF w.locks THEN "pack" ELSE "free") /\ UNCHANGED run
               ELSE IF here \/ HasWork \/ HasUnheld THEN Goto(p, "own lock") /\ UNCHANGED run
               ELSE Goto(p, "free") /\ run' = [run EXCEPT !.word = "was"]
  /\ UNCHANGED <<plan, job, reader, locks, single, packs, broken, rest, events, others, ghosts>>

\* "It makes `refs/register/ledger.lock`". From here on Git refuses every transaction that names the ledger, so others may come.
MakesItsLock ==
  /\ pc["repair"] = "own lock" /\ Runs("repair")
  /\ IF \E x \in reflocks : x.ref = "ledger"
       THEN Fail("repair") /\ UNCHANGED reflocks
       ELSE /\ reflocks' = reflocks \cup {[ref |-> "ledger", by |-> "repair"]}
            /\ run' = [run EXCEPT !.word = "was"]
            /\ Goto("repair", "pack") /\ UNCHANGED said
  /\ UNCHANGED <<plan, job, reader, locks, store, temps, files, events, others, ghosts>>

\* The store "has no object that no ref of gitregister reaches", no pack is left "whose index could not be made", and nothing
\* that "a killed Git left under a temporary name" (5.6): the unfinished file of a person's `git gc` which was killed while
\* the removal was at work can have all of the session, and Git shows no object of it. A temporary ref is one of
\* gitregister's, so what a killed writer left under one counts as reached: that is why leftovers go first (`Look`). `repair`
\* asks while its lock file is still there (5.1, step 5): after that an `import` can come, and what it has written, and no ref
\* reaches yet, would keep `here` for nothing. `transcript --fetch` asks when it has removed what it refuses, and says what it
\* got to know.
NoFileKeepsIt == \A x \in files : x.what \notin {"pack", "index", "unfinished"}
IsClean == ~HasUnreached /\ NoFileKeepsIt
\* When no file has `here`, `repair` counts only what no ref of the store leads to: that somebody else's ref keeps an object is
\* no disorder (D101). And a removal "names each ref that reaches one and how to delete it" (5.6), and says what goes with it,
\* as `repair` does (`Said`, `MayBeNamed`).
IsAsItShould == IF here THEN IsClean ELSE ~HasUnheld /\ NoFileKeepsIt
AsksStore(p) ==
  /\ pc[p] = "ask store" /\ Runs(p)
  /\ here' = (here /\ (HasRefused(p) \/ ~IsClean))
  /\ said' = IF HasRefused(p) THEN [said EXCEPT ![p] = IF IsClean THEN "refused" ELSE "something remains"] ELSE said
  /\ run' = IF p = "repair" THEN [run EXCEPT !.bad = @ \/ ~IsAsItShould] ELSE run
  /\ told' = IF here \/ HasRefused(p)
               THEN told \cup {Said(x) : x \in {y \in refs.theirs : ~(y.names \subseteq Reached) /\ MayBeNamed(y)}} ELSE told
  /\ Goto(p, IF p = "repair" THEN "unlock" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, guarded, keys, kills, robbed, mistaken, outside,
                  given>>

\* It "takes its lock file away, also when that gc failed" (5.1, step 5): then `Release` does it.
TakesItsLockAway ==
  /\ pc["repair"] = "unlock" /\ Runs("repair")
  /\ reflocks' = Not(reflocks, "repair")
  /\ Goto("repair", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, temps, files, events, others, ghosts>>

-----------------------------------------------------------------------------
\* `sync` as far as the store sees it: it fetches the remote's ledger and merges it, with the lock from the fetch to the end
\* of the merge (5.5: "held while a fetch writes and while a merge is written, never during the first look or a push").

\* It has removed what killed writers left before that, as before a write, because an empty file under the name of what it
\* fetches would end it (D96, point 10; `Look`, `Remove`, as "tidy" and "tidying"). Without locks it looks "for a lock file of
\* Git under `refs/register/` before every `git fetch` into the store" (5.5; D94, point 4), "as a writer does before
\* `fast-import`".
StartFetch(p) ==
  /\ pc[p] = "fetch" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, files>>
       ELSE /\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
            /\ files' = files \cup {File("unfinished", {}, p)}
            /\ Goto(p, "fetching") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* "The objects go to the store and no ref is written." Of an `index-pack` that goes on alone nobody hears, and the `.keep` of
\* its pack stays, because the `git fetch` that would have removed it is gone. What `transcript --fetch` has brought and the
\* checks refuse it removes at once with locks, as a purge does. Without them it says that it stays, and ends (5.5).
\* `index-pack` compares each object with the copy that the store has. Where that one is damaged and no pack has it whole, it
\* stops, and leaves its unfinished pack (tried with both Gits).
Brings(p) == IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther
FetchEnds(p) ==
  /\ job[p].does \in {"fetch", "index"}
  /\ IF Mine(files, p) # {} /\ \A x \in broken : x.of \notin Brings(p) \ There
       THEN /\ IF job[p].does = "index" THEN packs' = packs \cup {Brings(p) \cup {Keep}} /\ UNCHANGED single
                                         ELSE single' = single \cup (Brings(p) \ There) /\ UNCHANGED packs
            /\ files' = Not(files, p)
            /\ IF job[p].does = "index" \/ ~IsAlive(p) THEN UNCHANGED <<pc, said>>
               ELSE IF ~(Fetches(p) /\ w.refused) THEN Goto(p, IF p = "sync" THEN "read" ELSE "move") /\ UNCHANGED said
               ELSE IF w.locks THEN Goto(p, "look") /\ UNCHANGED said
               ELSE Goto(p, "free") /\ said' = [said EXCEPT ![p] = "something remains"]
            /\ UNCHANGED run
       ELSE \* Git fails: there, or because its unfinished pack was removed.
            /\ IF job[p].does = "fetch" /\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
            /\ files' = Left(files, p) /\ UNCHANGED <<single, packs>>
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ plan' = [plan EXCEPT ![p] = IF ~IsAlive(p) THEN NoPlan ELSE IF Fetches(p) /\ w.refused THEN [@ EXCEPT !.adds = {}] ELSE @]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, refs, broken, temps, reflocks, events, others, ghosts>>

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
\* Where Git has refused a pack beside a damaged copy, the removal "says `repair`" (D96, point 6), and that comes first: no
\* other command gives that pack its index. A person who has put a pack back after a purge runs that purge again, as `repair`
\* said when it named the pack (`PutsBack`). It is the same command: it writes the file again and does the removal again.
IsRefused(x) == x.what = "pack" /\ ~GetsNoIndex(x) /\ ~GetsIndex("purge", x, broken)
PurgeAgain ==
  /\ "purge" \in w.cast /\ pc["purge"] \in {"over", "dead"} /\ job["purge"] = NoJob
  /\ (here \/ outside.again) /\ ~WordHolds /\ \A x \in files : ~IsRefused(x)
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
            /\ job' = [job EXCEPT !["stray"] = [job[p] EXCEPT !.worded = w.anyhow /\ HasWord(p)], ![p] = NoJob]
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

\* A person deletes a ref that is not gitregister's, and has been told what goes with it: `git update-ref --no-deref -d <ref>
\* <id>`, or by hand the file of one that holds no ID (5.1; D101). That can be long after the command said it, and whoever is at
\* work then. Git needs `packed-refs.lock` for it.
DeletesTheirRef ==
  /\ \E x \in told :
       /\ x.ref \in refs.theirs
       /\ refs' = [refs EXCEPT !.theirs = @ \ {x.ref}]
       /\ given' = given \cup x.goes
  /\ \A x \in reflocks : x.ref # "packed-refs"
  /\ UNCHANGED <<progs, locks, single, packs, broken, rest, events, others, robbed, mistaken, told, outside>>

\* Where `repair` gets no further it says what a person can do: "if you know that the pack is bad, move <path> out of the
\* store, keep it, and run 'gitregister repair' again" (the words of the program for D96, point 8). It says the same of the
\* damaged file of an object that it cannot read (point 7.8), and of an index that Git cannot read, which the next `repair`
\* makes anew. The person goes by the newest answer (`RepairAgain`), and does it while no `repair` is at work. Git can have
\* refused the pack for a reason that has passed, so the person can be wrong, and puts it back, here once. That is when no
\* gitregister or Git command is at work, so far as the person can see: an older Git deletes a pack without its index when it
\* packs. A pack is named after its content: where one of that name is in the store again, the one that comes back is the same
\* file. No purge reaches it outside, so one that has ended since is run again (`again`). Only where a world says so
\* (`w.moves`): where a ref of gitregister needs what is in the pack, the way out is an `import`.
MovesOut ==
  /\ w.moves /\ pc["repair"] = "over" /\ said["repair"] = "something remains"
  /\ \/ \E x \in files : /\ x.what = "pack" /\ x.of \in outside.named
                            /\ files' = files \ {x}
                            /\ outside' = [outside EXCEPT !.packs = @ \cup {x}, !.named = @ \ {x.of}]
                            /\ UNCHANGED broken
     \/ /\ \E x \in broken : x.of \in Held \ Reads /\ broken' = broken \ {x}
        /\ UNCHANGED <<files, outside>>
     \/ /\ \E x \in files : x.what = "index" /\ files' = (files \ {x}) \cup {[x EXCEPT !.what = "pack"]}
        /\ UNCHANGED <<broken, outside>>
  /\ UNCHANGED <<progs, locks, refs, single, packs, temps, reflocks, events, others, robbed, mistaken, told, given>>
PutsBack ==
  /\ outside.packs # {} /\ outside.back = {} /\ NobodyIsSeen
  /\ files' = files \cup {x \in outside.packs : x.of \notin packs \cup {y.of : y \in {z \in files : z.what = "pack"}}}
  /\ \E passed \in BOOLEAN :
       outside' = [outside EXCEPT !.packs = {}, !.back = outside.packs, !.passed = passed, !.again = "t" \in refs.ledger.recs]
  /\ UNCHANGED <<progs, locks, store, temps, reflocks, events, others, robbed, mistaken, told, given>>

\* The person runs `repair` again for as long as something is left that it can put in order (in some worlds at any time,
\* because nobody sees whether something is left), and with `--nothing-running` or not. Without locks, for a pack that gets no
\* index and for a `gc.pid.lock` only that helps, as `repair` says itself. "With that option the person says that no other
\* gitregister or Git command is at work", and that is true as far as the person can see (`IsUnseen`).
RepairAgain ==
  LET needed == ~w.locks \/ \E x \in files : OnlyTheWordRemoves(x)
  IN /\ "repair" \in w.cast /\ pc["repair"] \in {"over", "dead"} /\ job["repair"] = NoJob
     /\ ~IsMended \/ aside # {} \/ (here /\ ~w.locks) \/ "repair" \in w.later
     /\ \E word \in IF w.anyhow THEN BOOLEAN ELSE {TRUE, needed} :
          /\ word => NobodyIsSeen
          /\ run' = [part |-> IF word /\ ~w.locks THEN 0 ELSE 1, word |-> IF word THEN "yes" ELSE "no", bad |-> FALSE,
                     unread |-> FALSE]
     /\ said' = [said EXCEPT !["repair"] = ""]
     \* The person goes by the newest answer. The pack that an older one names can have gone, and another one that has the same
     \* content, and so the same name, can be that of a `git gc` at work.
     /\ outside' = [outside EXCEPT !.named = {}]
     /\ Goto("repair", "ask")
     /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, robbed, mistaken, told, given>>

-----------------------------------------------------------------------------
ProgramStep(p) ==
  \/ Ask(p) \/ GiveSign(p) \/ Release(p)
  \/ Read(p) \/ Look(p) \/ Remove(p) \/ StartImport(p) \/ StartMove(p) \/ WriteState(p) \/ Settle(p)
  \/ WriteKeys(p) \/ AsksFiles(p) \/ ClearsFiles(p) \/ StartGc(p) \/ SkipGc(p) \/ StartFetch(p)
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
     \/ DeletesTheirRef \/ MovesOut \/ PutsBack
     \/ Finished

\* A program that runs goes on; a Git ends (nothing in the product makes sure of that: see the header); a child that is being
\* started gets to its exec; time passes; a person runs `repair` while something is left, and moves a file out or deletes a ref
\* when a command has said so; and with locks somebody runs a purge again that said that it is not finished. Nobody has to run
\* `sync` again.
Fairness ==
  /\ WF_vars(HookStep /\ w' = w)
  /\ \A p \in Programs : /\ WF_vars(p \in w.cast /\ (ProgramStep(p) \/ GiveUp(p)) /\ w' = w)
                         /\ WF_vars(p \in Cast /\ GitStep(p) /\ w' = w)
  /\ WF_vars(CopyGoes /\ w' = w) /\ WF_vars(AnHourPasses /\ w' = w)
  /\ SF_vars(RepairAgain /\ w' = w) /\ WF_vars(PurgeAgain /\ w.locks /\ w' = w) /\ WF_vars(DeletesTheirRef /\ w' = w)
  /\ SF_vars(MovesOut /\ w' = w)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* The promises.

Steps == {"off", "begin", "queued", "ask", "put back", "read", "look", "remove", "keys", "make", "making", "move", "moving",
          "state", "settle", "pack", "files", "clear", "pack now", "packing", "last look", "tidy", "tidying", "fetch",
          "fetching", "mark",
          "forget", "ask store", "probe", "own lock", "unlock", "set command", "set event", "read back", "set again",
          "unset", "free", "over", "dead"}

TypeOK ==
  /\ pc \in [Programs -> Steps]
  /\ \A p \in Programs : job[p].does \in {"none", "import", "move", "gc", "fetch", "index"}
                         /\ job[p].drops \in {"nothing", "old", "all"}
                         /\ job[p].form \in {"all", "usual", "big", "auto", "geometric"}
  /\ reader \subseteq Programs
  /\ run.part \in 0..3 /\ run.word \in {"no", "yes", "was"} /\ run.bad \in BOOLEAN
  /\ run.unread \in BOOLEAN
  /\ here \in BOOLEAN /\ refs.other \subseteq OfOther
  /\ \A p \in Programs : said[p] \in {"", "written", "refused", "failed", "busy", "in order", "something remains"}
  /\ lock \in Programs \cup {Nobody} /\ copy \in BOOLEAN /\ sign \in Programs \cup {Nobody}
  /\ \A x \in files : x.what \in Kinds
  /\ \A x \in broken : x.is \in {"empty", "nothing", "cut"}
  /\ \A x \in temps \cup files : x.by \in Programs \cup {Gone} /\ x.old \in BOOLEAN
  /\ \A x \in refs.theirs : x.at \in {"refs", "tmp", "ledger", "session", "other"} /\ x.holds \in BOOLEAN
  /\ (\A x \in outside.packs \cup outside.back : x.what = "pack") /\ {outside.passed, outside.again} \subseteq BOOLEAN
  /\ \A x \in reflocks : x.by \in Programs \cup {Gone} /\ x.ref \in {"ledger", "session", "remote", "other", "packed-refs"}
  /\ queue \subseteq {"e", "a"} /\ aside \subseteq {"a"} /\ captured \subseteq WithSnapshot
  /\ guarded \in BOOLEAN /\ keys \subseteq {"command", "event"} /\ kills \in 0..2

\* 1. A ref of gitregister, a temporary one too, never names what is not there, and all commits before it are there.
RefsNameWhatIsThere ==
  w.lost \/ (/\ OfLedger(refs.ledger) \subseteq There /\ OfLedger(refs.remote) \subseteq There
             /\ OfSession(refs.session) \subseteq There /\ refs.other \subseteq There
             /\ \A t \in temps : t.names \subseteq There)

\* 5. In a store whose pack has lost its index (`w.lost`) the refs name what no Git can read. The pack still has it, and "the
\* pack can then be the one that holds the ledger" (D90): nobody deletes it. This is about every ref of the store and its
\* `HEAD`: one that is not gitregister's "is somebody's work, and the product loses nobody's" (D96, point 3). Of two copies, one
\* of them damaged, the whole one is never the one that goes.
InAPackWithoutItsIndex ==                             \* or without one that Git can read, or a person keeps it
  UNION {x.of : x \in {y \in files : y.what \in {"pack", "index"}} \cup outside.packs}
WhatIsNeededIsNeverDeleted == Held \ w.nowhere \subseteq There \cup InAPackWithoutItsIndex

\* 5. The same of what a ref led to that is not gitregister's, also when that ref is gone (D101): only a person gives it up, by
\* deleting the ref, and only what a command has said that goes with it. Without the last condition gitregister could advise
\* somebody to lose what neither of them has seen.
WhatOthersNamedIsNeverDeleted ==
  UNION {x.names : x \in w.theirs} \ (w.nowhere \cup given) \subseteq There \cup InAPackWithoutItsIndex

\* 5. A damaged file with something in it stays as long as a ref needs its object and there is no whole copy: it is all that is
\* left, and to take it away is for a person, as with a pack that a ref needs (D90; D96, point 7).
TheLastTraceStays == \A x \in w.broken : x.is # "empty" /\ x.of \in Held \cap w.nowhere => x \in broken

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

\* 2. With the lock a command does not fail for anything that a killed writer or a power cut has left, now or before it began
\* (5.1, "running it again is always safe"; D96, point 10). It fails when its own Git is killed, and where a ref of somebody
\* else is in the way of its own (D101). And a removal that takes objects away does beside the `gc.pid` of another `git gc`, for
\* as long as Git respects that. (No world has a damaged file with something in it under the name of a commit that is written
\* next: Git fails there, and "What no rule closes" has it.)
ACommandFailsForAReason ==
  [][\A p \in Commands : w.locks /\ said'[p] = "failed" /\ said[p] # "failed" =>
       \/ kills' # kills /\ job'[p] # job[p]
       \/ TakesObjects(p) /\ \E x \in files : x.what \in {"gc.pid", "gc.pid.lock"}
       \/ \E x \in w.theirs : IsInTheWay(x)]_vars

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

\* 5. gitregister deletes no ref that it did not make, with the word of a person either (5.1, 5.6; D101).
ARefOfOthersIsLeftToThem == [][refs'.theirs = refs.theirs \/ DeletesTheirRef]_vars

\* 5. A pack without its index "is never removed by a writer": it gets its index, or stays, or a `gc` that makes the same pack
\* again names it anew. An older Git that a person starts can delete it. "Only `repair --nothing-running` removes" one that
\* gets no index, itself or with the `git gc` that it has started, also when that one outlives it. And without locks a `gc` that
\* no person sees can delete it: beside that command, or when the person has put this very pack back.
APackWithoutItsIndexStays ==
  [][\A x \in files : x.what = "pack" /\ x.by \in {Gone, "person"} =>
       \/ x.of \in packs' \/ \E y \in files' : y.what = "pack" /\ y.of = x.of
       \/ run.word # "no" /\ \E p \in {"repair", "stray"} : pc'[p] # pc[p] \/ job'[p] # job[p]
       \/ job'["person"] # job["person"] \/ x \in outside'.packs
       \/ (x.of \in {y.of : y \in outside.back} \/ job["stray"].worded) /\ job'["stray"] # job["stray"]]_vars

\* 5. "A `gc` which was killed between its two names is healed without a person" (5.1): when a drain is about to pack and no
\* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`). And where Git can walk every ref, no file that is no object
\* stops the `gc` that it has begun: with nobody there who runs `repair`, it would stop at that file each time (D96, point 9 c;
\* `Due.tla`, `AStoreThatGrowsIsPacked`).
ADrainCanPack ==
  /\ /\ pc["drain"] \in {"pack", "pack now"} /\ \A q \in Cast \ {"drain"} : ~IsAtWork(q)
     /\ \A x \in files : ~OnlyTheWordRemoves(x) /\ (x.what = "pack" => GetsIndex("drain", x, broken))
     /\ MayPack \/ (pc["drain"] = "pack" /\ ~AGcCanBeAtWork)
     => ENABLED (GiveIndexes \/ AsksFiles("drain") \/ (StartGc("drain") /\ job' # job))
  /\ IsAt("drain", "list") /\ CanBeWalked => ~IsBeside("drain")

\* 2. Objects, then refs, then state (5.1): so a state file never says more than the store has.
TheStateSaysNoMoreThanTheStore == \A x \in captured : IsRecorded(x)

\* 5. When `repair` answers that all is in order, it is. Where a person can have a Git at work in the store, that is said of the
\* moment of the look only, and not claimed here (`Release`).
RepairSaysInOrderOnlyWhenItIs == ~mistaken

\* 5. And one `repair` is enough. When nobody else is at work, nobody is killed meanwhile, every object that a ref needs has a
\* whole copy somewhere, and Git can read every index, all that is gitregister's is in order after its first run, whatever
\* other copies there are (D96, point 7). (Without locks some leftovers wait for an hour or for the person's word.)
\* And it says so, unless there was a ref that a person has to delete: one in the way, or one that holds no ID (D101).
\* Beside a ref that it cannot read it would say to delete that ref and to import the session again, and that loses what the
\* store has whole.
IsUndisturbed == w.cast = {"repair"} /\ w.unseen = "" /\ kills = w.kills
OneRepairIsEnough ==
  IsUndisturbed /\ ~here /\ ~w.full /\ (Held \cup UNION {x.names : x \in w.theirs}) \cap w.nowhere = {}
    /\ (\A x \in w.files : x.what # "index") /\ said["repair"] # "" =>
      /\ w.locks => OursIsMended
      /\ (\A x \in w.theirs : ~IsInTheWay(x) /\ x.holds) => said["repair"] = "in order"
\* 5. And whatever it says, nothing is left of a `git gc` that stopped (D96, point 7).
RepairLeavesNothingUnfinished == IsUndisturbed /\ w.locks /\ said["repair"] # "" => \A x \in files : x.what # "unfinished"

\* 5. A `repair` of a store in which all that is gitregister's is in order and packed changes nothing in it and starts no Git
\* that writes, also beside a ref that a person has to delete. So the second of
\* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Where others can be
\* at work, it can have planned to complete what one of them has completed since. The old values stop that write, so it is not
\* counted here: `PlanHolds`.)
IsQuietAround(p) == \A q \in Cast \ {p} : ~IsAtWork(q)
PlanHolds(p) == plan[p].ledger = refs.ledger /\ plan[p].session = refs.session /\ plan[p].remote = refs.remote
RepairOfAnOrderedStoreWritesNothing ==
  [][(/\ pc'["repair"] # pc["repair"] /\ ~IsAtWork("repair") /\ run.part # 2 /\ aside = {}
      /\ OursIsMended /\ IsPacked /\ ~here /\ IsQuietAround("repair") /\ Mine(reflocks, "repair") = {}
      /\ (run.part = 0 => ~HasUnheld)
      /\ (pc["repair"] \in {"make", "move"} => PlanHolds("repair")))
     => UNCHANGED <<store, rest, guarded, events, job>>]_vars

\* 5. "Never an entry without its snapshot, which nobody can make from an entry": the half that a crash leaves is the one that
\* can be completed from the store. When a session is captured again, its older entry is the current one until the ledger has
\* the new one, and the snapshot of that is no longer in the tree. The new one is there, which continues it and names it.
AnEntryHasItsSnapshot ==
  /\ (refs.ledger.recs \cap WithSnapshot) \subseteq refs.session \cup Replaced(refs.session)
  /\ "p" \in refs.ledger.recs /\ "t" \notin refs.ledger.recs => refs.other # {} \/ w.fetches

\* 5.6: `here` leaves the file only when the removal here is finished, and then nothing of the purged session is in this store,
\* also not in a pack without its index, in an unfinished one or under the temporary ref of a killed writer. A pack that a
\* person had moved out can bring it back afterwards, and then the purge is run again (`PutsBack`; D101, point 6).
IsNowhere == OfOther \cap (Listed \cup UNION {x.of : x \in files} \cup UNION {t.names : t \in temps}) = {}
FinishedHereIsGone == "t" \in refs.ledger.recs /\ ~here /\ ~outside.again => IsNowhere

\* 5.5: a tree that `transcript --fetch` refuses "gets no ref, its objects are removed from the store before the command ends".
\* With locks nothing of it is there when the command says "refused", and it says anything else only when a kill or the Git of a
\* person got in its way. Without locks the command says that something remains, and nothing does when `repair
\* --nothing-running` has said that all is in order.
WhatIsRefusedIsGone ==
  w.refused =>
    /\ said["import"] = "refused" \/ (said["repair"] = "in order" /\ run.word = "was") => IsNowhere
    /\ w.locks /\ said["import"] \in {"something remains", "failed"} => kills # w.kills \/ "person" \in w.cast

\* D89, point 3: "two run at once" when somebody removes `gc.pid`. (A person's one too.)
NoTwoGcAtOnce == \A p, q \in Programs : job[p].does = "gc" /\ job[q].does = "gc" => p = q

\* "Nobody removes `gc.pid`, `repair --nothing-running` neither" (D89, point 3). It goes with the end of a `git gc`, and Git
\* takes over that of one that has ended.
GcPidIsLeftToGit ==
  [][\A x \in files : x.what = "gc.pid" /\ (\A y \in files' : y.what # "gc.pid")
       => \E p \in Programs : job[p].does = "gc" /\ job'[p] # job[p]]_vars

\* 5.9: "An event key without its command key stops every commit". With locks there is never one.
NoEventKeyWithoutItsCommand == w.locks /\ "event" \in keys => "command" \in keys

\* 3. Needs only that the hook itself runs.
AHookEnds == pc["hook"] \in {"begin", "queued"} ~> pc["hook"] \in {"over", "dead"}

\* 4. Needs that every program that has the lock goes on or ends, and that every Git ends.
TheLockComesFree == lock # Nobody ~> lock = Nobody

\* 5.
RepairEnds == IsAlive("repair") ~> ~IsAlive("repair")

\* 5, 6. Need that somebody writes later or runs `repair`, and without locks that nothing else runs any more and a person
\* says so. And a ref that is a disorder and not gitregister's goes only when the person does what `repair` said.
NothingTemporaryStays == (temps # {} /\ "repair" \in w.cast) ~> temps = {}
NoLeftoverStays       == (~IsMended /\ "repair" \in w.cast) ~> IsMended

\* 4.3: "a superset of every remote ledger it has seen, once that merge has ended". Needs what the two above need. A next `sync`
\* or `fetch` with that remote ends it too, but nobody has to run one.
TheLedgerCatchesUp == (~IsMerged /\ "repair" \in w.cast) ~> IsMerged

\* 5.9; M7-5, item 67. Without locks `init` puts such a key right, which an `uninstall` beside it has left. Needs that `init`
\* goes on: one that is killed before it has read its section back leaves the key until the next `init` or `uninstall`.
AnEventKeyIsNotLeftAlone == ("event" \in keys /\ "command" \notin keys) ~> ("event" \in keys => "command" \in keys)

\* 5.6. A purge that was begun is finished here. Needs that somebody runs it again or, without locks, `repair
\* --nothing-running`. Where a ref that is not gitregister's keeps something, it needs the person who deletes that ref too.
APurgeIsFinished == here ~> ~here

\* 4. Under drains without an end a waiting command gets the lock. Needs no more than that it goes on asking.
AWaitingCommandGetsItsTurn == (w.endless /\ sign = "link") ~> (lock = "link" \/ pc["link"] = "dead")
\* 4. A command that is stopped while it waits does not keep the drains away.
AStoppedCommandKeepsNobodyAway == (w.endless /\ w.stopped # {} /\ pc["drain"] = "ask") ~> lock = "drain"

-----------------------------------------------------------------------------
\* The worlds. What the fields say whose names do not. packed: one pack has all that the refs reach. unreached: one more pack,
\* with what no ref reaches. guarded: the store has the keys. late: `PersonComes`. later: who comes in the middle
\* (`Comes`). alone: the first `repair` has the person's word. other, here: what the store has of the session that is purged,
\* and whether the file of the purge has its mark. same: the `import` records that very session. fetches: it is `transcript
\* --fetch`, and the clone knows the entry of the session and has not its content. refused: the checks refuse what it brings.
\* ahead: see `OfRemote`. full, lost: the damage that D90 is about. broken, rotten: the damaged copies of single objects and in
\* the pack (D96). kept: these last are in a pack of their own, and it has a `.keep`. half: the captures that have no entry
\* yet, because their writer was killed between its two transactions. nowhere: the objects that have no whole copy from the
\* beginning. loosens: every `git gc` leaves what nothing reaches as single objects, as Git 2.34 does. theirs: the refs that are
\* not gitregister's (`Theirs`). unseen: a `git gc` whose command was killed before is still at work, and what it drops. anyhow:
\* a person can type `repair` with `--nothing-running` and without it each time, also where only the first helps. moves: a
\* person can do what `MovesOut` says.

World(cast) == [cast |-> cast, locks |-> TRUE, slept |-> FALSE, kills |-> 0, older |-> {}, aside |-> {}, temps |-> {},
                files |-> {}, packed |-> TRUE, unreached |-> {}, guarded |-> TRUE, late |-> FALSE, copies |-> FALSE,
                signs |-> FALSE, endless |-> FALSE, stopped |-> {}, later |-> {}, alone |-> FALSE, other |-> {}, here |-> FALSE,
                same |-> FALSE, fetches |-> FALSE, refused |-> FALSE, ahead |-> FALSE, full |-> FALSE, lost |-> FALSE,
                half |-> {}, broken |-> {}, rotten |-> {}, kept |-> FALSE, nowhere |-> {}, loosens |-> FALSE, theirs |-> {},
                unseen |-> "", anyhow |-> FALSE, moves |-> FALSE]

Crashes   == [World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE]
\* This store was made before the keys were (D72, D102).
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
\* An older version made this store, so it does not have the keys, and a `gc` was killed in it. A person's one comes when a
\* drain is about to pack. That drain has recorded "e", so with the one session ref of the model this is what the same `import`
\* left there before.
AnOldStore == [World({"hook", "drain", "import", "person"}) EXCEPT !.kills = 1, !.guarded = FALSE, !.late = TRUE,
                 !.packed = FALSE, !.files = {HalfAPack}, !.unreached = OfSession({"e", "i"})]
NoLocks   == [World({"hook", "drain", "link"}) EXCEPT !.locks = FALSE, !.kills = 1]
\* A ref under `refs/register/tmp/` that nobody removes, and a pack that gets no index, which only a person's word removes.
Strange   == Theirs("tmp", {})
Spoilt    == [what |-> "pack", of |-> {}, by |-> Gone, old |-> TRUE]
Strangers == [World({"hook", "drain", "repair"}) EXCEPT !.theirs = {Strange}, !.files = {Spoilt}, !.packed = FALSE]
NoLocksRepair == [World({"import", "repair"}) EXCEPT !.locks = FALSE, !.slept = TRUE, !.kills = 1,
                    !.packed = FALSE, !.theirs = {Strange}, !.files = {HalfAPack}, !.unreached = Before]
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

\* The removal here of a purge (5.6), what `transcript --fetch` refuses (5.5), and `repair --nothing-running` without locks
\* (5.1; D89, D90, D94).
Removal(cast) == [World(cast) EXCEPT !.kills = 1, !.other = OfOther]
\* A writer had written the session and was killed before its refs moved: its temporary ref reaches it. Or a `gc` had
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
\* `transcript --fetch` brings a tree that it refuses.
Refused(cast) == [World(cast) EXCEPT !.kills = 1, !.same = TRUE, !.fetches = TRUE, !.refused = TRUE]
PurgeRefused  == Refused({"import", "purge", "repair"})
PersonRefused == Refused({"import", "person", "repair"})

\* Without locks: the purge without the person's word, others beside it, and `repair --nothing-running` at last.
Unlocked(x)    == [x EXCEPT !.locks = FALSE, !.later = {"repair"}]
NoLocksPurge   == [Unlocked(Removal({"purge", "repair"})) EXCEPT !.unreached = Before]
NoLocksImport  == Unlocked(Removal({"import", "purge", "repair"}))
NoLocksSame    == Unlocked(PurgeSame)
NoLocksFetch   == Unlocked(PurgeFetch)
NoLocksLeft    == Unlocked(PurgeLeft)
NoLocksHalf    == Unlocked(PurgeHalf)
\* The first `repair` is a plain one: its `gc` drops nothing, and puts the refused tree into the pack of the rest.
NoLocksRefused == [Refused({"import", "repair"}) EXCEPT !.locks = FALSE]
NoLocksBoth    == Unlocked(PurgeRefused)                                              \* the same beside a purge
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
\* No purge: only the tree that an earlier `transcript --fetch` left, in the pack of the rest. The next one brings it again.
WordFetch  == [Word({"import"}, {"import"}) EXCEPT !.here = FALSE, !.other = {}, !.same = TRUE, !.fetches = TRUE,
                 !.unreached = OfOther]
\* The same beside a `git gc` that nobody sees. That of a killed drain drops nothing. That of a killed `repair
\* --nothing-running` drops all that nothing reaches, whether a purge was open or not.
UnseenHere    == [WordImport EXCEPT !.unseen = "all"]
UnseenAll     == [UnseenHere EXCEPT !.here = FALSE, !.other = {}]
UnseenNothing == [UnseenAll EXCEPT !.unseen = "nothing"]
UnseenHalf    == [UnseenNothing EXCEPT !.files = {HalfGone(Before)}]
UnseenFull    == [World({"repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.alone = TRUE, !.packed = FALSE, !.full = TRUE,
                    !.unseen = "nothing"]
\* The one pack of the store has lost its index.
LostPack      == [World({"repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.lost = TRUE, !.files = {HalfAPack}]
LostPackFull  == [LostPack EXCEPT !.full = TRUE, !.files = @ \cup {File("gc.pid", {}, Gone)}]
\* That pack beside another copy of each object, and one of these is a single one and damaged (D96, points 1 and 2).
DamagedCopy     == [World({"repair"}) EXCEPT !.kills = 1, !.lost = TRUE, !.packed = FALSE, !.files = {HalfAPack},
                      !.broken = Damaged(OfSession({}), "cut")]
DamagedCopyFull == [DamagedCopy EXCEPT !.full = TRUE]
DamagedBytes    == [DamagedCopy EXCEPT !.broken = Damaged(OfSession({}), "nothing")]
\* A pack from which no index can be made, and one ref alone needs it: one that is not gitregister's, or a temporary one of a
\* killed writer (D96, point 3).
OfSomebody      == {[of |-> "mine", set |-> {}]}
SomebodysPack   == [World({"repair"}) EXCEPT !.kills = 1, !.full = TRUE, !.theirs = {Theirs("refs", OfSomebody)},
                      !.files = {File("pack", OfSomebody, Gone)}]
WritersPack     == [World({"repair"}) EXCEPT !.kills = 1, !.full = TRUE, !.lost = TRUE, !.files = {File("pack", OfOther, Gone)},
                      !.temps = {[by |-> Gone, old |-> FALSE, names |-> OfOther]}]
\* A ref that is not gitregister's reaches the session that is purged: the removal here does not end before a person has deleted
\* it, and `repair` says so (5.6).
SomebodyKeeps   == [Word({}, {}) EXCEPT !.theirs = {Theirs("refs", OfOther)}]
\* Damage that the `git gc` of `repair` puts right (D96, point 7). A pack with its index has the session, and there
\* is a file of its name that is no object, and another one of an `import` that was killed. Or that file was cut, and `repair`
\* has to read it to complete the capture. Or the copy in the pack is the damaged one. Or an `import` finds what it wants to
\* write in an old pack, beside a file that was cut. Or no copy is whole, and nothing puts that right: what is left is a file
\* that was cut, an empty one, one that is no object, or the damaged copy in the pack.
RepairAlone == [World({"repair"}) EXCEPT !.kills = 1]
EmptyCopy   == [RepairAlone EXCEPT !.broken = Damaged(OfSession({}) \cup Before, "nothing")]
CutCopy     == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged(Before, "cut")]
RottenPack  == [RepairAlone EXCEPT !.packed = FALSE, !.rotten = OfSession({})]
CutImport   == [World({"import", "repair"}) EXCEPT !.kills = 1, !.unreached = Before, !.broken = Damaged(Before, "cut")]
LostCopy    == [CutCopy EXCEPT !.packed = FALSE, !.lost = TRUE, !.nowhere = Before]
LostEmpty   == [LostCopy EXCEPT !.broken = Damaged(Before, "empty")]
LostBytes   == [LostCopy EXCEPT !.broken = Damaged(Before, "nothing")]
\* `repair` writes a commit of the ledger again, of which a part is a file of zeros, or an empty one: it wrote it before, and
\* the power went.
ZerosHalf   == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "nothing")]
EmptyHalf   == [ZerosHalf EXCEPT !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "empty")]
LostRotten  == [RottenPack EXCEPT !.lost = TRUE, !.nowhere = OfSession({}), !.files = {File("gc.pid", {}, Gone)}]
NoLocksDamage == {[x EXCEPT !.locks = FALSE] : x \in {EmptyCopy, CutCopy, RottenPack}}
\* The `git gc` of a drain beside such files (one whose object a ref needs and a pack has whole, and one that nobody needs; and
\* the second alone), and that of a person who has the older Git.
DrainDamaged  == [World({"hook", "drain", "repair"}) EXCEPT !.broken = Damaged(OfSession({}) \cup Before, "nothing")]
DrainUnneeded == [DrainDamaged EXCEPT !.broken = Damaged(Before, "nothing")]
OlderGit      == [World({"import", "person", "repair"}) EXCEPT !.unreached = Before, !.loosens = TRUE]
\* What a `git gc` that goes by names would lose (`Forms`): a single object is whole, and the copy in a pack that has a `.keep`
\* is not. A `sync` fetches beside it, a purge takes objects away, a person packs, or a drain does. That one has replaced the
\* commit of the session just before, so there it is one of the ledger, which stays needed.
Rotten(cast) == [World(cast) EXCEPT !.kills = 1, !.packed = FALSE, !.rotten = OfSession({}), !.kept = TRUE]
RottenDrain  == [Rotten({"hook", "drain", "repair"}) EXCEPT !.rotten = OfLedger(First)]
RottenSync   == Rotten({"sync", "repair"})
RottenPurge  == [Rotten({"purge", "repair"}) EXCEPT !.other = OfOther]
RottenPerson == Rotten({"person", "repair"})
RottenWorlds == {RottenDrain, RottenSync, RottenPurge, RottenPerson}
\* An empty file has the name of what is written next: by an `import`, by a hook's drain, by that of `repair`, by a purge, by a
\* `git fetch`, and by `repair --nothing-running` without locks (D96, point 10). (`repair` itself takes it away with the others
\* that are no object, before it reads.)
Empty(x, S)  == [x EXCEPT !.kills = 1, !.broken = Damaged(S, "empty")]
LedgerOf(x)  == {[of |-> "ledger", set |-> x]}
EmptyImport  == Empty(World({"import", "repair"}), OfSession({"i"}))
EmptyDrain   == Empty(World({"hook", "drain", "repair"}), OfSession({"e"}))
EmptyAside   == Empty([RepairAlone EXCEPT !.aside = {"a"}], OfSession({"a"}))
EmptyPurge   == Empty(Removal({"purge", "repair"}), LedgerOf({"p", "t"}))
EmptySync    == Empty(World({"sync", "repair"}), LedgerOf({"r"}))
EmptyWord    == Empty(Word({}, {}), LedgerOf({"p", "t"}))
EmptyWorlds  == {EmptyImport, EmptyDrain, EmptyAside, EmptyPurge, EmptySync, EmptyWord}
\* A removal beside such a file, and one of the purged session is cut: the purge, `transcript --fetch`, the person's word. In
\* `PurgeNeedsRepair` the pack has lost its index, and beside a damaged copy only `repair` can give it one (D96, point 6).
OneOther       == {[of |-> "other", set |-> {}]}
Beside(x)      == [x EXCEPT !.broken = Damaged(Before, "nothing") \cup Damaged(OneOther, "cut")]
PurgeDamaged   == Beside(Removal({"purge", "repair"}))
RefusedDamaged == [Refused({"import", "repair"}) EXCEPT !.broken = Damaged(Before, "nothing")]
WordDamaged    == Beside(Word({}, {}))
PurgeNeedsRepair == {[PurgeHalf EXCEPT !.broken = Damaged(OneOther, how)] : how \in {"cut", "nothing"}}
\* A damaged file is all that there is of a part of the session that is purged. Until its ref is gone nothing may take it away.
PurgeRuined == {[Removal({"purge", "repair"}) EXCEPT !.lost = TRUE, !.nowhere = OneOther, !.broken = Damaged(OneOther, how)] :
                  how \in {"cut", "nothing"}}
NothingWhole  == {LostCopy, LostEmpty, LostBytes, LostRotten} \cup PurgeRuined
DamagedWorlds == {EmptyCopy, CutCopy, RottenPack, CutImport, DrainDamaged, DrainUnneeded, OlderGit, PurgeDamaged,
                  RefusedDamaged, WordDamaged, DamagedBytes, ZerosHalf, EmptyHalf}
                 \cup PurgeNeedsRepair \cup NoLocksDamage \cup NothingWhole \cup RottenWorlds \cup EmptyWorlds

\* Refs that are not gitregister's (D101). `repair` comes at any time, with the person's word and without it. What the ref leads
\* to lies in a pack without its index that Git refuses ("refused"), in an old pack that has one ("packed"), or there as a
\* single object. Or it has two copies, and one is damaged: a file that was cut, or that is no object, beside a pack that has
\* lost its index ("cut", "nothing"; with "cut refused" Git refuses that pack too), or the copy in a pack beside a single one
\* ("rotten"). Or that damaged copy is the only one ("ruined"), or a pack that Git refuses has a whole one ("ruined refused").
\* Or a whole pack has it, and Git cannot read the index ("index").
AnyTime(x) == [x EXCEPT !.later = @ \cup {"repair"}, !.anyhow = TRUE]
ItsPack    == {File("pack", OfSomebody, Gone)}
Places     == {"refused", "packed", "single", "cut", "cut refused", "nothing", "rotten", "ruined", "ruined refused", "index"}
Lies(where, x) ==
  CASE where = "refused"     -> [x EXCEPT !.files = ItsPack, !.full = TRUE]
    [] where = "packed"      -> [x EXCEPT !.unreached = OfSomebody]
    [] where = "single"      -> x
    [] where = "cut"         -> [x EXCEPT !.files = ItsPack, !.broken = Damaged(OfSomebody, "cut")]
    [] where = "cut refused" -> [x EXCEPT !.files = ItsPack, !.broken = Damaged(OfSomebody, "cut"), !.full = TRUE]
    [] where = "nothing"     -> [x EXCEPT !.files = ItsPack, !.broken = Damaged(OfSomebody, "nothing")]
    [] where = "rotten"      -> [x EXCEPT !.rotten = OfSomebody]
    [] where = "ruined"      -> [x EXCEPT !.rotten = OfSomebody, !.nowhere = OfSomebody]
    [] where = "index"       -> [x EXCEPT !.files = {File("index", OfSomebody, Gone)}]
    [] where = "ruined refused" -> [x EXCEPT !.files = ItsPack, !.rotten = OfSomebody, !.full = TRUE]
With(at, x) == [x EXCEPT !.theirs = {Theirs(at, OfSomebody)}]
NoId(x)     == [x EXCEPT !.theirs = {[y EXCEPT !.holds = FALSE] : y \in @}]      \* that ref holds no object ID
\* `repair` alone, and beside a purge of another session. has: there are locks.
OthersAlone(at, where, has) ==
  Lies(where, With(at, AnyTime([World({"repair"}) EXCEPT !.kills = 1, !.locks = has, !.packed = FALSE])))
OthersPurge(at, where, has) == Lies(where, With(at, AnyTime([Removal({"purge", "repair"}) EXCEPT !.locks = has])))
\* The person moves the pack that Git refuses out of the store, the damaged file or the index, and can put the pack back
\* (`MovesOut`). In the second there are two refs: the one in the way can be read, and the other one leads into that pack.
OthersMoved(at, where, has) == [OthersAlone(at, where, has) EXCEPT !.moves = TRUE]
OthersBoth(has)             == [OthersMoved("refs", "refused", has) EXCEPT !.theirs = @ \cup {Theirs("session", OfOther)}]
\* No ref of others: the pack that is moved out has the session that is purged, and comes back after the purge.
MovedPurge == [PurgeHalf EXCEPT !.full = TRUE, !.moves = TRUE]
\* It leads to the session that is purged. In the second an `import` brings that session again.
OthersKeep(at, has) == [OthersPurge(at, "single", has) EXCEPT !.theirs = {Theirs(at, OfOther)}]
OthersSame(at, has) == [OthersKeep(at, has) EXCEPT !.cast = @ \cup {"import"}, !.other = {}, !.same = TRUE]
\* It is in the way of what the drain of a hook records, or of the ledger.
OthersHook(at, has) == With(at, AnyTime([World({"hook", "drain", "repair"}) EXCEPT !.kills = 1, !.locks = has]))
OthersSync(has)     == With("ledger", AnyTime([World({"import", "sync", "repair"}) EXCEPT !.kills = 1, !.locks = has]))
\* It is in the way of the session that an `import` or a `transcript --fetch` records.
OthersImport(has)   == With("other", AnyTime([World({"import", "repair"}) EXCEPT !.kills = 1, !.same = TRUE, !.locks = has]))
OthersFetch(has)    == [OthersImport(has) EXCEPT !.fetches = TRUE]
\* What it leads to is whole in an old pack, and the single file of that was cut. No `gc` puts that right as long as another one
\* is at work (a person's), or as long as a part of the purged session has no whole copy.
OthersCut(at, x)      == [With(at, x) EXCEPT !.unreached = OfSomebody, !.broken = Damaged(OfSomebody, "cut")]
OthersPerson(at, has) == OthersCut(at, AnyTime([World({"person", "repair"}) EXCEPT !.locks = has]))
OthersTwo(at, has)    == [OthersCut(at, OthersPurge(at, "single", has)) EXCEPT !.lost = TRUE, !.nowhere = OneOther]
\* What it leads to is not there. Beside such a ref Git ends every `gc` with an error, that of the purge too.
OthersLost(at, has)   == [OthersPurge(at, "single", has) EXCEPT !.nowhere = OfSomebody]

SomeOthers ==
  {OthersAlone(at, where, has) : at \in {"tmp", "session"}, where \in {"refused", "packed", "cut"}, has \in BOOLEAN}
  \cup {NoId(OthersAlone("session", "packed", has)) : has \in BOOLEAN}
  \cup {OthersPerson("tmp", TRUE), OthersKeep("session", TRUE), OthersHook("session", TRUE), OthersLost("tmp", TRUE),
        OthersMoved("session", "refused", TRUE), OthersAlone("session", "ruined", TRUE),
        OthersPurge("session", "index", TRUE), OthersBoth(TRUE), MovedPurge}
\* Without locks with one kill, because there are many more orders there. One world has two there as well: a person who goes by
\* an older answer of `repair` needs them (`RepairAgain`).
MoreOthers ==
  LET all(has) == {OthersAlone(at, where, has) : at \in {"tmp", "session", "ledger", "refs"}, where \in Places}
                  \cup {OthersPurge(at, where, has) : at \in {"tmp", "session"},
                                                      where \in {"refused", "packed", "cut", "ruined", "index"}}
                  \cup {OthersMoved(at, where, has) : at \in {"tmp", "session"},
                                                      where \in {"refused", "cut refused", "ruined refused", "index"}}
                  \cup {NoId(OthersAlone("tmp", "refused", has)), NoId(OthersAlone("tmp", "packed", has)),
                        NoId(OthersMoved("refs", "refused", has)),
                        NoId(OthersKeep("refs", has)), OthersKeep("session", has), OthersKeep("ledger", has),
                        OthersPerson("session", has), OthersTwo("session", has), OthersLost("session", has),
                        OthersImport(has), OthersFetch(has), OthersBoth(has), [MovedPurge EXCEPT !.locks = has]}
  IN all(FALSE) \cup {OthersHook("ledger", FALSE)}
     \cup {[x EXCEPT !.kills = 2] : x \in all(TRUE) \cup {OthersSync(TRUE), OthersMoved("session", "refused", FALSE)}}

SmallRemovals == {PurgeImport, PurgeSame, PurgeFetch, PurgeRefused, PersonRefused, PurgeLeft, PurgeLost, NoLocksSame,
                  NoLocksFetch, NoLocksRefused, NoLocksLeft, NoLocksFull, WordImport, WordSync, WordFetch, UnseenHere,
                  UnseenHalf, UnseenFull, LostPackFull, DamagedCopy, DamagedCopyFull, SomebodysPack, WritersPack,
                  SomebodyKeeps} \cup DamagedWorlds \cup SomeOthers
LargeRemovals ==
  {[x EXCEPT !.kills = 2] : x \in SmallRemovals \cup {PurgeHook, PurgePerson, PurgeFull, PurgeHalf, NoLocksPurge,
                              NoLocksImport, NoLocksBoth, NoLocksHalf, WordHook, WordLink, UnseenAll, UnseenNothing, LostPack}}
  \cup {NoLocksDrainGc} \cup MoreOthers
\* Over time. Not where a pack gets no index and is needed: it stays, and `repair` says so. Nor where an object that a ref of
\* gitregister needs has no whole copy, but for a purge alone and without a kill, which takes that ref away. A ref that is not
\* gitregister's goes there when a command has named it. The person says the word where that is needed (`AtLast`).
AtLast(x) == [x EXCEPT !.anyhow = FALSE]
SmallestRemovals == {PurgeLeft, NoLocksPurge, NoLocksRefused, DamagedCopy, EmptyCopy, CutCopy, WordDamaged, SomebodyKeeps,
                     AtLast(OthersAlone("session", "packed", TRUE)), AtLast(NoId(OthersAlone("tmp", "packed", FALSE))),
                     AtLast(OthersAlone("tmp", "ruined", TRUE))}
\* The full gate has them in two parts: what a purge and `transcript --fetch` take away, and `repair --nothing-running` without
\* locks; and damage, with the refs that are not gitregister's.
LongRemovals == {PurgeLeft, PurgeImport, PurgeSame, PurgeHalf, PurgeRefused, NoLocksPurge, NoLocksRefused, NoLocksImport,
                 NoLocksSame, NoLocksFetch, NoLocksBoth, NoLocksLeft, NoLocksHalf, NoLocksFull, WordImport, WordSync, WordLink,
                 WordFetch, UnseenHere, UnseenAll, UnseenHalf, UnseenFull, LostPack}
LongDamage   == (SmallestRemovals \ LongRemovals) \cup (DamagedWorlds \ NothingWhole) \cup
                {[x EXCEPT !.cast = {"purge"}, !.kills = 0] : x \in PurgeRuined} \cup
                {AtLast(x) : x \in {OthersAlone("session", "packed", FALSE), OthersAlone("session", "cut", TRUE),
                                    OthersAlone("session", "cut", FALSE), NoId(OthersAlone("tmp", "packed", TRUE)),
                                    OthersMoved("session", "cut refused", TRUE), OthersMoved("tmp", "refused", FALSE),
                                    OthersKeep("session", FALSE), OthersLost("tmp", FALSE),
                                    OthersPurge("session", "ruined", FALSE), OthersMoved("session", "index", FALSE),
                                    [OthersKeep("tmp", TRUE) EXCEPT !.later = {}]}}

LongWorlds == SmallWorlds \cup {NoLocksRepair, ASyncNoLocks} \cup {[x EXCEPT !.kills = 2] : x \in {ADrain, ASync, AGc}}

\* The promises over time in the fast gate. The full gate has `LongWorlds`, `LongRemovals` and `LongDamage` in a configuration
\* each, because together they take more than the hour that a line of it has. No step leads from one world into another
\* (`Next`), so the three find what one with all of these worlds would find.
SmallestOfAll == SmallestWorlds \cup SmallestRemovals

=============================================================================
