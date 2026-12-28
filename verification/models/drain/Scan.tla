-------------------------------- MODULE Scan --------------------------------
(***************************************************************************)
(* The command `scan` beside the hooks and the drain.                      *)
(***************************************************************************)
\* It captures sessions and links commits as a drain does. But no event waits in the queue that would have its work done again
\* when it is killed, and nobody tells the commits that wait what it has brought.
\*
\* WHAT IT MODELS. ARCHITECTURE 5.10, and of it what two programs touch: the store, `state/tried`, `state/captured/` with
\* `state/facts/`, and `lock`. With it 5.1 (the order of the writes, `tried` before `captured/`; a drain that waits gives up
\* after 10 seconds); 5.2 ("Decided again", which evidence there is, `scan` as an observer); 5.3, steps 5 to 9; 5.4, the pair of
\* an amend; 5.6 and 5.9, a purge and a pause that come in between; 4.3, what is not written again; FORMATS 6. DECISIONS D42,
\* D43, D56, D89. Packet M3-7b. REQ-CAPTURE-007, REQ-CAPTURE-009, REQ-LINK-007, REQ-LINK-008, REQ-LINK-009, REQ-PRIV-002,
\* REQ-PRIV-004. All of it as of commit 414f5d5.
\*
\* TAKEN OVER from `Drain.tla`, which has the inside of a drain: here a round is one step. `Round` says what a round looks at,
\* for which commits there is news, what it decides, and what is there after each of its six writes. A drain that is killed
\* leaves the first of them.
\*
\* HOW TO READ IT. A scenario is a small world (`Table`). An agent writes its transcript (`AgentWrites`). A commit is made and
\* is in the reflog at once; its event comes later or never (`CommitIsMade`, `HookWrites`). A drain waits for the lock and works
\* round by round (`SomebodyDrains`, `Drains`). The scan goes through these steps:
\*   first     it drains, as a reader does (`ScanDrains`);
\*   look      without the lock it finds out which sessions are of this repository, and reads the reflogs (`ScanLooks`);
\*   round     it asks for the lock (`ScanReads`) and
\*   captures  writes what it has read of one session (`ScanCaptures`), and so on for each session;
\*   again     it drains once more;
\*   commits   it asks for the lock (`ScanDecides`) and
\*   decides   writes the links that are missing (`ScanWrites`).
\* It can be cut short at any point, also between two writes (`ScanIsCut`): killed, or refused the lock for 10 seconds. `calm`
\* is "yes" when a scan came to its end and nothing has happened since it began.
\*
\* THE RULES OF A SCAN. These are the names in `Rules`. Every configuration has all of them, and `Captured = "all"`. They say
\* what 5.10 left open at that commit, and two of them are other than the packet had them before this model (its decisions 3 and
\* 4). Below each: what fails without it, in which scenarios, and the length of the trace. With two workers that can differ by a
\* step or two.
\*   tells           A capture that is news, because its snapshot is not the one that `captured/` names, takes all names out of
\*                   `decided` in `state/tried`: the next drain decides each commit that waits once more.
\*                     CapturedMeansTold             Waits, Silent, Family, Paused 7, Named, Beside 9, Late 10, Words 11
\*                     NoNewsIsHidden                Paused 6, Waits, Silent, Named, Family 7, Beside 9, Late 10, Words 11
\*   tells-first     That is the first write of the hold, before the store. A drain does it after the store, because its event
\*                   is still there when it is killed.
\*                     NoNewsIsHidden                Paused 6, Waits, Named 7, Family 8, Late 10, Beside, Words 11
\*   drains-again    After its last capture and before its commits the scan drains once more.
\*                     WhatIsThereIsFound            Amend 9, Waits, Silent, Named, Paused 10, Begins 11, Family, Beside 12,
\*                                                   Late, Words 13
\*                     AmendedKeepsItsSession        AmendMark 10, AmendBeside 12
\*   leaves-lock     Between two holds it leaves the lock alone for longer than the 50 ms after which a drain asks again.
\*                     ADrainWaitsForOneRound        Beside, Begins, AmendBeside, Rounds 8, all others 12 at most
\*   asks-in-hold    The pause and the tombstones are asked in the hold that writes.
\*                     NothingIsCapturedWhilePaused  Paused 8
\*                     PurgedStaysAway               Purged 8
\*   by-the-store    The commits are decided with the sessions that the ledger has in that hold, by what is stored of them.
\*                     NoLinkWithoutItsSession       Named 9
\*                     PurgedStaysAway               Purged 12
\*   commits-always  They are decided also when nothing was captured: an earlier scan can have been cut after its captures.
\*                     WhatIsThereIsFound            Amend 7, Late, Unheard, Script, Purged 9, Words 14, Beside, Begins,
\*                                                   AmendBeside 15, Family 21
\*                     AmendedKeepsItsSession        AmendMark 8
\*                     ASecondScanWritesNothing      Waits 9, Withdrawn 12, Paused 19, Named 20
\*   looked-too      A commit whose event waits is the drain's until a drain has looked at it: until `tried` names it, in
\*                   `decided` or in `unreached`. From then on the scan decides it too, because it knows sessions that no hook
\*                   and no marker told of.
\*                     WhatIsThereIsFound            Beside, Begins 13, Words 15
\*                     AmendedKeepsItsSession        Amend, AmendMark 12, AmendBeside 14
\*   marks           Such a commit is decided with the marker of its event.
\*                     AmendedKeepsItsSession        AmendMark 12
\*   old-too         A commit of the reflogs that an amend of them replaced is decided although nothing reaches it, as D56 has
\*                   it for the drain. (Of the reflogs: one that was made here, by its own entry. An amend can also replace a
\*                   commit that was fetched.)
\*                     AmendedKeepsItsSession        Amend, AmendMark 12, AmendBeside 14
\*   pairs-always    The pair of such an amend is handled whatever the queue has.
\*                     AmendedKeepsItsSession        AmendBeside 16
\*   adds-only       Nothing is written that says no more than what is there, `scan` not counted; and no `assisted` beside an
\*                   `agent`.
\*                     NothingIsWrittenTwice         Waits, Silent 10, Named, Amend, Paused 11, Late, Unheard, Purged 12, Script
\*                                                   13, and more
\*   heeds-voids     Nothing is written for a commit and a session whose link a person withdrew.
\*                     AWithdrawalStands             Withdrawn 10
\*   open-counts     A session that is open by its state file is waited for as a drain does it: while its transcript, as stored,
\*                   stops before the commit, the words of a command alone do not count.
\*                     NoWordsBeforeTheMaker         Words 12
\*
\* FOR WHICH SESSIONS it writes `captured/` and `facts/` (`Captured`) matters less than that it tells. With `tells` that can be
\* "all" or "without-state", which are those without a file in `state/sessions/`; "none" breaks ASecondScanWritesNothing
\* (Beside, Begins, AmendBeside 18, Words 20). Without `tells` each of the three hides news:
\*                       "all"            "without-state", as the packet had it               "none"
\*   CapturedMeansTold   as at `tells`    Family, Named 9                                     holds
\*   NoNewsIsHidden      as at `tells`    Waits, Named, Family, Paused 7, Beside 9, Late 10,  as beside it
\*                                        Words 11
\* In `Family` the sub-session that made the commit has no file in `state/sessions/`, because hooks told only of the one that
\* started it.
\*
\* TWO THINGS ARE NOT PROMISED. Both are rules of the drain (5.2), a whole scan makes both good at once, and otherwise the
\* commit is decided when its day is over or other news comes.
\*   - `unheard`. A scan captures a session of which no hook has told, and is cut before it comes to the commits. Then a hook
\*     tells of the session for the first time. Its transcript is that of the capture, so this is no news, and a commit that
\*     waits for another session is not decided again for this one, though this one made it. An `import` before the first hook
\*     does the same. Without this exception CapturedMeansTold fails (Begins 10). When the first event of a session counts as
\*     news, it is not needed (tried).
\*   - A purge is no news either. When somebody purges the session that a commit waits for, the commit goes on waiting, for
\*     nobody. No scan is needed for that. So after a purge the promises on news do not ask any more whom a commit waits for,
\*     only whether the link of its maker is missing. Without this exception CapturedMeansTold fails (7 states, in the runs on a
\*     copy that are named below). When the purge takes the names out of `decided` too, it is not needed (tried).
\*
\* FOUR THINGS DO NOT MATTER for these promises, each tried on a copy:
\*   - whether the scan drains at its beginning (it stays, because an event can say that a session also worked outside, which
\*     this model does not have);
\*   - whether it reads the reflogs before the files or in the hold of the commits;
\*   - whether it decides all commits in one hold, or each in a hold of its own with the pairs in the last one;
\*   - whether it leaves a commit to the drain that no drain has looked at (`looked-too`), or decides each commit of the
\*     reflogs, with the marker of its event if one waits. The rule is there for a rebase, which this model does not have: its
\*     commits wait until it has ended.
\*
\* LEFT OUT, AND WHY THAT IS SAFE.
\*   - Which files are looked at, the bound, which entries of a reflog count, what makes a session one of this repository,
\*     `mixed`, `register.exclude`, limits, unpacking, what is printed, `--dry-run`: the scan alone reads and says that. Tests
\*     have it.
\*   - Rounds with several sessions. Here a round has one. With more, `tried` comes first for all of them, and a cut leaves some
\*     of them captured and some not, as a cut between two rounds does here.
\*   - Files that fail, and a Git that refuses: the scan ends there, and that is a cut. So does a drain that cannot write
\*     `tried`. A `tried` that cannot be read, or of a newer version, is left alone, and every drain then decides each commit
\*     that waits (`Drain.tla`, `Newer`).
\*   - File systems without locks. There the scan writes neither `tried` nor `captured/`, as `import` (D89, point 5;
\*     `Announce.tla`). That is "none" without `tells`, above: CapturedMeansTold and WhatIsThereIsFound hold then, tried with
\*     the lock.
\*   - Two scans at once, and an `import` beside one. Each hold reads `tried`, `captured/` and the ledger anew, so two scans do
\*     what one after the other does, hold by hold. `import` writes `captured/` and tells nobody: without `tells`, see above.
\*     That is a fault of today.
\*   - What Git says of the commits, and whether a ref reaches them, can be read before the hold: a commit never changes, and a
\*     link of one that lost its last ref meanwhile does no harm. (Here it is asked in the hold.)
\*   - Several amends in a row: the pairs of the reflog go to the function of 5.4. A rebase: the scan does not look for its
\*     pairs. While one is under way the drain leaves the events of that worktree, `tried` does not name those that it left, and
\*     so they are not the scan's.
\*   - Sessions that a remote's ledger brought. A scan has to decide with those that this clone captured; here there are no
\*     others.
\*   - That the drain of a reader leaves alone what came after its first look (D73). What comes later makes `calm` "no" here.
\*   - The 64 latest sessions and the 30 days of a decision. The rest of the ledger: `sharing/` and `purge/`.
\*   - A power cut can keep `captured/` and lose `tried`, as after a drain (`Cut` in `Drain.tla`; D39, D73).
\*   - Time, except as order.
\*
\* SMALL NUMBERS, AND WHY THEY STILL SHOW THE FAULTS. Up to three sessions: one that made the commit, its sub-session, one that
\* the commit waits for. Up to two commits, because an amend has two. One drain that waits, since a second one could only wait
\* beside it. A round of the scan is shorter than the 10 seconds of a drain: it has the bound of a drain's own round. One cut
\* and two scans, so that one is cut and the next makes it good, or one is whole and the next finds nothing to do. The scenarios
\* are chosen by hand, and each begins in the middle of something, but for `Anew`, which begins with nothing. And once, on a
\* copy: 97 worlds from an empty register, 40 million states in all, with one commit and either two sessions of a worktree or a
\* session and its sub-session. They differ in who made the commit, what the transcript has of the call, whom the marker names,
\* who edited files of it, and whose words name a Git command; some have an amend, a withdrawn link, a pause, a purge, the end
\* of a session, a second write, a second scan or a second cut. They showed the second of the two exceptions above, which no
\* scenario here shows. With it every promise holds (`AScanEnds` was not asked there).
\*
\* FAIRNESS, AND WHAT GIVES IT IN THE PRODUCT.
\*   - A drain ends (`ADrainEnds` of `Drain.tla`), and so does the one of the scan.
\*   - A scan that needs no lock, or has it, goes on: the operating system, and files with an end.
\*   - A scan that asks again and again gets a lock that is free again and again: as every command it signs `lock.wait` when the
\*     lock is busy, and then drains give way after a round (5.1). Only `AScanEnds` needs this. Without the sign it fails
\*     (Paused 18): drains that find nothing to do can be in the way each time that the scan asks.
\*
\* THE CONFIGURATIONS. `Scan.cfg`, in the fast gate: all scenarios but `Anew`, all promises but `AScanEnds`. In the full gate:
\* `Scan.full.cfg`, the same with two cuts and three scans; `Scan.anew.cfg`, only `Anew`; `Scan.ends.cfg`, `AScanEnds` in the
\* scenarios of `Scan.cfg`.
\*
\* CHANGES THAT BITE, beside the rules above. Each was made in a copy of this file, never here.
\*   A round of the scan moves the ledger before the session ref      Late     AnEntryHasItsSnapshot 6
\*   `adds-only` without its second half, `assisted` beside `agent`   Script   NothingIsWrittenTwice 12
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
  Scenarios,  \* the names of the scenarios that are checked
  Rules,      \* the rules of a scan that hold (header)
  Captured,   \* for which sessions a scan writes `captured/` and `facts/`: "all", "without-state" or "none"
  Kills,      \* how often a drain or a scan is cut short: killed, or refused the lock
  Scans       \* how often somebody types `scan`

