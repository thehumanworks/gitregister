------------------------------ MODULE OnDemand ------------------------------
(* How `transcript --fetch` gets the transcript of one session from one remote: it looks, fetches, looks again and judges.

   WHAT IS MODELLED. ARCHITECTURE section 5.5, "A transcript that is not here", connection by connection, for one clone, one
   session and one remote. DECISIONS D49, D78 point 4, D93 points 1, 5 and 7. REQ-SYNC-007, REQ-PRIV-002. Between any two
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

   WHAT GIT DOES here was tried with 2.56.1 and 2.34.8 over `file://`, with protocol 0 and 2 (the report has the trials):
   - A fetch by ID asks nobody when the store and the code repository have the commit whole, or when the code repository has a
     part and calls that all (a shallow clone); see InSight. Otherwise it brings that commit or fails: with protocol 0 as soon
     as no ref of the remote has it, with protocol 2 only when the remote has thrown the objects away. Until then protocol 2
     gives a commit that no ref has any more.
   - A fetch by name brings what the listing of its own connection had, but from a server with `uploadpack.allowRefInWant` what
     the ref has at the pack. With `-v -v` Git prints `want <ID> (<ref>)`, always with the ID of the listing, and nothing at all
     when what the listing had is here already, whether or not the ref has moved.
   - A fetch that fails can leave objects behind.
   Only `file://` was tried: no other transport, and no forge. Taken for granted, as in `Sharing.tla`: a server reads its refs
   one after another by their names, so that of the ledger before that of a session.

   WHAT IS LEFT OUT.
   - Other remotes. They are asked one after another, each as here.
   - Without locks, what happens inside the physical deletion belongs to Store.tla. There a repair with the
     person's word takes the objects away under Git's lock file. Here the look for that lock file can fail
     before a fetch (Blocked), and until that repair nothing drops an object. What the command itself
     may have left has to be named. Every older configuration still models the same hold of the lock.
   - What can be wrong with a tree: Foreign stands for all that section 7.2 refuses. "bad" shares nothing with an honest state,
     and "child" has one as its parent, which no conforming client writes (FORMATS 4).
   - A scrub. For this command it is a purge of one snapshot: a tombstone in the ledger and another commit at the ref. That the
     removal always runs for such a session (D77) is not here.
   - What happens inside a merge, a purge and a removal. Each is one step here, and of what a kill leaves in them only the merge
     that has moved the copy of the remote's ledger and not the ledger of this clone (cut). The other models have the rest. A
     removal that cannot take everything out is said by the command.
   - What the second reader does before keeping a state. AnotherReader publishes one checked state the remote can
     have at this point. It can do so while we look, and without locks even during our fetch and judgement.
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
     configuration has it.
   - Starts: the four of the audit (nothing; the older state under the clone's own ref, or under that of the remote; the older
     state in the code repository), the newer state in the code repository, whole or in part, and in the store under no ref.
   - Events can happen without end. The ledger of the remote has no number for that: it matters only whether it moved since this
     clone accepted it and since the last look (fresh), and a ledger never goes back to what it was.

   WHAT NEEDS FAIRNESS. Only ItEnds, and only that a command that runs goes on, whatever others do and however often.

   THE CONFIGURATIONS, with distinct states, depth and seconds (2 workers, a busy machine).
                         gate  what for                                                         states  deep   time
     OnDemand.cfg        fast  all but the kill, two tries, four starts                      1,270,505    27    17s
     OnDemand.ends.cfg   fast  ItEnds, five tries, two starts                                  291,522    72    15s
     OnDemand.full.cfg   full  everything, five tries, all starts                           11,809,351    72   110s

   D94 AND TWO READERS. With no locks the store's ledger can change again after the look. EndsMerge runs before Judge
   and Publish compares that ledger. Even with locks a second reader could have published a newer state after the first
   look. The old state may still be whole under our own ref. Each try therefore takes the initial local value before
   looking. A change to a third value costs a try. The final transaction checks both the ledger and the previous ref.
   A move after a successful publication is a new observation, outside the command. One worker, locked TLC jar:
     OnDemand.unlocked.cfg          two tries, crossing a purge or cut merge                  1,120,302    29
     OnDemand.unlocked.ends.cfg     ItEnds, five tries                                          203,713    52
     OnDemand.readers.cfg           two tries, crossing another reader                           11,818    25
     OnDemand.readers.unlocked.cfg  the same without locks                                       33,711    28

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
     publish despite the ledger changing without locks                           WhatIsPurgedHereHasNoRef    14
     leave out the warning when no prune is possible                             WhatStaysIsNamed            12
     omit the second ref check without locks                                     WhatIsKeptWasStillThere     14
     leave a second cut merge unfinished                                         NothingPurgedIsKept         15
     let the locked reader overwrite a second reader (one try)                   NoReaderIsUndone             8
     let the unlocked reader do so after judgement (one try)                     NoReaderIsUndone             9
     a try that found the ref elsewhere is not counted                           ItEnds                      17 and back to 4 *)
