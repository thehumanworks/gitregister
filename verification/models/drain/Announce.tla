------------------------------ MODULE Announce ------------------------------
\* Drains on a file system without locks, and the removal of a purge beside them: each command announces itself, looks for
\* others, and gives way (DECISIONS D41, D85, D87).
\*
\* WHAT IT MODELS. ARCHITECTURE 5.1: of "Leftovers" the command that announces itself, from "Two drains at once would also
\* fold" to "the ordinary case of a busy lock"; of "Drain", step 3, that state files are replaced and "the events last". Of
\* 5.6 the removal here as far as it is about files: "the session's state files and its events that wait", the mark `here` in
\* the file `purging/<session id>`, and who does it: `purge`, "every `sync` and every `fetch`", "a clone that a tombstone
\* reaches". DECISIONS D41, D85 and D87, and D35 for what "without locks" is. REQ-CAPTURE-009, REQ-STORE-007, REQ-PRIV-002.
\* All of it as of commit dfbb3f3.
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
\*     (`SyncComes`). Such a command announces itself in the same way. It removes the state files, then the events, and looks
\*     at its own directory. Only when that is still there it says that the removal here is finished (`note = "done"`).
\*   - The file with `here` and the tombstone are there before anything goes. `purge` writes them when it has found nobody, a
\*     `sync` before it announces itself, and with `purge` doing that too every promise holds as well (tried).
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
\* WHY A REMOVAL LOOKS AT ITS OWN DIRECTORY (D87, point 2). Nothing stops a removal as a rename stops a replacement. One that
\* stood still for an hour goes on beside a drain that has taken its directory away, and that drain puts state files back. So
\* the removal looks when everything is removed. A directory that is there then was there all the time. Who was at work when
\* the removal began was seen, or has no directory any more and replaces nothing; who came later gave way; and who comes after
\* that look knows of the tombstone. So one look is enough, and the hour may pass between the look and the word (it does
\* here).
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
\*   - `repair`, which announces itself "before it puts events back" (D85, point 3). It is then one more of those that come
\*     here (tried in smaller worlds, with its own directory gone before its drain looks). With `--nothing-running` it takes
\*     all announcements away "before it puts events back and drains" (D85, point 2). One run is enough then; with its drain
\*     first it is not (tried, 9 states).
\*   - What a removal does to refs and objects. `here` leaves the file only when the store has no "object that no ref of
\*     gitregister reaches" either (5.6). That can keep the word "finished" back, and never brings it early. What a removal
\*     may do to the objects where nobody holds a lock is open (D87); the report has the trials and a rule.
\*   - What `Purge.tla` has, with locks: a kill between the file and the tombstone, which are one step here, and the remotes
\*     in the file. THIS IS A GAP: without locks two commands can replace that file at once, and no model has it.
\*   - `import`, which writes `state/captured/<id>` and announces nothing. THIS IS A GAP TOO: one that read the ledger before
\*     the tombstone puts that file back after the removal (tried, 12 states, without a kill or an hour). No text has a rule
\*     for it; the report has one.
\*   - A step of the removal that fails: `here` stays, as after a kill. Other sessions: a removal touches no file of theirs.
\*     The drain with which `purge` begins: one more reader, whose directory is gone before the removal makes one.
\*
\* SMALL NUMBERS, AND WHY THEY STILL SHOW THE FAULTS. The fault of D41 needs two drains and two events. Here are up to three
\* events, which wait or which hooks bring, and up to four drains at once. Two kills at most, and two drains that are older
\* than an hour. In the worlds with a removal there is one session, the one that is purged, with one event that waits, one
\* hook that comes before the tombstone or after it, and one command that reads. That gives a removal every neighbour it can
\* have: a drain at work, one that stands still, one that was killed, one that comes late, another removal.
\* `Announce.purge.full.cfg` has kills and hours together and does not ask for the promises about time, for which TLC needs
\* minutes; they hold for `purge` and for `sync` with a kill and an hour (tried).
\*
\* FAIRNESS, AND WHAT GIVES IT IN THE PRODUCT.
\*   - A drain or a removal that runs goes on: the operating system. For one that slept or was stopped that can be hours
\*     later.
\*   - Time passes.
\*   - While events wait somebody comes: a later hook, or a command that reads. Where they come one after another this is
\*     enough, and no luck is needed: who finds nobody does the work.
\*   - While a removal is not finished somebody comes: a person who types `purge` again, because it ended with status 2, or
\*     the next `sync` or `fetch`. No drain finishes a removal.
\*   - Where two come again and again AT THE SAME TIME, luck is needed (`w.luck`), because both can give way each time, and
\*     "the events wait for the next hook or the next reader that comes alone". Nothing in the product makes one come alone,
\*     only chance. It takes two pieces of luck: that one goes away before the other has announced itself, and that one looks
\*     before the other has. Where one of the two is missing the events, or the removal, can wait for ever (table below).
\*   - Where three do, two pieces are not enough (a loop of 31 states). That takes a removal that was cut short, and then
\*     `purge`, a `sync` and a reader that keep coming together, so `Both` has no kill and no hour where the promises about
\*     time are asked. And beside an agent whose hooks come one after another for ever a removal can give way for ever (tried,
\*     28 states; here each hook comes once).
\*   - Kills are finite in number, and so are commands that get older than an hour. (Where two clocks are always more than an
\*     hour apart there is no end to them. No event is lost then either, tried in the worlds of `Announce.cfg`, but two that
\*     keep coming at the same time take each other's directory away for ever.)
\*
\* WHY THE RULES ARE THERE. Each taken back, the others as they are: the promises that fail, and after each the length of the
\* trace, in states. (With two workers it can differ by one or two. For the promises about time it differs from run to run by
\* more, because TLC does not look for the shortest trace there.)
\*   nobody gives way                                      NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 14
\*   a drain looks first and announces itself after that   NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 15
\*   it reads the queue and the state before it looks      WhoWritesHasSeenWhatIsThere 13, NoEventIsLost 15
\*   its directory goes before it has replaced the state   EveryEventIsTaken 14; without D85 point 1 NoEventIsLost 14
\*   the events go before the state is replaced            NoEventIsLost 7
\*   an announcement counts whatever its age               AKilledDrainIsInTheWayForAnHour 7, EveryEventIsTaken 10
\*   an announcement goes whatever its age                 WhoGivesWayTouchesNothing 6
\*   a drain that gives way leaves its directory           NoFileWithoutItsDrain 7, EveryEventIsTaken 14
\*   a drain that gives way does the work all the same     WhoGivesWayTouchesNothing 7, WhoWritesHasSeenWhatIsThere 10
\*   a drain that ends leaves its directory                NoFileWithoutItsDrain 9
\*   without D85 point 1 (the text of D41)                 NoTwoFoldAtOnce 8, WhoWritesHasSeenWhatIsThere 13, NoEventIsLost 15
\*   of D85 point 1, that nothing is read before the old   NoTwoFoldAtOnce 8, WhoWritesHasSeenWhatIsThere 13
\*     announcement is gone
\*   of D85 point 1, that "the names never come again"     NoTwoFoldAtOnce 10, WhoWritesHasSeenWhatIsThere 15, NoEventIsLost 17
\*   somebody replaces a state file and has not announced  NoEventIsLost 11, WhoWritesHasSeenWhatIsThere 17
\*     himself, as `repair` with `state/tried` without
\*     D85 point 3
\*   one drain has a lock, which the others cannot see,    NoTwoFoldAtOnce 6, WhoWritesHasSeenWhatIsThere 11, NoEventIsLost 13
\*     and announces nothing
\*   a removal announces nothing                           FinishedHereIsGoneHere 14
\*   it goes on although somebody is there                 NoTwoFoldAtOnce 7, FinishedHereIsGoneHere 16
\*   it does not look at its own directory at the end      FinishedHereIsGoneHere 17
\*   it looks, but before it removes the events            FinishedHereIsGoneHere 17
\*   it writes the tombstone at the end                    FinishedHereIsGoneHere 11
\*   it forgets the events that were set aside, or         FinishedHereIsGoneHere 18
\*     removes them before those that wait
\*   D85 point 1 is there for it and not for a drain       FinishedHereIsGoneHere 17
\*   a drain writes `captured/` and `facts/` also for a    FinishedHereIsGoneHere 17
\*     session that it knows to be purged
\*   the promise without D87 point 1: no event at all; no  11; 17
\*     state file at all
\*   a drain that runs need not go on                      EveryEventIsTaken 12, ADrainEnds 15
\*   nobody has to come; no time has to pass               EveryEventIsTaken 13; 12
\*   nobody types `purge` again                            ARemovalIsFinished 16
\*   the first piece of luck; the second; both             EveryEventIsTaken 15; 17; 15, ARemovalIsFinished 19; 18; 16
\* Two drains that both give way do happen here (7 states), and so does a rename that finds nothing to rename (10). So do a
\* removal that finds its own directory gone (12), one whose directory goes between its look and its word (13), and one that
\* is still at work when another has said "finished" (15).
\*
\* OTHER WAYS TO CLOSE THE HOUR (tried; D85 has them as alternatives). A drain that looks at the clock before it replaces a
\* file, and ends when half an hour is over: enough as long as the time between that look and the replacement and the
\* difference of the two clocks are less than the other half hour together; otherwise NoEventIsLost fails (17 states). A drain
\* that looks whether its announcement is still there: NoEventIsLost fails (17 states), because a whole other drain can come
\* between that look and the replacement.
\*
\* OTHER WAYS FOR A REMOVAL (tried; the report has them). It meets somebody, keeps its directory, and waits until those are
\* gone that it saw at its first look: every promise holds, and it needs no luck, also beside an agent whose hooks come one
\* after another for ever. It takes every announcement away, young ones too, and announces nothing: FinishedHereIsGoneHere
\* fails (20 states), because the file that a late event brings can then say what earlier ones said.
\*
\* WHAT NO RULE HERE CLOSES (M7-5, item 94). A listing that does not show what another machine has just made, and a rename out
\* of a directory that is gone and does not fail: D41 and D85 rest on the two. A file system that has locks for one machine
\* and none for another (the table: one drain has a lock).
EXTENDS Naturals

CONSTANT Worlds

Hooks == {"start", "stop", "end"}   \* each writes one event about one session, which has its name, and starts a drain
Readers == {"show", "log"}          \* commands that read; each comes again and again while events wait
Drains == Hooks \cup Readers
Removers == {"purge", "sync"}       \* commands that do the removal here of 5.6 for that session; "sync" is `fetch` too
Commands == Drains \cup Removers
Events == Hooks

VARIABLES
  w,      \* the world
  pc,     \* where each command is
  view,   \* what each drain has read: the events, the state, and whether the ledger said that the session is purged
  file,   \* the announcement of each command, its directory in `state/drains/`: "none", "young", or "old" when it is older
          \* than an hour
  left,   \* the directories there of commands that were killed: {}, {"young"}, {"old"} or both. Two of one age are one here
  queue,  \* the events that wait
  state,  \* the events that the state files know of; for a session that is purged, those that `state/sessions/<id>` knows of
  came,   \* all events that ever came
  kills, hours,   \* how many kills, and hours that are over for a command at work, can still come
  \* The purge. In a world without one these stay as they are at the start, all but `facts`.
  tomb,   \* whether the ledger of this clone has the purge tombstone of the session
  note,   \* the file `purging/<session id>`: "none"; "here" while it has the mark that the removal here is not finished; "done"
          \* when the mark is out of it, or the file is gone
  facts,  \* whether a file is there that only a capture writes: `state/captured/<id>`, `state/facts/<id>`
  aside,  \* the events that were set aside, in `events/failed/`
  late    \* the events that came after the tombstone. No step reads it

vars == <<w, pc, view, file, left, queue, state, came, kills, hours, tomb, note, facts, aside, late>>
ofPurge == <<tomb, note, facts, aside, late>>

Nothing == [events |-> {}, state |-> {}, knows |-> FALSE]

Init ==
  /\ w \in Worlds
  /\ pc = [d \in Commands |-> "off"]
  /\ view = [d \in Drains |-> Nothing]
  /\ file = [d \in Commands |-> "none"]
  /\ left = {}
  /\ queue = w.waiting /\ came = w.waiting /\ state = {}
  /\ kills = w.kills /\ hours = w.hours
  /\ tomb = FALSE /\ note = "none" /\ facts = FALSE /\ aside = {} /\ late = {}

Goes(d, to) == pc' = [pc EXCEPT ![d] = to]

-----------------------------------------------------------------------------
\* Who comes.

\* "Hooks do one thing: write an event file and start `gitregister drain` detached".
HookComes(h) ==
  /\ h \in w.hooks \ came
  /\ queue' = queue \cup {h} /\ came' = came \cup {h}
  /\ late' = IF tomb THEN late \cup {h} ELSE late
  /\ Goes(h, "begun")
  /\ UNCHANGED <<w, view, file, left, state, kills, hours, tomb, note, facts, aside>>

\* "The commands that answer from the store [...] drain first". One that finds an empty queue is no drain.
ReaderComes(r) ==
  /\ r \in w.readers /\ pc[r] = "off" /\ queue # {}
  /\ Goes(r, "begun")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

\* "A queue with nothing to do is learned from the file system alone, with no Git process and no lock."
FindsNothing(d) ==
  /\ pc[d] = "begun" /\ queue = {}
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

\* Somebody runs `purge` for the session, and again as long as it did not say that the removal here is finished.
PurgeComes ==
  /\ "purge" \in w.removers /\ pc["purge"] = "off" /\ note # "done"
  /\ Goes("purge", "begun")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

\* "Every `sync` and every `fetch` do the removal here again before anything else". And in a world without `purge` the
\* tombstone comes with a `sync` from another clone: "it writes the file: `here`, [...]. Then the merge, the removal here".
\* The file and the merge need no announcement: no drain touches the one, and the other moves a ref.
SyncComes ==
  /\ "sync" \in w.removers /\ pc["sync"] = "off"
  /\ \/ note = "here" /\ UNCHANGED <<note, tomb>>
     \/ note = "none" /\ "purge" \notin w.removers /\ note' = "here" /\ tomb' = TRUE
  /\ Goes("sync", "begun")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, facts, aside, late>>

-----------------------------------------------------------------------------
\* It announces itself and looks around.

\* "So a drain there announces itself first [...]: it makes a directory with a name of its own in `state/drains/`". And
\* "whichever command does the removal here [...] announce themselves in the same way".
Announces(d) ==
  /\ pc[d] = "begun"
  /\ file' = [file EXCEPT ![d] = "young"]
  /\ Goes(d, "looks")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

SomebodyIsThere(d) == "young" \in left \/ \E x \in Commands \ {d} : file[x] = "young"

\* It "lists `state/drains/`, and ends without touching anything when it sees that of another drain that is younger than one
\* hour". One that is older "is that of a killed drain, or of one that stood still [...]. Any drain takes it away before it
\* reads anything: first what is in it, then the directory". The look and the taking away are one step here. A drain that gives
\* way takes the old ones away too; if it did not, no promise would break (tried).
LooksAround(d) ==
  /\ pc[d] = "looks"
  /\ file' = [x \in Commands |-> IF x # d /\ file[x] = "old" THEN "none" ELSE file[x]]
  /\ left' = left \ {"old"}
  /\ Goes(d, IF SomebodyIsThere(d) THEN "leaves" ELSE IF d \in Drains THEN "reads" ELSE "buries")
  /\ UNCHANGED <<w, view, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

\* "Two drains that start in the same instant both give way; the events wait for the next hook or the next reader that comes
\* alone". A `purge` that gives way "ends as one that meets a busy lock, with status 2", and has written nothing. "A `sync` or
\* `fetch` that has to give way leaves the removal here undone and goes on; `here` stays in the file".
GivesWay(d) ==
  /\ pc[d] = "leaves"
  /\ file' = [file EXCEPT ![d] = "none"]
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

-----------------------------------------------------------------------------
\* A drain works.

\* It looks at the queue and asks the ledger whether the session is purged, in each round.
ReadsQueue(d) ==
  /\ pc[d] = "reads" /\ d \in Drains
  /\ view' = [view EXCEPT ![d].events = queue, ![d].knows = tomb /\ queue # {}]
  /\ Goes(d, IF queue = {} THEN "ends" ELSE "folds")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

ReadsState(d) ==
  /\ pc[d] = "folds"
  /\ view' = [view EXCEPT ![d].state = state]
  /\ Goes(d, "writes")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

\* "What it replaces in `state/` it writes in its own directory first and renames from there." The first case: "A drain whose
\* directory was taken away replaces nothing any more: its rename finds nothing to rename, it ends, and its events stay."
\* Of a session that it knows to be purged it writes one file: it notes "in `state/sessions/<id>` that the session is at work".
WritesState(d) ==
  /\ pc[d] = "writes"
  /\ IF file[d] = "none"
       THEN /\ Goes(d, "ends")
            /\ view' = [view EXCEPT ![d] = Nothing]
            /\ UNCHANGED <<state, facts>>
       ELSE /\ state' = view[d].state \cup view[d].events
            /\ facts' = (facts \/ ~view[d].knows)
            /\ Goes(d, "deletes")
            /\ view' = [view EXCEPT ![d].state = {}, ![d].knows = FALSE]
  /\ UNCHANGED <<w, file, left, queue, came, kills, hours, tomb, note, aside, late>>

\* "[...] and the events last." One after another. Another drain may have deleted one before: what it asked for is in the state.
\* An event that failed three times is "moved to `events/failed/`" in place of that (`w.fails`). It is a rename in `events/`, so
\* a drain without its directory does it too. Only the purge asks what is there; what the state then says of it is not asked.
\* "A drain that a hook started then takes what came meanwhile", and a reader "starts no round for events that came later".
DeletesEvent(d) ==
  /\ pc[d] = "deletes"
  /\ \E e \in view[d].events :
       /\ queue' = queue \ {e}
       /\ aside' \in {aside} \cup (IF w.fails /\ e \in queue THEN {aside \cup {e}} ELSE {})
       /\ view' = [view EXCEPT ![d].events = @ \ {e}]
       /\ Goes(d, IF view[d].events # {e} THEN "deletes" ELSE IF d \in Hooks THEN "reads" ELSE "ends")
  /\ UNCHANGED <<w, file, left, state, came, kills, hours, tomb, note, facts, late>>

\* It makes its directory once, "and takes it away when it ends".
Ends(d) ==
  /\ pc[d] = "ends"
  /\ file' = [file EXCEPT ![d] = "none"]
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

-----------------------------------------------------------------------------
\* The removal here.

\* `purge` writes the file `purging/<session id>` with "the mark that the removal here is not finished (`here`)", and then the
\* tombstone. The two are one step here. `sync` has both, and reads the file again: another command can have finished meanwhile.
Buries(r) ==
  /\ pc[r] = "buries"
  /\ IF r = "purge"
       THEN note' = "here" /\ tomb' = TRUE /\ Goes(r, "clears")
       ELSE UNCHANGED <<note, tomb>> /\ Goes(r, IF note = "here" THEN "clears" ELSE "ends")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, facts, aside, late>>

\* It deletes "the session's state files and its events that wait". Nothing stops a removal whose directory was taken away.
RemovesState(r) ==
  /\ pc[r] = "clears"
  /\ state' = {} /\ facts' = FALSE
  /\ Goes(r, "drops")
  /\ UNCHANGED <<w, view, file, left, queue, came, kills, hours, tomb, note, aside, late>>

\* The events that wait first, and then those that were set aside: a drain without its directory can still move one from there
\* to here. (No text gives the order.)
RemovesEvents(r) ==
  /\ \/ pc[r] = "drops" /\ queue' = {} /\ Goes(r, "drops more") /\ UNCHANGED aside
     \/ pc[r] = "drops more" /\ aside' = {} /\ Goes(r, "checks") /\ UNCHANGED queue
  /\ UNCHANGED <<w, view, file, left, state, came, kills, hours, tomb, note, facts, late>>

\* It "says that the removal here is finished only when its directory is still there at its end; otherwise `here` stays in the
\* file".
LooksAtItsOwn(r) ==
  /\ pc[r] = "checks"
  /\ Goes(r, IF file[r] = "none" THEN "off" ELSE "says")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

SaysFinished(r) ==
  /\ pc[r] = "says"
  /\ note' = "done"
  /\ Goes(r, "ends")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours, tomb, facts, aside, late>>

-----------------------------------------------------------------------------
\* What can go wrong.

\* "On such a file system a drain that is killed delays capture by up to one hour" (D41).
Kill(d) ==
  /\ kills > 0 /\ pc[d] # "off"
  /\ kills' = kills - 1
  /\ Goes(d, "off")
  /\ view' = IF d \in Drains THEN [view EXCEPT ![d] = Nothing] ELSE view
  /\ file' = [file EXCEPT ![d] = "none"]
  /\ left' = left \cup ({file[d]} \ {"none"})
  /\ UNCHANGED <<w, queue, state, came, hours>> /\ UNCHANGED ofPurge

\* A command at work is older than an hour: it replaced nothing for so long, or it "stood still (a machine that slept, a program
\* that was stopped, a file system that did not answer)". Its clock or another says so.
AnHourPassesFor(d) ==
  /\ hours > 0 /\ file[d] = "young"
  /\ hours' = hours - 1
  /\ file' = [file EXCEPT ![d] = "old"]
  /\ UNCHANGED <<w, pc, view, left, queue, state, came, kills>> /\ UNCHANGED ofPurge

\* "The hour only says how long a killed drain is in the way." Its directory is older than the kill, so the hour is over at the
\* latest an hour after the kill.
AnHourPassesForTheKilled ==
  /\ "young" \in left
  /\ left' = (left \ {"young"}) \cup {"old"}
  /\ UNCHANGED <<w, pc, view, file, queue, state, came, kills, hours>> /\ UNCHANGED ofPurge

-----------------------------------------------------------------------------
Step(d) ==
  \/ Announces(d) \/ LooksAround(d) \/ GivesWay(d) \/ Ends(d)
  \/ d \in Drains /\ (FindsNothing(d) \/ ReadsQueue(d) \/ ReadsState(d) \/ WritesState(d) \/ DeletesEvent(d))
  \/ d \in Removers /\ (Buries(d) \/ RemovesState(d) \/ RemovesEvents(d) \/ LooksAtItsOwn(d) \/ SaysFinished(d))

Finished ==
  /\ \A d \in Commands : pc[d] = "off"
  /\ queue = {} /\ w.hooks \subseteq came
  /\ w.removers # {} => note = "done"
  /\ UNCHANGED vars

Next ==
  \/ \E h \in Hooks : HookComes(h)
  \/ \E r \in Readers : ReaderComes(r)
  \/ PurgeComes \/ SyncComes
  \/ \E d \in Commands : Step(d) \/ Kill(d) \/ AnHourPassesFor(d)
  \/ AnHourPassesForTheKilled
  \/ Finished

\* The header says what gives each part.
Fairness ==
  /\ \A d \in Commands : WF_vars(Step(d))
  /\ \A r \in Readers : WF_vars(ReaderComes(r))
  /\ WF_vars(PurgeComes) /\ WF_vars(SyncComes)
  /\ WF_vars(AnHourPassesForTheKilled)
  /\ SF_vars(w.luck /\ \E d \in Commands : GivesWay(d) /\ ~SomebodyIsThere(d))
  /\ SF_vars(w.luck /\ \E d \in Commands : LooksAround(d) /\ ~SomebodyIsThere(d))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* The promises.

AtWork == {"reads", "folds", "writes", "deletes", "buries", "clears", "drops", "drops more", "checks", "says"}
Announced == {"looks", "leaves", "ends"} \cup AtWork

TypeOK ==
  /\ w \in Worlds
  /\ pc \in [Commands -> {"off", "begun"} \cup Announced]
  /\ view \in [Drains -> [events : SUBSET Events, state : SUBSET Events, knows : BOOLEAN]]
  /\ file \in [Commands -> {"none", "young", "old"}]
  /\ left \subseteq {"young", "old"}
  /\ came \subseteq Events /\ queue \subseteq came /\ state \subseteq came
  /\ kills \in 0..w.kills /\ hours \in 0..w.hours
  /\ tomb \in BOOLEAN /\ note \in {"none", "here", "done"} /\ facts \in BOOLEAN
  /\ aside \subseteq came /\ late \subseteq came
  /\ note # "none" => tomb
  /\ w.removers = {} => ~tomb

\* No two drains fold the state of one session at once: of those that found nobody else, one at most can still replace it, in
\* this round or in a later one. And no removal that still has its directory is at work beside one.
CanWrite(d) == pc[d] \in AtWork /\ file[d] # "none"
NoTwoFoldAtOnce == \A d, x \in Commands : CanWrite(d) /\ CanWrite(x) => d = x

\* Who replaces a state file has read what it says now. (Of a session that is purged nothing has to be kept.)
WhoWritesHasSeenWhatIsThere ==
  ~tomb => \A d \in Drains : pc[d] = "writes" /\ file[d] # "none" => view[d].state = state

\* Each event that came waits, or the state knows of it. (As before.)
NoEventIsLost == ~tomb => came \subseteq queue \cup state

\* A command that is over has no directory there. That of a killed one is in `left`.
NoFileWithoutItsDrain == \A d \in Commands : file[d] # "none" => pc[d] \in Announced

\* Two that start in the same instant both give way, and nothing else happens. Until a command knows that nobody else is at work
\* it changes nothing but its own directory, and it takes away only those that are older than an hour.
WhoGivesWayTouchesNothing ==
  [][\A d \in Commands : pc[d] \in {"begun", "looks", "leaves"} /\ pc'[d] # pc[d] =>
       /\ queue' = queue /\ aside' = aside /\ state' = state /\ facts' = facts /\ note' = note /\ tomb' = tomb
       /\ \A x \in Commands \ {d} : file[x] = "young" => file'[x] = "young"
       /\ "young" \in left => "young" \in left']_vars

\* Who gives way does so for a directory that is younger than an hour. So a killed drain keeps nobody away for longer.
AKilledDrainIsInTheWayForAnHour == [][\A d \in Commands : pc[d] = "looks" /\ pc'[d] = "leaves" => SomebodyIsThere(d)]_vars

\* Once the file says that the removal here is finished, no state file and no event of the session is here, but what came after
\* the tombstone: such an event, and `state/sessions/<id>` with what such events say (D87, point 1).
FinishedHereIsGoneHere == note = "done" => ~facts /\ state \cup queue \cup aside \subseteq late

\* No event waits for ever. With `NoEventIsLost`: the state knows of it in the end, unless the session is purged.
EveryEventIsTaken == \A e \in Events : e \in queue ~> e \notin queue

ADrainEnds == \A d \in Commands : pc[d] # "off" ~> pc[d] = "off"

\* A removal that was begun is finished in the end.
ARemovalIsFinished == note = "here" ~> note = "done"

-----------------------------------------------------------------------------
\* The worlds. `luck` only where two commands come again and again.
World(hooks, readers) ==
  [waiting |-> {"start"}, hooks |-> hooks, readers |-> readers, removers |-> {}, kills |-> 0, hours |-> 0, luck |-> FALSE,
   fails |-> FALSE]

Killed == [World({"stop", "end"}, {"show"}) EXCEPT !.kills = 1]
Slept == [World({"end"}, {"show"}) EXCEPT !.kills = 1, !.hours = 1]
Crowd == [World({"end"}, {"show", "log"}) EXCEPT !.hours = 1, !.luck = TRUE]
SmallWorlds == {Killed, Slept, Crowd}

LargeWorlds ==
  { [Killed EXCEPT !.kills = 2],
    [Killed EXCEPT !.hours = 1],
    [Killed EXCEPT !.waiting = {}, !.hooks = Hooks],
    [Slept EXCEPT !.hours = 2],
    [Crowd EXCEPT !.kills = 1] }

\* The worlds with a removal: `purge` by itself, a tombstone that a `sync` brings, and both commands at once.
Purged == [World({"end"}, {"show"}) EXCEPT !.removers = {"purge"}, !.luck = TRUE]
Reached == [Purged EXCEPT !.removers = {"sync"}]
Both == [Purged EXCEPT !.removers = {"purge", "sync"}]
SmallRemovals ==
  { [Purged EXCEPT !.kills = 1],
    Reached,
    Both,
    [Reached EXCEPT !.hooks = {}, !.hours = 1, !.kills = 1],
    [Purged EXCEPT !.hooks = {}, !.hours = 1, !.fails = TRUE] }

LargeRemovals ==
  { [Purged EXCEPT !.hours = 2, !.kills = 2],
    [Reached EXCEPT !.hours = 2, !.kills = 1],
    [Both EXCEPT !.hours = 1, !.kills = 1],
    [Both EXCEPT !.hours = 1, !.fails = TRUE] }
=============================================================================
