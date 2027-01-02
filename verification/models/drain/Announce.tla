------------------------------ MODULE Announce ------------------------------
\* Drains on a file system without locks, and beside them `repair` and the removal of a purge: each drain and each `repair`
\* announces itself, looks for others, and gives way or waits (DECISIONS D41, D85, D94).
\*
\* WHAT IT MODELS. ARCHITECTURE 5.1: of "Leftovers" the command that announces itself, from "Two drains at once would also
\* fold" to "the ordinary case of a busy lock"; of "Drain", step 3, that state files are replaced and "the events last"; of
\* "The order of `repair`" that it "puts events back", and what `--nothing-running` does with announcements, with a removal
\* and with `here`, steps 1, 4, 5 and 6. Of 5.6 the removal here as far as it is about files: "the session's state files and
\* its events", the mark `here` in the file `purging/<session id>`, and who does it: `purge`, "every `sync` and every
\* `fetch`", "a clone that a tombstone reaches". Of "Packing" that a drain packs, with its two notes in `state/packed`, and that
\* this can take longer than `repair` waits. DECISIONS D41, D85, D87 (point 1), D89 (points 5 and 7), D94 (points 1 to 3), D102
\* (points 2, 3 and 8), and D35 for what "without locks" is. Packets M3-22, M3-23 and M4-8. REQ-CAPTURE-009, REQ-STORE-007,
\* REQ-PRIV-002. All of it as of commit e5e3eff4. (D101 is about refs and changes nothing here.)
\*
\* Where there are locks, `Drain.tla` has one drain at work at a time, and `purge/Purge.tla` has the removal in one hold of
\* the lock. Without locks two commands can be at work at once. The refs of the store are safe then, since Git moves each only
\* from the value that the command has read (`store/Store.tla`). The files in `state/` are not: a drain reads one, adds what
\* the events say, and replaces it.
\*
\* HOW TO READ IT. A hook writes an event and starts a drain (`HookComes`). A command that reads drains first (`ReaderComes`).
\* A drain announces itself by a directory of its own, looks at those of the others, and gives way or goes on. Then it reads
\* the queue and the state, replaces the state, deletes the events, and takes its directory away.
\*   - Somebody types `purge` (`PurgeComes`), or a `sync` or a `fetch` does the removal here again or brings the tombstone
\*     (`SyncComes`). Such a command removes the state files and then the events, whoever is at work, and has no directory.
\*     The removal is not finished then: `note` stays "here".
\*   - Somebody types `repair` (`RepairComes`). It announces itself and waits until those are gone that it saw, and moves the
\*     events that were set aside back into the queue. With `--nothing-running` it takes away what is still there when its
\*     wait is over, does the removal once more, looks at its own directory, says that the removal is finished (`note =
\*     "done"`), and then puts events back.
\*   - A hook's drain that has written and finds nothing more to do can find that the store is due, and packs (`NotesWeight` to
\*     `NotesAgain`). It keeps its directory meanwhile.
\*   - The file with `here` and the tombstone are there before anything goes.
\*   - At any moment a command can be killed, and an hour can pass. The announcement is called `file` here, and in the name of
\*     one promise, because it was a file until D85.
\*
\* WHY IT IS A DIRECTORY (D85, point 1). Of the file D41 said: "A file older than one hour is a killed drain's". It can be
\* that of a drain at work: its machine slept, somebody typed Ctrl-Z, a network file system did not answer, two clocks differ.
\* Another drain then took the file away and did its work. The first one went on and put its older state over the newer one,
\* whose events were gone. That is the fault for which D41 was made, an hour later (`Slept` without the point, 15 states; the
\* program of D41 does it, 20 of 20 times: docs/plan/reports/MODEL-announce.md).
\*
\* Now a drain writes each state file in its own directory first and renames it from there, and who takes a directory away
\* reads nothing before that is done. So "a drain whose directory was taken away replaces nothing any more: its rename finds
\* nothing to rename": the first case of `WritesState`. The look and the replacement are one step of the file system, and no
\* wait and no clock can come between them. What becomes of the state does not rest on the length of the hour: here it can
\* pass at any moment.
\*
\* Without the point every promise holds as long as no drain at work is older than an hour (tried, the two about time too).
\*
\* WHO ENDS A REMOVAL (D94, point 1). By D89 a `purge`, `sync` or `fetch` announced itself, waited, and took `here` out itself
\* when its own directory was still there at its end and the store had no object that nothing reaches. Each half has a trace
\* against it in which no person said anything wrong. Here: a plain `repair` has listed the events that were set aside and
\* stands still for an hour. A purge takes its directory away and removes the events that wait. `repair` goes on and moves an
\* event back to them, which is one rename in `events/` and asks for no directory. The purge removes the events that were set
\* aside, finds its own directory, and says "finished": FinishedHereIsGoneHere, 17 states with all that D89 had, and 12 when
\* it announces nothing. In `store/Store.tla` it is an `import` that has read the ledger before the tombstone and brings the
\* content afterwards. Nobody can see the one or the other. So only `repair --nothing-running` ends a removal: with the
\* person's word neither of them is at work.
\*
\* That costs nothing where the store had content of the session, because then only that command can remove it (D89, point 1).
\* And then a removal without the word needs no announcement, no wait and no look at a directory of its own. What a drain
\* beside it puts back, the end of the removal takes away.
\*
\* WHY THE END OF A REMOVAL LOOKS AT ITS OWN DIRECTORY. Nothing stops a removal as a rename stops a replacement. A `repair
\* --nothing-running` that stood still for an hour goes on beside a drain that has taken its directory away, and that drain
\* puts state files back. (A hook comes whatever a person said.) So it looks when everything is removed. A directory that is
\* there then was there all the time. Who came later gave way; and who comes after that look knows of the tombstone. So one
\* look is enough, and the hour may pass between the look and the word (it does here).
\*
\* WHY A DRAIN THAT HAS PACKED BEGINS ANEW (in no packet yet; proposed for M3-22 and M3-23). `repair` waits for 10 seconds. A
\* round is over well before that, unless its drain stands still. A packing is not: from about 900 MiB of packs on it takes
\* longer (D102, "What it costs"). So the wait can end while a hook's drain packs, and `repair --nothing-running` takes its
\* directory away. As long as the `git gc` works that does no harm: Git refuses a second one, and `repair` ends there
\* (`AsksForGc`). But the `gc` can end just before that question, and then `repair` goes on. When the drain goes on as well,
\* because an event came during its packing, it does a round beside `repair`, and neither of them knows. Its state files are
\* safe: its rename finds nothing. What it has in the store `repair` takes for leftovers (D94, "Not closed"; `store/Store.tla`).
\* That is WhoWorksHasItsPlace, 24 states, with two hooks and without a kill, an hour or a wrong word.
\*
\* So a drain without locks that finds something to do after its packing takes its directory away and begins as one that a hook
\* has just started: it announces itself, looks, and gives way to a `repair` that is there (`NotesAgain`). And when the rename
\* of its second note finds nothing, it ends, as after every such rename (D85, point 1). Packet M3-23 says of that note that a
\* failure "changes nothing of how the drain ends"; read like that, without locks, it is the same fault, 24 states.
\*
\* What `repair` does in the store beside a drain that still packs is not here. On a changed copy of `Store.tla` in which the
\* wait can end at any moment of a packing nothing is lost (docs/plan/reports/MODEL-sharing.md has the trial).
\*
\* WHY `repair` WAITS (D94, point 3). It keeps its directory until those are gone that it saw at its first look. Who comes
\* later sees it and gives way, so the wait has an end, also beside an agent whose hooks come one after another. A person
\* typed it, and when it gives way at once it can lose every time (a loop of 19 or 20 states). A directory that a killed
\* command left is in the way for an hour, and only `--nothing-running` takes it away earlier, after its wait.
\*
\* LEFT OUT, AND WHY THAT IS SAFE. "Tried", here and below, means: on a changed copy of this file, for all promises but those
\* about time, in the worlds of `Announce.cfg` and `Announce.full.cfg`, or in those of the two configurations with a removal.
\*   - The store: see above.
\*   - What the state files say. One `state` stands for all of them (`sessions/`, `tried`, `captured/`, `facts/`), and an
\*     event is in it or not. A drain that loses its announcement between two of them leaves what one leaves that was killed
\*     there, and `Drain.tla` has that. `tried` is no sum of events. So `WhoWritesHasSeenWhatIsThere` asks for more than that
\*     no event is lost. A drain that knows of a tombstone writes `sessions/` only, so for a purge there is `facts` beside it,
\*     which stands for `captured/` and `facts/`.
\*   - That a listing takes time. What is there from its beginning to its end is shown, and no more is needed: a drain that
\*     looks at one directory after another, in any order, and takes the old ones away after that, breaks no promise (tried in
\*     the worlds of `Announce.cfg`).
\*   - The single steps of the file system: a drain writes a file in its directory, then renames it; who takes a directory
\*     away removes what is in it, then the directory, and can fail at that. As steps of their own they break no promise
\*     (tried, without the one about the killed drain) as long as "when that fails, the drain gives way". Where it goes on
\*     instead, NoEventIsLost fails (21 states). A directory that nobody can remove keeps every drain away until a person
\*     removes it.
\*   - That a file is there whole or not at all, by a temporary name that no other writer has. The directory gives that to a
\*     drain. Two hooks share one name today and can lose an event by it (M7-5, item 29; packet M3-22, point 1).
\*   - Whose clock says that an hour has passed. Here it can pass at any moment, for one drain and not for another. "The time
\*     that the file system gives" a directory is that of the last change in it, so one that is old can become young again:
\*     with who replaces a state file, and with who begins to take it away. That breaks no promise (tried, with the steps
\*     above).
\*   - That a reader leaves alone what came after its first look. A drain that fails: it ends and takes its directory away,
\*     and when it cannot do that either it leaves what a killed one leaves. A `state/drains/` that cannot be read or has too
\*     many entries: then nobody works. A power cut, which `Drain.tla` has. `pause`, `status`, the deletion of the register.
\*   - That a drain reads `tried` once and keeps it for all its rounds. A state that is read once and kept breaks no promise
\*     (tried).
\*   - The drain of `repair`: one more reader, which announces itself when the directory of `repair` is gone. And that its
\*     events go back into the queue in one listing; one that is set aside later waits for the next `repair`.
\*   - When a store is due, and what the number in `state/packed` is: `store/Due.tla`. Here it can be due `w.packs` times,
\*     whenever a drain asks. That the packing fails, or that the drain cannot write its first note for another reason than a
\*     directory that is gone: it goes on as after one that got through. What the `git gc` does to the store, and the one of a
\*     killed drain, which goes on: `store/Store.tla`.
\*   - What a removal does to refs and objects, and the rest of the six steps of `repair --nothing-running`:
\*     `store/Store.tla`. There `here` leaves the file only when the store has no "object that no ref of gitregister reaches"
\*     (5.6). That can keep the word "finished" back, and never brings it early.
\*   - What `Purge.tla` has, with locks: a kill between the file and the tombstone, which are one step here, and the remotes
\*     in the file. THIS IS A GAP: without locks two commands can replace that file at once, and no model has it. (Packet M4-8
\*     has the file read again right before `here` is taken out. That makes the gap small and does not close it.)
\*   - `import`. It announces nothing, and so it "writes no `state/captured/<id>`" where there are no locks (D89, point 5).
\*     With that file FinishedHereIsGoneHere fails when a removal ends itself, 8 states, without a kill or an hour; and when
\*     only the person's word ends it, it holds, as long as no `import` is at work then. So now the rule is for a wrong word.
\*   - A step of the removal that fails: `here` stays, as after a kill. Other sessions: a removal touches no file of theirs.
\*     The drain with which `purge` begins: one more reader, whose directory is gone before the removal begins.
\*
\* SMALL NUMBERS, AND WHY THEY STILL SHOW THE FAULTS. The fault of D41 needs two drains and two events. Here are up to three
\* events, which wait or which hooks bring, and up to four drains at once. Two kills at most, and two drains that are older
\* than an hour. In the worlds with a removal there is one session, the one that is purged, with one event that waits, one
\* hook that comes before the tombstone or after it or an event that was set aside, one command that reads, and `repair`. That
\* gives a removal every neighbour it can have: a drain at work, one that stands still, one that was killed, one that comes
\* late, a `repair` that puts events back, another removal. One packing is enough (`packs`), because after it a drain is a new
\* one. It is the drain of a hook that packs, and in `Packing` and `Packed` another hook comes meanwhile. In these worlds, but
\* for the one with an hour, nothing else that a drain does takes as long as `repair` waits (`quick`). In all others the wait
\* can end at any moment.
\*
\* THE CONFIGURATIONS.
\*   Announce.cfg            fast   drains alone, `SmallWorlds`, with the promises about time
\*   Announce.purge.cfg      fast   `repair` and the removal, `SmallRemovals`, the promises about states and steps
\*   Announce.ends.cfg       fast   the same over time, `RemovalsInTime`
\*   Announce.full.cfg       full   as Announce.cfg, `LargeWorlds`
\*   Announce.purge.full.cfg full   as Announce.purge.cfg, `LargeRemovals`
\*
\* FAIRNESS, AND WHAT GIVES IT IN THE PRODUCT.
\*   - A drain or a removal that runs goes on: the operating system. For one that slept or was stopped that can be hours
\*     later.
\*   - Time passes.
\*   - While events wait somebody comes: a later hook, or a command that reads. Where they come one after another this is
\*     enough, and no luck is needed: who finds nobody does the work.
\*   - While a removal is not finished somebody types `repair --nothing-running`, because `purge`, `sync` and `fetch` end with
\*     status 2 and name it, and nobody else is at work then. No drain finishes a removal.
\*   - While an event is set aside somebody types `repair`; `status` counts such events.
\*   - Where two come again and again AT THE SAME TIME, luck is needed (`w.luck`), because both can give way each time, and
\*     "the events wait for the next hook or the next reader that comes alone". Nothing in the product makes one come alone,
\*     only chance. It takes two pieces of luck: that one goes away before the other has announced itself, and that one looks
\*     before the other has. Where one of the two is missing the events can wait for ever (table below). The worlds with a
\*     removal hold without them.
\*   - A person who has been told so starts nothing but `repair --nothing-running`, and waits for a moment in which nothing
\*     else runs. The worlds with `luck` have that for a removal. Without it a `purge`, a plain `repair` and a reader that
\*     come one after another for ever leave no such moment (ARemovalIsFinished, a loop of 37 states).
\*   - Kills are finite in number, and so are commands that get older than an hour. (Where two clocks are always more than an
\*     hour apart there is no end to them. No event is lost then either, tried in the worlds of `Announce.cfg`, but two that
\*     keep coming at the same time take each other's directory away for ever.)
\*
\* WHY THE RULES ARE THERE. Each taken back, the others as they are: the promises that fail, and after each the length of the
\* trace, in states. (With two workers it can differ by one or two. For the promises about time it differs from run to run by
\* more, because TLC does not look for the shortest trace there.)
\*   drains
\*   nobody gives way                                     NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 14
\*   a drain looks first and announces itself after that  NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 15
\*   it reads the queue and the state before it looks     WhoWritesHasSeenWhatIsThere 13, NoEventIsLost 15
\*   its directory goes before it has replaced the state  EveryEventIsTaken 14; without D85 point 1 NoEventIsLost 14
\*   the events go before the state is replaced           NoEventIsLost 7
\*   an announcement counts whatever its age              AKilledDrainIsInTheWayForAnHour 7, EveryEventIsTaken 8
\*   an announcement goes whatever its age                WhoGivesWayTouchesNothing 6
\*   a drain that gives way leaves its directory          NoFileWithoutItsDrain 7, EveryEventIsTaken 14
\*   a drain that gives way does the work all the same    WhoGivesWayTouchesNothing 7, WhoWritesHasSeenWhatIsThere 10
\*   a drain that ends leaves its directory               NoFileWithoutItsDrain 9
\*   without D85 point 1 (the text of D41)                NoTwoFoldAtOnce 8, WhoWritesHasSeenWhatIsThere 13, NoEventIsLost 15
\*   of D85 point 1, that nothing is read before the old  NoTwoFoldAtOnce 8, WhoWritesHasSeenWhatIsThere 13
\*     announcement is gone
\*   of D85 point 1, that "the names never come again"    NoTwoFoldAtOnce 10, WhoWritesHasSeenWhatIsThere 15, NoEventIsLost 17
\*   one drain has a lock, which the others cannot see,   NoTwoFoldAtOnce 6, WhoWritesHasSeenWhatIsThere 11, NoEventIsLost 13
\*     and announces nothing
\*   a drain that runs need not go on                     EveryEventIsTaken 12, ADrainEnds 17
\*   nobody has to come                                   EveryEventIsTaken 13
\*   no time has to pass                                  EveryEventIsTaken 15
\*   the first piece of luck; the second; both            EveryEventIsTaken 18; EveryEventIsTaken 17; EveryEventIsTaken 16
\*   `repair` and the removal
\*   a removal ends itself                                FinishedHereIsGoneHere 12
\*   `repair --nothing-running` announces nothing         FinishedHereIsGoneHere 16
\*   it does not look at its own directory at the end     FinishedHereIsGoneHere 19
\*   it looks, but before it removes the events           FinishedHereIsGoneHere 19
\*   `repair` goes on beside those that it sees           NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 11, NoEventIsLost 13,
\*                                                        FinishedHereIsGoneHere 18
\*   a removal takes the events that were set aside       FinishedHereIsGoneHere 39
\*     before those that wait
\*   it forgets the events that were set aside            FinishedHereIsGoneHere 16
\*   D85 point 1 is not there for a drain                 WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 14,
\*                                                        FinishedHereIsGoneHere 19
\*   a drain writes `captured/` and `facts/` also for a   FinishedHereIsGoneHere 23
\*     session that it knows to be purged
\*   `repair` puts events back and announces nothing      NoEventIsLost 11, WhoWritesHasSeenWhatIsThere 17
\*   the promise without D87 point 1: no event at all;    17; 23
\*     no state file at all
\*   a drain goes on in its place after it has packed     WhoWorksHasItsPlace 24
\*   its second note finds no directory, and it goes on   WhoWorksHasItsPlace 24
\*   nobody types `repair --nothing-running`              ARemovalIsFinished 17
\*   nobody types a plain `repair`                        WhatWasSetAsideComesBack 11
\*   no time has to pass                                  EveryEventIsTaken 7, WhatWasSetAsideComesBack 13
\* What the rules are about does happen here: two drains both give way (8 states), and a rename finds nothing to rename (10).
\* `repair --nothing-running` finds its own directory gone (14), or loses it between its look and its word (15). A plain
\* `repair` moves an event back when the tombstone is there (8), and a drain that knows of the tombstone writes the one file
\* (7).
\*
\* OTHER WAYS TO CLOSE THE HOUR (tried; D85 has them as alternatives). A drain that looks at the clock before it replaces a
\* file, and ends when half an hour is over: enough as long as the time between that look and the replacement and the
\* difference of the two clocks are less than the other half hour together; otherwise NoEventIsLost fails (17 states). A drain
\* that looks whether its announcement is still there: NoEventIsLost fails (17 states), because a whole other drain can come
\* between that look and the replacement.
\*
\* ANOTHER WAY FOR A REMOVAL (tried). It ends itself, as D89 had it, and `repair` moves an event back by way of its own
\* directory, so that the rename finds nothing when that is gone. Between the two renames a drain can set the event aside once
\* more, and `repair` then takes it away: NoEventIsLost, 25 states.
\*
\* WHAT NO RULE HERE CLOSES (M7-5, item 94). A listing that does not show what another machine has just made, and a rename out
\* of a directory that is gone and does not fail: D41 and D85 rest on the two. A file system that has locks for one machine
\* and none for another (the table: one drain has a lock).
EXTENDS Naturals

CONSTANT Worlds

Hooks == {"start", "stop", "end"}   \* each writes one event about one session, which has its name, and starts a drain
Readers == {"show", "log"}          \* commands that read; each comes again and again while events wait
Drains == Hooks \cup Readers
\* Commands that a person waits for. "purge" and "sync", which is `fetch` too, do the removal here of 5.6 for that session.
\* "repair" puts events back. Where the person typed `--nothing-running` it does the removal as well, and ends it.
Askers == {"purge", "sync", "repair"}
Commands == Drains \cup Askers
Events == Hooks

VARIABLES
  w,      \* the world
  pc,     \* where each command is
  view,   \* what each drain has read: the events, the state, whether the ledger said that the session is purged, and which of
          \* the events fail this time. Of `repair`: the events that were set aside, the state, and in `knows` whether the
          \* person typed `--nothing-running`
  file,   \* the announcement of each command, its directory in `state/drains/`: "none", "young", or "old" when it is older
          \* than an hour
  left,   \* the directories there of commands that were killed: {}, {"young"}, {"old"} or both. Two of one age are one here
  sees,   \* whom a `repair` that waits saw at its first look and who is still there; "killed" stands for `left`
  queue,  \* the events that wait
  state,  \* the events that the state files know of; for a session that is purged, those that `state/sessions/<id>` knows of
  came,   \* all events that ever came
  kills, hours,   \* how many kills, and hours that are over for a command at work, can still come
  packs,  \* how often a drain can still find that the store is due to be packed
  \* The purge. In a world without one these stay as they are at the start, all but `facts`.
  tomb,   \* whether the ledger of this clone has the purge tombstone of the session
  note,   \* the file `purging/<session id>`: "none"; "here" while it has the mark that the removal here is not finished; "done"
          \* when the mark is out of it, or the file is gone
  facts,  \* whether a file is there that only a capture writes: `state/captured/<id>`, `state/facts/<id>`
  aside,  \* the events that were set aside, in `events/failed/`
  late    \* the events that came after the tombstone. No step reads it

vars == <<w, pc, view, file, left, sees, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>
ofPurge == <<sees, tomb, note, facts, aside, late>>

Nothing == [events |-> {}, state |-> {}, knows |-> FALSE, fails |-> {}]

Init ==
  /\ w \in Worlds
  /\ pc = [d \in Commands |-> "off"]
  /\ view = [d \in Commands |-> Nothing]
  /\ file = [d \in Commands |-> "none"]
  /\ left = {} /\ sees = {}
  /\ queue = w.waiting /\ came = w.waiting \cup w.failed /\ state = {}
  /\ kills = w.kills /\ hours = w.hours /\ packs = w.packs
  /\ tomb = FALSE /\ note = "none" /\ facts = FALSE /\ aside = w.failed /\ late = {}

Goes(d, to) == pc' = [pc EXCEPT ![d] = to]

-----------------------------------------------------------------------------
\* Who comes.

\* "Hooks do one thing: write an event file and start `gitregister drain` detached".
HookComes(h) ==
  /\ h \in w.hooks \ came
  /\ queue' = queue \cup {h} /\ came' = came \cup {h}
  /\ late' = IF tomb THEN late \cup {h} ELSE late
  /\ Goes(h, "begun")
  /\ UNCHANGED <<w, view, file, left, sees, state, kills, hours, packs, tomb, note, facts, aside>>

\* "The commands that answer from the store [...] drain first". One that finds an empty queue is no drain.
ReaderComes(r) ==
  /\ r \in w.readers /\ pc[r] = "off" /\ queue # {}
  /\ Goes(r, "begun")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* "A queue with nothing to do is learned from the file system alone, with no Git process and no lock."
FindsNothing(d) ==
  /\ pc[d] = "begun" /\ queue = {}
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* Somebody runs `purge` for the session, and again as long as the removal here is not finished. "A removal (`purge`, `scrub`,
\* and every `sync` and `fetch` that does the removal here) announces nothing and waits for nobody" (5.1). Somebody can type
\* it also while `repair --nothing-running` is at work, against what the person said. In a world with `luck` the person starts
\* nothing but that command once a removal has said that it is needed.
HasWord == view["repair"].knows

