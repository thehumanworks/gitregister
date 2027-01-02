------------------------------ MODULE OnDemand ------------------------------
(* How `transcript --fetch` gets the transcript of one session from one remote: it looks, fetches, looks again and judges.

   WHAT IS MODELLED. ARCHITECTURE section 5.5, "A transcript that is not here", connection by connection, for one clone, one
   session and one remote, on a file system with locks and on one without (`Locks`). DECISIONS D49, D78 point 4, D93 points 1, 4,
   5 and 7, D94 points 1, 4 and 6, D101 point 5. REQ-SYNC-007, REQ-PRIV-002. Packets M4-5a, and M4-8 without locks. Between any two
   connections, and between the listing and the pack of one, the ref of the session there can move, go away or come back, and
   the ledger there can get an entry, somebody's record or a tombstone. `Sharing.tla` has this command beside everything else in
   two steps (Ask, TakeTranscript), and `purge/Purge.tla` has it beside a purge with all its steps (Bring, Store). In both the
   fetch is one step that knows what it brought, and just that is what Git does not say.

   THE TEXT THAT IS PROPOSED for D93 point 5, which had no form when this was written, is Form = "id" with After = "both":
   1. Look: one answer of the remote for two names, its ledger's first and then that of the session (ReadLedger, ReadRef). A
      ledger that has moved is fetched and merged as `fetch` does it (TakeLedger).
   2. In the hold of the lock a merge that another command of this clone left cut is ended first (EndsMerge). Without a ref
      there, or with a tombstone here, the command ends (Hold). When the store has all of the commit by itself nothing is
      fetched, and step 5 follows: nobody was asked for anything after the look.
   3. The fetch names the commit of the look by its ID, not the ref (List, Pack). What only the code repository has is copied;
      where that has only a part, the fetch is made once more with it out of sight (Fill).
   4. A second look for both names, in the same hold. When the session's ref does not have the commit any more, what came is
      taken out and the next try begins, five in all. When the ledger moved, it is taken in, in this hold.
   5. The commit is judged by the ledger that is here now, and gets its ref, or what came is taken out (Judge).
   The other values of Form and After are what else was weighed. OTHER TEXTS below says what each of them does not keep.

   WITHOUT LOCKS (Locks = FALSE; the text that is proposed for 5.5, which packet M4-8 waits for) the looks and the fetch are the
   same, and nobody is kept out: another command of this clone can come between any two steps. Five things are different.
   - Before it asks the store whether it has the commit, the command looks for a lock file of Git under `refs/register/`, also
     when it will fetch nothing, and ends with status 2 when there is one (Hold). Such a file is that of a `repair
     --nothing-running` at work (word). Its `git gc` can be taking away what the store still has, it can end before it is
     through, and then the lock file goes all the same (5.1, step 5). Git would write the ref, because it asks only whether the
     commit is there, and not what the commit needs (bare).
   - What a look saw is merged whenever the ledger here lacks something of it, whoever moved the store's copy of that ledger
     (IsNews). Another command can have moved it a moment before, and be at work still.
   - The ref is written by a transaction that names the ledger with the value by which the commit was judged (Judge, Keep).
     That is what keeps a purge away: its tombstone moves the ledger. When Git refuses, the command reads the ledger again. With
     a tombstone the session "was purged meanwhile". Without one a drain, a `link` or a `fetch` moved it, and that is one more
     try, which counts.
   - The command removes no object (D94, point 1). At its end it asks the store once whether there is something that no ref
     leads to, if it brought something that it did not keep or if its ref left another state, and says so (stays).
   - A purge that runs whole between the question and the fetch has `here` in its file whatever the store answered (open). So
     `repair --nothing-running` takes away what comes after it. That is the note for which D93, point 4, asked.
   The first step of the hold, that it ends a merge which was cut (EndsMerge), is not needed there: the second point does its work.
   It stays, so that there is one order for both.

   WHAT GIT DOES here was tried with 2.56.1 and 2.34.8 over `file://`, with protocol 0 and 2 (the report has the trials):
   - A fetch by ID asks nobody when the store and the code repository have the commit whole, or when the code repository has a
     part and calls that all (a shallow clone); see InSight. Otherwise it brings that commit or fails: with protocol 0 as soon
     as no ref of the remote has it, with protocol 2 only when the remote has thrown the objects away. Until then protocol 2
     gives a commit that no ref has any more. A commit that the store has, and no ref leads to, and of which something is gone
     (bare), it asks for like any other, and all of it comes.
   - A fetch by name brings what the listing of its own connection had, but from a server with `uploadpack.allowRefInWant` what
     the ref has at the pack. With `-v -v` Git prints `want <ID> (<ref>)`, always with the ID of the listing, and nothing at all
     when what the listing had is here already, whether or not the ref has moved.
   - A fetch that fails can leave objects behind.
   Only `file://` was tried: no other transport, and no forge. Taken for granted, as in `Sharing.tla`: a server reads its refs
   one after another by their names, so that of the ledger before that of a session.

   WHAT IS LEFT OUT.
   - Other remotes. They are asked one after another, each as here.
   - Without locks: a wrong word, that is, a `repair --nothing-running` that is typed, or that has not made its lock file yet,
     while the command is at work (D94, "Not closed"; `store/Store.tla` has who may come when). What `repair` does before and
     after it takes objects away: Store.tla too, where a tree that this command brought and refused is a world of its own. A
     lock file that a killed Git left: for this command it is one of a `repair` that never ends. That a live writer has such
     a file for a moment: the command looks twice, as a writer does. A clone that has never heard of the session has no file
     of a purge (5.6; M7-5 item 111), but there `transcript` finds no session to fetch.
     Taken for granted: no other `git gc` of gitregister drops an object there (5.1, "Packing"; packet M2-9 builds it, and
     until then a drain's drops what is two weeks old, also what this command has just found whole under no ref).
   - What can be wrong with a tree: Foreign stands for all that section 7.2 refuses. "bad" shares nothing with an honest state,
     and "child" has one as its parent, which no conforming client writes (FORMATS 4).
   - A scrub. For this command it is a purge of one snapshot: a tombstone in the ledger and another commit at the ref. That the
     removal always runs for such a session (D77) is not here.
   - What happens inside a merge, a purge and a removal. Each is one step here, and of what a kill leaves in them only the merge
     that has moved the copy of the remote's ledger and not the ledger of this clone (cut). Without locks a purge and a merge of
     another command have two steps, because this command can come between them. The other models have the rest. A removal that
     cannot take everything out is said by the command.
   - A second `transcript --fetch` of the same session in this clone. It can have kept a newer state of the remote since the
     look. When the older one is whole here too, it takes the ref back, and the next `--fetch` brings the newer one again.
   - The looks that the receiving half makes by itself when another command of this clone was faster.
   - Time. The lock is held as long as a download lasts, and a command that waits for it gives up after a while.
   - A pack can have more than the commit needs (the fault "extra"). D93 point 7 accepts that, so NothingStaysWithoutARef leaves
     it out (loose).
   It is a model of the design: that the code takes these steps and no others, the property tests have to show (README.md).

   WHAT BEFORE MEANS in the promises about a purge. The remote is as it was at the last connection in which the command asked
   for the session (last): a tombstone counts from the moment in which the remote reads its ledger's ref for that look, a ref
   that is gone from the moment in which it reads that ref, a little later. A purge that lands after that is one after the
   command, in every text: the next `fetch` or `sync` brings its tombstone, and step 4 of 5.5 takes the transcript away.

   THE CONSTANTS are small, and every change in the table below is found with them.
   - Two honest states and two foreign ones. A third honest one would do what the foreign ones do: be there for a while and go.
   - Tries: 5 is the product's. 2 is enough for every change below, so the fast configuration has 2.
   - A kill leaves what the state before it has, and what a kill could break is asked in every state. So only the full
     configuration has it, and of those without locks none: nobody does anything after it here.
   - Starts: the four of the audit (nothing; the older state under the clone's own ref, or under that of the remote; the older
     state in the code repository), the newer state in the code repository, whole or in part, and in the store under no ref.
     Without locks also a foreign state in the store under no ref, which an earlier run brought and refused.
   - Without locks others move the ledger here, or the copy, once each time that it makes a difference. One `repair
     --nothing-running` is at work from the beginning, or none.
   - Two things no configuration without locks has: records of other sessions at the remote (`other`), and the newer state whole
     in the code repository. Everything holds with them too: in the worlds of the fast one with such records (2,523,042
     states), and in those of the full one with that start alone (3,275,297). They are left out for their time, because no
     change in the tables needs them.
   - Events can happen without end. The ledger of the remote has no number for that: it matters only whether it moved since this
     clone accepted it and since the last look (fresh), and a ledger never goes back to what it was.

   WHAT NEEDS FAIRNESS. Only ItEnds, and only that a command that runs goes on, whatever others do and however often.

   THE CONFIGURATIONS, with distinct states, depth and seconds (2 workers; the busy cloud machine of the round without locks,
   which takes about three times as long as the Mac of the round before).
                                  gate  what for                                                       states  deep   time
     OnDemand.cfg                 fast  with locks: all but the kill, two tries, four starts        1,270,505    27    43s
     OnDemand.ends.cfg            fast  with locks: ItEnds, five tries, two starts                    291,522    72    29s
     OnDemand.full.cfg            full  with locks: everything, five tries, all starts             11,809,351    72   341s
     OnDemand.lockless.cfg        fast  without: protocol 2, two tries, four starts                 1,119,824    32    58s
     OnDemand.lockless.ends.cfg   fast  without: ItEnds, protocol 2, five tries, one start            270,221    54    31s
     OnDemand.lockless.full.cfg   full  without: both protocols, faults, two tries, seven starts   22,043,842    31   977s

   AGAINST THE AUDIT. With the steps of the code as it was in the second audit of M4-5a, and the remote of that audit (four
   commits, another one at each of three connections in turn, 64 orders, four starts), this model leaves objects in the same 15
   of 256 runs: 4 with the clone's own ref, 4 without a state, 7 with the older state in the code repository.

   OTHER TEXTS. What fails with each, with two tries, no other command of this clone beside it and no kill, and how many states
   the trace has. The worlds: every line of Git comes and is true (plain); a line can be lost, as when the remote's program
   writes more than is kept of standard error (lost); a server with ref-in-want (want); a program of the remote writes a line of
   its own (false); a look or a fetch fails, and the fetch leaves objects (fails). For a fetch by ID the middle three do not
   matter.
     words, "ref without a line", no line is nothing
       NothingPurgedIsKept        plain 10, lost 10, want 10, false 10, fails 10
       NothingStaysWithoutARef    lost 12, want 10, false 10
       WhatIsKeptWasStillThere    false 10
       ItSaysWhatIs               false 15
       AnHonestTranscriptComes    false 15
     words, "ref without a line", no line is unsure
       NothingPurgedIsKept        plain 10, lost 10, want 10, false 10, fails 10
       NothingStaysWithoutARef    want 10, false 10
       WhatIsKeptWasStillThere    false 10
       ItSaysWhatIs               false 15
       AnHonestTranscriptComes    false 15
     words, "both", no line is unsure
       NothingStaysWithoutARef    want 14, false 14
       ItSaysWhatIs               false 15
       AnHonestTranscriptComes    false 15
     words, "both", no line is nothing
       NothingStaysWithoutARef    lost 14, want 14, false 14
       ItSaysWhatIs               false 15
       AnHonestTranscriptComes    false 15
     id, "nothing"
       NothingPurgedIsKept        plain 10, fails 10
       WhatIsKeptWasStillThere    plain 10, fails 10
     id, "ref"
       NothingPurgedIsKept        plain 10, fails 10
     id, "ledger"
       WhatIsKeptWasStillThere    plain 12, fails 12
     id, "both, anew"
       AnHonestTranscriptComes    plain 19, fails 19
     id, "both"  (proposed)
       nothing fails

   THAT IT BITES. Each line is one change of the proposed text, made as the product could be wrong, checked and taken back: the
   property that failed, and the states in its trace.
     nobody asks the remote after the fetch                                      WhatIsKeptWasStillThere     10
     only the ledger of the remote is asked for after the fetch                  WhatIsKeptWasStillThere     12
     only the ref of the session is asked for after the fetch                    NothingPurgedIsKept         10
     a ledger that moved during the fetch means another try                      AnHonestTranscriptComes     19
     the fetch names the ref, and a Git that prints no line brought nothing      NothingStaysWithoutARef     14
     one try more than is allowed                                                TypeOK                      8
     what was fetched is judged without asking whether a tombstone took it away  RefsLeadToWhatIsThere       12
     a tree is kept without the checks of 7.2                                    OnlyWhatWasJudgedIsKept     12
     what came stays when a try ends without keeping it                          NothingStaysWithoutARef     8
     the state that a kept ref led to before stays                               NothingStaysWithoutARef     12
     a fetch that failed is taken for one that brought nothing                   NothingStaysWithoutARef     8
     the ledger of the second look is not taken                                  NothingPurgedIsKept         12
     a merge that was cut since the look is not ended in the hold of the lock    NothingPurgedIsKept         13
     the hold of the lock does not ask for the tombstone                         WhatIsPurgedHereStaysAway   7
     a ref that is gone at the second look is called a purge                     ItSaysWhatIs                10
     a transcript without an entry is refused at the first look                  NoHonestTranscriptIsRefused 8
     a try that found the ref elsewhere is not counted                           ItEnds                      17 and back to 4

   THE SAME WITHOUT LOCKS, each on a changed copy, in the worlds of OnDemand.lockless.cfg (that of ItEnds in those of
   OnDemand.lockless.ends.cfg).
     what the look saw is no news when the store's copy of that ledger has it    NothingPurgedIsKept         15
     the transaction does not name the ledger, or names it as read once more     APurgeMeanwhileIsSaid       8; and alone
                                                                                 WhatIsPurgedHereIsNoted     9
     nobody looks for a lock file of Git                                         RefsLeadToWhatIsThere       9
     the command looks for one only when it is about to fetch                    RefsLeadToWhatIsThere       9
     nobody asks for the tombstone before the fetch                              WhatIsPurgedHereIsNoted     8
     a purge takes `here` out itself when the store has nothing                  WhatIsPurgedHereIsNoted     9
     a tombstone that comes writes no file when the clone has no ref of it       WhatIsPurgedHereIsNoted     3
     when Git refuses the transaction, that is one more try, whatever moved      APurgeMeanwhileIsSaid       15
     when Git refuses the transaction, that is a purge, whatever moved           ItSaysWhatIs                8
     the command does not say what stays                                         WhatStaysIsSaid             5
     it goes by what it did, and does not ask the store                          WhatStaysIsSaid             5
     it forgets what a merge or an earlier try left                              WhatStaysIsSaid             5
     after such a refusal it judges again, and that is not counted               ItEnds                      16 and back to 12
     the hold does not end a merge that was cut                                  nothing
   And of the changes in the table before:
     nobody asks the remote after the fetch                                      WhatIsKeptWasStillThere     11
     only the ref of the session is asked for after the fetch                    NothingPurgedIsKept         12
     the ledger of the second look is not taken                                  NothingPurgedIsKept         14
     a tree is kept without the checks of 7.2                                    OnlyWhatWasJudgedIsKept     7
     a transcript without an entry is refused at the first look                  NoHonestTranscriptIsRefused 8
     one try more than is allowed                                                TypeOK                      16
     a ledger that moved during the fetch means another try                      nothing: what a try brought is still there at
                                                                                 the next, which so needs no fetch *)
EXTENDS Naturals

CONSTANTS
  Locks,      \* whether the file system has locks (packet M4-8 for FALSE)
  Form,       \* how the fetch names what it wants: "id" or "words"
  After,      \* what the remote is asked after a fetch: "both" names; "both, anew" (a ledger that moved is another try too); the
              \* "ledger" alone; the "ref" of the session alone; "ref without a line", only where Git printed none; "nothing"
  Protocols,  \* the versions of Git's protocol that the remote may speak: 0 (1 is the same here) and 2
  InWant,     \* whether the remote has the feature `ref-in-want`
  NoLine,     \* for "words", what the command makes of a fetch that printed no line: "unsure" or "nothing came"
  Tries,      \* how often one remote is tried
  Starts,     \* what the clone can have at the start
  Events,     \* what others can do meanwhile
  Faults      \* what can go wrong

VARIABLES
  ref, knows, tomb,  \* the remote: the ref of the session; the states with an entry in its ledger; whether a tombstone is there
  proto,             \* the version of the protocol that it speaks
  fresh,             \* whether its ledger moved since the one that this clone accepted (acc), and since the last look (seen)
  store, code,       \* the states whose objects the store has; those that the code repository has whole, and those in part
  own, kept,         \* the store's refs of the session: the clone's own, and the one of this remote
  led, cut,          \* the ledger of this clone, as `knows` and `tomb` of the remote's; and the store's copy of the remote's
                     \* ledger, when another command of this clone was killed in its merge and `led` lacks something of it
  pc, tries, held,   \* the command: its next step, its tries so far, whether it holds the lock
  seen,              \* its last look: what the ledger had, whether that is news here (moved), the ref, and whether both are as in
                     \* the look before (same)
  listed, line,      \* its fetch: what the listing of the connection had, and the commit of the line that Git printed
  alone,             \* whether the code repository is out of sight of that fetch
  came,              \* what it knows of what came in this try: "nothing", "this" (the commit of the look), "more" (or unsure)
  said,              \* what it said at the end
  loose, last,       \* for the promises only: what may lie in the store under no ref; the remote at the last connection for the
  calm, astray,      \* session; whether nothing disturbed the command; whether a transcript came to the remote without its entry
  open,              \* without locks only, from here on: what is left to do of a purge here: "no", nothing, or no purge was; the
                     \* "refs", which go next; the "objects", and as long as it is one of these the file of the purge has `here`
  word, bare,        \* whether a `repair --nothing-running` that came before the command is at work under its lock file; the
                     \* states of which its `git gc` has taken something, and not the commit
  based,             \* whether the ledger here, and the ref of this remote, are still as the command read them to judge
  stays              \* whether the command knows of something that it brought and did not keep; at the end, whether it says so

far     == <<ref, knows, tomb, proto, astray>>
here    == <<store, code, own, kept, led, loose>>
fetch   == <<listed, line, alone, came>>
command == <<pc, tries, held, seen, fetch, said>>
lockless == <<open, word, bare, based, stays>>
vars    == <<far, fresh, here, cut, command, last, calm, lockless>>
others  == <<far, cut>>   \* what no step of the command changes, but for EndsMerge

-----------------------------------------------------------------------------
None    == "none"
Honest  == {"old", "new"}
Foreign == {"bad", "child"}
Commits == Honest \cup Foreign

Newest(K) == IF "new" \in K THEN "new" ELSE "old"
NoLedger  == [knows |-> {}, tomb |-> FALSE]

\* A commit of a session has no parents (FORMATS 4). What a foreign program puts there can: the parent of "child" is "new".
All(c)   == IF c = None THEN {} ELSE IF c = "child" THEN {"child", "new"} ELSE {c}
Whole(c) == All(c) \subseteq store
Reached  == All(own) \cup All(kept)

\* Where Git finds a commit without asking the remote.
InSight == store \cup IF alone THEN {} ELSE code.whole \cup code.part

Begin == [nothing     |-> [store |-> {},      whole |-> {},      part |-> {},      own |-> None,  kept |-> None],
          kept        |-> [store |-> {"old"}, whole |-> {},      part |-> {},      own |-> None,  kept |-> "old"],
          own         |-> [store |-> {"old"}, whole |-> {},      part |-> {},      own |-> "old", kept |-> None],
          code        |-> [store |-> {},      whole |-> {"old"}, part |-> {},      own |-> None,  kept |-> None],
          codeHasNew  |-> [store |-> {},      whole |-> {"new"}, part |-> {},      own |-> None,  kept |-> None],
          codeHasPart |-> [store |-> {},      whole |-> {},      part |-> {"new"}, own |-> None,  kept |-> None],
          loose       |-> [store |-> {"new"}, whole |-> {},      part |-> {},      own |-> None,  kept |-> None],
          refused     |-> [store |-> {"bad"}, whole |-> {},      part |-> {},      own |-> None,  kept |-> None]]

Init ==
  /\ \E s \in Starts :
       /\ store = Begin[s].store /\ own = Begin[s].own /\ kept = Begin[s].kept
       /\ code = [whole |-> Begin[s].whole, part |-> Begin[s].part]
       /\ loose = store \ Reached
  /\ proto \in Protocols
  /\ knows \in {{"old"}, {"old", "new"}} /\ tomb \in BOOLEAN
  /\ ref \in {None} \cup Foreign \cup knows
  /\ word \in {FALSE} \cup (IF Locks \/ "repair" \notin Events THEN {} ELSE {TRUE}) /\ calm = ~word
  /\ led \in {[knows |-> {"old"}, tomb |-> FALSE], [knows |-> knows, tomb |-> FALSE]}
            \cup (IF word /\ Reached = {} THEN {[knows |-> {"old"}, tomb |-> TRUE]} ELSE {}) /\ cut = NoLedger
  /\ fresh \in [acc : BOOLEAN, seen : {TRUE}] /\ (led.knows # knows \/ tomb => fresh.acc)
  /\ pc = "look" /\ tries = 0 /\ held = FALSE
  /\ seen = [knows |-> {}, tomb |-> FALSE, moved |-> FALSE, ref |-> None, same |-> FALSE]
  /\ listed = None /\ line = None /\ alone = FALSE /\ came = "nothing" /\ said = "nothing"
  /\ last = [tomb |-> FALSE, has |-> FALSE, astray |-> FALSE] /\ astray = FALSE
  /\ open = (IF led.tomb THEN "objects" ELSE "no") /\ bare = {} /\ based = FALSE /\ stays = FALSE

-----------------------------------------------------------------------------
Ended == pc \in {"end", "dead"}

To(next) == pc' = next /\ UNCHANGED <<tries, held, seen, said>>

-----------------------------------------------------------------------------
(* The end of a try. When something was fetched the lock is still held from before the fetch. *)

\* "one that fails gets no ref, its objects are removed from the store before the command ends, as purge removes objects": the
\* removal takes out whatever no ref leads to. It runs when the command knows, or cannot rule out, that there is something of
\* this try. Without locks "the command itself removes no object" (D94, points 1 and 6). It remembers that there can be
\* something, and at its end it asks the store once, as a purge does, and says so when there is something that no ref leads to.
Judges == pc \in {"judge", "keep"}
SomethingStays(keeps) ==
  \/ came = "more"
  \/ ~keeps /\ (came = "this" \/ Judges)
  \/ keeps /\ kept \notin {None, seen.ref}

EndsTry(keeps) ==
  LET left == SomethingStays(keeps) IN
  /\ kept' = IF keeps THEN seen.ref ELSE kept
  /\ store' = IF left /\ Locks THEN All(own) \cup All(kept') ELSE store
  /\ loose' = IF left /\ Locks THEN {} ELSE IF Judges THEN loose \ All(seen.ref) ELSE loose
  /\ stays' = (~Locks /\ (left \/ stays) /\ (pc' = "end" => store # All(own) \cup All(kept')))
  /\ based' = FALSE /\ UNCHANGED <<open, word, bare>>
  /\ held' = FALSE /\ listed' = None /\ line' = None /\ alone' = FALSE /\ came' = "nothing"
  /\ UNCHANGED <<own, code, led, tries, seen>>

Ends(what, keeps) == pc' = "end" /\ said' = what /\ EndsTry(keeps)
Says(what)        == Ends(what, FALSE)
TriesAgain        == IF tries = Tries THEN Says("moving") ELSE pc' = "look" /\ EndsTry(FALSE) /\ UNCHANGED said

-----------------------------------------------------------------------------
(* The look, "one `ls-remote` for the two names", the ledger's read first. In the hold of the lock it is the second one. *)

ReadLedger ==
  /\ pc = "look" /\ pc' = "look at ref" /\ (held \/ cut = NoLedger \/ ~Locks)
  /\ tries' = IF held THEN tries ELSE tries + 1
  /\ seen' = [seen EXCEPT !.knows = knows, !.tomb = tomb, !.moved = fresh.acc, !.same = ~fresh.seen]
  /\ fresh' = [fresh EXCEPT !.seen = FALSE]
  /\ UNCHANGED <<others, here, held, fetch, said, last, calm, lockless>>

ReadRef ==
  /\ pc = "look at ref"
  /\ last' = [tomb |-> seen.tomb, has |-> ~held \/ ref = seen.ref, astray |-> astray]
  /\ IF held /\ After # "ledger" /\ (ref # seen.ref \/ (After = "both, anew" /\ ~seen.same)) THEN TriesAgain
     ELSE /\ pc' = "ledger" /\ seen' = IF held THEN seen ELSE [seen EXCEPT !.ref = ref, !.same = @ /\ ref = seen.ref]
          /\ UNCHANGED <<here, tries, held, fetch, said, lockless>>
  /\ UNCHANGED <<others, fresh, calm>>

\* "when the ledger moved since it was accepted last, steps 2 to 4 come first". A tombstone takes everything out of the store
\* that no ref leads to, also one that is for another session (sweeps), and so also what this command has just fetched. Without
\* locks no object goes: the refs do, and the file of the purge keeps `here`.
Takes(l, sweeps) ==
  /\ led' = [knows |-> led.knows \cup l.knows, tomb |-> led.tomb \/ l.tomb]
  /\ IF led'.tomb THEN own' = None /\ kept' = None ELSE UNCHANGED <<own, kept>>
  /\ LET goes == Locks /\ (led'.tomb \/ sweeps) IN
     /\ store' = IF goes THEN All(own') \cup All(kept') ELSE store
     /\ loose' = IF goes THEN {} ELSE IF led.tomb THEN loose \cup Reached ELSE loose
  /\ UNCHANGED code
  /\ LET buries == ~Locks /\ led'.tomb /\ ~led.tomb IN
     open' = (IF buries THEN "objects" ELSE open) /\ stays' = (stays \/ buries)
  /\ UNCHANGED <<word, bare, based>>

\* What the look saw counts as taken when this clone has accepted it, with locks. Without them another command of this clone can
\* have moved the copy a moment ago, or was killed after that, and `led` does not have it yet. So what the look saw is merged
\* whenever `led` lacks something of it, whoever moved the copy.
Lacks(l) == ~(l.knows \subseteq led.knows /\ (l.tomb => led.tomb))
IsNews   == seen.moved \/ (~Locks /\ Lacks(seen))

TakeLedger ==
  /\ pc = "ledger"
  /\ IF ~IsNews THEN To(IF held THEN "judge" ELSE "hold") /\ UNCHANGED <<here, fetch, fresh, calm, lockless>>
     ELSE IF word THEN Says("locked") /\ UNCHANGED <<fresh, calm>>
     ELSE \E sweeps \in {FALSE} \cup (IF Locks /\ "other" \in Events THEN {TRUE} ELSE {}) :
            /\ To(IF held THEN "judge" ELSE "hold") /\ Takes(seen, sweeps) /\ UNCHANGED fetch
            /\ fresh' = [fresh EXCEPT !.acc = fresh.seen /\ (Locks \/ fresh.acc)]
            /\ calm' = (calm /\ ~(sweeps /\ held /\ tries = Tries))
  /\ UNCHANGED <<others, last>>

-----------------------------------------------------------------------------
(* The hold of the lock. *)

\* A merge that was cut is ended from the store alone, "each time that a run starts or starts again (another program of this
\* clone can have been killed in its merge since [...])", and at the start of the hold too: the copy can have the tombstone that
\* the second look finds, which is no news then. Without locks the one before the look is left out here, and the other command
\* can also be at work still: `MergeEnds` then ends it.
EndsMerge ==
  /\ cut # NoLedger /\ ~held /\ pc \in (IF Locks THEN {"look", "hold"} ELSE {"hold"}) /\ held' = (pc = "hold")
  /\ Takes(cut, FALSE) /\ cut' = NoLedger
  /\ UNCHANGED <<far, fresh, pc, tries, seen, fetch, said, last, calm>>

\* It "asks the ledger for the purge tombstone again in the hold of the lock", "before anything of it is written there". What
\* the store has whole by itself is not fetched. Without locks it then looks for a lock file of Git, before it asks the store:
\* what the store has whole can be what the `git gc` of `repair --nothing-running` is taking away.
Hold ==
  /\ pc = "hold" /\ (cut = NoLedger \/ (held /\ ~Locks))
  /\ IF seen.ref = None THEN Says("no such ref")
     ELSE IF led.tomb THEN Says("purged")
     ELSE IF word THEN Says("locked")
     ELSE /\ pc' = IF Form = "id" /\ Whole(seen.ref) THEN "judge" ELSE "list"
          /\ held' = TRUE /\ UNCHANGED <<here, tries, seen, fetch, said, lockless>>
  /\ UNCHANGED <<others, fresh, last, calm>>

Connects == last' = [tomb |-> tomb, has |-> ref = seen.ref, astray |-> astray]

\* The fetch ended with an error. What it left in the store nobody says.
Fails(left) ==
  /\ To("failed") /\ came' = "more" /\ store' = store \cup left
  /\ UNCHANGED <<code, own, kept, led, loose, listed, line, alone>>

\* The fetch, until the remote has answered what there is. Git asks nobody for an ID that it finds here.
List ==
  /\ pc = "list"
  /\ IF Form = "id"
     THEN IF All(seen.ref) \subseteq InSight THEN To("fill") /\ UNCHANGED <<here, fetch, last>>
          ELSE /\ Connects
               /\ IF proto = 0 /\ ref # seen.ref THEN Fails({}) ELSE To("pack") /\ UNCHANGED <<here, fetch>>
     ELSE /\ Connects
          /\ IF ref = None THEN Fails({})
             ELSE IF All(ref) \subseteq InSight
             THEN /\ To("fill") /\ came' = IF NoLine = "unsure" THEN "more" ELSE came
                  /\ UNCHANGED <<here, listed, line, alone>>
             ELSE To("pack") /\ listed' = ref /\ UNCHANGED <<here, line, alone, came>>
  /\ UNCHANGED <<others, fresh, calm, lockless>>

\* What the command makes of the line: that this commit came, or another one, or that it does not know.
Heard(l) ==
  /\ line' = l
  /\ came' = IF l = seen.ref THEN IF came = "more" THEN "more" ELSE "this"
             ELSE IF l = None /\ NoLine # "unsure" THEN came ELSE "more"

\* The fetch, from the remote's answer to the end. A commit that no ref of the remote has any more can be gone there by now.
Pack ==
  /\ pc = "pack"
  /\ LET what == IF Form = "id" THEN seen.ref ELSE IF InWant /\ proto = 2 THEN ref ELSE listed IN
     \/ /\ what # None
        /\ \E extra \in {{}} \cup (IF "extra" \in Faults THEN {{"bad"}} ELSE {}) :
             store' = store \cup All(what) \cup extra /\ loose' = loose \cup (extra \ (store \cup All(what)))
        /\ IF Form = "id" THEN Heard(seen.ref)
           ELSE \E l \in {listed} \cup (IF "lost" \in Faults THEN {None} ELSE {})
                                  \cup (IF "false" \in Faults THEN Commits ELSE {}) : Heard(l)
        /\ To("fill") /\ UNCHANGED <<code, own, kept, led, listed, alone, calm>>
     \/ /\ what = None \/ what # ref \/ "fails" \in Faults
        /\ \E left \in {{}} \cup (IF "leaves" \in Faults THEN {All(seen.ref), {"bad"}} ELSE {}) : Fails(left)
        /\ calm' = FALSE
  /\ bare' = bare \ store' /\ UNCHANGED <<others, fresh, last, open, word, based, stays>>

\* What comes after a fetch that left the store with all of the commit.
Then ==
  To(CASE After \in {"both", "both, anew", "ledger"} -> "look"
       [] After = "ref"                              -> "after"
       [] After = "ref without a line"               -> IF line = seen.ref THEN "judge" ELSE "after"
       [] After = "nothing"                          -> "judge")

\* The store must have all of the commit by itself. What only the code repository has "is packed from the code repository's
\* objects into the store by gitregister"; where that has only a part, "the fetch is made once more with the code repository's
\* objects out of sight".
Fill ==
  /\ pc = "fill"
  /\ IF Form = "words" /\ line \notin {None, seen.ref} THEN TriesAgain
     ELSE IF Whole(seen.ref) THEN Then /\ UNCHANGED <<here, fetch, lockless>>
     ELSE IF All(seen.ref) \subseteq store \cup code.whole
     THEN /\ Then /\ store' = store \cup All(seen.ref) /\ bare' = bare \ store'
          /\ came' = IF came = "more" THEN "more" ELSE "this"
          /\ UNCHANGED <<code, own, kept, led, loose, listed, line, alone, open, word, based, stays>>
     ELSE IF alone THEN Fails({}) /\ UNCHANGED lockless
     ELSE To("list") /\ alone' = TRUE /\ line' = None /\ UNCHANGED <<here, listed, came, lockless>>
  /\ UNCHANGED <<others, fresh, last, calm>>

\* One more question for the session's ref alone: after a fetch that worked, where After says so. And after one that failed: of
\* the second look for both names only this part is used then, so the ledger's is left out here.
LookAtRef ==
  /\ pc \in {"after", "failed"} /\ Connects
  /\ IF ref # seen.ref THEN TriesAgain
     ELSE IF pc = "failed" THEN Says("not fetched")
     ELSE To("judge") /\ UNCHANGED <<here, fetch, lockless>>
  /\ UNCHANGED <<others, fresh, calm>>

\* The checks of 7.2, by the ledger that is here now. What another session's tombstone took out of the store is fetched again.
\* "a snapshot without an entry is refused only when a second look finds the remote's ledger unmoved". With locks the ref is
\* written before anybody else of this clone can do a thing, so that is one step.
Good == IF seen.ref = Newest(led.knows) THEN "shown" ELSE "older"
Judge ==
  /\ pc = "judge"
  /\ IF led.tomb THEN Says("purged")
     ELSE IF ~Whole(seen.ref) THEN TriesAgain
     ELSE IF seen.ref \in Foreign THEN Says("refused")
     ELSE IF seen.ref \notin led.knows THEN IF seen.same THEN Says("refused") ELSE TriesAgain
     ELSE IF Locks THEN Ends(Good, TRUE)
     ELSE To("keep") /\ based' = TRUE /\ UNCHANGED <<here, fetch, open, word, bare, stays>>
  /\ UNCHANGED <<others, fresh, last, calm>>

\* Without locks the transaction carries the promise about a purge. It names the ledger with the value by which the command
\* judged, "at least as a check" (D89, point 4), and the ref of this remote with the value that it had then. When Git refuses
\* it, the command reads the ledger again: with a tombstone the session "was purged meanwhile", and otherwise the ledger moved
\* for another reason, and that is one more try. Git writes no name into a ref when the commit is not there, and it does not
\* look at what the commit needs. When the ref has that commit already there is no transaction, and nothing is asked: a
\* `transcript` without `--fetch` that read the ledger when this command judged shows the same.
Keep ==
  /\ pc = "keep"
  /\ IF kept = seen.ref THEN Ends(Good, TRUE)
     ELSE IF word \/ seen.ref \notin store \cup bare THEN Says("locked")
     ELSE IF based THEN Ends(Good, TRUE)
     ELSE IF led.tomb THEN Says("purged")
     ELSE TriesAgain
  /\ UNCHANGED <<others, fresh, last, calm>>

\* A look or the fetch of the ledger that gets no answer, and a ledger that is not accepted.
NoAnswer ==
  /\ "fails" \in Faults /\ pc \in {"look", "look at ref", "ledger", "after", "failed"} /\ (pc = "ledger" => seen.moved)
  /\ Says("no answer") /\ calm' = FALSE
  /\ UNCHANGED <<others, fresh, last>>

\* The ledger that the look saw does not come: the remote has another history by now, or none.
LedgerIsGone ==
  /\ "fails" \in Faults /\ pc = "ledger" /\ seen.moved
  /\ TriesAgain /\ calm' = FALSE
  /\ UNCHANGED <<others, fresh, last>>

Command ==
  \/ ReadLedger \/ ReadRef \/ TakeLedger \/ EndsMerge \/ Hold \/ List \/ Pack \/ Fill \/ LookAtRef \/ Judge \/ Keep
  \/ NoAnswer \/ LedgerIsGone

-----------------------------------------------------------------------------
(* What others do meanwhile. *)

\* What others do at the remote matters only before a step that asks it, so it happens only there. Without locks other commands
\* of this clone ask it at any time.
AsksNext == pc \in {"look", "look at ref", "list", "pack", "after", "failed"} \/ (~Locks /\ ~Ended)
There(name) == name \in Events /\ AsksNext /\ UNCHANGED <<proto, here, cut, command, last, lockless>>
Moves == fresh' = [acc |-> TRUE, seen |-> TRUE]

\* Another clone's sync, a purge that deletes the ref (with its tombstone there or, when it could not be signed, without), a
\* clone that puts a deleted ref back, a foreign program.
RefMoves ==
  /\ There("ref") /\ \E c \in {None} \cup Foreign \cup knows : c # ref /\ ref' = c
  /\ calm' = (calm /\ tries = 0) /\ UNCHANGED <<knows, tomb, fresh, astray>>

EntryComes ==
  /\ There("entry") /\ "new" \notin knows /\ knows' = knows \cup {"new"} /\ Moves
  /\ UNCHANGED <<ref, tomb, calm, astray>>
OtherRecord == There("other") /\ Moves /\ fresh' # fresh /\ UNCHANGED <<ref, knows, tomb, calm, astray>>
Tombstone   == There("purge") /\ ~tomb /\ tomb' = TRUE /\ Moves /\ UNCHANGED <<ref, knows, calm, astray>>

\* Somebody puts a transcript there without its entry.
StrayComes ==
  /\ There("stray") /\ \E c \in Honest \ knows : c # ref /\ ref' = c
  /\ calm' = FALSE /\ astray' = TRUE /\ UNCHANGED <<knows, tomb, fresh>>

\* Other commands of this clone, while this one does not hold the lock. One that takes the ledger of the remote in can be
\* killed: "The copy of the remote's ledger moves first, in a transaction of its own [...], and the local ledger after it".
Beside == Locks /\ "beside" \in Events /\ ~held /\ ~Ended /\ calm' = FALSE /\ UNCHANGED <<far, command, last>>
PurgeHere   == Beside /\ ~led.tomb /\ Takes([NoLedger EXCEPT !.tomb = TRUE], TRUE) /\ UNCHANGED <<fresh, cut>>
RemovalHere == Beside /\ store # Reached /\ Takes(NoLedger, TRUE) /\ UNCHANGED <<fresh, cut>>
Accepts     == Beside /\ fresh.acc /\ fresh' = [fresh EXCEPT !.acc = FALSE]
FetchHere   == Accepts /\ Takes([knows |-> knows, tomb |-> tomb], FALSE) /\ cut' = NoLedger
CutHere ==
  /\ Accepts /\ ~(knows \subseteq led.knows /\ (tomb => led.tomb))
  /\ cut' = [knows |-> knows, tomb |-> tomb] /\ UNCHANGED <<here, lockless>>

-----------------------------------------------------------------------------
(* The same without locks. Nobody is kept out: each of these steps can come between any two of the command. *)

Meanwhile == ~Locks /\ "beside" \in Events /\ ~Ended /\ calm' = FALSE /\ UNCHANGED <<far, command, last, code, stays>>

\* Every transaction names the ledger, so none is done while the lock file of `repair --nothing-running` is there.
Writes == Meanwhile /\ ~word /\ UNCHANGED <<store, word, bare>>

\* A purge that a person types here: "the file with `here`, the tombstone" (Buries), and then the refs, which it reads after
\* that (RefsGo). The objects stay, and its file answers for them. It can be killed between the two.
Buries ==
  /\ Writes /\ ~led.tomb /\ led' = [led EXCEPT !.tomb = TRUE] /\ open' = "refs" /\ based' = FALSE
  /\ UNCHANGED <<own, kept, loose, fresh, cut>>
RefsGo ==
  /\ Writes /\ open = "refs" /\ open' = "objects" /\ own' = None /\ kept' = None /\ loose' = loose \cup Reached
  /\ UNCHANGED <<led, based, fresh, cut>>

\* A `fetch` or `sync` that takes the ledger of this remote in: first the copy moves, then the ledger. It can stand still
\* between the two, or be killed there and then another one ends it.
CopyMoves ==
  /\ Writes /\ fresh.acc /\ fresh' = [fresh EXCEPT !.acc = FALSE]
  /\ LET l == [knows |-> knows, tomb |-> tomb] IN cut' = IF Lacks(l) THEN l ELSE NoLedger
  /\ UNCHANGED <<led, own, kept, loose, open, based>>
MergeEnds ==
  /\ Writes /\ cut # NoLedger /\ cut' = NoLedger
  /\ led' = [knows |-> led.knows \cup cut.knows, tomb |-> led.tomb \/ cut.tomb]
  /\ open' = IF led'.tomb /\ ~led.tomb THEN "refs" ELSE open
  /\ based' = (based /\ ~Lacks(cut)) /\ UNCHANGED <<own, kept, loose, fresh>>

\* The ledger here gets a record that says nothing of this session: a hook's drain, a `link`. A drain that takes a new state of
\* this very session is the same for this command: the ledger moved. That state would be a third honest one.
LedgerMoves == Writes /\ based /\ based' = FALSE /\ UNCHANGED <<led, own, kept, loose, fresh, cut, open>>

\* `repair --nothing-running` made its lock file before the command came. Its `git gc` drops what no ref leads to, and can end
\* before it is through. Then the store is asked, `here` goes when nothing is left, and the lock file goes in any case.
Prunes ==
  /\ Meanwhile /\ word /\ store # Reached /\ store' = Reached /\ loose' = {} /\ bare' \in {{}, store \ Reached}
  /\ UNCHANGED <<led, own, kept, fresh, cut, open, word, based>>
WordEnds ==
  /\ Meanwhile /\ word /\ word' = FALSE /\ open' = IF store = Reached /\ bare = {} THEN "no" ELSE open
  /\ UNCHANGED <<store, led, own, kept, loose, fresh, cut, bare, based>>

-----------------------------------------------------------------------------
\* The system gives the lock back.
Kill ==
  /\ "kill" \in Faults /\ ~Ended /\ pc' = "dead"
  /\ UNCHANGED <<others, fresh, here, tries, held, seen, fetch, said, last, calm, lockless>>

Finished == Ended /\ UNCHANGED vars

Others == \/ RefMoves \/ EntryComes \/ OtherRecord \/ Tombstone \/ StrayComes
          \/ PurgeHere \/ RemovalHere \/ FetchHere \/ CutHere \/ Kill
          \/ Buries \/ RefsGo \/ CopyMoves \/ MergeEnds \/ LedgerMoves \/ Prunes \/ WordEnds
Next   == Command \/ Others \/ Finished

Spec     == Init /\ [][Next]_vars
FairSpec == Spec /\ WF_vars(Command)

-----------------------------------------------------------------------------
(* The promises. *)

TypeOK ==
  /\ ref \in {None} \cup Commits /\ knows \subseteq Honest /\ tomb \in BOOLEAN /\ proto \in {0, 2}
  /\ fresh \in [acc : BOOLEAN, seen : BOOLEAN]
  /\ store \subseteq Commits /\ loose \subseteq Commits /\ own \in {None, "old"} /\ kept \in {None} \cup Commits
  /\ code \in [whole : SUBSET Honest, part : SUBSET Honest]
  /\ {led, cut} \subseteq [knows : SUBSET Honest, tomb : BOOLEAN]
  /\ pc \in {"look", "look at ref", "ledger", "hold", "list", "pack", "fill", "after", "failed", "judge", "keep", "end", "dead"}
  /\ tries \in 0..Tries /\ held \in BOOLEAN /\ alone \in BOOLEAN /\ calm \in BOOLEAN
  /\ seen \in [knows : SUBSET Honest, tomb : BOOLEAN, moved : BOOLEAN, ref : {None} \cup Commits, same : BOOLEAN]
  /\ listed \in {None} \cup Commits /\ line \in {None} \cup Commits /\ came \in {"nothing", "this", "more"}
  /\ said \in {"nothing", "shown", "older", "no such ref", "purged", "refused", "not fetched", "no answer", "moving", "locked"}
  /\ last \in [tomb : BOOLEAN, has : BOOLEAN, astray : BOOLEAN] /\ astray \in BOOLEAN
  /\ open \in {"no", "refs", "objects"} /\ word \in BOOLEAN /\ bare \subseteq Commits \ store
  /\ based \in BOOLEAN /\ (based => pc \in {"keep", "dead"}) /\ stays \in BOOLEAN
  /\ Locks => lockless = <<"no", FALSE, {}, FALSE, FALSE>> /\ pc # "keep"

HasKept == said \in {"shown", "older"}

\* Each ref of the session leads to a state that the store has whole.
RefsLeadToWhatIsThere == Reached \subseteq store

\* (i) Only what was judged is kept under a ref or shown.
OnlyWhatWasJudgedIsKept ==
  /\ kept \in {None, "old", "new"}
  /\ HasKept => kept = seen.ref /\ kept \in led.knows /\ (said = "shown") = (kept = Newest(led.knows))

\* (ii) Nothing that the command fetched or judged stays without a ref when it ends. With locks.
NothingStaysWithoutARef == pc = "end" => store \subseteq Reached \cup loose

\* (ii) Without locks it stays, and the command says so: whenever there is something of it, and never when there is nothing.
WhatStaysIsSaid ==
  pc = "end" => /\ store \subseteq Reached \cup loose \/ stays
                /\ stays => store # Reached

\* (iii) What is kept or shown was still at the session's ref at the last connection, and the remote's ledger had no tombstone
\* then. (With After = "nothing" the fetch is that connection, with "both" the second look or, when nothing was fetched, the
\* first.)
WhatIsKeptWasStillThere == HasKept => last.has
NothingPurgedIsKept     == HasKept => ~last.tomb

\* What this clone knows to be purged is not in its store, also when the command is killed. With locks.
WhatIsPurgedHereStaysAway == led.tomb => store = {}

\* Without locks the refs of it go and do not come back, and as long as the store has something of it the file of the purge
\* has `here`, so that `repair --nothing-running` takes it away.
WhatIsPurgedHereIsNoted ==
  led.tomb => /\ open = "refs" \/ Reached = {}
              /\ open = "no" => store = {}

\* A purge here that comes before the ref would be written is what the command says, also at its last try.
APurgeMeanwhileIsSaid == [][pc = "keep" /\ pc' = "end" /\ led.tomb /\ kept # seen.ref => said' = "purged"]_vars

\* (iv) The command ends, whatever the remote does.
ItEnds == <>Ended

\* What it says is so.
ItSaysWhatIs ==
  /\ said = "no such ref" => seen.ref = None
  /\ said = "purged" => led.tomb
  /\ said = "refused" => seen.ref \in Foreign \/ seen.ref \notin seen.knows
  /\ said = "moving" => ~calm \/ ~seen.same
  /\ said \in {"not fetched", "no answer", "locked"} => ~calm

NoHonestTranscriptIsRefused == said = "refused" => seen.ref \in Foreign \/ last.astray

\* Also while others move the ledger, when the ref stays where it is, nothing fails, and no other session's tombstone comes at
\* every try.
AnHonestTranscriptComes == (pc = "end" /\ calm /\ ~tomb /\ ref \in knows) => HasKept

=============================================================================