EXTENDS Naturals

CONSTANTS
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
  pc, tries, held,   \* the command: its next step, its tries so far, whether in the part that normally holds the lock
  judged, warned,    \* ledger at judgement, for the check in the transaction; user told to run repair
  initial, previous, \* local ref at the start of this try and before its publication, for another reader of this session
  seen,              \* its last look: what the ledger had, whether that is news here (moved), the ref, and whether both are as in
                     \* the look before (same)
  listed, line,      \* its fetch: what the listing of the connection had, and the commit of the line that Git printed
  alone,             \* whether the code repository is out of sight of that fetch
  came,              \* what it knows of what came in this try: "nothing", "this" (the commit of the look), "more" (or unsure)
  said,              \* what it said at the end
  loose, last,       \* for the promises only: what may lie in the store under no ref; the remote at the last connection for the
  calm, astray       \* session; whether nothing disturbed the command; whether a transcript came to the remote without its entry

far     == <<ref, knows, tomb, proto, astray>>
here    == <<store, code, own, kept, led, loose>>
fetch   == <<listed, line, alone, came>>
command == <<pc, tries, held, seen, fetch, said>>
vars    == <<far, fresh, here, cut, command, last, calm, judged, warned, initial, previous>>
others  == <<far, cut>>   \* what no step of the command changes, but for EndsMerge

-----------------------------------------------------------------------------
Unlocked == "unlocked" \in Events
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
          loose       |-> [store |-> {"new"}, whole |-> {},      part |-> {},      own |-> None,  kept |-> None]]

Init ==
  /\ \E s \in Starts :
       /\ store = Begin[s].store /\ own = Begin[s].own /\ kept = Begin[s].kept
       /\ code = [whole |-> Begin[s].whole, part |-> Begin[s].part]
       /\ loose = IF s = "loose" THEN {"new"} ELSE {}
  /\ proto \in Protocols
  /\ knows \in {{"old"}, {"old", "new"}} /\ tomb \in BOOLEAN
  /\ ref \in {None} \cup Foreign \cup knows
  /\ led \in {[knows |-> {"old"}, tomb |-> FALSE], [knows |-> knows, tomb |-> FALSE]} /\ cut = NoLedger
  /\ fresh \in [acc : BOOLEAN, seen : {TRUE}] /\ (led.knows # knows \/ tomb => fresh.acc)
  /\ pc = "look" /\ tries = 0 /\ held = FALSE
  /\ judged = NoLedger /\ warned = FALSE /\ initial = None /\ previous = None
  /\ seen = [knows |-> {}, tomb |-> FALSE, moved |-> FALSE, ref |-> None, same |-> FALSE]
  /\ listed = None /\ line = None /\ alone = FALSE /\ came = "nothing" /\ said = "nothing"
  /\ last = [tomb |-> FALSE, has |-> FALSE, astray |-> FALSE] /\ calm = TRUE /\ astray = FALSE

Ended == pc \in {"end", "dead"}

To(next) == pc' = next /\ UNCHANGED <<tries, held, seen, said>>

-----------------------------------------------------------------------------
(* The end of a try. When something was fetched the lock is still held from before the fetch. *)

\* "one that fails gets no ref, its objects are removed from the store before the command ends, as purge removes objects": the
\* removal takes out whatever no ref leads to. It runs when the command knows, or cannot rule out, that there is something of
\* this try.
SomethingStays(keeps) ==
  \/ came = "more"
  \/ ~keeps /\ (came = "this" \/ pc \in {"judge", "publish"})
  \/ keeps /\ kept \notin {None, seen.ref}

EndsTry(keeps) ==
  /\ kept' = IF keeps THEN seen.ref ELSE kept
  /\ store' = IF ~Unlocked /\ SomethingStays(keeps) THEN All(own) \cup All(kept') ELSE store
  /\ loose' = IF ~Unlocked /\ SomethingStays(keeps) THEN {}
              ELSE IF pc \in {"judge", "publish"} THEN loose \ All(seen.ref) ELSE loose
  /\ held' = FALSE /\ listed' = None /\ line' = None /\ alone' = FALSE /\ came' = "nothing"
  /\ UNCHANGED <<own, code, led, tries, seen>>