PurgeComes ==
  /\ "purge" \in w.askers /\ pc["purge"] = "off" /\ note # "done"
  /\ w.luck => note = "none"
  /\ Goes("purge", "buries")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* "Every `sync` and every `fetch` do the removal here again before anything else". And in a world without `purge` the
\* tombstone comes with a `sync` from another clone: "it writes the file: `here`, [...]. Then the merge, the removal here".
\* No drain touches the file, and the merge moves a ref.
SyncComes ==
  /\ "sync" \in w.askers /\ pc["sync"] = "off"
  /\ \/ note = "here" /\ UNCHANGED <<note, tomb>>
     \/ note = "none" /\ "purge" \notin w.askers /\ note' = "here" /\ tomb' = TRUE
  /\ w.luck => note = "none"
  /\ Goes("sync", "buries")
  /\ UNCHANGED <<w, view, file, left, sees, queue, state, came, kills, hours, packs, facts, aside, late>>

\* Somebody runs `repair` while events are set aside, or because a removal said that only `repair --nothing-running` ends it.
\* "With that option the person says that no other gitregister or Git command is at work", which is true here. (But a hook comes
\* whatever a person said.)
RepairComes(word) ==
  /\ "repair" \in w.askers /\ pc["repair"] = "off"
  /\ IF word THEN note = "here" /\ \A d \in Commands : pc[d] = "off" ELSE aside # {} /\ (w.luck => note # "here")
  /\ view' = [view EXCEPT !["repair"] = [Nothing EXCEPT !.knows = word]]
  /\ Goes("repair", "begun")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

