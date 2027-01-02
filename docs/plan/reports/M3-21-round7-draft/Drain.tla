------------------------------- MODULE Drain -------------------------------
(***************************************************************************)
(* The queue of events, and the drain that empties it.                     *)
(***************************************************************************)
\* WHAT IT MODELS. ARCHITECTURE 5.1 "Events and the drain", above all "A drain ends" with its three rules. With it: when a commit
\* waits and when it is due again (5.2); the order of a round, and what `tried`, `captured/` and `facts/` say (FORMATS 6); the two
\* transactions of a write, and a Git that refuses one or is killed in it (DECISIONS D29, D72); one pair of an amend or a rebase (D55,
\* D56); files that fail (D82, D88, D102, below). Requirements: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004.
\*
\* HOW TO READ IT. `at` says where each event is, and `d[p]` what the drain `p` does and remembers. An agent writes its transcript
\* (`AgentWrites`). A hook writes an event, starts a drain and returns (`HookWrites`, `HookReturns`). A drain looks at the queue, asks
\* for the lock and goes round: `Round` reads and plans, six steps write the plan in the order of 5.1, and `After` goes on, gives way
\* or ends. Another command, a kill or a change of settings can come wherever the product lets them. `quiet` begins "a queue whose
\* files no longer change": nobody writes any more, and drains and commands go on.
\*
\* FILES THAT FAIL. A transcript cannot be read from some moment on, or is gone (`Breaks`), and perhaps it can be read again later, as
\* it was (`Heals`). Nobody tells of either. An event that asks for it fails and is counted. A commit goes by what the store has of the
\* session (`last-capture`). With `FilesFail` this happens once more in every scenario, at any moment. `tried` cannot be read any more
\* (`TriedIsLost`). A file of `captured/` cannot be written, or Git refuses a transaction (`kills` counts both). Files of
\* `state/sessions/` cannot be written in a round, whatever became of the captures, or never again (`CannotWriteStates`). With
\* `StatesFail` that happens in one round more in every scenario.
\*
\* THE RULES THAT CAN BE SWITCHED OFF. Six are of D73 and D82, three of D92 (M7-5, items 78 and 79), three of D102 (item 128) and two of
\* packet M3-21, round 3. These are the names in `Changes`. With all of them the model is the specification, with the text that this
\* packet brings for the last two, and so it is in every configuration.
\* This is what TLC finds without one of them. The number is the length of the trace. With two workers it can differ by a step or two,
\* and by more for a temporal property.
\*   only-first        The rounds of a command that reads leave alone what came after its first look.
\*                       ADrainIsBounded          LateStarts 142, Late 120
\*   missing-is-news   A session that has no file in `captured/` counts as changed.
\*                       QuietQueueIsDecided      Silent 18
\*   compare-secrets   What a turn learned outlasts it when secrets are named, too, unless they changed.
\*                       QuietQueueIsDecided      Secrets 84, SecretsBusy 85, SecretsLong 84, BetweenSecrets 85, AnyInTurns 84
\*   ask-store         What a turn learned of the store counts only while the store has it.
\*                       NoLinkWithoutItsSession  Between 21, BetweenSecrets 21
\*   last-capture      A session whose file cannot be read counts by its last capture, for a commit that this one reaches past.
\*                       NoLinkIsOverlooked       Vanishes 15, SubVanishes 22
\*                       EveryEventIsDecided      Vanishes 31
\*   begin-anew        When the register was made anew, the drain begins anew too. No promise needs this beside `ask-store`.
\*                       Without both, NoLinkWithoutItsSession: Recreated 23
\*   fresh-first       A round reads first the transcripts for which no round of this drain had room (item 78).
\*                       NoEventIsHeldUp          HeldUp 52
\*   until-read        The commits that are due wait with a family of sessions only until each of its transcripts had room in a round
\*                     of this drain. Before, they waited as long as the family had no room, and `fresh-first` alone does not end that.
\*                       NoEventIsHeldUp          Late 54, HeldBoth 70, HeldBehind 50
\*   family-news       News of a sub-session is news for the commits that wait for it because of the session that started it (item 79).
\*                       QuietQueueIsDecided      NewsElsewhere 28, NewsMeanwhile 20
\*                       EveryEventIsDecided      NewsElsewhere 31, NewsMeanwhile 31
\*   fold-again        A round also folds the events of sessions that an earlier round of the drain took and that are still in the queue.
\*                     (Since `turn-ends` only a command that reads needs this. After a round that left such an event, the drain of a hook
\*                     begins a new turn, and takes the event again. That command goes on in the same turn.)
\*                       NoLinkIsOverlooked       Unwritten 14, UnwrittenEver 14, UnwrittenFull 20
\*                       NoEventIsLost            NamedFull 17
\*   unwritten-stays   The events of a session whose state file cannot be written stay, and no try is counted. When it had none before, a
\*                     commit whose marker names the session stays with them.
\*                       NoEventLeavesUnfolded    UnwrittenEver 39, UnwrittenFull 44, UnwrittenBusy 33
\*                       NoEventIsLost            UnwrittenEver 49
\*                       QuietQueueIsDecided      UnwrittenEver 42
\*                       Without both, as the program was before D102, NoLinkIsOverlooked: Unwritten 13, UnwrittenTurns 15
\*   found-for-all     What the search of a round finds counts for every commit of the round. Before, it counted only for the commit whose
\*                     marker names the session, and a commit that names nobody was decided without it.
\*                       NoLinkIsOverlooked       NamedAtOnce 8, NamedPaused 7
\*                       NoEventIsLost            NamedByAnother 11, NamedFamily 11, NamedNoRoom 12
\*   found-for-first   It is also read for the first commit that no round has judged, whichever commit names the session. Before, it was
\*                     read only for the commits that name it, and so that first commit could wait for it without end.
\*                       NoEventIsHeldUp          NamedBusy 34, NamedTwice 34
\*   turn-ends         After a round that left something alone, because its worktree was busy, it failed, or it stays until the next turn,
\*                     the drain of a hook gives the lock back before its next round and begins again, as it does for a command. Before, a
\*                     turn went on for as long as something new came or had no room. What it had left alone waited for that, and so did
\*                     what had failed, because the drain of another hook did not get the lock.
\*                       NoEventIsHeldUp          RebaseOver 117, BrokenOver 119
\*                       WhatIsLeftEndsTheTurn    RebaseOver 11
\* For `last-capture`, "the last capture is what the ledger and the store have; `state/facts/` only saves reading it" (5.2, D88). That
\* file can be older: a drain goes on when it could not be written. By the file alone `Vanishes` fails as it does without the rule.
\*
\* TWO AGENTS THAT WRITE ON. `RoomOver` is in no configuration either, because TLC needs more than six minutes for it. Every promise that
\* is asked there holds (NoEventIsHeldUp, 1,280,043 distinct states). It shows why a turn ends also when something had no room.
\*
\* A POWER CUT. `Cut` is in no configuration, because it breaks QuietQueueIsDecided (15) and D73 accepts that. State files are not
\* synced (D39). So the disk can have the deletion of an event and the old `tried`, and a commit that was decided then stays in the
\* queue until its day is over. The answer would be a flush of `tried` before `captured/`. All other promises hold in `Cut`.
\* A kill can do the same in `Imported`, and so that scenario has none: the round has written the state file of the session that an
\* `import` captured, which ends that news, and not yet `tried` (14). The link of the commit is there by then.
\*
\* A SUB-SESSION THAT NO MARKER HAS NAMED YET. Nobody says that it is at work, so by 5.2 no commit waits for it. When it made a commit
\* whose marker does not name it either, and the commit is decided before its transcript shows the call, the link is lost with the
\* event. That breaks NoEventIsLost (9), so no scenario has it.
\*
\* A SESSION THAT IS NOT THERE YET. When the search finds nothing, the commit whose marker names the session waits for it (D42), and the
\* others are decided without it. When the session made one of these too and its transcript comes later, that link is lost with the
\* event. That breaks NoEventIsLost (11), so no scenario has it: here the file of a session that a marker names is there from the first,
\* and at most it cannot be read. It is the same when a round does not decide the commit with the name, because then nobody searches: its
\* worktree is in the middle of a rebase (9), or nothing reaches it any more and Git has not told of the pair yet (11). The program can
\* also find that it may not look into a directory. Then it knows no file that it could write down, and the commit fails (5.3). In a copy
\* the other commits are decided in that round, and that breaks NoEventIsLost, too (10). When those of the same worktree fail with the
\* first one, it holds for all that are in the queue together.
\*
\* THE FIRST EVENT AFTER AN IMPORT. An `import` or a `scan` has captured a session before any event told of it. Then its first event comes,
\* or a marker finds it, and nothing new is captured. A commit that waits for another open session hears nothing of that. When the first
\* session made it, the link comes with the next news or with the day's end: late, and not lost. No promise here says so, because the
\* commit waits for the other session on purpose. The cure is work of its own (packet M3-24).
\*
\* LEFT OUT, AND WHY THAT IS SAFE.
\*   - What transcripts say, hashes, redaction, the evidence of a link. A transcript is here "as it is now", "as it was" or not there,
\*     with the commits that it reaches past. Kernel proofs and tests have the rest. A marker that names a session is evidence without
\*     the transcript, so the program links that commit with a session that nobody could read yet. Here the link comes with the capture.
\*   - File systems without locks, where two drains can be at work at once: `Announce.tla` beside this file (D41, D85). What a
\*     writer removes there (D35), and what a killed writer leaves in the store beside the refs: the model `store`.
\*   - That a snapshot without its entry is completed from the store alone. Here a drain reads the transcript again, which is harder,
\*     because it takes room and a file that can be read.
\*   - Purge, `private`, `scrub`: the model `purge`. That they can take a snapshot away between two turns is here (`take`). In a copy with
\*     a whole purge, which can be killed after each of its writes, every promise holds when it takes the names out of `tried` before it
\*     writes the tombstone. After it, or without that, a commit that waited for this session waits on (QuietQueueIsDecided, 11).
\*   - Sub-agents that begin while a drain runs. Each is one session more, and 5.3 takes at most 1,000 of a session, so they give a
\*     drain that many more rounds and no more. (Without that limit they would keep it going: `ADrainIsBounded` fails, 76 steps.)
\*   - Chains of rewrites, what Git does between two steps of a round, and the "known limits of the 60 seconds": `Rewrites.tla` beside
\*     this file. Here Git tells of a pair before the minute is over. A round looks at the queue and at the worktrees in one step, but a
\*     rewrite can come between the two (`Lates`).
\*   - Files that are no event, and the newer formats but that of `tried`: each is decided at one place, in one round.
\*   - That `tried` can be read again later. "a commit whose news came meanwhile and found no room can wait until its session's next
\*     event or until its day is over (late, not lost; DECISIONS D88)" (5.1): `NewsBetween`, 41 steps.
\*   - How a drain finds a sub-session whose file is gone, and which session started one (D88: the ledger's entries have the `parent`).
\*     Here it knows the whole family, and the event of a session fails for a sub-session whose file is gone, too. The program does not
\*     let it fail for that, so there a commit may fail for such a sub-session only when it has an event of its own. In a copy with both
\*     every promise holds, as long as nobody asks for what was in a file that is gone. When the commit fails for the event of the
\*     other one too, it is set aside without need (31 steps).
\*     A family has two levels here. 5.3 has 16, and there news of a session is news for the commits of every one above it.
\*   - A state file that is there and cannot be read, or is of a newer version. The round then knows less than the file says. "A commit is
\*     not decided in a round ... in which the state file of a session that has an event could not be read" (5.2), whoever made it.
\*   - The loss of the newest events or of `state/sessions/` with a power cut: D39 accepts it, and `scan` finds what no event told of.
\*   - A change of settings while a turn runs. A turn reads them when it begins and does what comes meanwhile by them.
\*   - Time, except as order: "a day" and "a minute" are steps that can come at any moment.
\*   - The waits themselves (10 seconds, 50 ms, that of `post-rewrite`), packing, the log, `pushed` events, `link`, `unlink`, `repair`.
\*
\* SMALL NUMBERS, AND WHY THEY STILL SHOW THE FAULTS. A round has room for one transcript, because the faults need two that do not fit
\* together, and not what they weigh. (`KillTwo` has room for two, so that Git moves two session refs.) Up to three sessions: one that is
\* written to, its sub-session, an idle one. Up to three events, and four in `Amend`, `AmendTwice`, `NewsBetween`, `NamedTwice` and those
\* that `Unknowns` is in: one that waits, one behind it, one that comes; `Any` has every queue of three. One or two drains at once: the
\* lock lets one work, and a third could only give up. (While events never end it would get the lock some time. In `BrokenOver` an event
\* needs three drains that fail for it, so one has been there before.) A full batch is two events, or one (in the product 10,000). One of
\* these: a kill, a transaction that Git refuses, a file of `captured/` that cannot be written. One pause, one change of settings, one
\* transcript that cannot be read (with `FilesFail` one more), one round in which states cannot be written. `Ever` lets commands, or
\* events under one name or two, come without end, and says of states that no round can write them. What more events do together nothing
\* here says.
\* In `Writer`, `Late` and `LateStarts` a session and its sub-session both write on. With `fresh-first` one alone that does leaves the
\* others their room, and nothing there would need rule 2 or `only-first`.
\*
\* FAIRNESS, AND WHAT GIVES IT IN THE PRODUCT.
\*   - A drain that runs goes on: the operating system, and a Git that ends (nothing limits its time; M7-5, item 16).
\*   - A drain that asks again and again gets a lock that is free again and again, also when it gave way before: it asks some 200 times
\*     in its 10 seconds, and commands hold the lock for a moment. That is very likely, and nothing makes it certain. Only needed while
\*     commands or commits keep coming.
\*   - A command that has the lock gives it back: it ends, or the operating system takes the lock from a dead one. (Ctrl-Z on a command
\*     that HAS the lock stops every drain and every command until it goes on.)
\*   - While events wait, somebody drains: a later hook, or a command that reads. NO TIMER GIVES THIS. Where nobody works any more the
\*     queue stays as it is, and `status` shows it.
\*   - `AHookNeverWaits` needs nothing of anybody. Kills are finite in number: nothing in the product counts a crash, so a drain that
\*     dies at the same transcript every time never comes to what is behind it.
\*
\* CHANGES THAT BITE. Each was made in a copy of this file (never here), and TLC found the counterexample; the number is its length.
\* (With two workers another run can find one that is a step or two longer, and for a promise over time one that is much longer.) Where
\* an R follows, only a command that reads breaks the promise. The change is about what a later round of the same turn knows of an event
\* that stays, and with `turn-ends` the drain of a hook has no such round.
\*   None of the three rules, as the program was before M3-20              TwoWorktrees  ADrainIsBounded 83, ADrainEnds 89
\*   A drain goes on although it left work and settled nothing (rule 2)    Writer        ADrainIsBounded 76, ADrainEnds 90
\*   A session that is stored again is settled again (rule 2)              Writer        ADrainIsBounded 76, ADrainEnds 90
\*   Room for a transcript that the store has settles nothing (rule 2)     Known         QuietQueueIsDecided 32
\*   News from the disk counts in every round (rule 1), and the first
\*   commit of the batch has the room (rule 3). Either alone does no harm  TwoWorktrees  QuietQueueIsDecided 50
\*   The room bounds the first commit too (rule 3)                         TwoWorktrees  QuietQueueIsDecided 50
\*   A first transcript that is larger than the room is not read (rule 3)  Writer        QuietQueueIsDecided 40
\*   What waited in a full batch is not carried to the next turn (rule 3)  FullBatch     QuietQueueIsDecided 66
\*   It is, but not what a busy worktree keeps, as in the program          RebaseFull    QuietQueueIsDecided 56, NoEventIsHeldUp 73
\*   It is, but not a commit that nothing reaches yet, as in the program   RebaseFull    QuietQueueIsDecided 57
\*   It is, but not the event of a session whose state file cannot be
\*   written                                                               UnwrittenFull NoEventIsHeldUp 39
\*   After a round that left something without room the turn goes on
\*   (`turn-ends` for the others only)                                     RoomOver      NoEventIsHeldUp 169
\*                                                                         UnwrittenFull WhatIsLeftEndsTheTurn 11
\*   What waited in one turn counts as decided in the next, whatever
\*   `tried` says by then (as the program did in round 3 of M3-20)         NewsBetween   QuietQueueIsDecided 38, EveryEventIsDecided 39
\*   The ledger moves before the session refs                              Kill          AnEntryHasItsSnapshot 7
\*   One transaction moves all refs                                        Kill          AnEntryHasItsSnapshot 6
\*   `captured/` is written before `tried`                                 Kill          QuietQueueIsDecided 24
\*   Events are deleted before the refs move                               Kill          NoEventIsLost 6
\*   A round goes on as if Git had not refused                             Kill          NoEventIsLost 10
\*   A session's event is done although its family had no room             Writer        NoEventIsLost 12
\*   A commit that nothing reaches is dropped at once                      Amend         NoEventIsLost 11
\*   A rewrite is done while its old commit waits                          Amend         NoEventIsLost 29
\*   Links are written without a look at what the ledger has               Kill          NothingIsWrittenTwice 13
\*   A turn tries again what failed in an earlier one                      Broken        OnlyFailuresCount 17
\*   What had no room counts as a try                                      Writer        OnlyFailuresCount 10
\*   An event that failed three times is not set aside                     Broken        TypeOK 27
\*   A drain works without the lock                                        Writer        OneWriter 8
\*   A hook returns only when nobody has the lock                          Stopped       AHookNeverWaits 4
\*   A reader that stalls does not say so                                  Writer        AnAnswerSaysWhatItLacks 30
\*   A drain never asks for the lock while a command waits                 Stopped       EveryEventIsDecided 12
\*   `state/facts/` alone says what the last capture reaches (as in D82)   Vanishes      NoLinkIsOverlooked 15, QuietQueueIsDecided 30
\*   The last capture counts when the store has it no more                 Taken         NoLinkWithoutItsSession 21
\*   It counts for a commit that it stops before                           Broken        NoEventIsLost 9
\*   It does not count for a sub-session                                   SubVanishes   NoLinkIsOverlooked 22
\*   It does not count while an event of its session waits                 Vanishes      QuietQueueIsDecided 39
\*   A commit is decided without a session that is tried again             Broken        NoEventIsLost 9
\*   The same when the session failed earlier in this drain                SubVanishes   NoEventIsLost 19
\*   A session that failed once counts as unread for the whole drain,
\*   also when its file can be read again (M7-5, item 86)                  Appears       QuietQueueIsDecided 37, EveryEventIsDecided 38
\*   Each turn judges every commit anew when `tried` cannot be read        Newer         QuietQueueIsDecided 57, EveryEventIsDecided 74
\*   `fresh-first` holds from family to family, and not inside one         HeldUp        NoEventIsHeldUp 52
\*   `fresh-first` holds inside a family, and not from family to family    HeldMore      NoEventIsHeldUp 186
\*   A commit waits on with its own family (`until-read` for the others
\*   only), and stays the first that has its transcripts read              HeldBehind    NoEventIsHeldUp 50
\*   `family-news` holds for the file of a session that only a marker
\*   names, and not for a snapshot                                         NewsMeanwhile QuietQueueIsDecided 30
\*   `family-news` holds for a snapshot, and not for such a file           NewsMeanwhile QuietQueueIsDecided 20
\*   A commit waits only for the sessions that it knows itself             NewsElsewhere NoEventIsLost 16
\*   What a marker finds has begun only for the commit that names it       NewsElsewhere NoEventIsLost 10
\*   The drain goes on as if a state file had been written                 Unwritten     NoEventLeavesUnfolded 11, NoLinkIsOverlooked 14
\*   The state files are written when the events have gone                 Kill          NoEventLeavesUnfolded 9
\*   Of the events that a round does not take, it folds only those that
\*   failed                                                                Unwritten     NoLinkIsOverlooked 14 R
\*   A paused drain folds nothing                                          UnwrittenPaused NoEventIsLost 11
\*   An event that stays goes when a later round has written the file      Unwritten     NoEventIsLost 19 R
\*   An event stays only when what it asks for can be read, and fails
\*   otherwise (with `FilesFail`)                                          UnwrittenEver QuietQueueIsDecided 36, NoEventIsLost 43
\*   An event whose transcripts had no room stays as well                  UnwrittenEver NoEventIsHeldUp 34 R
\*   An event that stays settles nothing (rule 2)                          UnwrittenFull EveryEventIsDecided 36
\*   It settles something in every turn (rule 2)                           UnwrittenBusy ADrainIsBounded 147, ADrainEnds 158
\*   It has a place in each batch of the turn                              UnwrittenFull EveryEventIsDecided 35 R
\*   A later round forgets that it is tried again, at once or as soon as
\*   the file could be written                                             UnwrittenFull NoEventIsLost 23 R
\*   The same for an event that the pause keeps, as in the program         PausedFull    NoEventIsLost 17 R
\*   A commit that waits hears nothing of the new snapshot of a session
\*   whose state file the same round could not write                       UnwrittenTold QuietQueueIsDecided 28, EveryEventIsDecided 29
\*   A reader does not say that it waits                                   UnwrittenPaused AnAnswerSaysWhatItLacks 12
\*   The drain ends when it cannot write a state file                      UnwrittenEver EveryEventIsDecided 20, NoEventIsHeldUp 20
\*   Without `fold-again` and `unwritten-stays`, and every due commit fails
\*   in the rest of that drain                                             Unwritten     NoCommitFailsForAnother 12
\*   A sub-session whose file is gone does not count for its own event     SubGone       NoEventIsLost 10
\*   What the search finds counts for the others only when it can be read  NamedByAnother NoEventIsLost 11
\*   A commit goes, although the session that its marker names has no state
\*   file: it could not be written                                         NamedByAnother NoEventLeavesUnfolded 11, NoEventIsLost 17
\*   It fails and is counted for that                                      NamedByAnother NoEventIsLost 17
\*   It stays, and `tried` names it among the decided                      NamedByAnother QuietQueueIsDecided 20
\*   It stays, and a later round of the drain forgets what it found        NamedFull     NoEventIsLost 17 R
\*   It stays only when the search of this very round found that session
\*   (with `StatesFail`)                                                   Recreated     NoEventLeavesUnfolded 15
\*   It stays, and the `rewrite` event that names it as the old one goes   NamedAmend    NoEventIsLost 34
\*   A session that was captured and has no state file is no news          Imported      QuietQueueIsDecided 8, EveryEventIsDecided 10
\* Of `Fairness`, `ADrainEnds` needs only that a drain that runs goes on. `EveryEventIsDecided` needs every part: without any one of
\* them it fails, after 3 to 18 steps. So does `NoEventIsHeldUp`, after 3 to 23.
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS
  Scenarios,   \* the scenarios to run: names of `Table`, and of `Families`
  Changes,     \* the rules of the header that are switched on; all fourteen are ARCHITECTURE as the header says
  Drains,      \* after so many drains a quiet queue is decided
  FilesFail,   \* TRUE: once more than a scenario says, a transcript cannot be read from some moment on, perhaps not for long
  StatesFail   \* TRUE: in one round more than a scenario says, files of `state/sessions/` cannot be written

None == "-"
NotReadable == "?"   \* in `decided`: nobody can say what `tried` holds
Ever == 99     \* as often as it likes
Many == 99     \* more than there is

(***************************************************************************)
(* The scenarios: what the queue and the register hold at first, and what  *)
(* may happen meanwhile.                                                   *)
(***************************************************************************)
NoEvent == [kind |-> "", session |-> None, phase |-> None, place |-> None, marker |-> None, by |-> None, old |-> None, new |-> None]
Session(s, ph) == [NoEvent EXCEPT !.kind = "session", !.session = s, !.phase = ph]
\* `marker`: the session that the marker of the committing process names. `by`: the session whose tool call made the commit.
Commit(place, marker, by) == [NoEvent EXCEPT !.kind = "commit", !.place = place, !.marker = marker, !.by = by]
\* A commit that took the place of `old`, and the event in which Git tells of the pair.
Amended(place, marker, by, old) == [Commit(place, marker, by) EXCEPT !.old = old]
Rewrite(place, old, new) == [NoEvent EXCEPT !.kind = "rewrite", !.place = place, !.old = old, !.new = new]

Default ==
  [ decided |-> {},        \* the names in `tried.decided`
    behind |-> {},         \* pairs of a session and a commit: the transcript stops before the commit
    maybe |-> {},          \* pairs of which either may be so
    grows |-> {},          \* the sessions whose agent may write at any time
    comes |-> {}, times |-> 0,   \* the events that hooks may write, and how many of them
    again |-> FALSE,       \* the name of an event that is gone stands for a new event
    room |-> 1, batch |-> Many,  \* how many transcripts fit into a round, and how many events
    secrets |-> FALSE,     \* the user named secrets
    broken |-> {}, breaks |-> 0,   \* the sessions whose transcript cannot be read at first, and how many more it happens to
    heals |-> FALSE,       \* whether that can pass
    tried |-> {},          \* the events that a drain before these has failed for, once
    states |-> 0,          \* in how many rounds files of `state/sessions/` cannot be written
    newer |-> FALSE,       \* a later version of the program can write `tried`, and then this one cannot read it any more
    drains |-> {{"hook"}}, \* who drains, one of these: drains that hooks started, a command that reads, or both at once
    commands |-> 0, does |-> {"other"}, stops |-> FALSE,   \* the other commands that ask for the lock
    cmd |-> "none",        \* "stopped": one was stopped (Ctrl-Z) while it waited, and every round gives way to it
    kills |-> 0,           \* how many drains are killed, have a Git that refuses a transaction, or cannot write a file of `captured/`
    cuts |-> 0, pauses |-> 0, settings |-> 0, busy |-> {}, days |-> FALSE ]

\* One session, in the worktree `w1`. The store has its transcript as it was some time ago.
One ==
  [ ses |-> {"S"}, main |-> [S |-> "S"], dirs |-> [S |-> {"w1"}],
    phase |-> [S |-> "stop"], cap |-> [S |-> "old"], sto |-> [S |-> "old"] ] @@ Default

\* The same with a sub-session `T` that the store does not have, at the end of a turn. A person may commit in another worktree.
Two ==
  [ ses |-> {"S", "T"}, main |-> [S |-> "S", T |-> "S"], dirs |-> [S |-> {"w1"}, T |-> {"w1"}],
    ev |-> [s1 |-> Session("S", "stop"), p1 |-> Commit("w2", None, None)], order |-> <<"s1", "p1">>, queue |-> {"s1"},
    phase |-> [S |-> "start", T |-> "no"], cap |-> [S |-> "old", T |-> "no"], sto |-> [S |-> "old", T |-> "no"] ] @@ Default

\* A batch full of commits that wait for an idle session, and a person's commit behind them.
Full ==
  [ ses |-> {"D"}, main |-> [D |-> "D"], dirs |-> [D |-> {"w1"}],
    ev |-> [c1 |-> Commit("w1", None, None), c2 |-> Commit("w1", None, None), p1 |-> Commit("w2", None, None)],
    order |-> <<"c1", "c2", "p1">>, queue |-> {"c1", "c2", "p1"}, decided |-> {"c1", "c2"},
    phase |-> [D |-> "stop"], cap |-> [D |-> "same"], sto |-> [D |-> "same"],
    behind |-> {<<"D", "c1">>, <<"D", "c2">>, <<"D", "p1">>}, batch |-> 2 ] @@ Default

\* A session, one beside it that takes the room of a round, and a commit, which is then decided a round after the first is captured.
Apart ==
  [ ses |-> {"S", "Z"}, main |-> [S |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, Z |-> {"w2"}],
    ev |-> [s1 |-> Session("S", "stop"), z1 |-> Session("Z", "stop"), c1 |-> Commit("w1", None, "S")],
    order |-> <<"s1", "z1", "c1">>, queue |-> {"s1", "z1", "c1"},
    phase |-> [S |-> "start", Z |-> "start"], cap |-> [S |-> "old", Z |-> "old"], sto |-> [S |-> "old", Z |-> "old"],
    breaks |-> 1 ] @@ Default

\* The same when the register knows of the first session only by its event, with a commit of each. A round has room for one, so the
\* commits are decided in a later round than the one that was to write down where the first session works.
Unknowns ==
  [ ev |-> [s1 |-> Session("S", "stop"), z1 |-> Session("Z", "stop"), c1 |-> Commit("w1", None, "S"), c2 |-> Commit("w2", None, "Z")],
    order |-> <<"s1", "z1", "c1", "c2">>, queue |-> {"s1", "z1", "c1", "c2"},
    phase |-> [S |-> "no", Z |-> "start"], breaks |-> 0 ] @@ Apart

\* A session that said its last word, and a person's commit in a third worktree, beside a session that writes on and has a sub-session
\* that the store does not have.
Held ==
  [ ses |-> {"S", "T", "Z"}, main |-> [S |-> "S", T |-> "S", Z |-> "Z"],
    dirs |-> [S |-> {"w1"}, T |-> {"w1"}, Z |-> {"w2"}],
    ev |-> [s1 |-> Session("S", "stop"), z1 |-> Session("Z", "end"), p1 |-> Commit("w3", None, None)],
    order |-> <<"s1", "z1", "p1">>, queue |-> {"s1", "z1", "p1"},
    phase |-> [S |-> "start", T |-> "no", Z |-> "stop"],
    cap |-> [S |-> "old", T |-> "no", Z |-> "old"], sto |-> [S |-> "old", T |-> "no", Z |-> "old"],
    grows |-> {"S"} ] @@ Default

\* A session, and a sub-session that works in another worktree. A commit waits for the sub-session, whose transcript stops before it.
\* The marker of a commit that the sub-session makes in its own worktree names it.
Elsewhere ==
  [ ses |-> {"S", "T"}, main |-> [S |-> "S", T |-> "S"], dirs |-> [S |-> {"w1"}, T |-> {"w2"}],
    ev |-> [c1 |-> Commit("w1", None, "T"), c2 |-> Commit("w2", "T", "T")], order |-> <<"c1", "c2">>, queue |-> {"c1"},
    phase |-> [S |-> "stop", T |-> "start"], cap |-> [S |-> "same", T |-> "old"], sto |-> [S |-> "same", T |-> "old"],
    behind |-> {<<"T", "c1">>, <<"T", "c2">>}, grows |-> {"T"} ] @@ Default

\* Both commits are there, that marker is the first that names the sub-session, and the session that started it has ended.
Found ==
  [ queue |-> {"c1", "c2"}, phase |-> [S |-> "end", T |-> "no"],
    cap |-> [S |-> "same", T |-> "no"], sto |-> [S |-> "same", T |-> "no"], kills |-> 1 ] @@ Elsewhere

\* Two commits of a session of which nobody tells but the marker of the first one. That of the second one names nobody.
ByMarker ==
  [ ev |-> [c1 |-> Commit("w1", "S", "S"), c2 |-> Commit("w1", None, "S")], order |-> <<"c1", "c2">>, queue |-> {"c1", "c2"},
    maybe |-> {<<"S", "c1">>, <<"S", "c2">>}, grows |-> {"S"},
    phase |-> [S |-> "no"], cap |-> [S |-> "no"], sto |-> [S |-> "no"] ] @@ One

Table ==
  [ TwoWorktrees |->   \* the audit's first shape: a person's commit that waits for an idle session, before an agent's commit
      [ ses |-> {"A", "B", "D"}, main |-> [A |-> "A", B |-> "B", D |-> "D"],
        dirs |-> [A |-> {"w1"}, B |-> {"w2"}, D |-> {"w1"}],
        ev |-> [c1 |-> Commit("w1", None, None), c2 |-> Commit("w2", "A", "A")],
        order |-> <<"c1", "c2">>, queue |-> {"c1", "c2"},
        phase |-> [A |-> "start", B |-> "stop", D |-> "stop"],
        cap |-> [A |-> "old", B |-> "old", D |-> "same"], sto |-> [A |-> "old", B |-> "old", D |-> "same"],
        behind |-> {<<"D", "c1">>, <<"D", "c2">>}, maybe |-> {<<"A", "c1">>, <<"A", "c2">>, <<"B", "c2">>},
        grows |-> {"A"}, drains |-> {{"hook"}, {"reader"}} ] @@ Default,
    Writer |->         \* the audit's second shape: a turn ends, of a session with a sub-session, and both write on
      [ grows |-> {"S", "T"}, drains |-> {{"hook", "reader"}} ] @@ Two,
    TwoCommits |->     \* the same with two commits of one session in two worktrees
      [ ses |-> {"S", "B"}, main |-> [S |-> "S", B |-> "B"], dirs |-> [S |-> {"w1", "w2"}, B |-> {"w2"}],
        ev |-> [c1 |-> Commit("w1", "S", "S"), c2 |-> Commit("w2", "S", "S")], order |-> <<"c1", "c2">>, queue |-> {"c1", "c2"},
        phase |-> [S |-> "start", B |-> "stop"], cap |-> [S |-> "old", B |-> "old"], sto |-> [S |-> "old", B |-> "old"],
        maybe |-> {<<"S", "c1">>, <<"S", "c2">>, <<"B", "c2">>}, grows |-> {"S"}, drains |-> {{"hook"}, {"reader"}} ] @@ Default,
    HeldUp |-> Held,   \* a session that said its last word, and a person's commit, beside one that writes on
    HeldMore |->       \* the same, while the turns of the one that writes on keep ending
      [ comes |-> {"s1"}, times |-> Ever, again |-> TRUE ] @@ Held,
    HeldBoth |->       \* the same as `HeldUp`, while its sub-session writes on as well
      [ grows |-> {"S", "T"} ] @@ Held,
    HeldBehind |->     \* the same, and a commit of that agent stands in front of one for which a transcript has to be read
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S"), c2 |-> Commit("w2", None, "Z")],
        order |-> <<"s1", "c1", "c2">>, queue |-> {"s1", "c1", "c2"}, grows |-> {"S", "T"} ] @@ Held,
    Broken |->         \* a transcript that cannot be read, perhaps not for long; a command makes the drain give way
      [ ev |-> [s1 |-> Session("S", "end"), c1 |-> Commit("w1", None, "S"), p1 |-> Commit("w2", None, None)],
        order |-> <<"s1", "c1", "p1">>, queue |-> {"s1", "c1"},
        broken |-> {"S"}, heals |-> TRUE, comes |-> {"p1"}, times |-> 1, commands |-> 1 ] @@ One,
    Paused |->         \* somebody pauses the capture, and perhaps lets it go on
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", "S", "S")], order |-> <<"s1", "c1">>, queue |-> {"s1", "c1"},
        phase |-> [S |-> "start"], maybe |-> {<<"S", "c1">>}, pauses |-> 1, drains |-> {{"hook", "reader"}} ] @@ One,
    PausedFull |->     \* the session's last event fills a batch, the pause keeps it, and capture goes on before the next round
      [ drains |-> {{"hook"}, {"reader"}},
        ev |-> [s1 |-> Session("S", "end"), c1 |-> Commit("w1", None, "S")], order |-> <<"s1", "c1">>, queue |-> {"s1", "c1"},
        phase |-> [S |-> "start"], batch |-> 1, breaks |-> 1, heals |-> TRUE, pauses |-> 1 ] @@ One,
    Rebase |->         \* a commit that a rebase made, which goes on, ends, or is aborted
      [ dirs |-> [S |-> {"w1", "w2"}],
        ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S"), c2 |-> Commit("w2", None, "S")],
        order |-> <<"s1", "c1", "c2">>, queue |-> {"c1", "c2"}, decided |-> {"c1", "c2"},
        cap |-> [S |-> "same"], sto |-> [S |-> "same"], behind |-> {<<"S", "c1">>, <<"S", "c2">>},
        grows |-> {"S"}, comes |-> {"s1"}, times |-> 1, busy |-> {"w1"} ] @@ One,
    RebaseFull |->     \* commits of a rebase that goes on fill a batch, before a person's commit elsewhere, and every round gives way
      [ decided |-> {}, busy |-> {"w1"}, cmd |-> "stopped" ] @@ Full,
    RebaseOver |->     \* a rebase ends, while commits keep coming in another worktree
      [ ev |-> [c1 |-> Commit("w1", None, None), p1 |-> Commit("w2", None, None), p2 |-> Commit("w2", None, None)],
        order |-> <<"c1", "p1", "p2">>, queue |-> {"c1", "p1"}, cap |-> [S |-> "same"], sto |-> [S |-> "same"],
        comes |-> {"p1", "p2"}, times |-> Ever, again |-> TRUE, busy |-> {"w1"} ] @@ One,
    BrokenOver |->     \* the same while the transcript of a session cannot be read; one drain has failed for it, and two more are here
      [ ev |-> [s1 |-> Session("S", "stop"), p1 |-> Commit("w2", None, None), p2 |-> Commit("w2", None, None)],
        order |-> <<"s1", "p1", "p2">>, queue |-> {"s1", "p1"}, broken |-> {"S"}, tried |-> {"s1"},
        comes |-> {"p1", "p2"}, times |-> Ever, again |-> TRUE, drains |-> {{"hook", "hook2"}} ] @@ One,
    RoomOver |->       \* the same, while two agents write on and their turns keep ending, so that every round leaves one without room
      [ ses |-> {"S", "Z"}, main |-> [S |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w2"}, Z |-> {"w3"}],
        ev |-> [c1 |-> Commit("w1", None, None), s1 |-> Session("S", "stop"), z1 |-> Session("Z", "stop")],
        order |-> <<"c1", "s1", "z1">>, queue |-> {"c1", "s1", "z1"},
        phase |-> [S |-> "stop", Z |-> "stop"], cap |-> [S |-> "old", Z |-> "old"], sto |-> [S |-> "old", Z |-> "old"],
        grows |-> {"S", "Z"}, comes |-> {"s1", "z1"}, times |-> Ever, again |-> TRUE, busy |-> {"w1"} ] @@ Default,
    AmendTwice |->     \* a person amends one commit after another, and a rewrite can come between the listing of a round and its plan
      [ ev |-> [c1 |-> Commit("w1", None, "S"), c2 |-> Amended("w1", None, None, "c1"), r1 |-> Rewrite("w1", "c1", "c2"),
                b1 |-> Commit("w1", None, None), b2 |-> Amended("w1", None, None, "b1"), r2 |-> Rewrite("w1", "b1", "b2")],
        order |-> <<"b1", "b2", "c1", "c2", "r2", "r1">>, queue |-> {"c1", "r2"},
        cap |-> [S |-> "same"], sto |-> [S |-> "same"],
        comes |-> {"c2", "r1"}, times |-> 2, drains |-> {{"hook"}, {"reader"}} ] @@ One,
    Amend |->          \* a person amends an agent's commit
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S"), c2 |-> Amended("w1", None, None, "c1"),
                r1 |-> Rewrite("w1", "c1", "c2")],
        order |-> <<"s1", "c1", "c2", "r1">>, queue |-> {"c1"},
        cap |-> [S |-> "same"], sto |-> [S |-> "same"], behind |-> {<<"S", "c1">>},
        grows |-> {"S"}, comes |-> {"s1", "c2", "r1"}, times |-> 3 ] @@ One,
    FullBatch |->      \* a batch full of commits that wait
      [ commands |-> Ever ] @@ Full,
    Newer |->          \* the same, when a later version wrote `tried`, and every round gives way to a command that is stopped
      [ cmd |-> "stopped", newer |-> TRUE ] @@ Full,
    Stopped |->        \* a waiting command that is stopped (Ctrl-Z)
      [ ev |-> [s1 |-> Session("S", "stop"), s2 |-> Session("S", "stop")], order |-> <<"s1", "s2">>, queue |-> {"s1"},
        phase |-> [S |-> "start"], grows |-> {"S"}, comes |-> {"s2"}, times |-> 1, commands |-> 1, stops |-> TRUE,
        drains |-> {{"hook", "hook2"}} ] @@ One,
    Kill |->           \* news for a commit that waits, and a drain that is killed at any point
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S")], order |-> <<"s1", "c1">>,
        queue |-> {"s1", "c1"}, decided |-> {"c1"}, maybe |-> {<<"S", "c1">>}, grows |-> {"S"}, kills |-> 1 ] @@ One,
    KillTwo |->        \* the same with two sessions that one round stores, so that Git moves two session refs and then the ledger
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", "S", "S")], order |-> <<"s1", "c1">>, queue |-> {"s1", "c1"},
        maybe |-> {<<"S", "c1">>}, grows |-> {"S"}, room |-> 2, kills |-> 1 ] @@ Two,
    Known |->          \* a family that the store has as it is, when the user named secrets and so no file can say it
      [ secrets |-> TRUE, cap |-> [S |-> "same", T |-> "same"], sto |-> [S |-> "same", T |-> "same"] ] @@ Two,
    Turns |->          \* a family, and a command that waits after every round
      [ comes |-> {"p1"}, times |-> 1, commands |-> Ever ] @@ Two,
    NewsBetween |->    \* two drains in turns: one has the news for a commit that waits, but not the room for all
      [ ses |-> {"S", "Y", "Z"}, main |-> [S |-> "S", Y |-> "Y", Z |-> "Z"], dirs |-> [S |-> {"w1"}, Y |-> {"w2"}, Z |-> {"w3"}],
        ev |-> [y1 |-> Session("Y", "stop"), s1 |-> Session("S", "stop"), z1 |-> Session("Z", "stop"),
                c1 |-> Commit("w1", None, "S")],
        order |-> <<"y1", "s1", "z1", "c1">>, queue |-> {"y1", "s1", "z1", "c1"}, decided |-> {"c1"},
        phase |-> [S |-> "start", Y |-> "start", Z |-> "start"],
        cap |-> [S |-> "old", Y |-> "old", Z |-> "old"], sto |-> [S |-> "old", Y |-> "old", Z |-> "old"],
        cmd |-> "stopped", drains |-> {{"hook", "hook2"}} ] @@ Default,
    NewsElsewhere |->  \* both commits are there, that marker is the first that names the sub-session, and a drain is killed
      [ queue |-> {"c1", "c2"}, phase |-> [S |-> "stop", T |-> "no"],
        cap |-> [S |-> "same", T |-> "no"], sto |-> [S |-> "same", T |-> "no"], kills |-> 1 ] @@ Elsewhere,
    NewsMeanwhile |->  \* the sub-session is known, its commit comes later, and a rebase is under way where it works
      [ comes |-> {"c2"}, times |-> 1, busy |-> {"w2"} ] @@ Elsewhere,
    Resumed |->        \* beside `HeldBoth`: a session goes on after its last stop, and nobody tells that it has reached past its commit
      [ ev |-> [s1 |-> Session("S", "stop"), z1 |-> Session("Z", "start"), c1 |-> Commit("w2", "Z", "Z")],
        order |-> <<"s1", "z1", "c1">>, queue |-> {"s1", "z1", "c1"}, decided |-> {"c1"}, grows |-> {"S", "T"} ] @@ Held,
    Vanishes |->       \* a session is captured, and then its file cannot be read for a while, or is gone; a commit's day ends
      [ heals |-> TRUE, days |-> TRUE, kills |-> 1 ] @@ Apart,
    SubVanishes |->    \* the same for a sub-session, which is never open, so that no commit waits for it
      [ ses |-> {"S", "T", "Z"}, main |-> [S |-> "S", T |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, T |-> {"w1"}, Z |-> {"w2"}],
        ev |-> [s1 |-> Session("S", "stop"), z1 |-> Session("Z", "stop"), c1 |-> Commit("w1", None, "T")],
        order |-> <<"s1", "z1", "c1">>, queue |-> {"s1", "z1", "c1"},
        phase |-> [S |-> "start", T |-> "no", Z |-> "start"], cap |-> [S |-> "old", T |-> "no", Z |-> "old"],
        sto |-> [S |-> "old", T |-> "no", Z |-> "old"], breaks |-> 1, heals |-> TRUE, kills |-> 1 ] @@ Default,
    Taken |->          \* `Vanishes` for good, and another command takes what the store has of the session
      [ commands |-> 1, does |-> {"other", "take"} ] @@ Apart,
    Appears |->        \* the file is not there when the session's first event comes, and is there when the second one does
      [ ev |-> [s1 |-> Session("S", "stop"), s2 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S")],
        order |-> <<"s1", "s2", "c1">>, queue |-> {"s1", "c1"}, comes |-> {"s2"}, times |-> 1,
        phase |-> [S |-> "start"], cap |-> [S |-> "no"], sto |-> [S |-> "no"], broken |-> {"S"}, heals |-> TRUE ] @@ One,
    SubGone |->        \* a sub-session has an event of its own, its file is gone, and its last capture stops before the commit
      [ ev |-> [t1 |-> Session("T", "end"), c1 |-> Commit("w1", None, "T")], order |-> <<"t1", "c1">>, queue |-> {"t1", "c1"},
        behind |-> {}, grows |-> {}, broken |-> {"T"}, heals |-> TRUE, days |-> TRUE ] @@ Elsewhere,
    Unwritten |->      \* the state of a session cannot be written in one round, and a drain is killed
      [ states |-> 1, kills |-> 1, drains |-> {{"hook"}, {"reader"}} ] @@ Unknowns,
    UnwrittenEver |->  \* it can never be written, and both commits wait: one for that session, and for the other one an event has the news
      [ decided |-> {"c2"}, behind |-> {<<"S", "c1">>}, grows |-> {"S"}, states |-> Ever, drains |-> {{"hook"}, {"reader"}} ] @@ Unknowns,
    UnwrittenTurns |-> \* once, while two drains take turns, and a transcript cannot be read for a while
      [ breaks |-> 1, heals |-> TRUE, states |-> 1, cmd |-> "stopped", drains |-> {{"hook", "hook2"}} ] @@ Unknowns,
    UnwrittenPaused |-> \* once, while somebody pauses the capture, and perhaps lets it go on
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S")], order |-> <<"s1", "c1">>, queue |-> {"s1"},
        comes |-> {"c1"}, times |-> 1, phase |-> [S |-> "no"], pauses |-> 1, states |-> 1, drains |-> {{"hook"}, {"reader"}} ] @@ One,
    UnwrittenFull |->  \* it can never be written, and the session's last event fills a batch, with a person's commit and its own behind it
      [ ev |-> [s1 |-> Session("S", "end"), p1 |-> Commit("w2", None, None), c1 |-> Commit("w1", None, "S")],
        order |-> <<"s1", "p1", "c1">>, queue |-> {"s1", "p1", "c1"}, phase |-> [S |-> "no"],
        batch |-> 1, breaks |-> 1, heals |-> TRUE, states |-> Ever, drains |-> {{"hook"}, {"reader"}} ] @@ One,
    UnwrittenTold |->  \* once, when a round captures the session for one commit, which is news for another that waits for it
      [ ev |-> [s1 |-> Session("S", "start"), c1 |-> Commit("w1", None, "S"), c2 |-> Commit("w1", None, "S")],
        order |-> <<"s1", "c1", "c2">>, queue |-> {"s1", "c1", "c2"}, decided |-> {"c1"}, states |-> 1 ] @@ One,
    UnwrittenBusy |->  \* it can never be written, while a family writes on, and every round gives way to a command that is stopped
      [ ses |-> {"S", "F", "G"}, main |-> [S |-> "S", F |-> "F", G |-> "F"], dirs |-> [S |-> {"w1"}, F |-> {"w2"}, G |-> {"w2"}],
        ev |-> [s1 |-> Session("S", "stop"), f1 |-> Session("F", "stop")], order |-> <<"s1", "f1">>, queue |-> {"s1", "f1"},
        phase |-> [S |-> "no", F |-> "start", G |-> "no"], cap |-> [S |-> "same", F |-> "old", G |-> "old"],
        sto |-> [S |-> "same", F |-> "old", G |-> "old"], grows |-> {"F", "G"}, cmd |-> "stopped", states |-> Ever ] @@ Default,
    UnwrittenFound |-> \* once, that of a sub-session that only a marker names; perhaps a kill
      [ states |-> 1 ] @@ Found,
    UnwrittenFoundEver |-> \* the same, when it can never be written
      [ states |-> Ever ] @@ Found,
    NamedByAnother |-> \* the second commit comes later; perhaps the file cannot be read for a while, or one state file not be written
      [ queue |-> {"c1"}, comes |-> {"c2"}, times |-> 1, maybe |-> {}, grows |-> {},
        breaks |-> 1, heals |-> TRUE, states |-> 1 ] @@ ByMarker,
    NamedAtOnce |->    \* both are there, the transcript may stop before either, and a drain is killed
      [ kills |-> 1 ] @@ ByMarker,
    NamedFull |->      \* a batch takes one of them, and the state file cannot be written once, for a command that reads
      [ batch |-> 1, states |-> 1, drains |-> {{"reader"}} ] @@ ByMarker,
    NamedPaused |->    \* both are there, while somebody pauses the capture
      [ pauses |-> 1 ] @@ ByMarker,
    NamedNoRoom |->    \* the commit without a name comes first, and a session beside them takes the room and writes on
      [ ses |-> {"S", "Z"}, main |-> [S |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, Z |-> {"w2"}],
        ev |-> [z1 |-> Session("Z", "stop"), c2 |-> Commit("w1", None, "S"), c1 |-> Commit("w1", "S", "S")],
        order |-> <<"z1", "c2", "c1">>, queue |-> {"z1", "c2", "c1"}, grows |-> {"S", "Z"},
        phase |-> [S |-> "no", Z |-> "start"], cap |-> [S |-> "no", Z |-> "old"], sto |-> [S |-> "no", Z |-> "old"] ] @@ ByMarker,
    NamedBusy |->      \* the same, while the other agent's turns keep ending, each round gives way, and the state file can never be written
      [ ses |-> {"S", "Z"}, main |-> [S |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, Z |-> {"w2"}],
        ev |-> [z1 |-> Session("Z", "stop"), c2 |-> Commit("w1", None, "S"), c1 |-> Commit("w1", "S", "S")],
        order |-> <<"z1", "c2", "c1">>, queue |-> {"z1", "c2", "c1"}, comes |-> {"z1"}, times |-> Ever, again |-> TRUE,
        maybe |-> {}, grows |-> {"Z"}, cmd |-> "stopped", states |-> Ever,
        phase |-> [S |-> "no", Z |-> "start"], cap |-> [S |-> "no", Z |-> "old"], sto |-> [S |-> "no", Z |-> "old"] ] @@ ByMarker,
    NamedTwice |->     \* the same, when that turn has ended and a commit in a third worktree names the session first
      [ ses |-> {"S", "Z"}, main |-> [S |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1", "w3"}, Z |-> {"w2"}],
        ev |-> [z1 |-> Session("Z", "stop"), c2 |-> Commit("w1", None, "S"), c3 |-> Commit("w3", "S", "S"), c1 |-> Commit("w1", "S", "S")],
        order |-> <<"z1", "c2", "c3", "c1">>, queue |-> {"z1", "c2", "c3", "c1"},
        maybe |-> {}, grows |-> {"Z"}, cmd |-> "stopped", states |-> Ever,
        phase |-> [S |-> "no", Z |-> "start"], cap |-> [S |-> "no", Z |-> "old"], sto |-> [S |-> "no", Z |-> "old"] ] @@ ByMarker,
    NamedFamily |->    \* the session has a sub-session, which made the commit without a name
      [ ses |-> {"S", "T"}, main |-> [S |-> "S", T |-> "S"], dirs |-> [S |-> {"w1"}, T |-> {"w1"}],
        ev |-> [c1 |-> Commit("w1", "S", "S"), c2 |-> Commit("w1", None, "T")], maybe |-> {<<"S", "c1">>}, kills |-> 1,
        phase |-> [S |-> "no", T |-> "no"], cap |-> [S |-> "no", T |-> "no"], sto |-> [S |-> "no", T |-> "no"] ] @@ ByMarker,
    NamedEver |->      \* the state file can never be written, and the day of a commit ends
      [ days |-> TRUE, states |-> Ever ] @@ ByMarker,
    NamedTurns |->     \* it cannot be written once, while two drains take turns
      [ states |-> 1, cmd |-> "stopped", drains |-> {{"hook", "hook2"}} ] @@ ByMarker,
    NamedAmend |->     \* it cannot be written once, and a person amends that commit
      [ ev |-> [c1 |-> Commit("w1", "S", "S"), c2 |-> Amended("w1", None, None, "c1"), r1 |-> Rewrite("w1", "c1", "c2")],
        order |-> <<"c1", "c2", "r1">>, comes |-> {"c2", "r1"}, times |-> 2, queue |-> {"c1"}, maybe |-> {}, grows |-> {},
        states |-> 1 ] @@ ByMarker,
    Imported |->       \* a commit has waited since nobody knew its session, and then an `import` captured that one
      [ queue |-> {"c1"}, decided |-> {"c1"}, comes |-> {"c2"}, times |-> 1, maybe |-> {<<"S", "c1">>},
        cap |-> [S |-> "same"], sto |-> [S |-> "same"] ] @@ ByMarker,
    Ordinary |->       \* an agent commits, ends its turn and its session, beside a reader, and a drain is killed
      [ ev |-> [s1 |-> Session("S", "stop"), e1 |-> Session("S", "end"), c1 |-> Commit("w1", None, "S")],
        order |-> <<"s1", "e1", "c1">>, queue |-> {"c1"},
        phase |-> [S |-> "start"], cap |-> [S |-> "no"], sto |-> [S |-> "no"], behind |-> {<<"S", "c1">>},
        grows |-> {"S"}, comes |-> {"s1", "e1"}, times |-> 2, kills |-> 1, days |-> TRUE, drains |-> {{"hook", "reader"}} ] @@ One,

    \* Those below broke a promise before D73. The header says which of its rules they need.
    Late |->           \* `Writer`, for a command that reads, while commits keep coming
      [ grows |-> {"S", "T"}, comes |-> {"p1"}, times |-> Ever, again |-> TRUE, drains |-> {{"reader"}} ] @@ Two,
    LateStarts |->     \* `Late`, where it is other sessions that keep beginning
      [ ses |-> {"S", "T", "Z"}, main |-> [S |-> "S", T |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, T |-> {"w1"}, Z |-> {"w2"}],
        ev |-> [s1 |-> Session("S", "stop"), z1 |-> Session("Z", "start")], order |-> <<"s1", "z1">>, queue |-> {"s1"},
        phase |-> [S |-> "start", T |-> "no", Z |-> "no"],
        cap |-> [S |-> "old", T |-> "no", Z |-> "no"], sto |-> [S |-> "old", T |-> "no", Z |-> "no"],
        grows |-> {"S", "T"}, comes |-> {"z1"}, times |-> Ever, again |-> TRUE, drains |-> {{"reader"}} ] @@ Default,
    Silent |->         \* an agent without hooks commits, and the drain is killed
      [ ev |-> [c1 |-> Commit("w1", "S", "S")], order |-> <<"c1">>, queue |-> {"c1"},
        phase |-> [S |-> "no"], cap |-> [S |-> "no"], sto |-> [S |-> "no"], behind |-> {<<"S", "c1">>},
        grows |-> {"S"}, kills |-> 1 ] @@ One,
    Secrets |->        \* a family, when the user named secrets and every round gives way to a command that is stopped
      [ secrets |-> TRUE, comes |-> {"p1"}, times |-> 1, cmd |-> "stopped" ] @@ Two,
    SecretsBusy |->    \* the same with commands that wait after every round, and commits that keep coming
      [ secrets |-> TRUE, comes |-> {"p1"}, times |-> Ever, again |-> TRUE, commands |-> Ever ] @@ Two,
    SecretsLong |->    \* `Secrets`, with more events of the family in the queue
      [ ev |-> [s1 |-> Session("S", "stop"), s2 |-> Session("S", "stop"), s3 |-> Session("S", "stop")],
        order |-> <<"s1", "s2", "s3">>, queue |-> {"s1", "s2", "s3"},
        secrets |-> TRUE, cmd |-> "stopped" ] @@ Two,
    Recreated |->      \* the register is deleted and made again while a drain gives way
      [ ev |-> [s1 |-> Session("S", "stop"), e1 |-> Session("S", "end"), c1 |-> Commit("w1", "S", None)],
        order |-> <<"s1", "e1", "c1">>, queue |-> {"s1"}, phase |-> [S |-> "start"],
        comes |-> {"c1", "e1"}, times |-> 3, commands |-> 1, does |-> {"other", "recreate"} ] @@ One,
    Between |->        \* all that can happen while a drain gives way
      [ ev |-> [s1 |-> Session("S", "stop"), s2 |-> Session("S", "stop"), c1 |-> Commit("w1", "S", None)],
        order |-> <<"s1", "s2", "c1">>, queue |-> {"s1"}, comes |-> {"s2", "c1"}, times |-> 2,
        commands |-> 2, does |-> {"other", "recreate", "take"}, settings |-> 1 ] @@ Two,
    BetweenSecrets |-> \* the same, when the user named secrets
      [ ev |-> [s1 |-> Session("S", "stop"), s2 |-> Session("S", "stop"), c1 |-> Commit("w1", "S", None)],
        order |-> <<"s1", "s2", "c1">>, queue |-> {"s1"}, comes |-> {"s2", "c1"}, times |-> 2,
        commands |-> 2, does |-> {"other", "recreate", "take"}, settings |-> 1, secrets |-> TRUE ] @@ Two,

    \* In no configuration: 5.1 says what a power cut can do, and accepts it (see the header).
    Cut |->            \* `Kill`, with a power cut
      [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S")], order |-> <<"s1", "c1">>,
        queue |-> {"s1", "c1"}, decided |-> {"c1"}, maybe |-> {<<"S", "c1">>}, grows |-> {"S"}, cuts |-> 1 ] @@ One
  ]