Ends(what, keeps) == pc' = "end" /\ said' = what /\ EndsTry(keeps)
Says(what)        == Ends(what, FALSE)
TriesAgain        == IF tries = Tries THEN Says("moving") ELSE pc' = "look" /\ EndsTry(FALSE) /\ UNCHANGED said

-----------------------------------------------------------------------------
(* The look, "one `ls-remote` for the two names", the ledger's read first. In the hold of the lock it is the second one. *)

ReadLedger ==
  /\ pc = "look" /\ pc' = "look at ref" /\ (held \/ cut = NoLedger)
  /\ tries' = IF held THEN tries ELSE tries + 1
  /\ seen' = [seen EXCEPT !.knows = knows, !.tomb = tomb, !.moved = fresh.acc, !.same = ~fresh.seen]
  /\ fresh' = [fresh EXCEPT !.seen = FALSE]
  /\ UNCHANGED <<others, here, held, fetch, said, last, calm>>

ReadRef ==
  /\ pc = "look at ref"
  /\ last' = [tomb |-> seen.tomb, has |-> ~held \/ ref = seen.ref, astray |-> astray]
  /\ IF held /\ After # "ledger" /\ (ref # seen.ref \/ (After = "both, anew" /\ ~seen.same)) THEN TriesAgain
     ELSE /\ pc' = "ledger" /\ seen' = IF held THEN seen ELSE [seen EXCEPT !.ref = ref, !.same = @ /\ ref = seen.ref]
          /\ UNCHANGED <<here, tries, held, fetch, said>>
  /\ UNCHANGED <<others, fresh, calm>>

\* "when the ledger moved since it was accepted last, steps 2 to 4 come first". A tombstone takes everything out of the store
\* that no ref leads to, also one that is for another session (sweeps), and so also what this command has just fetched.
Takes(l, sweeps) ==
  /\ led' = [knows |-> led.knows \cup l.knows, tomb |-> led.tomb \/ l.tomb]
  /\ IF led'.tomb THEN own' = None /\ kept' = None ELSE UNCHANGED <<own, kept>>
  /\ store' = IF ~Unlocked /\ (led'.tomb \/ sweeps) THEN All(own') \cup All(kept') ELSE store
  /\ loose' = IF ~Unlocked /\ (led'.tomb \/ sweeps) THEN {} ELSE loose
  /\ UNCHANGED code

TakeLedger ==
  /\ pc = "ledger" /\ To(IF held THEN "judge" ELSE "hold")
  /\ IF ~seen.moved THEN UNCHANGED <<here, fresh, calm>>
     ELSE \E sweeps \in {FALSE} \cup (IF "other" \in Events THEN {TRUE} ELSE {}) :
            /\ Takes(seen, sweeps) /\ fresh' = [fresh EXCEPT !.acc = fresh.seen]
            /\ calm' = (calm /\ ~(sweeps /\ held /\ tries = Tries))
  /\ UNCHANGED <<others, fetch, last>>

-----------------------------------------------------------------------------
(* The hold of the lock. *)