(***************************************************************************)
(* Names                                                                   *)
(***************************************************************************)
None == "none"
\* S is the session that a scenario is about, T a sub-session that S started, D another session of the same worktree.
AllSes == {"S", "T", "D"}
AllCommits == {"c1", "c2"}

\* The events. That of a commit has the commit's name; `s`, `d` and `e` are those of sessions; `r` says that c2 took the place
\* of c1.
Said == [ s |-> [ses |-> "S", phase |-> "stop"],
          d |-> [ses |-> "D", phase |-> "stop"],
          e |-> [ses |-> "D", phase |-> "end"] ]
Names == AllCommits \cup DOMAIN Said \cup {"r"}
Kind(e) == IF e \in AllCommits THEN "commit" ELSE IF e = "r" THEN "rewrite" ELSE "session"

\* A state of a transcript: its number, and the commits that it reaches past.
V(number, past) == [n |-> number, past |-> past]
NoFile == V(0, {})

\* A record of a link (FORMATS 3.1): commit, session, kind, evidence, origin.
Link(c, x, kind, ev, from) == [c |-> c, x |-> x, kind |-> kind, ev |-> ev, from |-> from]

(***************************************************************************)
(* The scenarios. Each is a small world in which one question can be asked *)
(***************************************************************************)
All(value) == [x \in AllSes |-> value]
With(some) == [x \in AllSes |-> IF x \in DOMAIN some THEN some[x] ELSE NoFile]
Default ==
  [ ses     |-> {"S"},                          \* the sessions of this repository
    main    |-> All(None),                      \* the session that started a sub-session
    phase   |-> All("no"),                      \* the files of `state/sessions/` at the start
    file    |-> All(NoFile),                    \* the transcripts at the start
    kept    |-> All(NoFile),                    \* what the store and `captured/` have of them at the start
    writes  |-> All(0),                         \* how often the agent still writes on
    made    |-> {"c1"}, makes |-> {},           \* the commits that are there at the start, and those that somebody still makes
    by      |-> [c1 |-> "S", c2 |-> "S"],       \* who makes them ("P" is a person)
    tells   |-> [c1 |-> "id", c2 |-> "id"],     \* what a transcript has of the call: the commit's ID, only its words, or nothing
    marker  |-> [c1 |-> None, c2 |-> None],     \* the session that the marker of the committing process names
    edits   |-> {},                             \* <<x, c>>: the session edited files of the commit
    words   |-> {},                             \* <<x, c>>: a call of the session named a Git command, and did not make the commit
    voids   |-> {},                             \* <<c, x>>: a person withdrew the link
    amend   |-> FALSE,                          \* c2 takes the place of c1
    links   |-> {}, queue |-> {}, decided |-> {},
    comes   |-> {},                             \* the events that hooks can still write; each can also be lost
    days    |-> {},                             \* the commits whose day can end
    pauses  |-> 0, purges |-> {} ]