\* Every queue of three events out of these: S works in both worktrees, has a sub-session and writes on; B is idle in the second one.
Kinds == << Session("S", "stop"), Session("B", "end"), Commit("w1", None, None), Commit("w2", "S", "S"), Commit("w2", None, "B") >>
AnyQueue ==
  [ q \in [1..3 -> DOMAIN Kinds] |->
      [ ses |-> {"S", "T", "B"}, main |-> [S |-> "S", T |-> "S", B |-> "B"],
        dirs |-> [S |-> {"w1", "w2"}, T |-> {"w1", "w2"}, B |-> {"w2"}],
        ev |-> [e1 |-> Kinds[q[1]], e2 |-> Kinds[q[2]], e3 |-> Kinds[q[3]]],
        order |-> <<"e1", "e2", "e3">>, queue |-> {"e1", "e2", "e3"},
        phase |-> [S |-> "start", T |-> "no", B |-> "stop"],
        cap |-> [S |-> "old", T |-> "no", B |-> "old"], sto |-> [S |-> "old", T |-> "no", B |-> "old"],
        maybe |-> {"S", "B"} \X {"e1", "e2", "e3"}, grows |-> {"S"} ] @@ Default ]
\* The same queues, when nobody writes, the user named secrets, and every round gives way.
AnyInTurns == [ q \in DOMAIN AnyQueue |-> [ grows |-> {}, secrets |-> TRUE, cmd |-> "stopped" ] @@ AnyQueue[q] ]
Families == {"Any", "AnyInTurns"}