\* A merge that was cut is ended from the store alone, "each time that a run starts or starts again (another program of this
\* clone can have been killed in its merge since [...])", and at the start of the hold too: the copy can have the tombstone that
\* the second look finds, which is no news then.
EndsMerge ==
  /\ cut # NoLedger
  /\ (~held /\ pc \in {"look", "hold"}) \/ (Unlocked /\ pc \in {"hold", "judge"})
  /\ held' = (pc \in {"hold", "judge"})
  /\ Takes(cut, FALSE) /\ cut' = NoLedger
  /\ UNCHANGED <<far, fresh, pc, tries, seen, fetch, said, last, calm>>

\* It "asks the ledger for the purge tombstone again in the hold of the lock", "before anything of it is written there". What
\* the store has whole by itself is not fetched.
Hold ==
  /\ pc = "hold" /\ cut = NoLedger
  /\ IF seen.ref = None THEN Says("no such ref")
     ELSE IF led.tomb THEN Says("purged")
     ELSE /\ pc' = IF Form = "id" /\ Whole(seen.ref) THEN "judge" ELSE "list"
          /\ held' = TRUE /\ UNCHANGED <<here, tries, seen, fetch, said>>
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
  /\ UNCHANGED <<others, fresh, calm>>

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
  /\ UNCHANGED <<others, fresh, last>>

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
     ELSE IF Whole(seen.ref) THEN Then /\ UNCHANGED <<here, fetch>>
     ELSE IF All(seen.ref) \subseteq store \cup code.whole
     THEN /\ Then /\ store' = store \cup All(seen.ref)
          /\ came' = IF came = "more" THEN "more" ELSE "this"
          /\ UNCHANGED <<code, own, kept, led, loose, listed, line, alone>>
     ELSE IF alone THEN Fails({})
     ELSE To("list") /\ alone' = TRUE /\ line' = None /\ UNCHANGED <<here, listed, came>>
  /\ UNCHANGED <<others, fresh, last, calm>>

\* One more question for the session's ref alone: after a fetch that worked, where After says so. And after one that failed: of
\* the second look for both names only this part is used then, so the ledger's is left out here.
LookAtRef ==
  /\ pc \in {"after", "failed"} /\ Connects
  /\ IF ref # seen.ref THEN TriesAgain
     ELSE IF pc = "failed" THEN Says("not fetched")
     ELSE To("judge") /\ UNCHANGED <<here, fetch>>
  /\ UNCHANGED <<others, fresh, calm>>