Table ==
  [ \* c1 was decided early and waits for S, whose transcript stopped before it. S writes on. Its next event may never come.
    Waits |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(1, {})]), !.kept = With([S |-> V(1, {})]), !.writes["S"] = 2,
                      !.edits = {<<"S", "c1">>}, !.links = {Link("c1", "S", "assisted", {"files"}, None)},
                      !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"s"}, !.days = {"c1"}],
    \* The same with a silent session: only the marker of c1 named it.
    Silent |->
      [Default EXCEPT !.phase["S"] = "start", !.file = With([S |-> V(1, {})]), !.kept = With([S |-> V(1, {})]), !.writes["S"] = 2,
                      !.marker["c1"] = "S", !.links = {Link("c1", "S", "agent", {"env"}, None)}, !.queue = {"c1"}, !.decided = {"c1"}],
    \* The marker names a session whose transcript the drain did not find. It appears later.
    Named |->
      [Default EXCEPT !.writes["S"] = 2, !.marker["c1"] = "S", !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"s"}],
    \* T, a sub-session, made c1 and writes on. The commit waits for S, whose transcript need not grow.
    Family |->
      [Default EXCEPT !.ses = {"S", "T"}, !.main["T"] = "S", !.phase["S"] = "stop", !.file = With([S |-> V(1, {}), T |-> V(1, {})]),
                      !.kept = With([S |-> V(1, {}), T |-> V(1, {})]), !.writes = [All(1) EXCEPT !["D"] = 0], !.by["c1"] = "T",
                      !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"s"}],
    \* S, of which no hook told, made c1. The commit waits for D, which is open.
    Beside |->
      [Default EXCEPT !.ses = {"S", "D"}, !.phase["D"] = "stop", !.file = With([S |-> V(1, {"c1"}), D |-> V(1, {})]),
                      !.kept = With([D |-> V(1, {})]), !.writes["D"] = 1, !.edits = {<<"S", "c1">>},
                      !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"d", "e"}, !.days = {"c1"}],
    \* The same, and S gets its hooks while the commit waits.
    Begins |->
      [Default EXCEPT !.ses = {"S", "D"}, !.phase["D"] = "stop", !.file = With([S |-> V(1, {"c1"}), D |-> V(1, {})]),
                      !.kept = With([D |-> V(1, {})]), !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"s", "d"}],
    \* The events of two commits are lost or late. A drain and a scan decide them in any order. Hooks told of S.
    Late |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(2, {"c1"})]), !.kept = With([S |-> V(1, {})]), !.writes["S"] = 1,
                      !.makes = {"c2"}, !.tells["c2"] = "words", !.marker["c1"] = "S", !.edits = {<<"S", "c1">>, <<"S", "c2">>},
                      !.comes = {"c1", "c2", "s"}],
    \* No hook told of S yet. It goes on and makes a commit while the scan runs.
    Unheard |->
      [Default EXCEPT !.file = With([S |-> V(1, {"c1"})]), !.writes["S"] = 1, !.makes = {"c2"}, !.marker["c1"] = "S",
                      !.edits = {<<"S", "c1">>}, !.comes = {"c1", "s"}],
    \* A script of S made c1: only the marker says so, and the files that S edited.
    Script |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(2, {"c1"})]), !.kept = With([S |-> V(1, {})]),
                      !.tells["c1"] = "marker", !.marker["c1"] = "S", !.edits = {<<"S", "c1">>}, !.comes = {"c1", "s"}],
    \* D made c1 and has not written its answer yet. A call of S that named a Git command ran at the same time.
    Words |->
      [Default EXCEPT !.ses = {"S", "D"}, !.phase["D"] = "stop", !.file = With([S |-> V(1, {"c1"}), D |-> V(1, {})]),
                      !.kept = With([D |-> V(1, {})]), !.writes["D"] = 1, !.by["c1"] = "D", !.words = {<<"S", "c1">>},
                      !.edits = {<<"S", "c1">>}, !.comes = {"c1", "d"}, !.days = {"c1"}],
    \* A person took the link of c1 back, and amends the commit.
    Withdrawn |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(2, {"c1"})]), !.kept = With([S |-> V(1, {})]),
                      !.voids = {<<"c1", "S">>}, !.amend = TRUE, !.makes = {"c2"}, !.by["c2"] = "P", !.comes = {"s", "r"}],
    \* A person amends a commit of S before any drain decided it. The event of the amend is there, late or lost.
    Amend |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(1, {"c1"})]), !.kept = With([S |-> V(1, {"c1"})]),
                      !.amend = TRUE, !.makes = {"c2"}, !.by["c2"] = "P", !.queue = {"c1"}, !.comes = {"c2", "r"}],
    \* The same where only the marker says who made the commit.
    AmendMark |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(1, {"c1"})]), !.kept = With([S |-> V(1, {"c1"})]),
                      !.tells["c1"] = "marker", !.marker["c1"] = "S", !.amend = TRUE, !.makes = {"c2"}, !.by["c2"] = "P",
                      !.queue = {"c1"}, !.comes = {"r"}],
    \* The same where no hook told of S, and the commit waits for D.
    AmendBeside |->
      [Default EXCEPT !.ses = {"S", "D"}, !.phase["D"] = "stop", !.file = With([S |-> V(1, {"c1"}), D |-> V(1, {})]),
                      !.kept = With([D |-> V(1, {})]), !.amend = TRUE, !.makes = {"c2"}, !.by["c2"] = "P",
                      !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"r", "d"}],
    \* Somebody types `pause`, and `resume`.
    Paused |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(2, {"c1"})]), !.kept = With([S |-> V(1, {})]), !.writes["S"] = 1,
                      !.queue = {"c1"}, !.decided = {"c1"}, !.comes = {"s"}, !.pauses = 2],
    \* Somebody types `purge S`.
    Purged |->
      [Default EXCEPT !.phase["S"] = "stop", !.file = With([S |-> V(2, {"c1"})]), !.kept = With([S |-> V(1, {})]), !.writes["S"] = 1,
                      !.comes = {"c1", "s"}, !.purges = {"S"}],
    \* Three sessions, so four times that the scan has the lock, and events that come meanwhile.
    Rounds |->
      [Default EXCEPT !.ses = AllSes, !.file = All(V(1, {"c1"})), !.by["c1"] = "P", !.comes = {"c1", "s", "d"}],
    \* Nothing is there yet: agents, hooks, drains and scans make every state themselves.
    Anew |->
      [Default EXCEPT !.ses = {"S", "D"}, !.writes = [S |-> 2, T |-> 0, D |-> 1], !.made = {}, !.makes = {"c1"},
                      !.words = {<<"D", "c1">>}, !.edits = {<<"S", "c1">>}, !.comes = {"c1", "s", "d"}, !.days = {"c1"}] ]