-----------------------------------------------------------------------------
\* It announces itself and looks around.

\* A directory of `gone` is not there any more, so nobody waits for it. (A later one of the same command has another name.)
NobodyWaitsFor(gone) == sees' = sees \ gone

\* "So a drain there announces itself first [...]: it makes a directory with a name of its own in `state/drains/`". So does
\* `repair`, because it changes what a drain replaces.
Announces(d) ==
  /\ pc[d] = "begun"
  /\ file' = [file EXCEPT ![d] = "young"]
  /\ Goes(d, "looks")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

Neighbours(d) == {x \in Commands \ {d} : file[x] = "young"} \cup (IF "young" \in left THEN {"killed"} ELSE {})
SomebodyIsThere(d) == Neighbours(d) # {}
Old(d) == {x \in Commands \ {d} : file[x] = "old"} \cup (IF left = {"old"} THEN {"killed"} ELSE {})

\* What it does first when it has found nobody. With the person's word it "makes sure that no `git gc` is at work" (step 2);
\* that is a step here only where a drain can pack.
Begins == IF ~HasWord THEN "gathers" ELSE IF w.packs = 0 THEN "buries" ELSE "asks"

\* It "lists `state/drains/`, and ends without touching anything when it sees that of another drain that is younger than one
\* hour". One that is older "is that of a killed drain, or of one that stood still [...]. Any drain takes it away before it
\* reads anything: first what is in it, then the directory". The look and the taking away are one step here. A drain that gives
\* way takes the old ones away too; if it did not, no promise would break (tried).
LooksAround(d) ==
  /\ pc[d] = "looks"
  /\ file' = [x \in Commands |-> IF x # d /\ file[x] = "old" THEN "none" ELSE file[x]]
  /\ left' = left \ {"old"}
  /\ IF d \in Drains
       THEN Goes(d, IF SomebodyIsThere(d) THEN "leaves" ELSE "reads") /\ NobodyWaitsFor(Old(d))
       ELSE Goes(d, IF SomebodyIsThere(d) THEN "waits" ELSE Begins) /\ sees' = Neighbours(d)
  /\ UNCHANGED <<w, view, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>