\* The checks of 7.2, by the ledger that is here now. What another session's tombstone took out of the store is fetched again.
\* "a snapshot without an entry is refused only when a second look finds the remote's ledger unmoved".
\* Even with locks, another reader could have kept a more recent state after the first look.
\* The old tree may still be whole here (for instance under the clone's own ref). Only keep
\* it if this remote's ref stayed where it was before that look, or already names that tree.
MayKeep == "reader" \notin Events \/ kept \in {initial, seen.ref}

Judge ==
  /\ pc = "judge" /\ (~Unlocked \/ cut = NoLedger)
  /\ IF led.tomb THEN Says("purged")
     ELSE IF ~Whole(seen.ref) THEN TriesAgain
     ELSE IF seen.ref \in Foreign THEN Says("refused")
     ELSE IF seen.ref \notin led.knows THEN IF seen.same THEN Says("refused") ELSE TriesAgain
     ELSE IF Unlocked THEN To("publish") /\ UNCHANGED <<here, fetch>>
     ELSE IF ~MayKeep THEN TriesAgain
     ELSE Ends(IF seen.ref = Newest(led.knows) THEN "shown" ELSE "older", TRUE)
  /\ UNCHANGED <<others, fresh, last, calm>>

\* The state was judged against judged. A transaction must verify that ledger even if the tree is
\* already there. A purge between the check and this step makes the transaction fail.
Publish ==
  /\ pc = "publish"
  /\ IF led # judged \/ ~MayKeep THEN TriesAgain
     ELSE Ends(IF seen.ref = Newest(judged.knows) THEN "shown" ELSE "older", TRUE)
  /\ UNCHANGED <<others, fresh, last, calm>>

\* Before each fetch of a ledger or session a Git lock file may already be there.
Blocked ==
  /\ Unlocked /\ "blocked" \in Faults /\ (pc = "list" \/ (pc = "ledger" /\ seen.moved))
  /\ Says("busy") /\ calm' = FALSE
  /\ UNCHANGED <<others, fresh, last>>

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
  \/ ReadLedger \/ ReadRef \/ TakeLedger \/ EndsMerge \/ Hold \/ List \/ Pack \/ Fill \/ LookAtRef \/ Judge
  \/ NoAnswer \/ LedgerIsGone \/ Publish \/ Blocked

-----------------------------------------------------------------------------
(* What others do meanwhile. *)

\* What others do at the remote matters only before a step that asks it, so it happens only there.
AsksNext == pc \in {"look", "look at ref", "list", "pack", "after", "failed"}
There(name) == name \in Events /\ AsksNext /\ UNCHANGED <<proto, here, cut, command, last>>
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
Beside == "beside" \in Events /\ (Unlocked \/ ~held) /\ ~Ended /\ calm' = FALSE /\ UNCHANGED <<far, command, last>>
PurgeHere   == Beside /\ ~led.tomb /\ Takes([NoLedger EXCEPT !.tomb = TRUE], TRUE) /\ UNCHANGED <<fresh, cut>>
RemovalHere == ~Unlocked /\ Beside /\ store # Reached /\ Takes(NoLedger, TRUE) /\ UNCHANGED <<fresh, cut>>
Accepts     == Beside /\ fresh.acc /\ fresh' = [fresh EXCEPT !.acc = FALSE]
FetchHere   == Accepts /\ Takes([knows |-> knows, tomb |-> tomb], FALSE) /\ cut' = NoLedger
CutHere ==
  /\ Accepts /\ ~(knows \subseteq led.knows /\ (tomb => led.tomb))
  /\ cut' = [knows |-> knows, tomb |-> tomb] /\ UNCHANGED here

\* Another reader of the same session can keep the remote's state while we look.
\* Its fetch and judgement are taken as one, for a commit that has an entry here.
\* The old ref can leave objects behind without locks. That reader is the one to say so.
AnotherReader ==
  /\ "reader" \in Events /\ Beside /\ ~led.tomb /\ ~tomb /\ ref \in led.knows /\ ref # kept
  /\ kept' = ref
  /\ store' = IF ~Unlocked /\ kept # None THEN All(own) \cup All(ref) ELSE store \cup All(ref)
  /\ loose' = IF Unlocked THEN (loose \cup All(kept)) \ All(ref)
              ELSE IF kept # None THEN {} ELSE loose \ All(ref)
  /\ UNCHANGED <<fresh, cut, led, code, own>>

\* The system gives the lock back.
Kill ==
  /\ "kill" \in Faults /\ ~Ended /\ pc' = "dead"
  /\ UNCHANGED <<others, fresh, here, tries, held, seen, fetch, said, last, calm>>

Finished == Ended /\ UNCHANGED vars

Others == \/ RefMoves \/ EntryComes \/ OtherRecord \/ Tombstone \/ StrayComes
          \/ PurgeHere \/ RemovalHere \/ FetchHere \/ CutHere \/ AnotherReader \/ Kill
\* The answer remembers every unfinished removal, even across retries. A failed fetch can leave
\* objects even when Git did not say what it brought.
LeavesTry == ~Ended /\ (pc' = "end" \/ (pc # "look" /\ pc' = "look" /\ ~held'))
Observe ==
  /\ initial' = IF "reader" \in Events /\ ~held /\ pc = "look" /\ pc' = "look at ref" THEN kept ELSE initial
  /\ previous' = IF "reader" \in Events /\ LeavesTry /\ said' \in {"shown","older"} THEN kept ELSE previous
  /\ judged' = IF pc' = "publish" THEN IF pc = "publish" THEN judged ELSE led ELSE NoLedger
  /\ warned' = (warned \/ (Unlocked /\ LeavesTry /\ SomethingStays(said' \in {"shown", "older"})))
Next   == /\ Command \/ Others \/ Finished
          /\ Observe

Spec     == Init /\ [][Next]_vars
FairSpec == Spec /\ WF_vars(Command /\ Observe)