VARIABLES
  sc,                                        \* the scenario
  made, over, minute, file, writes,          \* the world: the commits, those whose day or minute is over, the transcripts
  at, phase, decided, noted, cap, paused,    \* the register: events, `state/sessions/`, `state/tried` (two), `captured/`, the pause
  snap, entry, links, tomb,                  \* the store: the session refs, and in the ledger the entries, links and tombstones
  d, n,                                      \* a drain that a hook or a reader started, and the scan
  left,                                      \* what can still be cut short, how many scans are still typed, how many pauses
  calm, hushed, unheard                      \* for the promises alone

world == <<made, over, minute, file, writes>>
local == <<at, phase, decided, noted, cap>>
store == <<snap, entry, links, tomb>>
vars  == <<sc, world, local, paused, store, d, n, left, calm, hushed, unheard>>

X == Table[sc]
Ses == X.ses

\* The scan: where it is, the sessions that are still to capture, the commits of the reflogs, the transcript that it has read,
\* the records that it will write. `saw` and `news` are only for two of the rules that can be switched off.
Idle == [pc |-> "idle", todo |-> {}, list |-> {}, view |-> NoFile, plan |-> {}, saw |-> {}, news |-> FALSE]

Init ==
  /\ sc \in Scenarios
  /\ made = X.made /\ over = {} /\ minute = {} /\ file = X.file /\ writes = X.writes
  /\ at = [e \in Names |-> IF e \in X.queue THEN "queue" ELSE "none"]
  /\ phase = X.phase /\ decided = X.decided /\ noted = {} /\ cap = X.kept /\ paused = FALSE
  /\ snap = X.kept /\ entry = X.kept /\ links = X.links /\ tomb = {}
  /\ d = 0 /\ n = Idle /\ left = [kills |-> Kills, scans |-> Scans, pauses |-> X.pauses]
  /\ calm = "no" /\ hushed = FALSE /\ unheard = {}

(***************************************************************************)
(* What is said of a commit (5.2). `M`: the sessions of the decision. `v`: *)
(* for each of them the commits that its transcript, as far as it is known,*)
(* reaches past.                                                           *)
(***************************************************************************)
\* `tool-commit`: "the call's output contains ... the commit ID", or "the call's command has the word `git` followed ... by"
\* one that commits. "If this holds for more than one session, it holds only for those whose output has the commit ID; if that
\* is still more than one, it holds for none".
ById(c, M, v) == {x \in M : c \in v[x] /\ X.by[c] = x /\ X.tells[c] = "id"}
ByWords(c, M, v) == {x \in M : c \in v[x] /\ ((X.by[c] = x /\ X.tells[c] = "words") \/ <<x, c>> \in X.words)}
Maker(c, M, v) ==
  LET some == ById(c, M, v) \cup ByWords(c, M, v)
  IN IF Cardinality(some) <= 1 THEN some ELSE IF Cardinality(ById(c, M, v)) = 1 THEN ById(c, M, v) ELSE {}