\* The `git gc` of this drain is at work. A killed command is in `sees` by the word "killed".
Packs(x) == x \in {"killed"} \cup {d \in Drains : pc[d] = "packs"}

\* "`repair` does not give way at once: it keeps its directory and waits, 10 seconds at most as for a busy lock, until those
\* are gone that it saw at its first look; who comes later sees it and gives way" (5.1; D94, point 3). One that gets older
\* than an hour meanwhile is taken away like any other. There is no clock here, so it can give up at any moment. In a world
\* with `luck` it does so only where the wait does not end by itself: for one that was killed.
Waits ==
  /\ pc["repair"] = "waits"
  /\ \/ /\ sees = {}
        /\ Goes("repair", Begins) /\ UNCHANGED <<file, left, sees>>
     \/ /\ Old("repair") # {}
        /\ file' = [x \in Commands |-> IF x # "repair" /\ file[x] = "old" THEN "none" ELSE file[x]]
        /\ left' = left \ {"old"}
        /\ NobodyWaitsFor(Old("repair")) /\ UNCHANGED pc
     \/ /\ sees # {} /\ (w.luck => \E x \in sees : Packs(x)) /\ (w.quick => \A x \in sees : Packs(x))
        /\ IF HasWord THEN Goes("repair", "takes") /\ UNCHANGED sees ELSE Goes("repair", "leaves") /\ sees' = {}
        /\ UNCHANGED <<file, left>>
  /\ UNCHANGED <<w, view, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>

