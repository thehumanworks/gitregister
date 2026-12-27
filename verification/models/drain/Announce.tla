------------------------------ MODULE Announce ------------------------------
\* Drains on a file system without locks: each announces itself, looks for others, and gives way (DECISIONS D41, D85).
\*
\* WHAT IT MODELS. ARCHITECTURE 5.1: of "Leftovers" the drain that announces itself, from "Two drains at once would also fold"
\* to "the ordinary case of a busy lock"; of "Drain", step 3, that state files are replaced and "the events last". DECISIONS
\* D41 and D85, and D35 for what "without locks" is. REQ-CAPTURE-009, REQ-STORE-007. All of it as of commit e01424d.
\*
\* `Drain.tla` has one drain at work at a time, because a lock sees to that. Without locks two can be at work at once. The
\* refs of the store are safe then, since Git moves each only from the value that the drain has read (`store/Store.tla`). The
\* files in `state/` are not: a drain reads one, adds what the events say, and replaces it.
\*
\* HOW TO READ IT. A hook writes an event and starts a drain (`HookComes`). A command that reads drains first (`ReaderComes`).
\* A drain announces itself by a directory of its own, looks at those of the others, and gives way or goes on. Then it reads
\* the queue and the state, replaces the state, deletes the events, and takes its directory away. At any moment it can be
\* killed, and an hour can pass. The announcement is called `file` here, and in the name of one promise, because it was a file
\* until D85.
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
\* LEFT OUT, AND WHY THAT IS SAFE. "Tried", here and below, means: on a changed copy of this file, in the worlds of both
\* configurations, for all promises but the last two, which are about time.
\*   - The store: see above.
\*   - What the state files say. One `state` stands for all of them (`sessions/`, `tried`, `captured/`, `facts/`), and an
\*     event is in it or not. A drain that loses its announcement between two of them leaves what one leaves that was killed
\*     there, and `Drain.tla` has that. `tried` is no sum of events. So `WhoWritesHasSeenWhatIsThere` asks for more than that
\*     no event is lost.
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
\*   - `purge`, and `sync` and `fetch` where they do the same removal here (5.6). This is a gap: no model has one without
\*     locks, because `purge/Purge.tla` has the lock. `purge` announces itself (D85, point 3), but what such a removal does in
\*     `state/` is to remove, and no rename stops that. A trial is in the report.
\*
\* SMALL NUMBERS, AND WHY THEY STILL SHOW THE FAULTS. The fault of D41 needs two drains and two events. Here are up to three
\* events, which wait or which hooks bring, and up to four drains at once. Two kills at most, and two drains that are older
\* than an hour.
\*
\* FAIRNESS, AND WHAT GIVES IT IN THE PRODUCT.
\*   - A drain that runs goes on: the operating system. For one that slept or was stopped that can be hours later.
\*   - Time passes.
\*   - While events wait somebody comes: a later hook, or a command that reads. Where they come one after another this is
\*     enough, and no luck is needed: who finds nobody does the work.
\*   - Where two come again and again AT THE SAME TIME, luck is needed (`w.luck`), because both can give way each time, and
\*     "the events wait for the next hook or the next reader that comes alone". Nothing in the product makes one come alone,
\*     only chance. It takes two pieces of luck: that one goes away before the other has announced itself, and that one looks
\*     before the other has. Where one of the two is missing the events can wait for ever (table below).
\*   - Kills are finite in number, and so are drains that get older than an hour. (Where two clocks are always more than an
\*     hour apart there is no end to them. No event is lost then either, tried in the worlds of `Announce.cfg`, but two that
\*     keep coming at the same time take each other's directory away for ever.)
\*
\* WHY THE RULES ARE THERE. Each taken back, the others as they are: the promises that fail, and after each the length of the
\* trace, in states. (With two workers it can differ by one or two. For the last two promises, which are about time, it
\* differs from run to run by more, because TLC does not look for the shortest trace there.)
\*   nobody gives way                                      NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 14
\*   a drain looks first and announces itself after that   NoTwoFoldAtOnce 7, WhoWritesHasSeenWhatIsThere 12, NoEventIsLost 15
\*   it reads the queue and the state before it looks      WhoWritesHasSeenWhatIsThere 13, NoEventIsLost 15
\*   its directory goes before it has replaced the state   EveryEventIsTaken 15; without D85 point 1 NoEventIsLost 14
\*   the events go before the state is replaced            NoEventIsLost 7
\*   an announcement counts whatever its age               AKilledDrainIsInTheWayForAnHour 7, EveryEventIsTaken 9
\*   an announcement goes whatever its age                 WhoGivesWayTouchesNothing 6
\*   a drain that gives way leaves its directory           NoFileWithoutItsDrain 7, EveryEventIsTaken 15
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
\*   a drain that runs need not go on                      EveryEventIsTaken 18, ADrainEnds 17
\*   nobody has to come; no time has to pass               EveryEventIsTaken 13; 12
\*   the first piece of luck; the second; both             EveryEventIsTaken 15; 14; 16
\* Two drains that both give way do happen here (7 states), and so does a rename that finds nothing to rename (10).
\*
\* OTHER WAYS TO CLOSE THE HOUR (tried; D85 has them as alternatives). A drain that looks at the clock before it replaces a
\* file, and ends when half an hour is over: enough as long as the time between that look and the replacement and the
\* difference of the two clocks are less than the other half hour together; otherwise NoEventIsLost fails (17 states). A drain
\* that looks whether its announcement is still there: NoEventIsLost fails (17 states), because a whole other drain can come
\* between that look and the replacement.
\*
\* WHAT NO RULE HERE CLOSES (M7-5, item 94). A listing that does not show what another machine has just made, and a rename out
\* of a directory that is gone and does not fail: D41 and D85 rest on the two. A file system that has locks for one machine
\* and none for another (the table: one drain has a lock).
EXTENDS Naturals

CONSTANT Worlds

Hooks == {"start", "stop", "end"}   \* each writes one event about one session, which has its name, and starts a drain
Readers == {"show", "log"}          \* commands that read; each comes again and again while events wait
Drains == Hooks \cup Readers
Events == Hooks

VARIABLES
  w,      \* the world
  pc,     \* where each drain is
  view,   \* what each has read: the events, and the state
  file,   \* the announcement of each drain, its directory in `state/drains/`: "none", "young", or "old" when it is older
          \* than an hour
  left,   \* the directories there of drains that were killed: {}, {"young"}, {"old"} or both. Two of one age are one here
  queue,  \* the events that wait
  state,  \* the events that the state files know of
  came,   \* all events that ever came
  kills, hours    \* how many kills, and hours that are over for a drain at work, can still come

vars == <<w, pc, view, file, left, queue, state, came, kills, hours>>

Nothing == [events |-> {}, state |-> {}]

Init ==
  /\ w \in Worlds
  /\ pc = [d \in Drains |-> "off"]
  /\ view = [d \in Drains |-> Nothing]
  /\ file = [d \in Drains |-> "none"]
  /\ left = {}
  /\ queue = w.waiting /\ came = w.waiting /\ state = {}
  /\ kills = w.kills /\ hours = w.hours

Goes(d, to) == pc' = [pc EXCEPT ![d] = to]

-----------------------------------------------------------------------------
\* Who comes.

\* "Hooks do one thing: write an event file and start `gitregister drain` detached".
HookComes(h) ==
  /\ h \in w.hooks \ came
  /\ queue' = queue \cup {h} /\ came' = came \cup {h}
  /\ Goes(h, "begun")
  /\ UNCHANGED <<w, view, file, left, state, kills, hours>>

\* "The commands that answer from the store [...] drain first". One that finds an empty queue is no drain.
ReaderComes(r) ==
  /\ r \in w.readers /\ pc[r] = "off" /\ queue # {}
  /\ Goes(r, "begun")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours>>

\* "A queue with nothing to do is learned from the file system alone, with no Git process and no lock."
FindsNothing(d) ==
  /\ pc[d] = "begun" /\ queue = {}
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, file, left, queue, state, came, kills, hours>>

-----------------------------------------------------------------------------
\* It announces itself and looks around.

\* "So a drain there announces itself first [...]: it makes a directory with a name of its own in `state/drains/`".
Announces(d) ==
  /\ pc[d] = "begun"
  /\ file' = [file EXCEPT ![d] = "young"]
  /\ Goes(d, "looks")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours>>

SomebodyIsThere(d) == "young" \in left \/ \E x \in Drains \ {d} : file[x] = "young"

\* It "lists `state/drains/`, and ends without touching anything when it sees that of another drain that is younger than one
\* hour". One that is older "is that of a killed drain, or of one that stood still [...]. Any drain takes it away before it
\* reads anything: first what is in it, then the directory". The look and the taking away are one step here. A drain that gives
\* way takes the old ones away too; if it did not, no promise would break (tried).
LooksAround(d) ==
  /\ pc[d] = "looks"
  /\ file' = [x \in Drains |-> IF x # d /\ file[x] = "old" THEN "none" ELSE file[x]]
  /\ left' = left \ {"old"}
  /\ Goes(d, IF SomebodyIsThere(d) THEN "leaves" ELSE "reads")
  /\ UNCHANGED <<w, view, queue, state, came, kills, hours>>

\* "Two drains that start in the same instant both give way; the events wait for the next hook or the next reader that comes
\* alone".
GivesWay(d) ==
  /\ pc[d] = "leaves"
  /\ file' = [file EXCEPT ![d] = "none"]
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours>>

-----------------------------------------------------------------------------
\* It works.

ReadsQueue(d) ==
  /\ pc[d] = "reads"
  /\ view' = [view EXCEPT ![d].events = queue]
  /\ Goes(d, IF queue = {} THEN "ends" ELSE "folds")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours>>

ReadsState(d) ==
  /\ pc[d] = "folds"
  /\ view' = [view EXCEPT ![d].state = state]
  /\ Goes(d, "writes")
  /\ UNCHANGED <<w, file, left, queue, state, came, kills, hours>>

\* "What it replaces in `state/` it writes in its own directory first and renames from there." The first case: "A drain whose
\* directory was taken away replaces nothing any more: its rename finds nothing to rename, it ends, and its events stay."
WritesState(d) ==
  /\ pc[d] = "writes"
  /\ IF file[d] = "none"
       THEN /\ Goes(d, "ends")
            /\ view' = [view EXCEPT ![d] = Nothing]
            /\ UNCHANGED state
       ELSE /\ state' = view[d].state \cup view[d].events
            /\ Goes(d, "deletes")
            /\ view' = [view EXCEPT ![d].state = {}]
  /\ UNCHANGED <<w, file, left, queue, came, kills, hours>>

\* "[...] and the events last." One after another. Another drain may have deleted one before: what it asked for is in the state.
\* "A drain that a hook started then takes what came meanwhile", and a reader "starts no round for events that came later".
DeletesEvent(d) ==
  /\ pc[d] = "deletes"
  /\ \E e \in view[d].events :
       /\ queue' = queue \ {e}
       /\ view' = [view EXCEPT ![d].events = @ \ {e}]
       /\ Goes(d, IF view[d].events # {e} THEN "deletes" ELSE IF d \in Hooks THEN "reads" ELSE "ends")
  /\ UNCHANGED <<w, file, left, state, came, kills, hours>>

\* It makes its directory once, "and takes it away when it ends".
Ends(d) ==
  /\ pc[d] = "ends"
  /\ file' = [file EXCEPT ![d] = "none"]
  /\ Goes(d, "off")
  /\ UNCHANGED <<w, view, left, queue, state, came, kills, hours>>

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
  /\ UNCHANGED <<w, queue, state, came, hours>>

\* A drain at work is older than an hour: it replaced nothing for so long, or it "stood still (a machine that slept, a program
\* that was stopped, a file system that did not answer)". Its clock or another says so.
AnHourPassesFor(d) ==
  /\ hours > 0 /\ file[d] = "young"
  /\ hours' = hours - 1
  /\ file' = [file EXCEPT ![d] = "old"]
  /\ UNCHANGED <<w, pc, view, left, queue, state, came, kills>>

\* "The hour only says how long a killed drain is in the way." Its directory is older than the kill, so the hour is over at the
\* latest an hour after the kill.
AnHourPassesForTheKilled ==
  /\ "young" \in left
  /\ left' = (left \ {"young"}) \cup {"old"}
  /\ UNCHANGED <<w, pc, view, file, queue, state, came, kills, hours>>

-----------------------------------------------------------------------------
DrainStep(d) ==
  \/ FindsNothing(d) \/ Announces(d) \/ LooksAround(d) \/ GivesWay(d)
  \/ ReadsQueue(d) \/ ReadsState(d) \/ WritesState(d) \/ DeletesEvent(d) \/ Ends(d)

Finished ==
  /\ \A d \in Drains : pc[d] = "off"
  /\ queue = {} /\ w.hooks \subseteq came
  /\ UNCHANGED vars

Next ==
  \/ \E h \in Hooks : HookComes(h)
  \/ \E r \in Readers : ReaderComes(r)
  \/ \E d \in Drains : DrainStep(d) \/ Kill(d) \/ AnHourPassesFor(d)
  \/ AnHourPassesForTheKilled
  \/ Finished

\* The header says what gives each part.
Fairness ==
  /\ \A d \in Drains : WF_vars(DrainStep(d))
  /\ \A r \in Readers : WF_vars(ReaderComes(r))
  /\ WF_vars(AnHourPassesForTheKilled)
  /\ SF_vars(w.luck /\ \E d \in Drains : GivesWay(d) /\ ~SomebodyIsThere(d))
  /\ SF_vars(w.luck /\ \E d \in Drains : LooksAround(d) /\ ~SomebodyIsThere(d))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* The promises.

Announced == {"looks", "leaves", "reads", "folds", "writes", "deletes", "ends"}

TypeOK ==
  /\ w \in Worlds
  /\ pc \in [Drains -> {"off", "begun"} \cup Announced]
  /\ view \in [Drains -> [events : SUBSET Events, state : SUBSET Events]]
  /\ file \in [Drains -> {"none", "young", "old"}]
  /\ left \subseteq {"young", "old"}
  /\ came \subseteq Events /\ queue \subseteq came /\ state \subseteq came
  /\ kills \in 0..w.kills /\ hours \in 0..w.hours

\* No two drains fold the state of one session at once: of those that found nobody else, one at most can still replace it, in
\* this round or in a later one.
CanWrite(d) == pc[d] \in {"reads", "folds", "writes", "deletes"} /\ file[d] # "none"
NoTwoFoldAtOnce == \A d, x \in Drains : CanWrite(d) /\ CanWrite(x) => d = x

\* Who replaces a state file has read what it says now.
WhoWritesHasSeenWhatIsThere == \A d \in Drains : pc[d] = "writes" /\ file[d] # "none" => view[d].state = state

\* Each event that came waits, or the state knows of it.
NoEventIsLost == came \subseteq queue \cup state

\* A drain that is over has no directory there. That of a killed one is in `left`.
NoFileWithoutItsDrain == \A d \in Drains : file[d] # "none" => pc[d] \in Announced

\* Two that start in the same instant both give way, and nothing else happens. Until a drain knows that nobody else is at work
\* it changes nothing but its own directory, and it takes away only those that are older than an hour.
WhoGivesWayTouchesNothing ==
  [][\A d \in Drains : pc[d] \in {"begun", "looks", "leaves"} /\ pc'[d] # pc[d] =>
       /\ queue' = queue /\ state' = state
       /\ \A x \in Drains \ {d} : file[x] = "young" => file'[x] = "young"
       /\ "young" \in left => "young" \in left']_vars

\* Who gives way does so for a directory that is younger than an hour. So a killed drain keeps nobody away for longer.
AKilledDrainIsInTheWayForAnHour == [][\A d \in Drains : pc[d] = "looks" /\ pc'[d] = "leaves" => SomebodyIsThere(d)]_vars

\* No event waits for ever. With `NoEventIsLost`: the state knows of it in the end.
EveryEventIsTaken == \A e \in Events : e \in queue ~> e \notin queue

ADrainEnds == \A d \in Drains : pc[d] # "off" ~> pc[d] = "off"

-----------------------------------------------------------------------------
\* The worlds. `luck` only where two commands come again and again.
World(hooks, readers) ==
  [waiting |-> {"start"}, hooks |-> hooks, readers |-> readers, kills |-> 0, hours |-> 0, luck |-> FALSE]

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
=============================================================================