\* `early`: "the drain does not yet record a `tool-commit` that rests on the words of a command alone ... while a session that
\* is open in the worktree ... has a transcript that stops before the commit". `isScan`: "`scan` adds the evidence `scan`"
\* (5.2).
Decide(c, M, v, marker, early, isScan) ==
  LET maker == IF early THEN Maker(c, M, v) \cap ById(c, M, v) ELSE Maker(c, M, v)
      ev(x) == (IF x = marker THEN {"env"} ELSE {}) \cup (IF x \in maker THEN {"tool"} ELSE {})
               \cup (IF <<x, c>> \in X.edits THEN {"files"} ELSE {})
      kind(x) == IF ev(x) = {"files"} THEN "assisted" ELSE "agent"
  IN {Link(c, x, kind(x), IF isScan THEN ev(x) \cup {"scan"} ELSE ev(x), None) : x \in {x \in M : ev(x) # {}}}

\* "An observation by a hook or a scan is not written when the pair has a Void, or when the ledger already has a record of the
\* same logical link whose evidence includes all of the new evidence" (4.3).
IsVoid(l) == <<l.c, l.x>> \in X.voids
IsSame(l, m) == l.c = m.c /\ l.x = m.x /\ l.kind = m.kind /\ l.from = m.from
IsThere(l, all) == \E m \in all : IsSame(l, m) /\ l.ev \subseteq m.ev
\* The same with what decision 5 of the packet adds for a scan.
SaysNoMore(l, all) ==
  \E m \in all : \/ IsSame(l, m) /\ l.ev \ {"scan"} \subseteq m.ev
                 \/ l.kind = "assisted" /\ m.kind = "agent" /\ l.c = m.c /\ l.x = m.x

\* The links of c1 that go to c2, which took its place (5.4). "A session that was withdrawn from a commit goes no further".
Copies(all) ==
  {Link("c2", l.x, "rewritten", {"amend"}, "c1") : l \in {l \in all : l.c = "c1" /\ ~IsVoid(l) /\ <<"c2", l.x>> \notin X.voids}}

(***************************************************************************)
(* The queue                                                               *)
(***************************************************************************)
Queue == {e \in Names : at[e] = "queue"}
\* Nothing reaches a commit that was amended. It is left when "no `rewrite` event in the queue names" it either (5.1).
Lost == IF X.amend /\ "c2" \in made THEN {"c1"} ELSE {}
IsLeft(c) == c \in Lost /\ "r" \notin Queue
IsStored(x) == snap[x] = file[x] /\ entry[x] = file[x]
AsCaptured(x) == cap[x] = file[x] /\ IsStored(x)

\* The sessions that can have made a commit: "known to have worked in that worktree", and that is by `state/sessions/`, or
\* named by its marker, and those that these started.
Candidates(c, ph) ==
  LET own == {x \in Ses : ph[x] # "no" \/ x = X.marker[c]}
  IN (own \cup {x \in Ses : X.main[x] \in own}) \ tomb
\* Those that it waits for: the open ones, and a session that the marker names and nobody has found (D42).
Awaited(c, ph) == {x \in Candidates(c, ph) : ph[x] \in {"start", "stop"} \/ (ph[x] = "no" /\ x = X.marker[c])}

\* News that no event brings: of a silent session that the marker names "each drain asks for the size and the modification
\* time of its file"; one that is not here yet is waited for "until a session with that ID is captured".
SilentNews(c) ==
  LET x == X.marker[c]
  IN /\ x \in Ses \ tomb
     /\ \/ phase[x] = "start" /\ file[x].n > 0 /\ cap[x] # file[x]
        \/ phase[x] = "no" /\ cap[x].n > 0

\* "Between two decisions a waiting commit costs nothing ... until there is news" (5.2). `state/tried` says which were
\* decided.
IsDue(c, ph, news) ==
  \/ c \notin decided \/ c \in over
  \/ Awaited(c, ph) = {}
  \/ Candidates(c, ph) \cap news # {}
  \/ SilentNews(c)

\* What the events `now` say of the sessions: their state afterwards, and for which of them there is news: "a new snapshot of
\* a session that is open in the worktree, the end of such a session" (5.2). A sub-session is looked at with the session that
\* started it.
Says(now, x) == {Said[e].phase : e \in {e \in now : Said[e].ses = x}}
PhaseAfter(now) == [x \in AllSes |-> IF "end" \in Says(now, x) THEN "end" ELSE IF "stop" \in Says(now, x) THEN "stop" ELSE phase[x]]
LookedAt(now) == {x \in Ses \ tomb : file[x].n > 0 /\ {x, X.main[x]} \cap {Said[e].ses : e \in now} # {}}
NewsOf(now) == {x \in LookedAt(now) : cap[x] # file[x]} \cup {x \in Ses : "end" \in Says(now, x)}
OfSessions == {e \in Queue : Kind(e) = "session"}

HasWork ==
  \E e \in Queue :
    CASE Kind(e) = "session" -> ~paused
      [] Kind(e) = "commit" -> IF IsLeft(e) THEN e \notin noted \/ e \in minute ELSE IsDue(e, phase, {})
      [] OTHER -> e \notin decided \/ "c1" \notin Queue

(***************************************************************************)
(* A round of a drain, taken over from Drain.tla as one step: all that it  *)
(* reads and decides, and what is there after its six writes.              *)
(***************************************************************************)
Round ==
  LET now     == IF paused THEN {} ELSE OfSessions
      ph      == PhaseAfter(now)
      looked  == LookedAt(now)
      news    == NewsOf(now)
      commits == {c \in Queue : Kind(c) = "commit"}
      gone    == {c \in commits : IsLeft(c)}
      due     == {c \in commits \ gone : IsDue(c, ph, news)}
      idle    == (commits \ gone) \ due
      have(c) == {x \in Candidates(c, ph) : file[x].n > 0}
      \* "A `commit` event whose decision needs a capture that the pause holds back waits with it" (5.9).
      held    == {c \in due : paused /\ \E x \in have(c) : ~AsCaptured(x)}
      able    == due \ held
      \* A session that a marker named and whose file was found "is treated as if a `session` event had named it" (5.3).
      ph2     == [x \in AllSes |-> IF ph[x] = "no" /\ \E c \in able : x = X.marker[c] /\ x \in have(c) THEN "start" ELSE ph[x]]
      past    == [x \in AllSes |-> file[x].past]
      \* "until the transcripts of those sessions reach past the commit or one day has passed" (5.2)
      waits   == {c \in able : c \notin over /\ \E x \in Awaited(c, ph2) : c \notin past[x]}
      found   == {l \in UNION {Decide(c, have(c), past, X.marker[c], c \in waits, FALSE) : c \in able} : ~IsVoid(l)}
      fresh   == {l \in found : ~IsThere(l, links)}
      read    == looked \cup UNION {have(c) : c \in able}
      stores  == {x \in looked \cup {l.x : l \in found} : ~IsStored(x)}
      caps    == {x \in read : x \in stores \/ IsStored(x)}
      \* A capture that is news for a commit that this round did not decide: its name goes from `decided`.
      missed  == {c \in idle : \E x \in Candidates(c, ph2) \cap caps : cap[x] # file[x]}
      dropped == {c \in gone : c \in noted /\ c \in minute}
      pairs   == {r \in Queue : Kind(r) = "rewrite"}
      holds   == {r \in pairs : "c1" \in Queue \ (able \cup idle)}
      rests   == {r \in pairs \ holds : "c1" \in waits \cup idle}
      copied  == IF pairs = holds THEN {} ELSE {l \in Copies(links \cup fresh) : ~IsThere(l, links)}
      done    == now \cup (able \ waits) \cup dropped \cup (pairs \ (holds \cup rests))
  IN [ snap    |-> [x \in AllSes |-> IF x \in stores THEN file[x] ELSE snap[x]],
       entry   |-> [x \in AllSes |-> IF x \in stores THEN file[x] ELSE entry[x]],
       links   |-> links \cup fresh \cup copied,
       phase   |-> ph2,
       decided |-> ((idle \cap decided) \ missed) \cup waits \cup rests,
       noted   |-> gone \ dropped,
       cap     |-> [x \in AllSes |-> IF x \in caps THEN file[x] ELSE cap[x]],
       at      |-> [e \in Names |-> IF e \in done THEN "gone" ELSE at[e]] ]

Changes(p) ==
  p # [snap |-> snap, entry |-> entry, links |-> links, phase |-> phase, decided |-> decided, noted |-> noted, cap |-> cap,
       at |-> at]

\* The first `k` of the six writes: "the first moves each session ref ...; the second moves `refs/register/ledger`";
\* "`state/sessions/`, then `state/tried`, then `state/captured/` and `state/facts/`, and the events last" (5.1).
Writes(p, k) ==
  /\ snap' = IF k >= 1 THEN p.snap ELSE snap
  /\ entry' = IF k >= 2 THEN p.entry ELSE entry
  /\ links' = IF k >= 2 THEN p.links ELSE links
  /\ phase' = IF k >= 3 THEN p.phase ELSE phase
  /\ decided' = IF k >= 4 THEN p.decided ELSE decided
  /\ noted' = IF k >= 4 THEN p.noted ELSE noted
  /\ cap' = IF k >= 5 THEN p.cap ELSE cap
  /\ at' = IF k >= 6 THEN p.at ELSE at
  /\ unheard' = {x \in unheard : cap'[x] = cap[x]}
  /\ UNCHANGED tomb

(***************************************************************************)
(* The world. After each of these steps a scan has something new to find,  *)
(* or can have it.                                                         *)
(***************************************************************************)
\* The scan has the lock. (A drain has it only within one step.)
IsHeld == n.pc \in {"captures", "decides"}
Stirs == calm' = "no"

\* What an agent writes reaches past every commit that is there by then.
AgentWrites(x) ==
  /\ writes[x] > 0
  /\ file' = [file EXCEPT ![x] = V(@.n + 1, made)]
  /\ writes' = [writes EXCEPT ![x] = @ - 1]
  /\ Stirs
  /\ UNCHANGED <<sc, made, over, minute, local, paused, store, d, n, left, hushed, unheard>>

\* A commit is in the reflog at once. Its event comes later, or never.
CommitIsMade(c) ==
  /\ c \in X.makes \ made
  /\ made' = made \cup {c}
  /\ Stirs
  /\ UNCHANGED <<sc, over, minute, file, writes, local, paused, store, d, n, left, hushed, unheard>>

\* A hook writes its event, without the lock, and starts a drain. "while [the pause] is there the hooks write no event" (5.9).
HookWrites(e) ==
  /\ e \in X.comes /\ at[e] = "none" /\ ~paused
  /\ CASE Kind(e) = "session" -> file[Said[e].ses].n > 0
       [] Kind(e) = "commit" -> e \in made
       [] OTHER -> "c2" \in made
  /\ at' = [at EXCEPT ![e] = "queue"]
  /\ d' = IF d = 0 THEN (IF IsHeld THEN 2 ELSE 1) ELSE d
  /\ Stirs
  /\ UNCHANGED <<sc, world, phase, decided, noted, cap, paused, store, n, left, hushed, unheard>>

DayEnds(c) ==
  /\ c \in X.days \ over
  /\ over' = over \cup {c}
  /\ Stirs
  /\ UNCHANGED <<sc, made, minute, file, writes, local, paused, store, d, n, left, hushed, unheard>>

\* The 60 seconds of a commit that nothing reaches (5.1).
MinuteEnds(c) ==
  /\ c \in noted \ minute
  /\ minute' = minute \cup {c}
  /\ Stirs
  /\ UNCHANGED <<sc, made, over, file, writes, local, paused, store, d, n, left, hushed, unheard>>

\* "`pause` returns when that is true: after it has created the file it waits for `lock`" (5.9).
PauseBegins ==
  /\ ~paused /\ left.pauses > 0
  /\ paused' = TRUE /\ left' = [left EXCEPT !.pauses = @ - 1]
  /\ Stirs
  /\ UNCHANGED <<sc, world, local, store, d, n, hushed, unheard>>
PauseReturns ==
  /\ paused /\ ~hushed /\ ~IsHeld
  /\ hushed' = TRUE
  /\ UNCHANGED <<sc, world, local, paused, store, d, n, left, calm, unheard>>
Resumes ==
  /\ hushed
  /\ paused' = FALSE /\ hushed' = FALSE
  /\ Stirs
  /\ UNCHANGED <<sc, world, local, store, d, n, left, unheard>>

\* The removal here, in one hold of the lock (5.6; its inside is `purge/Purge.tla`). The links stay in the ledger.
Purges(x) ==
  /\ x \in X.purges \ tomb /\ ~IsHeld
  /\ tomb' = tomb \cup {x}
  /\ snap' = [snap EXCEPT ![x] = NoFile] /\ entry' = [entry EXCEPT ![x] = NoFile] /\ cap' = [cap EXCEPT ![x] = NoFile]
  /\ phase' = [phase EXCEPT ![x] = "no"]
  /\ at' = [e \in Names |-> IF e \in Queue /\ Kind(e) = "session" /\ Said[e].ses = x THEN "gone" ELSE at[e]]
  /\ Stirs
  /\ UNCHANGED <<sc, world, decided, noted, paused, links, d, n, left, hushed, unheard>>

(***************************************************************************)
(* A drain that a hook or a reader started. `d`: 0, there is none; 1, it   *)
(* waits; 2, it waits and has found the lock busy with a scan; 3, and with *)
(* a second round of it. It asks every 50 ms for 10 seconds.               *)
(***************************************************************************)
SomebodyDrains ==
  /\ d = 0 /\ HasWork
  /\ d' = IF IsHeld THEN 2 ELSE 1
  /\ UNCHANGED <<sc, world, local, paused, store, n, left, calm, hushed, unheard>>

\* Round after round, until there is no work or a round settles nothing.
Drains ==
  /\ d > 0 /\ ~IsHeld
  /\ \E p \in {Round} :
       IF HasWork /\ Changes(p)
       THEN Writes(p, 6) /\ d' = 1
       ELSE UNCHANGED <<local, store, unheard>> /\ d' = 0
  /\ UNCHANGED <<sc, world, paused, n, left, calm, hushed>>

DrainIsKilled ==
  /\ d > 0 /\ ~IsHeld /\ HasWork /\ left.kills > 0
  /\ \E p \in {Round}, k \in 0..5 : Writes(p, k)
  /\ d' = 0 /\ left' = [left EXCEPT !.kills = @ - 1]
  /\ Stirs
  /\ UNCHANGED <<sc, world, paused, n, hushed>>

\* Its 10 seconds can be over when the scan had the lock at least twice. (One round alone is shorter: "Small numbers".)
DrainGivesUp ==
  /\ d = 3 /\ IsHeld
  /\ d' = 0
  /\ UNCHANGED <<sc, world, local, paused, store, n, left, calm, hushed, unheard>>

(***************************************************************************)
(* The scan                                                                *)
(***************************************************************************)
To(pc) == n' = [n EXCEPT !.pc = pc]
Ends == n' = Idle /\ calm' = IF calm = "runs" THEN "yes" ELSE calm

ScanBegins ==
  /\ n.pc = "idle" /\ left.scans > 0
  /\ To("first") /\ left' = [left EXCEPT !.scans = @ - 1]
  /\ calm' = IF calm = "yes" THEN "yes" ELSE "runs"
  /\ UNCHANGED <<sc, world, local, paused, store, d, hushed, unheard>>

\* "it drains first" (5.10), as a reader does, and once more after its captures (`drains-again`).
AfterDrain == IF n.pc = "first" THEN "look" ELSE "commits"
ScanDrains ==
  /\ n.pc \in {"first", "again"}
  /\ \E p \in {Round} :
       IF HasWork /\ Changes(p)
       THEN Writes(p, 6) /\ UNCHANGED n
       ELSE UNCHANGED <<local, store, unheard>> /\ To(AfterDrain)
  /\ UNCHANGED <<sc, world, paused, d, left, calm, hushed>>

\* A reader whose drain does not get the lock goes on, and says that events wait.
ScanSkipsDrain ==
  /\ n.pc \in {"first", "again"} /\ left.kills > 0
  /\ To(AfterDrain) /\ left' = [left EXCEPT !.kills = @ - 1]
  /\ calm' = IF n.pc = "first" THEN calm ELSE "no"
  /\ UNCHANGED <<sc, world, local, paused, store, d, hushed, unheard>>

\* Without the lock: which commits the reflogs name, and which sessions are of this repository. Nothing else is kept of the
\* files.
ScanLooks ==
  /\ n.pc = "look"
  /\ n' = [n EXCEPT !.pc = "round", !.todo = {x \in Ses : file[x].n > 0}, !.list = made,
                    !.saw = IF "asks-in-hold" \in Rules THEN {} ELSE tomb \cup (IF paused THEN {"paused"} ELSE {})]
  /\ UNCHANGED <<sc, world, local, paused, store, d, left, calm, hushed, unheard>>

\* Between two rounds the lock is free for longer than a drain waits between two requests: a drain that waits has had it
\* before the scan asks again (`leaves-lock`).
MayTake == "leaves-lock" \in Rules => d < 2
Passed == IF d \in {1, 2} THEN d + 1 ELSE d

FirstOf(some) == IF "S" \in some THEN "S" ELSE IF "T" \in some THEN "T" ELSE "D"

\* A round has room for one session here. It takes the lock and reads the transcript.
ScanReads ==
  /\ n.pc = "round" /\ n.todo # {} /\ MayTake
  /\ n' = [n EXCEPT !.pc = "captures", !.view = file[FirstOf(n.todo)]]
  /\ d' = Passed
  /\ UNCHANGED <<sc, world, local, paused, store, left, calm, hushed, unheard>>

\* A hook has told of the session, or of the one that started it.
IsTold(x) == {y \in Ses : phase[y] # "no"} \cap {x, X.main[x]} # {}

\* "a drain looks for the file again before each capture" (5.9), and asks the ledger for a tombstone.
IsBarred(x) == IF "asks-in-hold" \in Rules THEN paused \/ x \in tomb ELSE {"paused", x} \cap n.saw # {}

\* The first `k` of the four writes of a round: `state/tried` without the names in `decided`, the session ref, the ledger,
\* `captured/` with `facts/`. Without `tells-first` the state file comes after the store, as in a round of a drain.
Captures(x, v, k) ==
  LET may    == ~IsBarred(x)
      isNew  == cap[x] # v
      isSaid == isNew /\ (Captured = "all" \/ (Captured = "without-state" /\ phase[x] = "no"))
      first  == "tells-first" \in Rules
  IN /\ decided' = IF may /\ isNew /\ "tells" \in Rules /\ k >= (IF first THEN 1 ELSE 3) THEN {} ELSE decided
     /\ snap' = IF may /\ k >= (IF first THEN 2 ELSE 1) THEN [snap EXCEPT ![x] = v] ELSE snap
     /\ entry' = IF may /\ k >= (IF first THEN 3 ELSE 2) THEN [entry EXCEPT ![x] = v] ELSE entry
     /\ cap' = IF may /\ isSaid /\ k >= 4 THEN [cap EXCEPT ![x] = v] ELSE cap
     /\ unheard' = IF cap'[x] = cap[x] THEN unheard ELSE IF IsTold(x) THEN unheard \ {x} ELSE unheard \cup {x}
     /\ UNCHANGED <<at, phase, noted, links, tomb>>

ScanCaptures ==
  /\ n.pc = "captures"
  /\ LET x == FirstOf(n.todo)
     IN /\ Captures(x, n.view, 4)
        /\ n' = [n EXCEPT !.pc = "round", !.todo = @ \ {x}, !.view = NoFile,
                          !.news = @ \/ ("commits-always" \notin Rules /\ <<snap, entry>>' # <<snap, entry>>)]
  /\ UNCHANGED <<sc, world, paused, d, left, calm, hushed>>

ScanHasCaptured ==
  /\ n.pc = "round" /\ n.todo = {}
  /\ IF "commits-always" \in Rules \/ n.news
     THEN To(IF "drains-again" \in Rules THEN "again" ELSE "commits") /\ UNCHANGED calm
     ELSE Ends
  /\ UNCHANGED <<sc, world, local, paused, store, d, left, hushed, unheard>>

\* What the scan has to add for the commits of the reflogs, by what the queue, the state and the store say in one hold of the
\* lock.
Found ==
  LET byStore  == "by-the-store" \in Rules
      known    == IF byStore THEN {x \in Ses \ tomb : entry[x].n > 0} ELSE {x \in Ses : file[x].n > 0}
      past     == [x \in AllSes |-> IF byStore THEN entry[x].past ELSE file[x].past]
      early(c) == "open-counts" \in Rules /\ c \notin over
                  /\ \E x \in Ses \ tomb : phase[x] \in {"start", "stop"} /\ c \notin past[x]
      \* The entry of an amend names both commits.
      isOld(c) == c = "c1" /\ X.amend /\ "c2" \in n.list
      isWanted(c) == c \notin Lost \/ ("old-too" \in Rules /\ isOld(c))
      \* A commit whose event waits is the drain's, unless `state/tried` says that a drain has looked at it and left it there:
      \* as decided, or as one that nothing reaches.
      isMine(c) == c \notin Queue \/ ("looked-too" \in Rules /\ c \in decided \cup noted)
      marker(c) == IF c \in Queue /\ "marks" \in Rules THEN X.marker[c] ELSE None
      heeds(l) == "heeds-voids" \in Rules => ~IsVoid(l)
      adds(l)  == IF "adds-only" \in Rules THEN ~SaysNoMore(l, links) ELSE ~IsThere(l, links)
      found    == UNION {Decide(c, known, past, marker(c), early(c), TRUE) : c \in {c \in n.list : isWanted(c) /\ isMine(c)}}
      fresh    == {l \in found : heeds(l) /\ adds(l)}
      isPair   == isOld("c1") /\ ("pairs-always" \in Rules \/ "r" \notin Queue)
  IN fresh \cup (IF isPair THEN {l \in Copies(links \cup fresh) : adds(l)} ELSE {})

ScanDecides ==
  /\ n.pc = "commits" /\ MayTake
  /\ n' = [n EXCEPT !.pc = "decides", !.plan = Found]
  /\ d' = Passed
  /\ UNCHANGED <<sc, world, local, paused, store, left, calm, hushed, unheard>>

\* One transaction of the ledger.
ScanWrites ==
  /\ n.pc = "decides"
  /\ links' = links \cup n.plan
  /\ Ends
  /\ UNCHANGED <<sc, world, local, paused, snap, entry, tomb, d, left, hushed, unheard>>

\* The scan is killed, between any two of its writes and between any two of its drain's, or finds the lock busy for 10
\* seconds.
ScanIsCut ==
  /\ n.pc # "idle" /\ left.kills > 0
  /\ n' = Idle /\ left' = [left EXCEPT !.kills = @ - 1]
  /\ Stirs
  /\ CASE n.pc = "captures" -> \E k \in 0..3 : Captures(FirstOf(n.todo), n.view, k)
       [] n.pc \in {"first", "again"} /\ HasWork -> \E p \in {Round}, k \in 0..5 : Writes(p, k)
       [] OTHER -> UNCHANGED <<local, store, unheard>>
  /\ UNCHANGED <<sc, world, paused, d, hushed>>

(***************************************************************************)
(* All steps, and which of them must come                                  *)
(***************************************************************************)
WorldStep ==
  \/ \E x \in Ses : AgentWrites(x) \/ Purges(x)
  \/ \E c \in AllCommits : CommitIsMade(c) \/ DayEnds(c) \/ MinuteEnds(c)
  \/ \E e \in Names : HookWrites(e)
  \/ PauseBegins \/ PauseReturns \/ Resumes
ScanStep == ScanDrains \/ ScanLooks \/ ScanReads \/ ScanCaptures \/ ScanHasCaptured \/ ScanDecides \/ ScanWrites

\* The model ends where no program runs. Any other state without a next step is a deadlock.
Finished == n.pc = "idle" /\ d = 0 /\ UNCHANGED vars

Next ==
  \/ WorldStep \/ SomebodyDrains \/ Drains \/ DrainIsKilled \/ DrainGivesUp
  \/ ScanBegins \/ ScanStep \/ ScanSkipsDrain \/ ScanIsCut
  \/ Finished

Leaves(some) == []<>(n.pc \notin some)
Fairness ==
  \* A drain ends, that of the scan too: `ADrainEnds` of Drain.tla.
  /\ []<>(d = 0) /\ Leaves({"first", "again"})
  \* Weak: a scan that needs no lock, or has it, goes on.
  /\ Leaves({"look"}) /\ Leaves({"captures", "decides"})
  \* Strong: when the lock is free for it again and again, it gets it.
  /\ <>[]~(n.pc \in {"round", "commits"} /\ MayTake) \/ []<><<n' # n>>_n

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* The promises                                                            *)
(***************************************************************************)
IsState(v) == v.n \in 0..3 /\ v.past \subseteq AllCommits
TypeOK ==
  /\ sc \in Scenarios /\ made \cup over \cup minute \cup noted \subseteq AllCommits /\ tomb \cup unheard \subseteq Ses
  /\ at \in [Names -> {"none", "queue", "gone"}] /\ decided \subseteq Names
  /\ phase \in [AllSes -> {"no", "start", "stop", "end"}]
  /\ \A x \in AllSes : IsState(file[x]) /\ IsState(cap[x]) /\ IsState(snap[x]) /\ IsState(entry[x])
  /\ d \in 0..3 /\ {paused, hushed} \subseteq BOOLEAN /\ calm \in {"no", "runs", "yes"}
  /\ n.pc \in {"idle", "first", "look", "round", "captures", "again", "commits", "decides"}

Has(c, x, tag) == \E l \in links : l.c = c /\ l.x = x /\ (tag \in l.ev \/ (tag = "files" /\ l.kind = "agent"))
\* A commit that waits, and that the next round does not decide again: no event that is there by now brings news for it.
Waiting == {c \in Queue \cap AllCommits : ~IsLeft(c) /\ ~IsDue(c, PhaseAfter(OfSessions), NewsOf(OfSessions))}
\* What these transcripts say is news for it: each session that it waits for has reached past it, or the link of the one that
\* made it is missing. (Two exceptions, `unheard` and what a purge takes away: the header, "Two things are not promised".)
IsUntold(c, v) ==
  \/ tomb = {} /\ \A x \in Awaited(c, phase) : c \in v[x]
  \/ \E x \in ById(c, Candidates(c, phase) \ (unheard \ {X.marker[c]}), v) : <<c, x>> \notin X.voids /\ ~Has(c, x, "tool")

\* CAPTURED MEANS TOLD, whatever is cut short. "`captured` says that a session is unchanged, so it may not be on the disk
\* before `tried` has noted which waiting commits that capture was news for" (5.1). Otherwise the next event of the session
\* finds nothing new, and the commit waits until that session has written once more or its day is over.
CapturedMeansTold == \A c \in Waiting : ~IsUntold(c, [x \in AllSes |-> cap[x].past])

\* NO NEWS IS HIDDEN. A commit is decided again "whenever a later capture of a session that was open in the worktree made a
\* new snapshot" (5.2), whoever captured it: when the queue has nothing to do, no commit waits for what the store has, also
\* when no event of that session comes any more.
NoNewsIsHidden == ~HasWork => \A c \in Waiting : ~IsUntold(c, [x \in AllSes |-> entry[x].past])

\* `calm` = "yes": a scan came to its end, and since it began nothing happened but what programs do that are not cut short.
Free(x) == x \in Ses \ tomb /\ file[x].n > 0 /\ (paused => IsStored(x))
Past == [x \in AllSes |-> file[x].past]
IsBehind(c) == c \notin over /\ \E y \in Ses \ tomb : phase[y] \in {"start", "stop"} /\ c \notin file[y].past

\* WHAT IS THERE IS FOUND (5.10; REQ-CAPTURE-007, REQ-LINK-008), whatever was cut short before, and whatever waits in the
\* queue: after a whole scan each commit that somebody reaches has the link that the transcripts show. While capture is paused
\* that is said of what the store has, and a commit whose decision the pause holds back waits (5.9).
WhatIsThereIsFound ==
  calm = "yes" =>
    \A c \in {c \in made \ Lost : ~(paused /\ c \in Queue \ decided)} : \A x \in {x \in Ses : Free(x) /\ <<c, x>> \notin X.voids} :
      /\ x \in ById(c, Ses, Past) => Has(c, x, "tool")
      /\ x \in Maker(c, Ses \ tomb, Past) /\ ~IsBehind(c) /\ ~paused => Has(c, x, "tool")
      /\ <<x, c>> \in X.edits => Has(c, x, "files")

\* AN AMENDED COMMIT KEEPS ITS SESSION. The pair of the reflog "completes what a lost `post-rewrite` event left" (5.10): after
\* a whole scan the new commit has the sessions of the old one: those that transcripts show, that the marker of an event names
\* that still waits, and that the ledger has.
AmendedKeepsItsSession ==
  calm = "yes" /\ Lost # {} =>
    \A x \in {x \in Ses : Free(x) /\ {<<"c1", x>>, <<"c2", x>>} \cap X.voids = {}} :
      (x \in ById("c1", Ses, Past) \/ (at["c1"] = "queue" /\ X.marker["c1"] = x) \/ \E l \in links : l.c = "c1" /\ l.x = x)
        => \E l \in links : l.c = "c2" /\ l.x = x

\* As in Drain.tla.
NoLinkWithoutItsSession == \A l \in links : entry[l.x].n > 0 \/ l.x \in tomb
AnEntryHasItsSnapshot == \A x \in AllSes : entry[x].n <= snap[x].n

\* A DRAIN WAITS FOR ONE ROUND of a scan at most: "the lock is given back between rounds, so a hook's drain never waits longer
\* than for a round" (packet, decision 2). One that waits for longer can give up, and its events wait for the next hook.
ADrainWaitsForOneRound == d <= 2

\* NOTHING IS WRITTEN TWICE (4.3; packet, decision 5), in whichever order drain and scan come to a commit: no record says only
\* what one that is there says, and a scan writes none that says less.
NothingIsWrittenTwice == [][\A l \in links' \ links : ~IsThere(l, links) /\ (n.pc = "decides" => ~SaysNoMore(l, links))]_links

\* A SECOND SCAN WRITES NOTHING, not in the store, not in `state/`, and it leaves the queue as it is.
ASecondScanWritesNothing == [][calm = "yes" /\ calm' = "yes" => UNCHANGED <<local, store>>]_vars

\* NOTHING IS CAPTURED WHILE PAUSED, from the return of `pause` on (5.9, REQ-PRIV-004).
NothingIsCapturedWhilePaused == [][hushed => \A x \in AllSes : snap'[x] \in {snap[x], NoFile}]_vars

\* A PURGED SESSION STAYS AWAY: "never captured ... again ..., also when its source file is found again by a scan" (5.6,
\* REQ-PRIV-002), and nothing new names it.
PurgedStaysAway ==
  [][\A x \in tomb : snap'[x] = NoFile /\ entry'[x] = NoFile /\ cap'[x] = NoFile /\ ~\E l \in links' \ links : l.x = x]_vars

\* A WITHDRAWAL STANDS (4.3, 5.4; REQ-LINK-009).
AWithdrawalStands == [][\A l \in links' \ links : ~IsVoid(l) /\ (l.from = "c1" => <<"c1", l.x>> \notin X.voids)]_links

\* NO WORDS BEFORE THE MAKER. While the session that made a commit is open and its transcript stops before the commit, no
\* other session gets it for the words of a command (5.2; packet, decision 6). A drain reads the transcripts; a scan goes by
\* what the store has. Neither waits for a session that was purged.
NoWordsBeforeTheMaker ==
  [][\A l \in links' \ links : "tool" \in l.ev /\ l.c \notin over =>
       LET known == IF n.pc = "decides" THEN entry ELSE file
       IN \A y \in Ses \ (tomb \cup {l.x}) : ~(X.by[l.c] = y /\ phase'[y] \in {"start", "stop"} /\ l.c \notin known[y].past)]_links

\* A SCAN ENDS, whatever comes meanwhile.
AScanEnds == n.pc # "idle" ~> n.pc = "idle"
=============================================================================