\* With `--nothing-running` it "only then takes away what is left of these" (5.1, "The order of `repair`", step 1). For the
\* files here it would be as good to take all away at once (tried), and for the store it is not: one of them can be that of a
\* drain at work, which came after the person had typed the command, or which the person did not see (`store/Store.tla`).
TakesTheRestAway ==
  /\ pc["repair"] = "takes"
  /\ file' = [d \in Commands |-> IF d \in sees THEN "none" ELSE file[d]]
  /\ left' = IF "killed" \in sees THEN {} ELSE left
  /\ NobodyWaitsFor(sees)
  /\ Goes("repair", Begins)
  /\ UNCHANGED <<w, view, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>

\* Step 2: "when there is a `gc.pid` it runs `git gc` [...]. Git [...] refuses beside one that lives, so when a `gc.pid` is
\* there afterwards, the command ends with status 2 and has removed nothing else". (The `gc` of a killed command: `Store.tla`.)
AsksForGc ==
  /\ pc["repair"] = "asks"
  /\ Goes("repair", IF \E d \in Drains : Packs(d) THEN "ends" ELSE "buries")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* "Two drains that start in the same instant both give way; the events wait for the next hook or the next reader that comes
\* alone". "A `repair` that has to give way ends as one that meets a busy lock, with status 2", and has written nothing.
GivesWay(d) ==
  /\ pc[d] = "leaves"
  /\ file' = [file EXCEPT ![d] = "none"] /\ NobodyWaitsFor({d})
  /\ Goes(d, "off") /\ view' = [view EXCEPT ![d] = Nothing]
  /\ UNCHANGED <<w, left, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>

-----------------------------------------------------------------------------
\* A drain works.

\* It looks at the queue and asks the ledger whether the session is purged, in each round.
ReadsQueue(d) ==
  /\ pc[d] \in {"reads", "reads more"} /\ d \in Drains
  /\ view' = [view EXCEPT ![d].events = queue, ![d].knows = tomb /\ queue # {}]
  /\ \/ Goes(d, IF queue = {} THEN "ends" ELSE "folds") /\ UNCHANGED packs
     \/ pc[d] = "reads more" /\ queue = {} /\ packs > 0 /\ packs' = packs - 1 /\ Goes(d, "notes")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

\* An event fails when its transcript cannot be read, for one (`w.fails`): then the state does not get to know of it.
ReadsState(d) ==
  /\ pc[d] = "folds"
  /\ \E bad \in IF w.fails THEN SUBSET view[d].events ELSE {{}} : view' = [view EXCEPT ![d].state = state, ![d].fails = bad]
  /\ Goes(d, "writes")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* "What it replaces in `state/` it writes in its own directory first and renames from there." The first case: "A drain whose
\* directory was taken away replaces nothing any more: its rename finds nothing to rename, it ends, and its events stay."
\* Of a session that it knows to be purged it writes one file: it notes "in `state/sessions/<id>` that the session is at work".
WritesState(d) ==
  /\ pc[d] = "writes"
  /\ IF file[d] = "none"
       THEN /\ Goes(d, "ends")
            /\ view' = [view EXCEPT ![d] = Nothing]
            /\ UNCHANGED <<state, facts>>
       ELSE /\ state' = view[d].state \cup (view[d].events \ view[d].fails)
            /\ facts' = (facts \/ ~view[d].knows)
            /\ Goes(d, "deletes")
            /\ view' = [view EXCEPT ![d].state = {}, ![d].knows = FALSE]
  /\ UNCHANGED <<w, file, left, sees, queue, came, kills, hours, packs, tomb, note, aside, late>>