-----------------------------------------------------------------------------
(* The promises. *)

TypeOK ==
  /\ {initial, previous} \subseteq {None} \cup Honest
  /\ ref \in {None} \cup Commits /\ knows \subseteq Honest /\ tomb \in BOOLEAN /\ proto \in {0, 2}
  /\ fresh \in [acc : BOOLEAN, seen : BOOLEAN]
  /\ store \subseteq Commits /\ loose \subseteq Commits /\ own \in {None, "old"} /\ kept \in {None} \cup Commits
  /\ code \in [whole : SUBSET Honest, part : SUBSET Honest]
  /\ {led, cut, judged} \subseteq [knows : SUBSET Honest, tomb : BOOLEAN] /\ warned \in BOOLEAN
  /\ pc \in {"look", "look at ref", "ledger", "hold", "list", "pack", "fill", "after", "failed", "judge", "publish", "end", "dead"}
  /\ tries \in 0..Tries /\ held \in BOOLEAN /\ alone \in BOOLEAN /\ calm \in BOOLEAN
  /\ seen \in [knows : SUBSET Honest, tomb : BOOLEAN, moved : BOOLEAN, ref : {None} \cup Commits, same : BOOLEAN]
  /\ listed \in {None} \cup Commits /\ line \in {None} \cup Commits /\ came \in {"nothing", "this", "more"}
  /\ said \in {"nothing", "shown", "older", "no such ref", "purged", "refused", "not fetched", "no answer", "moving", "busy"}
  /\ last \in [tomb : BOOLEAN, has : BOOLEAN, astray : BOOLEAN] /\ astray \in BOOLEAN

HasKept == said \in {"shown", "older"}

\* Each ref of the session leads to a state that the store has whole.
RefsLeadToWhatIsThere == Reached \subseteq store

\* (i) Only what was judged is kept under a ref or shown.
OnlyWhatWasJudgedIsKept ==
  /\ kept \in {None, "old", "new"}
  /\ HasKept => kept = seen.ref /\ kept \in led.knows /\ (said = "shown") = (kept = Newest(led.knows))

\* (ii) Nothing that the command fetched or judged stays without a ref when it ends.
NothingStaysWithoutARef == pc = "end" => store \subseteq Reached \cup loose

\* (iii) What is kept or shown was still at the session's ref at the last connection, and the remote's ledger had no tombstone
\* then. (With After = "nothing" the fetch is that connection, with "both" the second look or, when nothing was fetched, the
\* first.)
WhatIsKeptWasStillThere == HasKept => last.has
NothingPurgedIsKept     == HasKept => ~last.tomb

\* What this clone knows to be purged is not in its store, also when the command is killed.
WhatIsPurgedHereStaysAway == led.tomb => store = {}

\* D94. A removal without locks leaves here in the purge file (Store.tla). Even if this command
\* is killed, none of the local refs can still lead to a state the ledger says was purged.
WhatIsPurgedHereHasNoRef == led.tomb => Reached = {}

\* With no purge file to name it, what the command brought but did not keep must be reported.
WhatStaysIsNamed == pc = "end" /\ ~led.tomb /\ ~(store \subseteq Reached \cup loose) => warned

\* M7-5 item 121. No reader who kept a newer state has its work taken back by an older look.
NoReaderIsUndone == HasKept => previous \in {initial, kept}

\* (iv) The command ends, whatever the remote does.
ItEnds == <>Ended

\* What it says is so.
ItSaysWhatIs ==
  /\ said = "no such ref" => seen.ref = None
  /\ said = "purged" => led.tomb
  /\ said = "refused" => seen.ref \in Foreign \/ seen.ref \notin seen.knows
  /\ said = "moving" => ~calm \/ ~seen.same
  /\ said \in {"not fetched", "no answer", "busy"} => ~calm

NoHonestTranscriptIsRefused == said = "refused" => seen.ref \in Foreign \/ last.astray

\* Also while others move the ledger, when the ref stays where it is, nothing fails, and no other session's tombstone comes at
\* every try.
AnHonestTranscriptComes == (pc = "end" /\ calm /\ ~tomb /\ ref \in knows) => HasKept

=============================================================================