\* A name that is written wrong in a configuration is an error, and not a run that looks at less.
ASSUME Scenarios # {} /\ Scenarios \subseteq DOMAIN Table \cup Families
ASSUME Changes \subseteq {"only-first", "missing-is-news", "compare-secrets", "ask-store", "begin-anew", "last-capture", "fresh-first",
                          "until-read", "family-news", "fold-again", "unwritten-stays", "found-for-all", "found-for-first", "turn-ends"}

(***************************************************************************)
(* The state                                                               *)
(***************************************************************************)
VARIABLES
  sc,       \* the scenario
  \* The world.
  past,     \* the commits that the transcript of a session reaches past
  broken,   \* the sessions whose transcript cannot be read
  busy,     \* the worktrees in the middle of a rebase
  over,     \* the commits whose day has passed
  minute,   \* the notes of unreached commits whose minute has passed
  lost,     \* the commits that nothing reaches any more
  quiet,    \* no agent writes any more and no hook runs
  budget,   \* what may still happen
  \* The files and the store.
  at,       \* where an event is: "none" before it is written, "queue", or how it left the queue ("alone": see `NoEventIsLost`)
  paused,   \* `state/paused`
  phase,    \* `state/sessions/`: the phase that a session had at first, or the name of the latest event that is folded into it
  tries, decided, noted,   \* `state/tried`: `events`, `decided`, `unreached`
  cap,      \* `state/captured/` and `state/facts/`
  sto,      \* the sessions in the store: the entry in the ledger, the snapshot, and the commits that the entry's one reaches past
  links,    \* the links in the ledger
  \* The programs.
  lock,     \* who holds `lock`
  cmd,      \* another command
  hook,     \* a hook
  d,        \* the drains
  \* What only the promises look at.
  owed,     \* the sessions of which an event asked for more than the store has
  told,     \* pairs of a commit and a session: an event of its family came when the session's transcript reached past the commit
  faults,   \* how many drains failed with an event
  since     \* how many drains began and ended since everything is quiet