\* "[...] and the events last." One after another. Another drain may have deleted one before: what it asked for is in the state.
\* An event that failed three times is "moved to `events/failed/`" in place of that; here one time is enough. It is a rename in
\* `events/`, so a drain without its directory does it too.
\* "A drain that a hook started then takes what came meanwhile", and a reader "starts no round for events that came later".
DeletesEvent(d) ==
  /\ pc[d] = "deletes"
  /\ \E e \in view[d].events :
       /\ queue' = queue \ {e}
       /\ aside' = aside \cup (view[d].fails \cap queue \cap {e})
       /\ view' = [view EXCEPT ![d].events = @ \ {e}, ![d].fails = @ \ {e}]
       /\ Goes(d, IF view[d].events # {e} THEN "deletes" ELSE IF d \notin Hooks THEN "ends"
                 ELSE IF w.packs = 0 THEN "reads" ELSE "reads more")
  /\ UNCHANGED <<w, file, left, sees, state, came, kills, hours, packs, tomb, note, facts, late>>

\* A drain that a hook started asks "when it has written, nothing is left to do" whether the store is due to be packed (D102,
\* point 2), and `store/Due.tla` says when it is. Here it can be so each time that the queue is empty, `w.packs` times in all.
\* "A drain that is due writes [the note] before anything else that belongs to packing, and again when that has ended, well or
\* not. When it cannot be written before, nothing is packed" (point 3). The note is one more file in `state/`, so it goes there
\* by way of the drain's own directory, and when that is gone the rename finds nothing and the drain ends.
NotesWeight(d) ==
  /\ pc[d] = "notes"
  /\ Goes(d, IF file[d] = "none" THEN "ends" ELSE "packs")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* The `git gc`: seconds, and more than the 10 for which `repair` waits "from about 900 MiB of packs on" (D102, "What it
\* costs"). The drain keeps its directory, so who comes meanwhile gives way, and its event waits.
GcEnds(d) ==
  /\ pc[d] = "packs" /\ Goes(d, "notes again")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* So the drain looks at the queue again. Without locks it does not go on with what has come: it begins anew, as a drain that
\* a hook has just started. A `repair --nothing-running` can have waited for it all the time, and takes its directory away in
\* the next moment.
NotesAgain(d) ==
  /\ pc[d] = "notes again"
  /\ IF file[d] = "none" \/ queue = {}
       THEN Goes(d, "ends") /\ UNCHANGED <<file, sees>>
       ELSE Goes(d, "begun") /\ file' = [file EXCEPT ![d] = "none"] /\ NobodyWaitsFor({d})
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>

\* It makes its directory once, "and takes it away when it ends".
Ends(d) ==
  /\ pc[d] = "ends"
  /\ file' = [file EXCEPT ![d] = "none"] /\ NobodyWaitsFor({d})
  /\ Goes(d, "off") /\ view' = [view EXCEPT ![d] = Nothing]
  /\ UNCHANGED <<w, left, queue, state, came, kills, hours, packs, tomb, note, facts, aside, late>>

-----------------------------------------------------------------------------
\* The removal here.

\* `purge` writes the file `purging/<session id>` with "the mark that the removal here is not finished (`here`)", and then the
\* tombstone. The two are one step here. `sync` has both, and reads the file again: another command can have finished meanwhile.
Buries(r) ==
  /\ pc[r] = "buries"
  /\ IF r = "purge"
       THEN note' = "here" /\ tomb' = TRUE /\ Goes(r, "clears")
       ELSE /\ UNCHANGED <<note, tomb>>
            /\ Goes(r, IF note = "here" THEN "clears" ELSE IF r = "repair" THEN "gathers" ELSE "ends")
  /\ UNCHANGED <<w, view, file, left, sees, queue, state, came, kills, hours, packs, facts, aside, late>>

\* It deletes "the session's state files and its events". Nothing stops a removal, also not that of a `repair` whose directory
\* was taken away.
RemovesState(r) ==
  /\ pc[r] = "clears"
  /\ state' = {} /\ facts' = FALSE
  /\ Goes(r, "drops")
  /\ UNCHANGED <<w, view, file, left, sees, queue, came, kills, hours, packs, tomb, note, aside, late>>

\* "First those in `events/` and then those in `events/failed/`": a drain that lost its directory can still move one into the
\* second while the removal is in the first (5.6; D89, point 7). A `purge`, `sync` or `fetch` ends there, and `here` stays:
\* "without locks no removal says that it is finished here" (5.1; D94, point 1). Only `repair --nothing-running` takes it out,
\* because only then nobody is at work behind the removal: no `repair` that stood still for an hour and now moves an event
\* back, which is a rename the other way, and no `import` that has read the ledger before the tombstone (`store/Store.tla`).
RemovesEvents(r) ==
  /\ \/ pc[r] = "drops" /\ queue' = {} /\ Goes(r, "drops more") /\ UNCHANGED aside
     \/ pc[r] = "drops more" /\ aside' = {} /\ Goes(r, IF r = "repair" THEN "checks" ELSE "ends") /\ UNCHANGED queue
  /\ UNCHANGED <<w, view, file, left, sees, state, came, kills, hours, packs, tomb, note, facts, late>>

\* "Only `repair --nothing-running` takes it out, when its own directory is still there at its end" (5.1): that is when it has
\* removed everything, and before the rest of the command.
LooksAtItsOwn ==
  /\ pc["repair"] = "checks"
  /\ Goes("repair", IF file["repair"] = "none" THEN "ends" ELSE "says")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

SaysFinished ==
  /\ pc["repair"] = "says"
  /\ note' = "done"
  /\ Goes("repair", "gathers")
  /\ UNCHANGED <<w, view, file, left, sees, queue, state, came, kills, hours, packs, tomb, facts, aside, late>>

-----------------------------------------------------------------------------
\* `repair` puts events back.

\* It lists `events/failed/` and reads `state/tried`, which has how often each event was tried.
Gathers ==
  /\ pc["repair"] = "gathers"
  /\ view' = [view EXCEPT !["repair"].events = aside, !["repair"].state = state]
  /\ Goes("repair", IF aside = {} THEN "ends" ELSE "counts")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* It takes them out of `state/tried`, which it replaces as a drain replaces a state file.
WritesTried ==
  /\ pc["repair"] = "counts"
  /\ IF file["repair"] = "none"
       THEN Goes("repair", "ends") /\ view' = [view EXCEPT !["repair"] = Nothing] /\ UNCHANGED state
       ELSE Goes("repair", "puts") /\ view' = [view EXCEPT !["repair"].state = {}] /\ state' = view["repair"].state
  /\ UNCHANGED <<w, file, left, queue, came, kills, hours, packs>> /\ UNCHANGED ofPurge

\* It moves each event back into `events/`, by one rename, whether its directory is still there or not. One that somebody has
\* taken away meanwhile it does not find.
PutsBack ==
  /\ pc["repair"] = "puts"
  /\ \E e \in view["repair"].events :
       /\ queue' = queue \cup ({e} \cap aside) /\ aside' = aside \ {e}
       /\ view' = [view EXCEPT !["repair"].events = @ \ {e}]
       /\ Goes("repair", IF view["repair"].events # {e} THEN "puts" ELSE "ends")
  /\ UNCHANGED <<w, file, left, sees, state, came, kills, hours, packs, tomb, note, facts, late>>

-----------------------------------------------------------------------------
\* What can go wrong.

\* "On such a file system a drain that is killed delays capture by up to one hour" (D41).
Kill(d) ==
  /\ kills > 0 /\ pc[d] # "off"
  /\ kills' = kills - 1
  /\ Goes(d, "off")
  /\ view' = [view EXCEPT ![d] = Nothing]
  /\ file' = [file EXCEPT ![d] = "none"]
  /\ left' = left \cup ({file[d]} \ {"none"})
  /\ sees' = IF d = "repair" THEN {} ELSE IF d \in sees THEN (sees \ {d}) \cup {"killed"} ELSE sees
  /\ UNCHANGED <<w, queue, state, came, hours, packs, tomb, note, facts, aside, late>>

\* A command at work is older than an hour: it replaced nothing for so long, or it "stood still (a machine that slept, a program
\* that was stopped, a file system that did not answer)". Its clock or another says so.
AnHourPassesFor(d) ==
  /\ hours > 0 /\ file[d] = "young"
  /\ hours' = hours - 1
  /\ file' = [file EXCEPT ![d] = "old"]
  /\ UNCHANGED <<w, pc, view, left, queue, state, came, kills, packs>> /\ UNCHANGED ofPurge

\* "The hour only says how long a killed drain is in the way." Its directory is older than the kill, so the hour is over at the
\* latest an hour after the kill.
AnHourPassesForTheKilled ==
  /\ "young" \in left
  /\ left' = (left \ {"young"}) \cup {"old"}
  /\ UNCHANGED <<w, pc, view, file, queue, state, came, kills, hours, packs>> /\ UNCHANGED ofPurge

-----------------------------------------------------------------------------
Step(d) ==
  \/ Announces(d) \/ LooksAround(d) \/ GivesWay(d) \/ Ends(d)
  \/ d \in Drains /\ (FindsNothing(d) \/ ReadsQueue(d) \/ ReadsState(d) \/ WritesState(d) \/ DeletesEvent(d))
  \/ d \in Drains /\ (NotesWeight(d) \/ GcEnds(d) \/ NotesAgain(d))
  \/ d \in Askers /\ (Buries(d) \/ RemovesState(d) \/ RemovesEvents(d))
  \/ d = "repair" /\ (Waits \/ TakesTheRestAway \/ AsksForGc \/ LooksAtItsOwn \/ SaysFinished \/ Gathers \/ WritesTried \/ PutsBack)

Finished ==
  /\ \A d \in Commands : pc[d] = "off"
  /\ queue = {} /\ w.hooks \subseteq came
  /\ w.askers \cap {"purge", "sync"} # {} => note = "done"
  /\ "repair" \in w.askers => aside = {}
  /\ UNCHANGED vars

Next ==
  \/ \E h \in Hooks : HookComes(h)
  \/ \E r \in Readers : ReaderComes(r)
  \/ PurgeComes \/ SyncComes \/ RepairComes(TRUE) \/ RepairComes(FALSE)
  \/ \E d \in Commands : Step(d) \/ Kill(d) \/ AnHourPassesFor(d)
  \/ AnHourPassesForTheKilled
  \/ Finished

\* The header says what gives each part. Where no `repair` runs there are drains alone, and they need luck (`SpecOfDrains`).
\* The worlds with a removal need none, but somebody who types `repair`, with the option and without it. TLC takes twice the
\* time for each `SF`, so each of the two has only its own.
GoOn ==
  /\ \A d \in Commands : WF_vars(Step(d))
  /\ \A r \in Readers : WF_vars(ReaderComes(r))
  /\ WF_vars(AnHourPassesForTheKilled)
Luck ==
  /\ SF_vars(w.luck /\ \E d \in Commands : GivesWay(d) /\ ~SomebodyIsThere(d))
  /\ SF_vars(w.luck /\ \E d \in Commands : LooksAround(d) /\ ~SomebodyIsThere(d))

SpecOfDrains == Init /\ [][Next]_vars /\ GoOn /\ Luck
Spec == Init /\ [][Next]_vars /\ GoOn /\ SF_vars(RepairComes(TRUE)) /\ SF_vars(RepairComes(FALSE))

-----------------------------------------------------------------------------
\* The promises.

InARound == {"reads", "reads more", "folds", "writes", "deletes"}
AtWork == InARound \cup {"notes", "packs", "notes again", "asks", "buries", "clears", "drops", "drops more", "checks", "says",
                         "gathers", "counts", "puts"}
Announced == {"looks", "waits", "takes", "leaves", "ends"} \cup AtWork

TypeOK ==
  /\ w \in Worlds
  /\ pc \in [Commands -> {"off", "begun"} \cup Announced]
  /\ view \in [Commands -> [events : SUBSET Events, state : SUBSET Events, knows : BOOLEAN, fails : SUBSET Events]]
  /\ file \in [Commands -> {"none", "young", "old"}]
  /\ left \subseteq {"young", "old"}
  /\ sees \subseteq {x \in Commands : file[x] # "none"} \cup {"killed"}
  /\ sees # {} => pc["repair"] \in {"waits", "takes"}
  /\ file["purge"] = "none" /\ file["sync"] = "none"
  /\ came \subseteq Events /\ queue \subseteq came /\ state \subseteq came
  /\ kills \in 0..w.kills /\ hours \in 0..w.hours /\ packs \in 0..w.packs
  /\ tomb \in BOOLEAN /\ note \in {"none", "here", "done"} /\ facts \in BOOLEAN
  /\ aside \subseteq came /\ late \subseteq came
  /\ note # "none" => tomb
  /\ w.askers \cap {"purge", "sync"} = {} => ~tomb

\* No two drains fold the state of one session at once: of those that found nobody else, one at most can still replace it, in
\* this round or in a later one. And no `repair` that still has its directory is at work beside one.
CanWrite(d) == pc[d] \in AtWork /\ file[d] # "none"
NoTwoFoldAtOnce == \A d, x \in Commands : CanWrite(d) /\ CanWrite(x) => d = x

\* Who replaces a state file has read what it says now. (Of a session that is purged nothing has to be kept.)
WhoWritesHasSeenWhatIsThere ==
  ~tomb => \A d \in Commands : pc[d] \in {"writes", "counts"} /\ file[d] # "none" => view[d].state = state

\* A drain in a round has its directory, as long as no round takes longer than `repair` waits (`w.quick`) and no hour passes
\* for a drain at work. So `repair --nothing-running` never does its work in the store beside a round (D94, point 2: "a hook's
\* drain that began a moment before is at work, and the person does not know of it").
WhoWorksHasItsPlace == w.quick /\ w.hours = 0 => \A d \in Drains : pc[d] \in InARound => file[d] # "none"

\* Each event that came waits, or was set aside, or the state knows of it. (As before.)
NoEventIsLost == ~tomb => came \subseteq queue \cup aside \cup state

\* A command that is over has no directory there. That of a killed one is in `left`.
NoFileWithoutItsDrain == \A d \in Commands : file[d] # "none" => pc[d] \in Announced

\* Two that start in the same instant both give way, and nothing else happens. Until a command knows that nobody else is at work
\* it changes nothing but its own directory, and it takes away only those that are older than an hour. (With the person's
\* word `repair` takes younger ones away too: `TakesTheRestAway`.)
WhoGivesWayTouchesNothing ==
  [][\A d \in Commands : pc[d] \in {"begun", "looks", "waits", "leaves"} /\ pc'[d] # pc[d] =>
       /\ queue' = queue /\ aside' = aside /\ state' = state /\ facts' = facts /\ note' = note /\ tomb' = tomb
       /\ \A x \in Commands \ {d} : file[x] = "young" => file'[x] = "young"
       /\ "young" \in left => "young" \in left']_vars

\* Who gives way or waits does so for a directory that is younger than an hour. So a killed drain keeps nobody away for longer.
AKilledDrainIsInTheWayForAnHour ==
  [][\A d \in Commands : pc[d] = "looks" /\ pc'[d] \in {"leaves", "waits"} => SomebodyIsThere(d)]_vars

\* Once the file says that the removal here is finished, no state file and no event of the session is here, but what came after
\* the tombstone: such an event, and `state/sessions/<id>` with what such events say (D87, point 1).
FinishedHereIsGoneHere == note = "done" => ~facts /\ state \cup queue \cup aside \subseteq late

\* No event waits for ever. With `NoEventIsLost`: the state knows of it in the end, unless the session is purged.
EveryEventIsTaken == \A e \in Events : e \in queue ~> e \notin queue

ADrainEnds == \A d \in Commands : pc[d] # "off" ~> pc[d] = "off"

\* An event that was set aside gets back into the queue when somebody runs `repair`.
WhatWasSetAsideComesBack == ("repair" \in w.askers /\ ~w.fails /\ aside # {}) ~> aside = {}

\* A removal that was begun is finished in the end.
ARemovalIsFinished == note = "here" ~> note = "done"

-----------------------------------------------------------------------------
\* The worlds. `luck` where two commands come again and again: only there are the promises over time asked of a removal.
World(hooks, readers) ==
  [waiting |-> {"start"}, failed |-> {}, hooks |-> hooks, readers |-> readers, askers |-> {}, kills |-> 0, hours |-> 0,
   packs |-> 0, luck |-> FALSE, quick |-> FALSE, fails |-> FALSE]

Killed == [World({"stop", "end"}, {"show"}) EXCEPT !.kills = 1]
Slept == [World({"end"}, {"show"}) EXCEPT !.kills = 1, !.hours = 1]
Crowd == [World({"end"}, {"show", "log"}) EXCEPT !.hours = 1, !.luck = TRUE]
\* A drain packs while another hook comes. Here and in the other worlds with `packs`, nothing else of a drain takes as long as
\* `repair` waits (`quick`).
Packing == [World({"stop", "end"}, {"show"}) EXCEPT !.waiting = {}, !.packs = 1, !.quick = TRUE]
SmallWorlds == {Killed, Slept, Crowd, Packing}

LargeWorlds ==
  { [Killed EXCEPT !.kills = 2],
    [Killed EXCEPT !.hours = 1],
    [Killed EXCEPT !.waiting = {}, !.hooks = Hooks],
    [Slept EXCEPT !.hours = 2],
    [Crowd EXCEPT !.kills = 1] }

\* `repair` by itself, for an event that was set aside.
Repaired == [World({"end"}, {"show"}) EXCEPT !.failed = {"stop"}, !.askers = {"repair"}]
\* The removal here: somebody runs `purge`, or a `sync` brings the tombstone, or both. A plain `repair` comes when an event
\* was set aside, and `repair --nothing-running` at last.
Purged  == [World({"end"}, {"show"}) EXCEPT !.askers = {"purge", "repair"}]
Reached == [Purged EXCEPT !.askers = {"sync", "repair"}]
Both    == [Purged EXCEPT !.askers = Askers]
\* No hook brings an event, and one can fail or was set aside before; an hour passes for somebody at work.
Aside   == [Purged EXCEPT !.hooks = {}, !.failed = {"stop"}, !.hours = 1]
Fails   == [Purged EXCEPT !.hooks = {}, !.fails = TRUE, !.hours = 1]
\* A drain packs beside the two forms of `repair`: with a removal to end, and with an event that was set aside.
Packed  == [Packing EXCEPT !.askers = {"purge", "repair"}]
PackedAside == [Packing EXCEPT !.askers = {"repair"}, !.hooks = {"end"}, !.failed = {"stop"}, !.kills = 1]
SmallRemovals ==
  { Purged, Aside, Fails, [Reached EXCEPT !.hours = 1],
    [Reached EXCEPT !.hooks = {}, !.hours = 1, !.kills = 1],
    [Both EXCEPT !.hooks = {}, !.hours = 1, !.kills = 1],
    [Repaired EXCEPT !.kills = 1],
    Packed, PackedAside }

LargeRemovals ==
  { [Purged EXCEPT !.hours = 1, !.kills = 1],
    [Reached EXCEPT !.hours = 1, !.kills = 1],
    [Both EXCEPT !.hours = 1],
    [Aside EXCEPT !.fails = TRUE],
    [Repaired EXCEPT !.fails = TRUE, !.hours = 1],
    [Repaired EXCEPT !.waiting = {}, !.hooks = Hooks],
    [Packed EXCEPT !.kills = 1],
    [Purged EXCEPT !.packs = 1, !.hours = 1] }

\* For the promises over time.
RemovalsInTime ==
  {[x EXCEPT !.luck = TRUE] : x \in
     { Aside, Fails, [Purged EXCEPT !.hooks = {}, !.kills = 1],
       [Reached EXCEPT !.hooks = {}, !.hours = 1], [Reached EXCEPT !.hooks = {}, !.kills = 1],
       [Repaired EXCEPT !.kills = 1],
       [Packed EXCEPT !.hooks = {"end"}], PackedAside }}
=============================================================================