world == <<past, broken, busy, over, minute, lost, quiet, budget>>
files == <<at, paused, phase, tries, decided, noted, cap, sto, links>>
ghosts == <<owed, told, faults, since>>
vars == <<sc, world, files, lock, cmd, hook, d, ghosts>>

X == CASE sc.name = "Any" -> AnyQueue[sc.queue] [] sc.name = "AnyInTurns" -> AnyInTurns[sc.queue] [] OTHER -> Table[sc.name]
Ses == X.ses
Names == DOMAIN X.ev
Kind(e) == X.ev[e].kind
Commits == {e \in Names : Kind(e) = "commit"}
Queue == {e \in Names : at[e] = "queue"}
\* The rewrites of a worktree that has more than one of them in this scenario.
Paired == {r \in Names : Kind(r) = "rewrite" /\ \E w \in Names \ {r} : Kind(w) = "rewrite" /\ X.ev[w].place = X.ev[r].place}
\* "A family is a session with the sessions it started" (5.2).
Family(s) == {x \in Ses : x = s \/ X.main[x] = s}
FamilyOf(e) == Family(X.ev[e].session)
AsksForCapture(e) == Kind(e) = "session" /\ X.ev[e].phase \in {"stop", "end"}
Free(e) == X.ev[e].place \notin busy
\* What a file of `state/sessions/` says. (A commit is there for a session that its marker found: "as if a `session` event had named it".)
Phase(said) == IF said \notin Names THEN said ELSE IF Kind(said) = "session" THEN X.ev[said].phase ELSE "start"
Phases == [x \in Ses |-> Phase(phase[x])]
Procs == DOMAIN d
IsReader(p) == p = "reader"
Min(a, b) == IF a < b THEN a ELSE b
Picks(S, n) == {T \in SUBSET S : Cardinality(T) = Min(Cardinality(S), n)}
Place(e) == CHOOSE i \in DOMAIN X.order : X.order[i] = e
First(S) == CHOOSE e \in S : \A f \in S : Place(e) <= Place(f)

\* What a drain knows of a transcript: as the file is "now", or as it was. `kept`: the store has it like that.
Unknown == [is |-> "no", kept |-> FALSE]
NoPlan ==
  [ links |-> {}, store |-> {}, held |-> [x \in Ses |-> [is |-> "no", past |-> {}]], covers |-> {}, caps |-> {},
    phase |-> [x \in Ses |-> "no"],
    needs |-> {}, failed |-> {}, aside |-> {}, done |-> {}, alone |-> {}, dropped |-> {}, decided |-> {}, noted |-> {},
    settles |-> FALSE, left |-> {}, listed |-> {}, takes |-> {}, unread |-> FALSE ]
NoDrain ==
  [ pc |-> "none",
    began |-> FALSE,       \* it began when everything was quiet
    rounds |-> 0,
    later |-> FALSE,       \* it gave way before
    begins |-> FALSE,      \* its next round is the first of a turn
    first |-> {},          \* what a reader saw at its first look
    judged |-> {}, looked |-> {}, stored |-> {}, gave |-> {},   \* what it has settled, each once
    waited |-> {},         \* the commits that have waited in it
    failed |-> {},         \* what failed in it
    erred |-> {},          \* the same for the promises, whatever a drain makes of its memory
    stays |-> {},          \* what stays until its next turn, and is no failure: the pause, a state file that was not written
    held |-> {},           \* the same, because its worktree was busy
    base |-> {},           \* the rewrites that are there when its next round lists the queue; only those in `Paired`, for TLC's sake
    passed |-> {},         \* what waits and gave up its place in a full batch
    awaits |-> {},         \* the commits and rewrites that its last round left waiting
    known |-> [x \in Ses |-> Unknown],   \* what it learned of the transcripts
    anew |-> FALSE, changed |-> FALSE,   \* the register is another one than in its last turn; the settings are
    kept |-> {}, unread |-> FALSE,   \* for the answer of a reader: what stays on purpose, and whether it says that events wait
    plan |-> NoPlan ]

\* An agent writes the end of its call before it says that the session ended.
HasSaidAll(e) ==
  X.ev[e].phase = "end" => \A c \in Commits : X.ev[c].by = X.ev[e].session /\ at[c] # "none" => c \in past[X.ev[e].session]

Init ==
  /\ sc \in [name : Scenarios \ Families, queue : {<<>>}] \cup [name : Scenarios \cap Families, queue : DOMAIN AnyQueue]
  /\ \E some \in SUBSET {m \in X.maybe : Kind(m[2]) = "commit"} :
       past = [x \in Ses |-> {c \in Commits \cap X.queue : <<x, c>> \notin X.behind \cup some}]
  /\ broken = X.broken /\ busy = X.busy
  /\ over = {} /\ minute = {} /\ lost = {}
  /\ quiet = FALSE
  /\ budget = [events |-> X.times, commands |-> X.commands, kills |-> X.kills, cuts |-> X.cuts, pauses |-> X.pauses,
               settings |-> X.settings, breaks |-> IF FilesFail THEN X.breaks + 1 ELSE X.breaks,
               states |-> IF StatesFail /\ X.states # Ever THEN X.states + 1 ELSE X.states]
  /\ at = [e \in Names |-> IF e \in X.queue THEN "queue" ELSE "none"]
  /\ \A e \in X.queue : HasSaidAll(e)
  /\ paused = FALSE
  /\ phase = X.phase
  /\ tries = [e \in Names |-> IF e \in X.tried THEN 1 ELSE 0] /\ faults = tries /\ decided = X.decided /\ noted = {}
  /\ cap = [x \in Ses |-> [is |-> X.cap[x], past |-> IF X.cap[x] = "same" THEN past[x] ELSE {}]]
  /\ sto = [x \in Ses |-> [entry |-> X.sto[x], snap |-> X.sto[x], past |-> IF X.sto[x] = "same" THEN past[x] ELSE {}]]
  /\ links = {}
  /\ lock = "free" /\ cmd = X.cmd /\ hook = "none"
  /\ \E who \in X.drains : d = [p \in who |-> NoDrain]
  /\ owed = {x \in Ses : X.sto[x] # "same" /\ \E e \in X.queue : AsksForCapture(e) /\ x \in FamilyOf(e)}
  /\ told = {<<c, x>> \in Commits \X Ses : c \in past[x] /\ \E e \in X.queue : Kind(e) = "session" /\ x \in FamilyOf(e)}
  /\ since = 0

(***************************************************************************)
(* The world                                                               *)
(***************************************************************************)
Older(is) == IF is = "same" THEN "old" ELSE is
Aged(k) == IF k.is = "now" THEN [k EXCEPT !.is = "old"] ELSE k
May(what) == budget[what] > 0
Used(what) == IF budget[what] = Ever THEN budget ELSE [budget EXCEPT ![what] = @ - 1]

\* "What an agent writes while a drain runs": at any time, also between a drain's read and its writes. The transcript may then
\* reach past the commits that are made by now.
AgentWrites(s) ==
  /\ ~quiet /\ s \in X.grows
  /\ \E reach \in {past[s], {c \in Commits : at[c] # "none"}} : past' = [past EXCEPT ![s] = reach]
  /\ cap' = [cap EXCEPT ![s].is = Older(@)]
  /\ sto' = [sto EXCEPT ![s].entry = Older(@), ![s].snap = Older(@)]
  /\ d' = [p \in Procs |-> [d[p] EXCEPT !.known[s] = Aged(@), !.plan.held[s] = Aged(@)]]
  /\ UNCHANGED <<sc, broken, busy, over, minute, lost, quiet, budget, at, paused, phase, tries, decided, noted, links>>
  /\ UNCHANGED <<lock, cmd, hook, ghosts>>

\* Nothing that a drain noted under this name is about the event that has it now (only where `again` lets a name stand for more).
Forget(me, e) ==
  [me EXCEPT !.first = @ \ {e}, !.judged = @ \ {e}, !.waited = @ \ {e}, !.failed = @ \ {e}, !.erred = @ \ {e},
             !.passed = @ \ {e}, !.gave = @ \ {e}, !.kept = @ \ {e}, !.stays = @ \ {e}, !.held = @ \ {e},
             !.plan.held = [x \in Ses |-> [@[x] EXCEPT !.past = @ \ {e}]]]

CanCome(e) ==
  /\ at[e] = "none" \/ at[e] = "lost" \/ (X.again /\ at[e] \in {"done", "alone", "dropped"})
  /\ HasSaidAll(e)
  \* "Git runs `post-commit` before `post-rewrite`."
  /\ Kind(e) = "rewrite" => at[X.ev[e].new] # "none"
  /\ \A p \in Procs : e \notin d[p].plan.listed

\* "Hooks do one thing: write an event file and start `gitregister drain` detached." The first half. One hook at a time is enough:
\* two hooks touch nothing in common, so what they do is what they would do one after the other.
HookWrites(e) ==
  /\ ~quiet /\ hook = "none" /\ e \in X.comes /\ May("events") /\ CanCome(e)
  \* "`pause` creates `state/paused` ...; while it is there the hooks write no event" (5.9).
  /\ ~paused
  /\ at' = [at EXCEPT ![e] = "queue"]
  /\ hook' = "wrote"
  /\ budget' = Used("events")
  /\ tries' = [tries EXCEPT ![e] = 0] /\ decided' = decided \ {e} /\ noted' = noted \ {e} /\ faults' = [faults EXCEPT ![e] = 0]
  /\ IF Kind(e) = "commit"
     THEN /\ past' = [x \in Ses |-> past[x] \ {e}]
          /\ cap' = [x \in Ses |-> [cap[x] EXCEPT !.past = @ \ {e}]]
          /\ sto' = [x \in Ses |-> [sto[x] EXCEPT !.past = @ \ {e}]]
          /\ links' = {l \in links : l[1] # e}
          /\ over' = over \ {e} /\ minute' = minute \ {e}
          /\ lost' = (lost \ {e}) \cup ({X.ev[e].old} \ {None})
     ELSE UNCHANGED <<past, cap, sto, links, over, minute, lost>>
  \* The event asks for what the transcripts of the family hold now.
  /\ owed' = IF AsksForCapture(e) THEN owed \cup {x \in FamilyOf(e) : sto[x].entry # "same" \/ sto[x].snap # "same"} ELSE owed
  /\ told' = IF Kind(e) = "session" THEN told \cup {<<c, x>> \in Commits \X FamilyOf(e) : c \in past[x]} ELSE {n \in told : n[1] # e}
  /\ d' = [p \in Procs |->
             IF d[p].pc = "none" THEN d[p]
             ELSE LET me == Forget(d[p], e)
                  IN IF AsksForCapture(e)
                     THEN [me EXCEPT !.plan.covers = {x \in @ : x \notin FamilyOf(e) \/ me.plan.held[x].is = "now"}]
                     ELSE me]
  /\ UNCHANGED <<sc, broken, busy, quiet, paused, phase, lock, cmd, since>>

Begins(p) ==
  /\ d[p].pc = "none"
  /\ d' = [d EXCEPT ![p] = [NoDrain EXCEPT !.pc = "look", !.began = quiet, !.first = IF IsReader(p) THEN Queue ELSE {}]]

\* The second half: it started a drain, or could not, and it returns. (A drain more than there are in `Procs` is one that gives up.)
HookReturns ==
  /\ hook = "wrote"
  /\ hook' = "none"
  /\ \/ \E p \in Procs : ~IsReader(p) /\ Begins(p)
     \/ UNCHANGED d
  /\ UNCHANGED <<sc, world, files, lock, cmd, ghosts>>

\* "the holder or the next drain will take the events": a later hook, a `drain` that somebody types, a command that reads.
SomebodyDrains ==
  /\ Queue # {}
  /\ \E p \in Procs : Begins(p)
  /\ UNCHANGED <<sc, world, files, lock, cmd, hook, ghosts>>

\* "a queue whose files no longer change"
EverythingIsQuiet ==
  /\ ~quiet /\ hook = "none"
  /\ quiet' = TRUE
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, budget, files, lock, cmd, hook, d, ghosts>>

\* "for one day at most"
DayEnds(c) ==
  /\ ~quiet /\ X.days /\ at[c] = "queue" /\ c \notin over
  /\ over' = over \cup {c}
  /\ UNCHANGED <<sc, past, broken, busy, minute, lost, quiet, budget, files, lock, cmd, hook, d, ghosts>>

\* "a drain that finds the commit still so 60 seconds or more after that time drops the event". Git tells of a pair within that
\* time; what happens where it does not are the "known limits of the 60 seconds" of 5.1.
MinuteEnds(c) ==
  /\ c \in noted /\ c \notin minute
  /\ ~\E r \in Names : Kind(r) = "rewrite" /\ X.ev[r].old = c /\ at[r] = "none"
  /\ minute' = minute \cup {c}
  /\ since' = 0
  /\ UNCHANGED <<sc, past, broken, busy, over, lost, quiet, budget, files, lock, cmd, hook, d, owed, told, faults>>

\* "events kept while capture is paused"
Pauses ==
  /\ ~quiet
  /\ \/ ~paused /\ May("pauses") /\ paused' = TRUE /\ budget' = Used("pauses")
     \/ paused /\ paused' = FALSE /\ UNCHANGED budget
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, at, phase, tries, decided, noted, cap, sto, links>>
  /\ UNCHANGED <<lock, cmd, hook, d, ghosts>>

\* "Events of a worktree that is in the middle of a rebase ... wait until it ends." When it is aborted nothing reaches the commits
\* that it made: "this is what an aborted rebase leaves".
RebaseEnds(w) ==
  /\ ~quiet /\ w \in busy
  /\ busy' = busy \ {w}
  /\ \E made \in {{}, {c \in Commits : X.ev[c].place = w /\ at[c] # "none"}} : lost' = lost \cup made
  /\ UNCHANGED <<sc, past, broken, over, minute, quiet, budget, files, lock, cmd, hook, d, ghosts>>

\* "the rules, the secrets that the user names, the limits, the excludes or the worktrees changed". What was captured by other rules is
\* not what would be captured now. A turn works by what it read when it began, so for it a later change is one that comes after it.
SettingsChange ==
  /\ ~quiet /\ May("settings")
  /\ \A p \in Procs : d[p].pc \in {"none", "look"}
  /\ budget' = Used("settings")
  /\ cap' = [x \in Ses |-> [cap[x] EXCEPT !.is = Older(@)]]
  /\ sto' = [x \in Ses |-> [sto[x] EXCEPT !.entry = Older(@), !.snap = Older(@)]]
  /\ d' = [p \in Procs |-> [d[p] EXCEPT !.changed = d[p].later]]
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, at, paused, phase, tries, decided, noted, links>>
  /\ UNCHANGED <<lock, cmd, hook, ghosts>>

\* "a `tried` file that cannot be read is treated like one of a newer version, so nothing is counted and nothing is overwritten; what
\* waited in the turn before counts as decided" (`Handled`).
TriedIsLost ==
  /\ ~quiet /\ X.newer /\ lock = "free" /\ NotReadable \notin decided
  /\ decided' = {NotReadable} /\ tries' = [e \in Names |-> 0] /\ noted' = {}
  /\ UNCHANGED <<sc, world, at, paused, phase, cap, sto, links, lock, cmd, hook, d, ghosts>>

\* The transcript of a session cannot be read from now on, and perhaps it can again later, as it was. No event tells of either.
Breaks(s) ==
  /\ ~quiet /\ s \notin broken /\ May("breaks")
  /\ broken' = broken \cup {s}
  /\ budget' = Used("breaks")
  /\ UNCHANGED <<sc, past, busy, over, minute, lost, quiet, files, lock, cmd, hook, d, ghosts>>

Heals(s) ==
  /\ ~quiet /\ (X.heals \/ FilesFail) /\ s \in broken
  /\ broken' = broken \ {s}
  /\ UNCHANGED <<sc, past, busy, over, minute, lost, quiet, budget, files, lock, cmd, hook, d, ghosts>>

(***************************************************************************)
(* The other commands. "every command but `drain` that finds `lock` busy   *)
(* takes a lock ... on ... `lock.wait` and keeps it until it has `lock` or *)
(* gives up".                                                              *)
(***************************************************************************)
CommandComes ==
  /\ cmd = "none" /\ May("commands")
  /\ cmd' = "waits"
  /\ budget' = Used("commands")
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, files, lock, hook, d, ghosts>>

CommandTakesLock ==
  /\ cmd = "waits" /\ lock = "free"
  /\ lock' = "command" /\ cmd' = "works"
  /\ UNCHANGED <<sc, world, files, hook, d, ghosts>>

\* "waits up to 10 seconds for `lock` and then ends with status 2"
CommandGivesUp ==
  /\ cmd = "waits" /\ lock # "free"
  /\ cmd' = "none"
  /\ UNCHANGED <<sc, world, files, lock, hook, d, ghosts>>

\* "A waiting command that is stopped and not killed (Ctrl-Z) keeps its lock on `lock.wait`."
CommandIsStopped ==
  /\ cmd = "waits" /\ X.stops
  /\ cmd' = "stopped"
  /\ UNCHANGED <<sc, world, files, lock, hook, d, ghosts>>

NotStored == [entry |-> "no", snap |-> "no", past |-> {}]

\* Any gitregister command can have the lock while a drain gives way. "other" is one that takes nothing away that a drain can rely
\* on. "take": a snapshot is gone, or is not current any more. An event that waits for it asks for it again. (Links that name the
\* session are the affair of the one who took it, so here none does.) "recreate": the register is deleted, and `init` makes a new one.
CommandWorks ==
  /\ cmd = "works"
  /\ cmd' = "none" /\ lock' = "free"
  /\ \/ "other" \in X.does /\ UNCHANGED <<files, d, owed, told, faults>>
     \/ /\ "take" \in X.does /\ ~quiet
        /\ \E x \in Ses :
             /\ sto[x].snap # "no" /\ ~\E l \in links : l[2] = x
             /\ sto' = [sto EXCEPT ![x] = NotStored]
             /\ owed' = owed \cup {y \in {x} : \E e \in Queue : AsksForCapture(e) /\ y \in FamilyOf(e)}
        /\ UNCHANGED <<at, paused, phase, tries, decided, noted, cap, links, d, told, faults>>
     \/ /\ "recreate" \in X.does /\ ~quiet
        /\ at' = [e \in Names |-> IF at[e] \in {"queue", "failed"} THEN "lost" ELSE at[e]]
        /\ paused' = FALSE /\ phase' = [x \in Ses |-> "no"]
        /\ tries' = [e \in Names |-> 0] /\ decided' = {} /\ noted' = {}
        /\ cap' = [x \in Ses |-> [is |-> "no", past |-> {}]]
        /\ sto' = [x \in Ses |-> NotStored]
        /\ links' = {} /\ owed' = {} /\ told' = {} /\ faults' = [e \in Names |-> 0]
        /\ d' = [p \in Procs |-> [d[p] EXCEPT !.anew = d[p].later]]
  /\ UNCHANGED <<sc, world, hook, since>>

\* "It looks whether somebody has it before each request for `lock` and after each round."
IsSigned == cmd \in {"waits", "stopped"}
\* A command that reads has it too, once it has found `lock` busy.
ReaderMaySign == "reader" \in Procs /\ d["reader"].pc = "wait"

(***************************************************************************)
(* A drain, until it has the lock                                          *)
(***************************************************************************)
Named == {X.ev[c].marker : c \in {c \in Queue : Kind(c) = "commit"}} \ {None}
\* "a session that a marker named and whose agent has told nothing but, at most, that it began ... While a commit whose marker names
\* such a session is in the queue, each drain asks for the size and the modification time of its file, ... and captures it again when
\* they changed" (5.2). "A session that has no `captured/` file, or one that could not be written, counts as changed"
\* (`missing-is-news`). Where a session has no state file nothing says which file is its own, and then the one in `captured/` is the news:
\* an `import` left it, or a drain that could not write the other. Without either file nobody looks for the session between two
\* decisions, and nobody needs to: the commit that found it was not decided then (`CannotWriteStates`), and finds it again.
IsSilent(x) == Phases[x] \in {"no", "start"}
SilentNews(x) ==
  /\ x \in Named /\ IsSilent(x)
  /\ IF Phases[x] = "no" THEN cap[x].is # "no" ELSE cap[x].is = "old" \/ ("missing-is-news" \in Changes /\ cap[x].is = "no")

\* The sessions that can have made a commit. Its own ones are those "known to have worked in that worktree", and the one that its
\* marker names. The others are those that its own ones started.
Own(c, ph) == {x \in Ses : (ph[x] # "no" /\ X.ev[c].place \in X.dirs[x]) \/ x = X.ev[c].marker}
Candidates(c, ph) == {x \in Ses : x \in Own(c, ph) \/ X.main[x] \in Own(c, ph)}
\* Those of which more can come: "a session that is open in its worktree (a `session` event and no `end` after it), or a sub-session
\* that a marker named and that a session of that worktree started" (5.1). No event names a sub-session. Once a marker did, it is
\* open, as "if a `session` event had named it" (5.3), and a commit waits for it "wherever the sub-session itself works" (5.2).
Open(c, ph) == {x \in Candidates(c, ph) : ph[x] # "end" /\ (x \in Own(c, ph) \/ ph[x] # "no")}
\* Those whose news is news for the commit. "What is news of a sub-session is therefore news for every commit that a session above it
\* can have made, whatever event or commit a drain captured it for" (5.2; `family-news`). Before, it was news only for the commits that
\* know the sub-session themselves, unless the round looked at it as one of the family of the session that started it. (`names`: the
\* sessions whose families the round looks at.)
Hears(c, ph, names) == {x \in Candidates(c, ph) : "family-news" \in Changes \/ x \in Own(c, ph) \/ X.main[x] \in names}
\* "no longer reachable from `HEAD` or any ref", but for "a commit that a `rewrite` event in the queue names as its old commit".
IsLeft(c) == c \in lost /\ ~\E r \in Queue : Kind(r) = "rewrite" /\ X.ev[r].old = c

\* "Between two decisions a waiting commit costs nothing ... until there is news" (5.2). `s.news`: the sessions of which there is some.
\* Whether it was decided the file says, in every round anew. Between two turns another drain can have had the news and no room for the
\* commit. Then its missing name is all that tells of the news (`NewsBetween`).
Handled(me) == IF NotReadable \in decided THEN me.awaits ELSE decided
IsDue(me, c, s) ==
  \/ c \notin Handled(me) \/ c \in over
  \/ Open(c, s.phase) \cap Hears(c, s.phase, {}) = {}
  \/ Hears(c, s.phase, s.names) \cap s.news # {}
  \* RULE 1. "News from the disk counts once in a drain."
  \/ c \notin me.waited /\ \E x \in Hears(c, s.phase, {}) : SilentNews(x)

\* The events that a drain takes. "It does what the queue had at its first look, ... and starts no round for events that came later
\* ...; the rounds that it does start leave those events alone too" (`only-first`).
Mine(p) == IF IsReader(p) /\ "only-first" \in Changes THEN Queue \cap d[p].first ELSE Queue

HasWork(p) ==
  LET me      == [d[p] EXCEPT !.awaits = {}]
      nothing == [phase |-> Phases, news |-> {}, names |-> {}]
  IN
  \E e \in Mine(p) \ me.failed :
    CASE Kind(e) = "session" -> ~paused
      [] Kind(e) = "commit" -> Free(e) /\ (IF IsLeft(e) THEN e \notin noted \/ e \in minute ELSE IsDue(me, e, nothing))
      [] OTHER -> Free(e) /\ (e \notin decided \/ X.ev[e].old \notin Queue)

\* A drain counts when it began in the quiet and no other one was at work when it had looked or was done.
Ran(p) == since' = IF d[p].began /\ lock \notin Procs \ {p} THEN Min(since + 1, Drains) ELSE since

\* "A queue with nothing to do is learned from the file system alone, with no Git process and no lock."
LooksAtQueue(p) ==
  /\ d[p].pc = "look"
  /\ IF HasWork(p)
     THEN d' = [d EXCEPT ![p].pc = "wait"] /\ UNCHANGED since
     ELSE d' = [d EXCEPT ![p] = NoDrain] /\ Ran(p)
  /\ UNCHANGED <<sc, world, files, lock, cmd, hook, owed, told, faults>>

IsStored(x) == sto[x].entry = "same" /\ sto[x].snap = "same"
IsThere(x) == sto[x].entry # "no" /\ sto[x].snap # "no"

Takes(p) == lock' = p /\ d' = [d EXCEPT ![p].pc = "round", ![p].begins = TRUE, ![p].base = Queue \cap Paired]

\* "Take `lock` (wait a bounded time ...)"; "while somebody does, it does not ask for `lock`".
AsksForLock(p) ==
  /\ d[p].pc = "wait" /\ lock = "free" /\ ~IsSigned
  /\ Takes(p)
  /\ UNCHANGED <<sc, world, files, cmd, hook, ghosts>>

\* "the last request of a drain's bounded wait asks for `lock` whatever the sign says"
AsksOnceMore(p) ==
  /\ d[p].pc = "wait" /\ lock = "free" /\ IsSigned
  /\ Takes(p)
  /\ UNCHANGED <<sc, world, files, cmd, hook, ghosts>>

\* "if it stays busy, exit". A reader "still answers ..., says ... that events wait".
GivesUp(p) ==
  /\ d[p].pc = "wait" /\ lock # "free"
  /\ d' = [d EXCEPT ![p] = NoDrain]
  /\ UNCHANGED <<sc, world, files, lock, cmd, hook, ghosts>>

(***************************************************************************)
(* A round: "Read the ... events. ... Turn them into one plan"             *)
(***************************************************************************)
\* "When the file of a session that can have made the commit cannot be read or is gone, and the session's last capture reaches past the
\* commit, the session counts by that capture, as long as the store has the snapshot. That holds for a main session and a sub-session,
\* open or ended, and also while an event of the session is tried again" (5.2; `last-capture`). `sto` is that capture: it is "what the
\* ledger and the store have". `sto[x].past` is empty when the store has none.
Shows(x, c) == "last-capture" \in Changes /\ c \in sto[x].past
\* The sessions that cannot be read and that say nothing about this commit.
Unread(c) == {x \in broken : ~Shows(x, c)}
\* The session "is tried again for an event of its own", whatever keeps that in the queue: a failure, a pause that is over by now
\* (`PausedFull`), a state file that cannot be written (`UnwrittenFull`).
AsksToo(x) == \E e \in Queue : AsksForCapture(e) /\ x \in FamilyOf(e)

\* `captured/` "says that a session is unchanged", and its snapshot is current and here. With secrets it has no `rules` (FORMATS 6).
Unchanged(x) == ~X.secrets /\ cap[x].is = "same" /\ IsStored(x)
AsCaptured(me, x) == Unchanged(x) \/ (me.known[x].is = "now" /\ me.known[x].kept)
\* "When there is no room for a transcript, what an earlier round of this drain learned of it (its facts, not its bytes) is enough to
\* judge a commit". Whether that holds when the file has changed since 5.1 does not say. In the program it does not, and so here.
Remembers(me, x) == me.known[x].is = "now"

\* RULE 3, on. "What a turn learned is kept for the next turn of the same drain, unless the rules, the secrets that the user names, the
\* limits, the excludes or the worktrees changed between them. The drain compares the secrets in memory" (`compare-secrets`; before it,
\* nothing was kept when secrets were named). "What it learned of the store counts only while the store has that snapshot as a current
\* one" (`ask-store`). "When the register was made anew in between, the drain begins anew" (`begin-anew`). What is settled, what waited
\* and what failed is kept in any case: "a drain that gave way and began again is one drain for" the three rules.
\*
\* All of it is asked with the look at the queue that the first round of a turn takes. (Nobody takes a snapshot away while a drain has
\* the lock, so to ask then is to ask before each use.)
AtItsLook(me) ==
  LET isOver  == me.changed \/ (X.secrets /\ "compare-secrets" \notin Changes)
      has(x)  == "ask-store" \in Changes => IsThere(x)
      held(x) == IF isOver THEN Unknown ELSE [me.known[x] EXCEPT !.kept = @ /\ has(x)]
  IN IF ~me.begins THEN me
     ELSE IF me.anew /\ "begin-anew" \in Changes THEN [NoDrain EXCEPT !.pc = "round", !.began = me.began, !.later = TRUE]
     ELSE [me EXCEPT !.begins = FALSE, !.anew = FALSE, !.changed = FALSE, !.stays = {}, !.held = {}, !.known = [x \in Ses |-> held(x)]]

\* The session of which an event tells. A commit tells of the one that its marker names, once the search has found it.
Of(e) == IF Kind(e) = "commit" THEN X.ev[e].marker ELSE X.ev[e].session

\* What the state file of a session says after these events. The latest one counts, in the order of FORMATS 6. So an event that is
\* folded once more, or after one that came later, changes nothing.
Folded(s, events) ==
  LET new == {e \in events : Of(e) = s /\ (phase[s] \in Names => Place(e) > Place(phase[s]))}
  IN IF new = {} THEN phase[s] ELSE CHOOSE e \in new : \A f \in new : Place(f) <= Place(e)

\* "all `session` events first, then `commit`, then `rewrite`, each kind in name order" (FORMATS 6), up to 10,000. "a waiting commit
\* that gives up its place in a full batch" is not counted in the next one, and neither is what this turn does not take again.
Batch(me, mine) ==
  LET behind == me.failed \cup me.stays \cup me.held
      rest   == mine \ (me.passed \cup behind)
      rank(e) == IF Kind(e) = "session" THEN 1 ELSE IF Kind(e) = "commit" THEN 2 ELSE 3
      before(e) == {f \in rest : rank(f) < rank(e) \/ (rank(f) = rank(e) /\ Place(f) < Place(e))}
  IN IF Cardinality(mine \ behind) <= X.batch THEN mine
     ELSE (mine \ rest) \cup {e \in rest : Cardinality(before(e)) < X.batch}

\* RULE 3, on. "When there is no room for all, a round reads first the transcripts for which no round of this drain had room, of
\* whichever family they are" (`fresh-first`; before, any). "Otherwise an agent that writes on between two rounds has the room again
\* and again, its sub-session never has any". There is always room for one: "A round reads its first transcript whatever its size".
FreshFirst(me, wants) ==
  LET new  == wants \ me.looked
      room == IF Cardinality(new) < X.room THEN X.room - Cardinality(new) ELSE 0
  IN IF "fresh-first" \in Changes THEN {some \cup more : some \in Picks(new, X.room), more \in Picks(wants \ new, room)}
     ELSE Picks(wants, X.room)

\* The events of sessions. The transcripts of one family are looked at in the same round, as many as there is room for.
OfSessions(me, batch) ==
  LET events == {e \in batch : Kind(e) = "session"}
      \* "While capture is paused the round keeps every `session` event and captures nothing." It folds them all the same.
      now    == events \ (me.failed \cup me.stays)
      takes  == IF paused THEN {} ELSE now
      asks   == {e \in takes : AsksForCapture(e)}
      \* "Besides the `session` events that it takes, every round folds those that an earlier round of the drain took and that are still
      \* in the queue" (`fold-again`; before, only those that it takes). Where no event tells of a session, a commit that found it and
      \* stays does. A drain may as well carry what it folded to its later rounds, until it gives the lock back: nobody else writes these
      \* files meanwhile. (In a copy that does so every promise holds, when each of these rounds tries the write again. Otherwise an event
      \* that had no room is done in the next round, and no file has what it said: NoEventLeavesUnfolded, `Unwritten` 18.)
      finds  == {c \in me.stays \cap Queue : Kind(c) = "commit"}
      byEvent == [x \in Ses |-> Folded(x, IF "fold-again" \in Changes THEN events ELSE now)]
      says   == [x \in Ses |-> IF "fold-again" \in Changes /\ Phase(byEvent[x]) = "no" THEN Folded(x, finds) ELSE byEvent[x]]
      wants  == {x \in Ses : x \notin broken /\ ~AsCaptured(me, x) /\ \E e \in asks : x \in FamilyOf(e)}
      \* "A failed event (unreadable transcript, ...)"
      fails  == {e \in asks : FamilyOf(e) \cap broken # {}}
  IN { LET done == {e \in takes \ fails : AsksForCapture(e) => \A x \in FamilyOf(e) : x \in read \/ AsCaptured(me, x)}
       IN [ read |-> read, says |-> says, phase |-> [x \in Ses |-> Phase(says[x])], fails |-> fails, done |-> done,
            noroom |-> takes \ (fails \cup done), takes |-> takes, kept |-> now \ takes,
            names |-> {X.ev[e].session : e \in asks},
            \* Those for which no round of this drain had room, this one included.
            unseen |-> (wants \ read) \ me.looked,
            \* "a new snapshot of a session that is open in the worktree, the end of such a session" (5.2)
            news |-> {x \in read : cap[x].is # "same"} \cup {X.ev[e].session : e \in {e \in now : X.ev[e].phase = "end"}} ]
     : read \in FreshFirst(me, wants) }

\* A rebase goes on, and ends, while a round works, and here a round looks at the queue and at the worktrees in one step. `late`: a rewrite
\* that came after the round had listed the queue. The worktree of the rewrites that it holds counts as busy then, and so does one that was
\* busy in an earlier round of the turn, and for a reader one of which a rewrite came after its first look. `Rewrites.tla` beside this
\* file has the steps in between, and says why this is needed. Here it shows that no other promise pays for it.
IsLate(p, r) == \E w \in Mine(p) \ {r} : Kind(w) = "rewrite" /\ X.ev[w].place = X.ev[r].place
Lates(p) == {{}} \cup {{r} : r \in {r \in (Queue \cap Paired) \ d[p].base : IsLate(p, r)}}
Shut(p, me, late) ==
  busy \cup {X.ev[e].place : e \in me.held \cup late}
       \cup (IF IsReader(p) THEN {X.ev[r].place : r \in {r \in Queue \ me.first : Kind(r) = "rewrite"}} ELSE {})

\* Which commits are decided in this round, and which transcripts are read for them. `shut`: the worktrees that count as busy.
OfCommits(me, batch, s, shut) ==
  LET commits == {c \in batch : Kind(c) = "commit" /\ c \notin me.failed \cup me.stays \cup me.held}
      IsOpen(c) == X.ev[c].place \notin shut
      left    == {c \in commits : IsLeft(c)}
      due     == {c \in commits \ left : IsDue(me, c, s)}
      \* RULE 3. "The sessions come first (FORMATS 6): while a family of sessions waits for room, the commits that are due wait with
      \* it, until each transcript of that family had room in a round of this drain" (`until-read`; before, without this end).
      isLate  == s.noroom # {} /\ ("until-read" \in Changes => s.unseen # {})
      ready   == IF isLate THEN {} ELSE {c \in due : IsOpen(c)}
      \* "the drain looks for the file where the adapter says such a session lies ... A file that is found is treated as if a `session`
      \* event had named it, for every commit of the round and not only for the one whose marker names it, and also when it cannot be
      \* read" (5.3; `found-for-all`). So the commits are matched with the sessions once more after the search.
      begun   == {x \in Ses : s.phase[x] = "no" /\ \E c \in ready : X.ev[c].marker = x}
      ph      == IF "found-for-all" \in Changes THEN [x \in Ses |-> IF x \in begun THEN "start" ELSE s.phase[x]] ELSE s.phase
      \* "Not without its session. A commit is not decided in a round in which a session that can have made it could not be read ...
      \* and is tried again for an event of its own ... A session that is still open is waited for" (5.2).
      lacks   == {c \in ready : \E x \in Candidates(c, ph) \cap Unread(c) : AsksToo(x) /\ (x \notin Open(c, ph) \/ c \in over)}
      \* What a commit has read is settled before the search. Of a session that the search found, only the commits that name it ask for the
      \* transcript, and the first one that no round has judged (`must`). When there is no room for that, the others go to the next round.
      wants(c, phases) == {x \in Candidates(c, phases) \ broken : ~AsCaptured(me, x) /\ x \notin s.read}
      needs   == [c \in ready \ lacks |-> wants(c, s.phase)]
      \* "A `commit` event whose decision needs a capture that the pause holds back waits with it" (5.9). So does one whose session cannot
      \* be read and is not tried again before the pause is over.
      held    == IF paused THEN lacks \cup {c \in ready \ lacks : wants(c, ph) # {}} ELSE {}
      fails   == lacks \ held
      able    == ready \ (lacks \cup held)
      \* RULE 3. "In every round in which the commits do not wait so, one of them has its transcripts read whatever the room is: the
      \* first that no round of this drain has judged, a commit of that very family included". "the room bounds what a round reads
      \* beyond that commit."
      new     == able \ me.judged
      \* "Its transcripts include that of a session which the search of the same round finds, when any commit that names it was made in the
      \* worktree of that first commit" (`found-for-first`; before, only for the commits that name it).
      must    == IF new = {} THEN {} ELSE IF "found-for-first" \in Changes THEN wants(First(new), ph) ELSE needs[First(new)]
      rest    == (UNION {needs[c] : c \in able}) \ must
      taken   == Cardinality(s.read) + Cardinality(must)
  IN { [ read |-> s.read \cup must \cup more, idle |-> (commits \ left) \ due, fails |-> fails, held |-> held, able |-> able,
         \* Those that tell of a session which has no state file yet (`CannotWriteStates`).
         tells |-> {c \in ready : X.ev[c].marker # None /\ phase[X.ev[c].marker] = "no"}, begun |-> begun, phase |-> ph,
         names |-> s.names \cup UNION {Own(c, ph) : c \in able},
         left |-> IF isLate THEN {} ELSE {c \in left : IsOpen(c)}, noroom |-> IF isLate THEN {c \in left \cup due : IsOpen(c)} ELSE {},
         shut |-> {c \in left \cup due : ~IsOpen(c)} ]
     : more \in Picks(rest, IF X.room > taken THEN X.room - taken ELSE 0) }

\* What a round says of a commit: whether it can say anything, its links, and whether the commit waits for a session.
Decision(me, t, c) ==
  LET has(x)   == x \in t.read \/ AsCaptured(me, x) \/ Remembers(me, x) \/ x \in broken
      reach(x) == IF x \in broken THEN sto[x].past ELSE past[x]
      e        == X.ev[c]
      all      == Candidates(c, t.phase) \ Unread(c)
      \* The marker "holds for that session and for no other"; without a name it takes the output of the call (5.2).
      to       == IF e.marker # None THEN {e.marker} \cap all ELSE {x \in {e.by} \cap all : has(x) /\ c \in reach(x)}
  IN [ \* "a link is stored with the bytes of every transcript that it names"
       can |-> (\A x \in all : has(x)) /\ (\A x \in to : AsCaptured(me, x) \/ x \in t.read \/ x \in broken),
       to |-> to,
       \* "until the transcripts of those sessions reach past the commit or one day has passed" (5.2). (What has begun in this very round
       \* is open by `t.phase`. It is named here for the model without `found-for-all`.)
       waits |-> c \notin over /\ \E x \in Open(c, t.phase) \cup (all \cap t.begun) :
                                     x \in Unread(c) \/ ~has(x) \/ c \notin reach(x) ]

\* "A `rewrite` event ... is handled after the `commit` events of its batch, and waits with its old commit."
OfRewrites(me, batch, t, judged, waits, shut) ==
  LET all == {r \in batch : Kind(r) = "rewrite" /\ r \notin me.failed \cup me.stays \cup me.held}
      now == {r \in all : X.ev[r].place \notin shut}
      old(r) == X.ev[r].old
      \* "while that commit's own event failed, had no room in the round or belongs to a busy worktree, the pair is not copied yet"
      holds == {r \in now : old(r) \in Queue /\ old(r) \notin judged \cup t.idle}
      \* "When the old commit only waits for a transcript, what the ledger has is copied at once and the rewrite stays"
      rests == {r \in now \ holds : old(r) \in waits \cup t.idle}
  IN [ holds |-> holds, rests |-> rests, done |-> now \ (holds \cup rests), copies |-> now \ holds, shut |-> all \ now ]

\* "Events that a drain keeps on purpose (a commit that waits for a transcript, a worktree in the middle of a rebase, events kept
\* while capture is paused)", a commit that nothing reaches until its minute is over, and a rewrite with its old commit. A commit
\* that was decided waits on, although the transcript has reached past it, when nobody has told so; not when an event did, not when
\* the drain itself is to look (a silent session that a marker names), and not when what was captured already reaches past it. (By
\* `captured/`: a kill before this file is written, and a transcript that cannot be read from then on, leave a commit in the queue
\* until its day is over although its link is there. A power cut does the same.) The event of a session stays for as long as its state
\* cannot be written, but only for that: what it asks for is captured, or cannot be read. So does a commit whose marker names a session
\* without a state file: its link is there, or the session cannot be read.
IsLacking(e) == phase[X.ev[e].session] \notin Names \/ Place(phase[X.ev[e].session]) < Place(e)
KeptOnPurpose(e, ph) ==
  CASE Kind(e) = "session" ->
         paused \/ (budget.states = Ever /\ IsLacking(e) /\ (AsksForCapture(e) => FamilyOf(e) \cap owed \subseteq broken))
    [] Kind(e) = "commit" ->
         \/ ~Free(e)
         \/ budget.states = Ever /\ LET x == X.ev[e].marker IN x # None /\ phase[x] = "no" /\ (x \in Unread(e) \/ <<e, x>> \in links)
         \/ IsLeft(e) /\ e \notin minute
         \/ paused /\ \E x \in Candidates(e, ph) : ~Unchanged(x) \/ (x \in Unread(e) /\ AsksToo(x))
         \/ /\ e \notin over /\ ~IsLeft(e)
            /\ \E x \in Open(e, ph) :
                 \/ x \in Unread(e) \/ e \notin past[x]
                 \/ /\ e \in decided /\ <<e, x>> \notin told /\ ~(x \in Named /\ IsSilent(x))
                    /\ cap[x].is # "same" /\ e \notin cap[x].past
    [] OTHER -> ~Free(e) \/ X.ev[e].old \in Queue

\* "at most three things for each event (a waiting commit in a full batch can settle three), two for each session", and the last round.
MostRounds == 1 + 3 * Cardinality(X.queue \cup X.comes) + 2 * Cardinality(Ses)

\* The round reads what it needs and makes its plan. What an agent writes from here on is not in it.
Round(p) ==
  /\ d[p].pc = "round"
  /\ \E me \in {AtItsLook(d[p])} :
     \E late \in Lates(p) :
     \E shut \in {Shut(p, me, late)} :
     \E batch \in {Batch(me, Mine(p) \ late)} :
     \E s \in OfSessions(me, batch) :
     \E t \in OfCommits(me, batch, s, shut) :
     \E r \in {[c \in t.able |-> Decision(me, t, c)]} :
     \E judged \in {{c \in t.able : r[c].can}} :
     \E waits \in {{c \in judged : r[c].waits}} :
     \E q \in {OfRewrites(me, batch, t, judged, waits, shut)} :
     \E store \in {{x \in s.read \cup (t.read \cap UNION {r[c].to : c \in judged}) : ~IsStored(x)}} :
     LET mine    == Mine(p) \ late
         more    == mine \ batch # {}
         held    == t.shut \cup q.shut
         says    == [x \in Ses |-> IF x \in t.begun THEN First({c \in t.tells : X.ev[c].marker = x}) ELSE s.says[x]]
         ph      == [x \in Ses |-> Phase(says[x])]
         caps    == store \cup {x \in t.read : IsStored(x)}
         fresh   == {<<c, x>> \in judged \X Ses : x \in r[c].to}
         copied  == {<<X.ev[w].new, l[2]>> : <<w, l>> \in {<<w, l>> \in q.copies \X (links \cup fresh) : l[1] = X.ev[w].old}}
         \* "A name goes when news arrives that a round cannot use" (FORMATS 6): a commit that this round took for one that waits. So it is
         \* also when the state file of that session cannot be written, because the next round knows the session all the same.
         missed  == {c \in t.idle : \E x \in Hears(c, ph, t.names) \cap caps : cap[x].is # "same"}
         waiting == ((t.idle \cap Handled(me)) \ missed) \cup waits \cup q.rests
         \* What keeps its place beside the others: a commit that waits, or that nothing reaches yet, a rewrite that waits, and the events
         \* of a busy worktree. "What waited in a full batch is carried to the next turn like everything else that waited".
         beside  == t.idle \cup t.left \cup q.rests \cup held
         dropped == {c \in t.left : c \in noted /\ c \in minute}
         fails   == s.fails \cup t.fails
         \* What asked for something that this round writes into the store.
         needs   == {e \in batch \ (fails \cup me.failed) : AsksForCapture(e) /\ FamilyOf(e) \cap store # {}}
                    \cup {c \in judged : r[c].to \cap store # {} \/ \E x \in r[c].to : <<c, x>> \notin links}
                    \cup {w \in q.copies : \E l \in copied \ links : l[1] = X.ev[w].new}
         done    == s.done \cup (judged \ waits) \cup q.done
         alone   == {c \in judged \ waits : X.ev[c].by \in Candidates(c, t.phase) \cap Unread(c) /\ ~AsksToo(X.ev[c].by)}
         looked  == judged \cup t.left \cup s.kept \cup q.copies \cup t.held \cup held
         noroom  == s.noroom \cup t.noroom \cup (t.able \ judged) \cup {c \in missed : X.ev[c].place \notin shut}
                    \cup {w \in q.holds : LET c == X.ev[w].old
                                          IN c \in batch /\ c \notin fails \cup me.held /\ X.ev[c].place \notin shut}
         \* RULE 2. "A round settles something when an event leaves the queue (done, dropped, set aside), when an event fails and is
         \* counted, when a commit or a rewrite is judged for the first time in this drain (also when the judgement is to wait), when
         \* a session is stored for the first time in this drain, or when a round has room for a session's transcript for the first
         \* time in this drain ... In the same way, once each: a session's event that is kept for the first time while capture is
         \* paused or because its state file could not be written, and a waiting commit that gives up its place in a full batch." What
         \* left the queue or failed is known at the end (`After`), and so is what stays for its state file (`CannotWriteStates`).
         settles == \/ looked \ me.judged # {}
                    \/ store \ me.stored # {} \/ t.read \ me.looked # {}
                    \/ more /\ beside \ me.gave # {}
     IN
     /\ faults' = [e \in Names |-> IF e \in fails \ me.erred THEN Min(faults[e] + 1, 3) ELSE faults[e]]
     /\ d' = [d EXCEPT ![p] =
          [me EXCEPT
            \* "A write that has only one of the halves ... has one transaction."
            !.pc = IF store # {} THEN "snaps" ELSE IF (fresh \cup copied) \ links # {} THEN "ledger" ELSE "states",
            !.rounds = Min(@ + 1, MostRounds + 1),
            !.judged = @ \cup looked, !.waited = @ \cup t.idle \cup waits, !.looked = @ \cup t.read,
            !.failed = @ \cup fails, !.erred = @ \cup fails, !.stays = @ \cup s.kept, !.held = @ \cup held, !.base = {},
            !.passed = IF more THEN @ \cup beside ELSE @,
            !.gave = IF more THEN @ \cup beside ELSE @,
            !.awaits = waiting,
            !.known = [x \in Ses |-> IF x \in t.read THEN [is |-> "now", kept |-> IsStored(x)] ELSE @[x]],
            !.kept = IF IsReader(p) THEN @ \cup {e \in Queue : KeptOnPurpose(e, ph)} ELSE @,
            !.plan =
              [ links |-> (fresh \cup copied) \ links, store |-> store,
                held |-> [x \in Ses |-> IF x \in t.read THEN [is |-> "now", past |-> past[x]] ELSE [is |-> "no", past |-> {}]],
                covers |-> t.read, caps |-> caps, phase |-> says,
                needs |-> needs, failed |-> {e \in fails : tries[e] < 2}, aside |-> {e \in fails : tries[e] = 2},
                done |-> done, alone |-> alone, dropped |-> dropped,
                decided |-> waiting,
                \* "The note goes when the commit is reached again or a rewrite names it".
                noted |-> {c \in (noted \cap Queue) \cup t.left : IsLeft(c)} \ dropped,
                settles |-> settles, left |-> noroom \cup (mine \ batch),
                listed |-> Queue \ late, takes |-> s.takes \cup t.tells, unread |-> fails # {} ]]]
     /\ UNCHANGED <<sc, world, files, lock, cmd, hook, owed, told, since>>

(***************************************************************************)
(* What a round writes: "Objects", "Refs", then "`state/sessions/`, then   *)
(* `state/tried`, then `state/captured/` and `state/facts/`, and the       *)
(* events last".                                                           *)
(***************************************************************************)
Plan(p) == d[p].plan
To(p, pc) == d' = [d EXCEPT ![p].pc = pc]
As(held) == IF held.is = "now" THEN "same" ELSE "old"

\* The objects, and "two `git update-ref --stdin` transactions, in this order: the first moves each session ref to its new commit; the
\* second moves `refs/register/ledger`". `some`: the refs that move.
MovesSnaps(p, some) == sto' = [x \in Ses |-> IF x \in some THEN [sto[x] EXCEPT !.snap = As(Plan(p).held[x])] ELSE sto[x]]

WritesSnaps(p) ==
  /\ d[p].pc = "snaps"
  /\ MovesSnaps(p, Plan(p).store)
  /\ To(p, "ledger")
  /\ UNCHANGED <<sc, world, at, paused, phase, tries, decided, noted, cap, links, lock, cmd, hook, ghosts>>

\* The entries of the sessions and the links. An event that asked for a session is owed nothing more once the store has the transcript
\* as it was then, or later.
WritesLedger(p) ==
  /\ d[p].pc = "ledger"
  /\ links' = links \cup Plan(p).links
  /\ sto' = [x \in Ses |-> IF x \in Plan(p).store THEN [sto[x] EXCEPT !.entry = As(Plan(p).held[x]), !.past = Plan(p).held[x].past]
                             ELSE sto[x]]
  /\ owed' = owed \ (Plan(p).covers \cap Plan(p).store)
  /\ d' = [d EXCEPT ![p] =
       [@ EXCEPT !.pc = "states", !.stored = @ \cup Plan(p).store,
                 !.known = [x \in Ses |-> IF x \in Plan(p).store THEN [@[x] EXCEPT !.kept = TRUE] ELSE @[x]]]]
  /\ UNCHANGED <<sc, world, at, paused, phase, tries, decided, noted, cap, lock, cmd, hook, told, faults, since>>

\* "A failed event (..., a Git error)". "a transaction that cannot go through changes nothing", but the one before it can have gone
\* through. What needed them fails and is counted, and the drain goes on.
GitRefuses(p) ==
  /\ d[p].pc \in {"snaps", "ledger"} /\ May("kills")
  /\ budget' = Used("kills")
  /\ LET needs == Plan(p).needs
     IN /\ faults' = [e \in Names |-> IF e \in needs \ d[p].erred THEN Min(faults[e] + 1, 3) ELSE faults[e]]
        /\ d' = [d EXCEPT ![p] =
             [@ EXCEPT !.pc = "states", !.failed = @ \cup needs, !.erred = @ \cup needs,
                       !.plan =
                         [@ EXCEPT !.links = {}, !.store = {}, !.covers = {}, !.caps = @ \ Plan(p).store,
                                   !.failed = @ \cup {e \in needs : tries[e] < 2}, !.aside = @ \cup {e \in needs : tries[e] = 2},
                                   !.done = @ \ needs, !.decided = @ \ needs, !.left = @ \ needs, !.unread = TRUE ]]]
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, files, lock, cmd, hook, owed, told, since>>

WritesStates(p) ==
  /\ d[p].pc = "states"
  /\ phase' = Plan(p).phase
  /\ To(p, "tried")
  /\ UNCHANGED <<sc, world, at, paused, tries, decided, noted, cap, sto, links, lock, cmd, hook, ghosts>>

\* "When the state file of a session cannot be written, the events of that session stay in the queue and no try is counted, also when
\* its capture failed in the same round, because nothing is wrong with them" (`unwritten-stays`; before, they failed and were counted, and
\* after three drains nobody knew the session). "When the session had no state file before, a commit whose marker names it stays in the
\* same way, and `tried` does not name that commit among the decided": perhaps nothing else tells of the session, and then only this
\* commit finds it again. `these`: some of the round's files or all of them, as with a full disk or without the permission. Such a drain
\* counts no try, so it is none of those that a quiet queue needs. (In a copy in which no file is ever written every drain counts, and
\* every promise holds.)
CannotWriteStates(p) ==
  /\ d[p].pc = "states" /\ May("states")
  /\ budget' = Used("states")
  /\ \E these \in (SUBSET {x \in Ses : Plan(p).phase[x] # phase[x]}) \ {{}} :
       LET all  == {e \in Plan(p).takes : Of(e) \in these}
           \* What had no room goes to the next round like any other. It would never have any beside an agent that writes on, if it stayed.
           own  == IF "unwritten-stays" \in Changes THEN all \ Plan(p).left ELSE {}
           \* "A `rewrite` event ... waits with its old commit" (5.1), so also with one that stays for this.
           stay == own \cup {r \in Plan(p).done \cup Plan(p).decided : Kind(r) = "rewrite" /\ X.ev[r].old \in own}
           fail == IF "unwritten-stays" \in Changes THEN {} ELSE {e \in all : Kind(e) = "session"}
       IN /\ phase' = [x \in Ses |-> IF x \in these THEN phase[x] ELSE Plan(p).phase[x]]
          /\ faults' = [e \in Names |-> IF e \in fail \ d[p].erred THEN Min(faults[e] + 1, 3) ELSE faults[e]]
          /\ d' = [d EXCEPT ![p] =
               [@ EXCEPT !.pc = "tried", !.began = @ /\ stay = {},
                         !.failed = (@ \cup fail) \ stay, !.erred = @ \cup fail, !.stays = @ \cup stay, !.judged = @ \cup stay,
                         !.awaits = @ \ stay,
                         !.plan =
                           [@ EXCEPT !.failed = (@ \cup {e \in fail : tries[e] < 2}) \ stay,
                                     !.aside = (@ \cup {e \in fail : tries[e] = 2}) \ stay,
                                     !.done = @ \ (stay \cup fail), !.decided = @ \ stay, !.left = @ \ fail,
                                     !.settles = @ \/ stay \ d[p].judged # {}, !.unread = @ \/ stay \cup fail # {} ]]]
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, at, paused, tries, decided, noted, cap, sto, links, lock, cmd, hook>>
  /\ UNCHANGED <<owed, told, since>>

Tried(p) ==
  IF NotReadable \in decided THEN UNCHANGED <<tries, decided, noted>> ELSE
  /\ tries' = [e \in Names |-> IF e \in Plan(p).failed THEN tries[e] + 1
                              ELSE IF e \in Plan(p).aside \cup Plan(p).done THEN 0 ELSE tries[e]]
  /\ decided' = Plan(p).decided
  /\ noted' = Plan(p).noted

WritesTried(p) ==
  /\ d[p].pc = "tried"
  /\ Tried(p)
  /\ To(p, "captured")
  /\ UNCHANGED <<sc, world, at, paused, phase, cap, sto, links, lock, cmd, hook, ghosts>>

Captured(p, caps) ==
  cap' = [x \in Ses |-> IF x \in caps THEN [is |-> As(Plan(p).held[x]), past |-> Plan(p).held[x].past] ELSE cap[x]]

\* A file of `captured/` "that could not be written" does not stop a drain: it only saves work.
WritesCaptured(p) ==
  /\ d[p].pc = "captured"
  /\ \/ Captured(p, Plan(p).caps) /\ UNCHANGED budget
     \/ \E caps \in SUBSET Plan(p).caps : caps # Plan(p).caps /\ May("kills") /\ Captured(p, caps) /\ budget' = Used("kills")
  /\ To(p, "events")
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, at, paused, phase, tries, decided, noted, sto, links>>
  /\ UNCHANGED <<lock, cmd, hook, ghosts>>

Leaving(p) == Plan(p).done \cup Plan(p).dropped \cup Plan(p).aside
Gone(p, gone) ==
  /\ at' = [e \in Names |-> IF e \notin gone THEN at[e]
                            ELSE IF e \in Plan(p).done THEN (IF e \in Plan(p).alone THEN "alone" ELSE "done")
                            ELSE IF e \in Plan(p).dropped THEN "dropped" ELSE "failed"]
  \* What an event told is told no more when the event is set aside: `status` shows it there.
  /\ told' = {n \in told : ~\E e \in gone \cap Plan(p).aside : Kind(e) = "session" /\ n[2] \in FamilyOf(e)}

\* "An event is deleted only when what it asked for is true of the store"; "then moved to `events/failed/`".
DeletesEvents(p) ==
  /\ d[p].pc = "events"
  /\ Gone(p, Leaving(p))
  /\ To(p, "after")
  /\ UNCHANGED <<sc, world, paused, phase, tries, decided, noted, cap, sto, links, lock, cmd, hook, owed, faults, since>>

(***************************************************************************)
(* After a round                                                           *)
(***************************************************************************)
\* What a drain takes along when it gives way. "What waited in a full batch is carried to the next turn like everything else that
\* waited", and so is the place of what it left alone. `AtItsLook` says what does not outlast it.
ForNextTurn(me) ==
  [me EXCEPT !.pc = "look", !.plan = NoPlan, !.later = TRUE, !.passed = IF X.batch = Many THEN @ ELSE @ \cup me.stays \cup me.held]

After(p) ==
  /\ d[p].pc = "after"
  /\ LET me     == d[p]
         plan   == me.plan
         \* What came after the round's look, and for a reader also what it saw and left alone: "such events are unread".
         isNew  == Queue \ (plan.listed \cap Mine(p)) # {}
         unread == IsReader(p) /\ (me.unread \/ plan.unread \/ plan.left # {} \/ isNew)
         \* RULE 2. "A drain ends after a round that settled nothing and left work that had no room (it stalls)."
         stalls == ~plan.settles /\ Leaving(p) \cup plan.failed = {} /\ plan.left # {}
         \* A reader "does what the queue had at its first look, in as many rounds as that takes". "a drain that a hook started then
         \* takes what came meanwhile", also after a round that settled nothing, if that left nothing without room.
         goes   == ~stalls /\ (IF IsReader(p) THEN plan.left \cap me.first # {} ELSE plan.left # {} \/ isNew)
         \* `turn-ends`: what a round left alone waits for no other round of this turn.
         isOver == "turn-ends" \in Changes /\ ~IsReader(p) /\ (me.failed \cup me.stays \cup me.held) \cap Queue # {}
     IN \/ /\ ~goes
           /\ d' = [d EXCEPT ![p] = [me EXCEPT !.pc = "leave", !.plan = NoPlan, !.unread = unread]]
           /\ UNCHANGED lock
        \/ \* "after a round it gives `lock` back ... and begins again with its own bounded wait". A reader "does not give way".
           /\ goes /\ ~IsReader(p) /\ (IsSigned \/ ReaderMaySign \/ isOver)
           /\ d' = [d EXCEPT ![p] = ForNextTurn(me)]
           /\ lock' = "free"
        \/ \* "A round can leave work to the next round of the same drain."
           /\ goes /\ (IsReader(p) \/ ~IsSigned) /\ ~isOver
           /\ d' = [d EXCEPT ![p] = [me EXCEPT !.pc = "round", !.plan = NoPlan, !.unread = unread, !.base = Queue \cap Paired]]
           /\ UNCHANGED lock
  /\ UNCHANGED <<sc, world, files, cmd, hook, ghosts>>

Leaves(p) ==
  /\ d[p].pc = "leave"
  /\ d' = [d EXCEPT ![p] = NoDrain]
  /\ lock' = "free"
  /\ Ran(p)
  /\ UNCHANGED <<sc, world, files, cmd, hook, owed, told, faults>>

(***************************************************************************)
(* Crashes: "A crash anywhere leaves events in the queue, and the next     *)
(* drain works from the store as it is".                                   *)
(***************************************************************************)
HasLock(p) == d[p].pc \in {"round", "snaps", "ledger", "states", "tried", "captured", "events", "after", "leave"}

\* A drain is killed between two writes, or within one that is not a single file. "the operating system releases `lock` when its holder
\* ends". Without the lock it has done nothing yet, so a kill there is a drain that gives up.
IsKilled(p) ==
  /\ ~quiet /\ HasLock(p) /\ May("kills")
  /\ budget' = Used("kills")
  /\ d' = [d EXCEPT ![p] = NoDrain] /\ lock' = "free"
  /\ \/ UNCHANGED <<files, owed, told>>
     \/ \* "a Git that is killed while it carries a transaction out: it moves the refs one after another". The ledger is one ref, so
        \* there a kill comes before or after.
        /\ d[p].pc = "snaps"
        /\ \E some \in SUBSET Plan(p).store : MovesSnaps(p, some)
        /\ UNCHANGED <<at, paused, phase, tries, decided, noted, cap, links, owed, told>>
     \/ /\ d[p].pc = "states"
        /\ \E some \in SUBSET Ses : phase' = [x \in Ses |-> IF x \in some THEN Plan(p).phase[x] ELSE phase[x]]
        /\ UNCHANGED <<at, paused, tries, decided, noted, cap, sto, links, owed, told>>
     \/ /\ d[p].pc = "captured"
        /\ \E caps \in SUBSET Plan(p).caps : Captured(p, caps)
        /\ UNCHANGED <<at, paused, phase, tries, decided, noted, sto, links, owed, told>>
     \/ /\ d[p].pc = "events"
        /\ \E gone \in SUBSET Leaving(p) : Gone(p, gone)
        /\ UNCHANGED <<paused, phase, tries, decided, noted, cap, sto, links, owed>>
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, cmd, hook, faults, since>>

\* "The order holds against a kill and not against a power cut, because the state files are not synced": after one, any of those of a
\* round can be on the disk and any other not, and an event can be gone. "What the store holds is written by Git with Git's own care."
PowerGoes(p) ==
  /\ ~quiet /\ d[p].pc = "states" /\ May("cuts")
  /\ budget' = Used("cuts")
  /\ d' = [q \in Procs |-> NoDrain] /\ lock' = "free" /\ cmd' = "none" /\ hook' = "none"
  /\ \E states, tried \in BOOLEAN, caps \in SUBSET Plan(p).caps, gone \in SUBSET Leaving(p) :
       /\ phase' = IF states THEN Plan(p).phase ELSE phase
       /\ IF tried THEN Tried(p) ELSE UNCHANGED <<tries, decided, noted>>
       /\ Captured(p, caps)
       /\ Gone(p, gone)
  /\ UNCHANGED <<sc, past, broken, busy, over, minute, lost, quiet, paused, sto, links, owed, faults, since>>

(***************************************************************************)
(* All steps, and which of them must come                                  *)
(***************************************************************************)
DrainStep(p) ==
  \/ LooksAtQueue(p) \/ AsksForLock(p) \/ AsksOnceMore(p) \/ GivesUp(p) \/ Round(p)
  \/ WritesSnaps(p) \/ WritesLedger(p) \/ WritesStates(p) \/ WritesTried(p) \/ WritesCaptured(p) \/ DeletesEvents(p)
  \/ After(p) \/ Leaves(p)

CommandStep == CommandTakesLock \/ CommandGivesUp \/ CommandWorks

WorldStep ==
  \/ \E s \in Ses : AgentWrites(s) \/ Breaks(s) \/ Heals(s)
  \/ \E e \in Names : HookWrites(e)
  \/ \E c \in Commits : DayEnds(c) \/ MinuteEnds(c)
  \/ \E w \in busy : RebaseEnds(w)
  \/ TriedIsLost \/ Pauses \/ SettingsChange \/ CommandComes \/ CommandIsStopped \/ EverythingIsQuiet
  \/ \E p \in Procs : IsKilled(p) \/ GitRefuses(p) \/ CannotWriteStates(p) \/ PowerGoes(p)

\* The model ends here. Any other state without a next step is a deadlock.
Finished ==
  /\ quiet /\ hook = "none" /\ cmd \in {"none", "stopped"}
  /\ \A p \in Procs : d[p].pc = "none"
  /\ UNCHANGED vars

Next ==
  \/ WorldStep \/ HookReturns \/ SomebodyDrains \/ CommandStep
  \/ \E p \in Procs : DrainStep(p)
  \/ Finished

\* FAIRNESS
\* The drains of the scenarios that a configuration names. (TLC multiplies the cases of `Fairness` with each of them.)
These == UNION {UNION Table[s].drains : s \in Scenarios \ Families} \cup (IF Scenarios \cap Families = {} THEN {} ELSE {"hook"})
Runs(p) == p \in Procs /\ d[p].pc # "none"
Moves(p) == p \in Procs /\ d[p].pc # d'[p].pc
Waits(p) == p \in Procs /\ d[p].pc = "wait"
WaitsAgain(p) == Waits(p) /\ d[p].later
TakesIt(p) == lock # p /\ lock' = p
CanBegin == Queue # {} /\ \E p \in Procs : d[p].pc = "none"
OneBegins == \E p \in Procs : d[p].pc = "none" /\ d'[p].pc = "look"

\* A drain asks some 200 times before it gives up, and here it can give up at the first busy moment. So what is fair is said of all
\* requests together: when the lock is free again and again, drains that ask again and again get it. That it IS free again and again is
\* not assumed, for that would assume that a drain ends.
Fairness ==
  \* Weak: a drain that runs goes on.
  /\ \A p \in These : []<>~Runs(p) \/ []<><<Moves(p)>>_vars
  \* Strong: when the lock is free again and again, drains get it, and so do those that gave way (a reader never does).
  /\ \/ <>[](lock # "free")
     \/ /\ \A p \in These : <>[]~Waits(p) \/ []<><<TakesIt(p)>>_vars
        /\ \A p \in These \ {"reader"} : <>[]~WaitsAgain(p) \/ []<><<WaitsAgain(p) /\ TakesIt(p)>>_vars
  \* Weak: a command that has the lock gives it back. While events wait, somebody drains.
  /\ []<>(cmd # "works")
  /\ []<>~CanBegin \/ []<><<OneBegins>>_vars

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* The promises                                                            *)
(***************************************************************************)
TypeOK ==
  /\ sc.name \in Scenarios
  /\ at \in [Names -> {"none", "queue", "done", "alone", "dropped", "failed", "lost"}]
  /\ tries \in [Names -> 0..2] /\ faults \in [Names -> 0..3]
  /\ (decided \subseteq Names \/ decided = {NotReadable}) /\ noted \subseteq Commits
  /\ links \subseteq Commits \X Ses /\ told \subseteq Commits \X Ses
  /\ \A x \in Ses : {sto[x].entry, sto[x].snap, cap[x].is} \subseteq {"no", "old", "same"} /\ sto[x].past \subseteq Commits
  /\ lock \in {"free", "command"} \cup Procs
  /\ cmd \in {"none", "waits", "stopped", "works"}
  /\ hook \in {"none", "wrote"}
  /\ \A p \in Procs :
       d[p].pc \in {"none", "look", "wait", "round", "snaps", "ledger", "states", "tried", "captured", "events", "after", "leave"}

\* Two drains at once "would also fold the same session state from different views of the queue".
OneWriter ==
  /\ \A p \in Procs : HasLock(p) <=> lock = p
  /\ cmd = "works" <=> lock = "command"

\* NO EVENT IS LOST. "An event is deleted only when what it asked for is true of the store", or it is set aside. A session's event
\* asked for the transcripts of its family; a commit for the link to the session that made it; a rewrite for the links of the old
\* commit. A commit is dropped only when nothing reaches it and Git told of no pair. Two kinds of commit may go without that link. The
\* day of one is over (`over`): "in that decision nobody is waited for", and `NoLinkIsOverlooked` says what it has then. The session of
\* the other could not be read and was not to be tried again ("alone"): "A session without an event of its own holds no commit up,
\* because it may never be readable again" (5.2).
NoEventIsLost ==
  /\ \A x \in owed : \E e \in Names : AsksForCapture(e) /\ x \in FamilyOf(e) /\ at[e] \in {"queue", "failed"}
  /\ \A c \in Commits : at[c] = "done" /\ X.ev[c].by # None /\ c \notin over => <<c, X.ev[c].by>> \in links
  /\ \A c \in Commits : at[c] = "dropped" => c \in lost /\ \A r \in Names : Kind(r) = "rewrite" /\ X.ev[r].old = c => at[r] = "none"
  /\ \A r \in Names : Kind(r) = "rewrite" /\ at[r] = "done" =>
       \A l \in links : l[1] = X.ev[r].old => <<X.ev[r].new, l[2]>> \in links

\* NO LINK IS OVERLOOKED. A commit that leaves the queue has the link that the last capture in the store shows, also when the file can
\* be read no more, and also when the commit's day is over: "it neither waits for a file that may be readable again without anybody
\* saying so, nor loses its link" (5.2, D88).
NoLinkIsOverlooked ==
  \A p \in Procs : \A c \in Commits \cap Plan(p).done :
    LET x == X.ev[c].by
    IN x # None /\ X.ev[c].marker \in {None, x} /\ c \in sto[x].past => <<c, x>> \in links \cup Plan(p).links

\* NONE IS DECIDED TWICE. The next drain "adds what is missing", and nothing that is there.
NothingIsWrittenTwice ==
  \A p \in Procs : d[p].pc \in {"snaps", "ledger"} =>
    /\ Plan(p).links \cap links = {}
    /\ \A x \in Plan(p).store : ~(IsStored(x) /\ Plan(p).held[x].is = "now")

\* AN ENTRY HAS ITS SNAPSHOT. A kill leaves "a snapshot without its entry in the ledger, ... and never an entry without its
\* snapshot, which nobody can make from an entry". (What takes content away writes its tombstone first: the model `purge`.)
AnEntryHasItsSnapshot ==
  \A x \in Ses : (sto[x].entry # "no" => sto[x].snap # "no") /\ (sto[x].entry = "same" => sto[x].snap = "same")

\* NO LINK NAMES A SESSION THAT THE STORE DOES NOT HAVE, also after a kill: the ledger moves last.
NoLinkWithoutItsSession == \A l \in links : IsThere(l[2])

\* A STALLED DRAIN COUNTS NO TRY. "What is left stays in the queue as it is, with no count in `state/tried`"; what fails is "tried
\* again by the next two drains", and a drain "counts it once".
OnlyFailuresCount ==
  /\ \A e \in Names : tries[e] <= faults[e]
  /\ \A e \in Names : at[e] = "failed" => faults[e] = 3

\* NO EVENT LEAVES BEFORE THE STATE FILE OF ITS SESSION SAYS WHAT IT SAID, whether it is done or set aside. "`state/sessions/`, then ...
\* and the events last" (5.1). After it has gone nothing else tells where the session works, and which commits it can have made. A commit
\* leaves only when there is a state file of the session that its marker names: here the search finds every such session.
NoEventLeavesUnfolded ==
  \A p \in Procs : d[p].pc = "events" =>
    /\ \A e \in Leaving(p) : Kind(e) = "session" => ~IsLacking(e)
    /\ \A c \in Commits \cap (Plan(p).done \cup Plan(p).aside) : X.ev[c].marker # None => phase[X.ev[c].marker] # "no"

\* A COMMIT FAILS ONLY FOR A SESSION THAT CAN HAVE MADE IT. "A commit is not decided in a round in which a session that can have made it
\* could not be read ... The handling of the commit fails with it" (5.2). So no commit is set aside for a session that has nothing to
\* do with it. (Git can refuse what a commit needs, too. That is `GitRefuses`.)
CanHaveMade(x, c) == \E y \in {x, X.main[x]} : X.ev[c].place \in X.dirs[y] \/ X.ev[c].marker = y
NoCommitFailsForAnother ==
  [][\A p \in Procs : d[p].pc = "round" =>
       \A c \in Commits \cap (d'[p].plan.failed \cup d'[p].plan.aside) : \E x \in broken : CanHaveMade(x, c)]_vars

\* A HOOK RETURNS WITHOUT WAITING FOR A DRAIN (REQ-CAPTURE-009), whoever has the lock and whatever a drain does.
AHookNeverWaits == hook # "none" => ENABLED HookReturns

\* "a query never gives part of an answer as the whole"
AnAnswerSaysWhatItLacks ==
  \A p \in Procs : IsReader(p) /\ d[p].pc = "leave" /\ ~d[p].unread => d[p].first \cap Queue \subseteq d[p].kept

\* A DRAIN ENDS, whatever the queue holds and whatever agents write. A command that reads ends whatever comes, too. The drain of a hook
\* goes on for events that come, so it ends when they stop.
ADrainEnds ==
  /\ Runs("reader") ~> ~Runs("reader")
  /\ \A p \in {"hook", "hook2"} : []<>~Runs(p) \/ []<>(hook = "wrote")
\* The same with a number: "All of these are bounded by the queue".
ADrainIsBounded == \A p \in Procs : IsReader(p) \/ ~X.again => d[p].rounds <= MostRounds

\* WHAT A ROUND LEFT ALONE ENDS THE TURN. No other round of the turn takes it, so it would wait for the end of a turn that goes on for as
\* long as something new comes or has no room. It waits for this one round: the drain gives the lock back before the next one. (A command
\* that reads goes on, and it ends whatever comes.)
WhatIsLeftEndsTheTurn ==
  \A p \in Procs : d[p].pc = "round" /\ ~d[p].begins /\ ~IsReader(p) => (d[p].failed \cup d[p].stays \cup d[p].held) \cap Queue = {}

\* EVERY EVENT IS DECIDED BY SOME DRAIN. "a queue whose files no longer change is empty, or holds only events that are kept on
\* purpose, after a number of drains that depends on the queue alone."
\* The sessions are here as the state files and the events in the queue say together. When no state file can be written, a session that a
\* marker in the queue names counts as begun: each drain finds it again. (`TLCEval` only saves time.)
PhasesInAll ==
  TLCEval([x \in Ses |-> LET said == Phase(Folded(x, {e \in Queue : Kind(e) = "session"}))
                         IN IF said = "no" /\ budget.states = Ever /\ x \in Named THEN "start" ELSE said])
OnlyKept == \A e \in Queue : KeptOnPurpose(e, PhasesInAll)
EveryEventIsDecided == quiet ~> OnlyKept
\* The same with a number.
QuietQueueIsDecided == quiet /\ since >= Drains => OnlyKept

\* NO EVENT IS HELD UP by what another agent writes. One whose own files no longer change is decided, also while others write on
\* (rule 3). An agent whose transcript fills a round and who writes on kept its sub-session out of every round, and with that family
\* all that was due in the other worktrees waited for as long (`HeldUp`; `fresh-first` ends that). When its sub-agent writes on as
\* well, each of the two has room in turn and never both, and the commits that were due waited on (`HeldBoth`, `Late`; `until-read`).
\* A commit of that family is then decided like any other. Where it waited on and stayed the first in line, nothing was read for the
\* commits behind it (`HeldBehind`).
IsHeldUp(e) ==
  /\ e \in Names /\ at[e] = "queue" /\ ~KeptOnPurpose(e, PhasesInAll)
  /\ \A x \in X.grows : IF Kind(e) = "session" THEN x \notin FamilyOf(e) ELSE x \notin Candidates(e, PhasesInAll)
AllNames == UNION {DOMAIN Table[s].ev : s \in Scenarios \ Families}
\* (`IsHeldUp(e) ~> ~IsHeldUp(e)` says the same, and gives TLC one branch more to check for each name.)
NoEventIsHeldUp == \A e \in AllNames : []<>~IsHeldUp(e)

\* About the model and not about the product: `Fairness` is written by hand, because TLC would try all of `Next` for each ENABLED, and
\* this says that each of its conditions is the one under which the step can be taken. It is slow, so it is for a change of the steps
\* and not for the gate.
CanMove ==
  /\ \A p \in Procs : Runs(p) <=> ENABLED DrainStep(p)
  /\ \A p \in Procs : Waits(p) /\ lock = "free" <=> ENABLED (AsksForLock(p) \/ AsksOnceMore(p))
  /\ cmd = "works" <=> ENABLED CommandWorks
  /\ CanBegin <=> ENABLED SomebodyDrains
=============================================================================
