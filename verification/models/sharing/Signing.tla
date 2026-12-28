------------------------------ MODULE Signing ------------------------------
(* How the commit that `sync` publishes gets its signature, when the program that signs can wait for a person as long as it likes.

   WHAT IS MODELLED. ARCHITECTURE section 5.5: step 6, the last look before its push, "Signing" and "Auto"; of 5.1 the lock and
   the leftovers; of 5.6 a removal, its question to the store, and the visit of a purge at the remote, whose commit is signed as
   well. DECISIONS D31, D47, D57, D78, D83; FORMATS 6, `remote-error`; REQ-LEDGER-004; packet M4-3. One clone, one remote, one
   session. `Sharing.tla` has all steps of a sync and leaves out a signature that cannot be made. Here steps 1 to 5 are one step
   (Looks): what can move between them is looked at again before the push.

   THE TEXTS. Git makes one object, the signed commit, and writes it when the key has answered. Where it does, and which failure is
   the key's (the only one that may be remembered as `unsigned`):
     own        (proposed) Without the lock, in a directory that only this run has. The tree and the parent were put there in the
                hold of the lock that made the tree. The run brings the commit into the store itself, with the lock. A failure is
                the key's when the directory is still there.
     alternate  The same, but Git finds the tree and the parent in the store. When it ends with 128 and they are not there, the run
                starts again.
     store      Without the lock, into the store. A failure is judged as in "alternate" (M4-3, point 3).
     swept      As "store", and a failure is not the key's either when a holder of the lock took leftovers away meanwhile.
     lock       With the lock, into the store.
   A run that starts again asks the key again: "always" (the packet); "same" (proposed): not when it comes to the tree and the
   parent that it has a signed commit for; "still": and what a drain adds does not make it start again, because the last look asks
   whether what the commit adds may still go, and not whether the ledger is the same.

   WHAT GIT DOES here was tried with 2.56.1 and 2.34.8 and an SSH key (docs/plan/reports/MODEL-signing.md):
   - `commit-tree -S` opens the tree and the parent before it asks the key, and not again. One that is missing is status 128.
   - After the answer it writes `tmp_obj_*` and gives it its name. When a sweep takes that file in between, it ends with 1, as it
     does when the key says No.
   - An object directory that has the tree and the parent and nothing else is enough for it.

   WHAT IS LEFT OUT.
   - Whatever comes after step 6; other remotes, one after another, each as here; a push that is refused or gets no answer. The
     second push of a refused ref takes the same commit, with a last look of its own (`Sharing.tla`).
   - A run with nothing to publish: it makes no commit and asks no key. So each commit here has something new.
   - What is decided after the last look: that push does not see it (5.5, a known limit). What a purge does before and after its
     removal, and a purge that is killed: `purge/Purge.tla`.
   - A store that cannot be written when the commit is brought in: a fault of this clone, and none of the key.
   - Content. The tree, the parent and the signed commit have no text of a session, so none of them makes "nothing of the session is
     left here" wrong.
   - Time. A run that does not get the lock in its time ends as busy; its signature is lost. While a key only waits nothing is in
     `error`, so each further push starts an automatic sync that asks as well.
   - A file system without locks: what can happen there to the directory of a run is IsRobbed.

   THE CONSTANTS are small, and every change in the table below is found with them. Tries is 5 in the product; 2 show a run that
   starts again with a signature that it has, and one that gives up. Events can happen without end; a ledger has no number for that,
   only whether it moved since the look (moved). With Together = FALSE one run is at work at a time, and another sync is what a run
   can notice of it (Beside, OthersPublish). Two real ones at once were tried with a drain, a purge here, `private` and other
   clones: 2,519,626 states, 67 s, and all promises hold.

   WHAT NEEDS FAIRNESS. ARunEnds: a run goes on, and one that waits for the lock gets it at last or gives up, which ends it too. The
   key has none. NothingStaysOfAKilledRun: a drain comes again; a hook starts one.

   THE CONFIGURATIONS, with distinct states, depth and seconds (2 workers, a busy machine).
                         gate  what for                                                          states  deep   time
     Signing.cfg         fast  one run at a time, beside everything but the kill                482,574    25    22s
     Signing.ends.cfg    fast  two syncs at once, `share none`, kills; the promises over time    19,684    52     4s

   WHAT THE OTHER TEXTS DO NOT KEEP, with a drain, a purge, other removals, another sync, `private`, an old Git, a lost directory and
   kills, and how many states the trace has. The rest holds.
     own        nothing fails (63,644 states)
     alternate  OnlyTheKeysFailureIsRemembered 9: a removal takes the tree, and another sync makes it again before the run asks
     store      OnlyTheKeysFailureIsRemembered 9: a drain sweeps the file that Git is about to name
                ARemovalIsNotDenied            9: Git writes between a removal and its question
     swept      ANoIsHeeded                    7: the key says No, and a drain has swept meanwhile
                ARemovalIsNotDenied            9
     lock       NobodyIsRefusedForAKey         4
                ARunEnds                       8: another run waits for the lock as long as the key does not answer

   HOW OFTEN THE KEY IS ASKED: at most once in each try, so five times for a remote. Whether one answer is enough (OneAnswerIsEnough):
                                                         always  same  still
     a drain that adds nothing for the remote              no     yes   yes
     a drain that adds something for it                    no     no    yes
     a removal that takes the tree                         no     yes   yes
     something in the commit is purged or `private` now    no     no    no
     the remote moves, or the directory is lost            no     no    no
   All promises hold with each of the three, but for TheSameIsSignedOnce with "always".

   PURGED WHILE THE KEY WAITS. Each way has one rule that carries it; without that rule, and with all others, it fails:
     here, or by a tombstone that another sync brings    the last look compares the ledger, after the signing      11
     at the remote                                       the expected old value of the push                        11
     and the commit is not taken back into `trusted`     it is taken only when the copy is what the run left       13

   THAT IT BITES. Each line is one change of the proposed text, checked and taken back: the property that failed, and the states in
   its trace. The lines with a star are found by Signing.ends.cfg, the others by Signing.cfg.
     nobody looks again after the signing                               WhatWasDecidedMeanwhileCounts         10
                                                                        WhatWasPurgedMeanwhileIsNotPublished  10
     the last look does not compare the ledger of this clone            WhatWasPurgedMeanwhileIsNotPublished  6
     ... nor the sharing states                                         WhatWasDecidedMeanwhileCounts         6
     ... nor the consent *                                              WhatWasDecidedMeanwhileCounts         11
     ... nor whether commits are to be signed                           NothingUnsignedLands                  6
     the push has no expected old value                                 WhatWasPurgedMeanwhileIsNotPublished  7
     what was pushed is taken whatever was accepted meanwhile           WhatWasPurgedMeanwhileIsNotTakenBack  8
     the commit that comes back is not read                             NothingUnsignedLands                  10
     the push does not ask whether the store has the commit whole       WhatLandsIsWhole                      7
     every failure is taken for the key's                               OnlyTheKeysFailureIsRemembered        6
     a failure starts the run again when the ledger moved               ANoIsHeeded                           7
     an automatic sync looks at `error` only when it begins             AnAutomaticSyncDoesNotAskAgain        5
     a sync by hand heeds `error` too                                   ASyncByHandAsksAgain                  2
     the signed commit is written into the store without the lock       ARemovalIsNotDenied                   11
     a run uses the signature that it has for any tree                  WhatWasDecidedMeanwhileCounts         14
                                                                        WhatWasPurgedMeanwhileIsNotPublished  14
     ... and for any parent                                             WhatWasPurgedMeanwhileIsNotPublished  15
     a run that starts again always signs again (Again = "always")      TheSameIsSignedOnce                   11
     a drain takes the directory of a run that is at work too           ANoIsHeeded                           7
     one try more than is allowed                                       TypeOK                                8
     a try that moved is not counted *                                  ARunEnds                              11
     nobody takes the directory of a killed run away *                  NothingStaysOfAKilledRun              7 *)
EXTENDS Naturals

CONSTANTS
  Text,     \* where Git signs: "own" (proposed), "alternate", "store", "swept" or "lock"; see THE TEXTS
  Again,    \* when a run that starts again asks the key again: "always", "same" (not for the commit that it has a signature
            \* for) or "still" (and what only came to the ledger of this clone is no reason to start again)
  Runs,     \* the commands of this clone that publish. Each can begin again when it has ended
  Together, \* whether two of them can be at work at one time
  Auto,     \* those of them that are an automatic sync; the others are run by a person
  Purges,   \* those of them that are the visit of a purge at the remote, for its tombstone
  Tries,    \* how often a run tries
  Starts,   \* how the clone and the remote can be at the start
  Events    \* what others do meanwhile, and what goes wrong

VARIABLES
  rem,      \* the records in the ledger of the remote
  fresh,    \* whether its ledger moved since this clone accepted it
  led,      \* the ledger of this clone
  copy,     \* the store's copy of the remote's ledger; `trusted` moves with it
  user,     \* what the user decided: whether to share, whether the session is private, whether commits are signed
  err,      \* remotes/<remote>/error. "wrongly" is `unsigned` for a failure that was not the key's: no program can tell
  lock,     \* who holds `lock`
  removal,  \* the last removal in this clone. "disturbed": something came into the store after it, before its question
  rubbish,  \* whether the directory of a run that was killed lies there
  run       \* the runs, each with
            \*   pc     its next step
            \*   tries  its tries so far
            \*   tree   the records in the tree of its commit; adds: those that the remote did not have
            \*   sig    the commit that it has: none, one that is "signed" or one that is "unsigned"
            \*   has    what of its commit the store has: "tree" (with the parent), "commit", "tmp" (one that Git writes)
            \*   moved  what has moved since its look
            \*   git    the Git that signs for it
            \*   own    its directory
            \*   asOf   for the promises only: what was decided at its last step that could see it

clone == <<led, copy, user, err>>
disk  == <<lock, removal, rubbish>>
vars  == <<rem, fresh, clone, disk, run>>

-----------------------------------------------------------------------------
\* "x" is the entry of a session, "t" its tombstone. Each commit of a sync has something new besides, which is not written
\* down.
Records == {"x", "t"}

Off == [pc |-> "off", tries |-> 0, tree |-> {}, adds |-> {}, sig |-> "none", has |-> {}, moved |-> {}, git |-> "none",
        own |-> "none", asOf |-> {}]

Apart     == Text \in {"own", "alternate"}
Ended     == {"no", "failed", "not begun", "made", "made plain"}   \* what a Git that has ended came to
IsOver(s) == run[s].pc \in {"off", "dead"}

Init ==
  /\ \E b \in Starts :
       /\ rem = IF b \in {"there", "owed"} THEN {"x"} ELSE {}
       /\ led = {"x"} \cup IF b \in {"purged", "owed"} THEN {"t"} ELSE {}
       /\ user = [shares |-> TRUE, private |-> FALSE, signs |-> b # "unsigned"]
  /\ copy = rem /\ fresh = FALSE /\ err = "none" /\ lock = "free" /\ removal = "over" /\ rubbish = FALSE
  /\ run = [s \in Runs |-> Off]

\* What may go to a remote that has the records r, from a ledger with the records l ("Eligible for R"). A purge brings its
\* tombstone and nothing else.
MayGo(s, l, r) ==
  (IF s \notin Purges /\ "x" \in l /\ "t" \notin l /\ ~user.private THEN {"x"} ELSE {})
  \cup (IF "t" \in l /\ "x" \in r THEN {"t"} ELSE {})

\* What must not happen any more, as far as anybody has decided by now.
Decided ==
  (IF user.signs THEN {"signs"} ELSE {}) \cup (IF ~user.shares THEN {"none"} ELSE {})
  \cup (IF user.private THEN {"private"} ELSE {}) \cup (IF "t" \in led \cup rem THEN {"purged"} ELSE {})

-----------------------------------------------------------------------------
(* What a step does to the runs. *)

\* Only what a run can still look at is noted.
Heeded == {"remote", "copy", "ledger", "news", "state"}
          \cup (IF Again = "still" THEN {"purged"} ELSE {}) \cup (IF Text = "swept" THEN {"swept"} ELSE {})
Noted(r, what) ==
  IF r.pc \in {"off", "dead"} \/ (r.pc = "look" /\ r.sig # "signed") THEN r
  ELSE [r EXCEPT !.moved = @ \cup (what \cap Heeded)]
All(what) == [q \in Runs |-> Noted(run[q], what)]

Goes(s, r) == run' = [run EXCEPT ![s] = r]
Ends(s)    == Goes(s, Off)

\* "go back to step 1, at most five times". What it made lies in the store under no ref. A signed commit that it has it
\* keeps.
StartsAgain(s) ==
  LET r == run[s]
      new == [Off EXCEPT !.pc = "look", !.tries = r.tries + 1] IN
  IF r.tries = Tries THEN Ends(s)
  ELSE Goes(s, IF r.sig = "signed" THEN [new EXCEPT !.sig = r.sig, !.tree = r.tree, !.moved = r.moved] ELSE new)

\* Something is written into the store by a program that does not hold the lock.
Disturbs == removal' = IF removal = "removes" THEN "disturbed" ELSE removal

LetsGo(s) == lock' = IF lock = s THEN "free" ELSE lock

-----------------------------------------------------------------------------
(* One run, for one remote. *)

\* An automatic sync "does nothing when `remotes/<remote>/error` exists with a kind other than `incomplete`"; a sync by hand
\* removes that file before it tries (FORMATS 6). The visit of a purge is ordered by a person, and needs no consent.
Begins(s) ==
  /\ run[s].pc = "off" /\ (Together \/ \A q \in Runs : IsOver(q))
  /\ IF s \in Purges THEN "t" \in led ELSE user.shares
  /\ s \in Auto => err = "none"
  /\ err' = IF s \in Auto \cup Purges THEN err ELSE "none"
  /\ Goes(s, [Off EXCEPT !.pc = "look", !.tries = 1])
  /\ UNCHANGED <<rem, fresh, led, copy, user, disk>>

\* Steps 1 to 5, and the first half of step 6: "make a commit whose parent is the remote's ledger and whose tree is the
\* remote's records plus the selection". The tree is made in a hold of the lock. Where nothing is signed, so is the commit.
\* Another run that made this very tree, on this very parent, has it again if somebody took it away.
Looks(s) ==
  /\ run[s].pc = "look" /\ lock = "free"
  /\ LET r        == run[s]
         ours     == led \cup rem
         adds     == MayGo(s, ours, rem) \ rem
         tree     == rem \cup adds
         isTheSame(q) == run[q].tree = tree /\ {"remote", "news"} \cap run[q].moved = {}
         next     == IF ~user.signs THEN "last"
                     ELSE IF Again # "always" /\ r.sig = "signed" /\ isTheSame(s) THEN "bring" ELSE "ask"
         came     == (IF fresh THEN {"copy", "ledger"} ELSE {}) \cup (IF ours # led THEN {"purged"} ELSE {})
         other(q) == [Noted(run[q], came) EXCEPT
                       !.has = IF ~IsOver(q) /\ run[q].pc # "look" /\ (q \in Purges <=> s \in Purges) /\ isTheSame(q)
                               THEN @ \cup {"tree"} ELSE @]
     IN IF (s \notin Purges /\ ~user.shares) \/ (s \in Purges /\ adds = {})
        THEN Ends(s) /\ UNCHANGED <<led, copy, fresh, lock>>
        ELSE /\ led' = ours /\ copy' = rem /\ fresh' = FALSE
             /\ lock' = IF Text = "lock" /\ next = "ask" THEN s ELSE lock
             /\ run' = [q \in Runs |-> IF q # s THEN other(q) ELSE
                  [r EXCEPT !.pc = next, !.moved = {}, !.asOf = IF next = "ask" THEN {} ELSE Decided,
                            !.tree = IF next = "bring" THEN r.tree ELSE tree, !.adds = IF Again = "still" THEN adds ELSE {},
                            !.sig = CASE next = "last" -> "unsigned" [] next = "bring" -> "signed" [] next = "ask" -> "none",
                            !.has = IF next = "last" THEN {"tree", "commit"} ELSE {"tree"},
                            !.own = IF next = "ask" /\ Apart THEN "there" ELSE "none"]]
  /\ UNCHANGED <<rem, user, err, removal, rubbish>>

\* "after one failure the `error` file keeps it from trying again": also when another run failed since this one began.
LeavesTheKeyAlone(s) ==
  /\ run[s].pc = "ask" /\ s \in Auto /\ err # "none"
  /\ Ends(s) /\ LetsGo(s)
  /\ UNCHANGED <<rem, fresh, clone, removal, rubbish>>

\* `git commit-tree -S`. It opens the tree and the parent before it asks the key, and ends with status 128 where it finds one
\* of them not.
AsksTheKey(s) ==
  /\ run[s].pc = "ask" /\ (s \in Auto => err = "none")
  /\ LET finds == (Apart => run[s].own = "there") /\ (Text = "own" \/ "tree" \in run[s].has) IN
     Goes(s, [run[s] EXCEPT !.pc = "signs", !.git = IF finds THEN "waits" ELSE "not begun"])
  /\ UNCHANGED <<rem, fresh, clone, disk>>

\* The person at the key, or the agent: a signature, a No, or, with an old Git, an end without either. It can take any time.
KeyAnswers(s) ==
  /\ run[s].git = "waits"
  /\ \E a \in {"writes", "no"} \cup (IF "plain" \in Events THEN {"writes plain"} ELSE {}) :
       Goes(s, [run[s] EXCEPT !.git = a, !.asOf = IF run[s].pc = "dead" THEN {} ELSE Decided])
  /\ UNCHANGED <<rem, fresh, clone, disk>>

\* Git writes the one object that it makes: under a temporary name, and then it gives it its own.
GitWrites(s) ==
  LET r == run[s] IN
  /\ r.git \in {"writes", "writes plain", "names it"}
  /\ IF Apart
     THEN /\ Goes(s, [r EXCEPT !.git = IF r.own # "there" THEN "failed" ELSE IF @ = "writes" THEN "made" ELSE "made plain"])
          /\ UNCHANGED removal
     ELSE /\ Disturbs
          /\ Goes(s, CASE r.git = "writes"       -> [r EXCEPT !.git = "names it", !.has = @ \cup {"tmp"}]
                       [] r.git = "writes plain" -> [r EXCEPT !.git = "made plain", !.has = @ \cup {"commit"}]
                       [] r.git = "names it"     -> IF "tmp" \in r.has
                                                    THEN [r EXCEPT !.git = "made", !.has = (@ \ {"tmp"}) \cup {"commit"}]
                                                    ELSE [r EXCEPT !.git = "failed"])
  /\ UNCHANGED <<rem, fresh, clone, lock, rubbish>>

\* How a run judges a failure. It has no more to go by than the status of Git (128 or 1) and what is there when it asks.
IsTheKeys(r) ==
  CASE Text = "own"       -> r.own = "there"
    [] Text = "alternate" -> r.own = "there" /\ (r.git = "not begun" => "tree" \in r.has)
    [] Text = "store"     -> r.git = "not begun" => "tree" \in r.has
    [] Text = "swept"     -> (r.git = "not begun" => "tree" \in r.has) /\ "swept" \notin r.moved
    [] Text = "lock"      -> TRUE

\* "the status alone says nothing: the commit that comes back is read". When it "cannot be signed, nothing is published to
\* that remote [...], and `remotes/<remote>/error` gets the kind `unsigned`". The directory goes.
ComesBack(s) ==
  LET r == run[s] IN
  /\ r.pc = "signs" /\ r.git \in Ended /\ LetsGo(s)
  /\ IF r.git = "made"
     THEN /\ Goes(s, [r EXCEPT !.pc = IF Apart THEN "bring" ELSE "last", !.sig = "signed", !.git = "none", !.own = "none"])
          /\ UNCHANGED err
     ELSE IF r.git = "made plain" \/ IsTheKeys(r)
     THEN Ends(s) /\ err' = IF r.git \in {"no", "made plain"} THEN "unsigned" ELSE "wrongly"
     ELSE StartsAgain(s) /\ UNCHANGED err
  /\ UNCHANGED <<rem, fresh, led, copy, user, removal, rubbish>>

\* The signed commit is written into the store, in a hold of the lock.
BringsIn(s) ==
  /\ run[s].pc = "bring" /\ lock = "free"
  /\ Goes(s, [run[s] EXCEPT !.pc = "last", !.has = @ \cup {"commit"}])
  /\ UNCHANGED <<rem, fresh, clone, disk>>

\* The last look: "the consent with its URLs, the level, [...] the sharing state of each session, and the ledger of this
\* clone that the selection was made from". The commit of a purge has only what the remote had and the tombstone.
MayStillGo(s) ==
  LET r == run[s] IN
  /\ user.signs => r.sig # "unsigned"
  /\ s \in Purges \/ /\ user.shares
                     /\ IF Again = "still" THEN r.adds \subseteq MayGo(s, led, copy) ELSE {"state", "ledger"} \cap r.moved = {}

LastLook(s) ==
  /\ run[s].pc = "last"
  /\ IF MayStillGo(s) THEN Goes(s, [run[s] EXCEPT !.pc = "push", !.asOf = Decided])
     ELSE IF s \notin Purges /\ ~user.shares THEN Ends(s)
     ELSE StartsAgain(s)
  /\ UNCHANGED <<rem, fresh, clone, disk>>

\* "Push it to `refs/register/ledger` with the fetched commit as the expected old value". What the store does not have whole
\* is not sent. In both cases "the run goes back to step 1".
Whole(s) == {"tree", "commit"} \subseteq run[s].has
Pushes(s) ==
  /\ run[s].pc = "push"
  /\ IF Whole(s) /\ "remote" \notin run[s].moved
     THEN /\ rem' = run[s].tree /\ fresh' = TRUE
          /\ run' = [q \in Runs |-> IF q # s THEN Noted(run[q], {"remote"})
                                    ELSE [r \in DOMAIN Off |-> CASE r = "pc" -> "take" [] r \in {"tries", "tree"} -> run[s][r]
                                                                 [] r = "moved" -> run[s].moved \cap {"copy"}
                                                                 [] OTHER -> Off[r]]]
     ELSE StartsAgain(s) /\ UNCHANGED <<rem, fresh>>
  /\ UNCHANGED <<clone, disk>>

\* "The pushed commit is taken only when the store's copy of the remote's ledger and `trusted` are still what this run left
\* there; when another program of this clone accepted something meanwhile, nothing is written". A run that is done with the
\* remote removes `error`.
Takes(s) ==
  /\ run[s].pc = "take" /\ lock = "free" /\ err' = "none"
  /\ IF "copy" \in run[s].moved THEN UNCHANGED <<copy, led, fresh>> /\ Ends(s)
     ELSE /\ copy' = run[s].tree /\ led' = led \cup run[s].tree /\ fresh' = ("remote" \in run[s].moved)
          /\ run' = [q \in Runs |-> IF q = s THEN Off ELSE Noted(run[q], {"copy", "ledger"})]
  /\ UNCHANGED <<rem, user, disk>>

-----------------------------------------------------------------------------
(* What others do meanwhile, and what goes wrong. *)

\* A drain, a `link`, an `import`: a writer with the lock. It "removes what a killed writer left in the store" whatever its
\* own plan is about, and records something, which may go to the remote or not yet. The directory of a run that is over goes
\* too.
Drains ==
  /\ "drain" \in Events /\ lock = "free"
  /\ \E news \in {FALSE} \cup (IF "news" \in Events THEN {TRUE} ELSE {}) :
       run' = [q \in Runs |-> [Noted(run[q], {"ledger", "swept"} \cup IF news THEN {"news"} ELSE {}) EXCEPT !.has = @ \ {"tmp"}]]
  /\ rubbish' = FALSE
  /\ UNCHANGED <<rem, fresh, clone, lock, removal>>

\* A purge here writes the tombstone, takes out everything that no ref leads to, and asks the store, in one hold of the lock.
\* Other removals write no tombstone: of a purge that goes on, or of `transcript --fetch`, which takes out what it does not
\* keep.
RemovalBegins ==
  /\ lock = "free" /\ lock' = "removal" /\ removal' = "begins"
  /\ \/ "purge here" \in Events /\ led' = led \cup {"t"}
     \/ "removal" \in Events /\ UNCHANGED led
  /\ run' = All(IF led' = led THEN {} ELSE {"ledger", "purged"})
  /\ UNCHANGED <<rem, fresh, copy, user, err, rubbish>>
Removes ==
  /\ removal = "begins" /\ removal' = "removes" /\ rubbish' = FALSE
  /\ run' = [q \in Runs |-> [Noted(run[q], {"swept"}) EXCEPT !.has = {}]]
  /\ UNCHANGED <<rem, fresh, clone, lock>>
AsksTheStore ==
  /\ removal \in {"removes", "disturbed"} /\ lock' = "free" /\ removal' = IF removal = "removes" THEN "over" ELSE "denied"
  /\ UNCHANGED <<rem, fresh, clone, rubbish, run>>

\* Another clone publishes: something, the session, or the tombstone of the session that the remote has.
OthersPublish ==
  /\ \E new \in {{}} \cup (IF "other" \in Events THEN {{"x"}} ELSE {})
                    \cup (IF "purge there" \in Events /\ "x" \in rem THEN {{"t"}} ELSE {}) :
       /\ new # {} \/ "other" \in Events
       /\ rem' = rem \cup new
  /\ fresh' = TRUE /\ run' = All({"remote"})
  /\ UNCHANGED <<clone, disk>>

\* Another `sync` or `fetch` of this clone, step by step where Together is TRUE and here as far as a run can notice it. It
\* accepts what the remote has, or takes the tombstone from another remote, and it can make the tree again that somebody took
\* away. It fails at its key; a person starts it, or it ends well (only an automatic sync looks at `error`, so this happens
\* only before it does).
Beside ==
  /\ "beside" \in Events
  /\ \/ /\ lock = "free" /\ UNCHANGED err
        /\ \/ copy' = rem /\ led' = led \cup rem /\ fresh' = FALSE
           \/ "purge elsewhere" \in Events /\ led' = led \cup {"t"} /\ UNCHANGED <<copy, fresh>>
        /\ \E made \in SUBSET {"tree"} : run' = [q \in Runs |->
             [Noted(run[q], (IF fresh # fresh' THEN {"copy", "ledger"} ELSE {})
                            \cup IF led' # led THEN {"ledger", "purged"} ELSE {}) EXCEPT
               !.has = IF ~IsOver(q) /\ run[q].pc # "look" /\ {"remote", "news"} \cap run[q].moved = {}
                          /\ run[q].tree = rem \cup MayGo(q, led', rem)
                       THEN @ \cup made ELSE @]]
     \/ /\ \E s \in Auto : run[s].pc \in {"off", "ask"}
        /\ err' \in {"none", "unsigned"} /\ UNCHANGED <<copy, led, fresh, run>>
  /\ UNCHANGED <<rem, user, disk>>

\* `private`, `share <remote> none` and the configuration take no lock.
Decides ==
  /\ \/ /\ "private" \in Events /\ ~user.private /\ user' = [user EXCEPT !.private = TRUE] /\ run' = All({"state"})
     \/ /\ "none" \in Events /\ user.shares /\ user' = [user EXCEPT !.shares = FALSE] /\ UNCHANGED run
     \/ /\ "sign" \in Events /\ ~user.signs /\ user' = [user EXCEPT !.signs = TRUE] /\ UNCHANGED run
  /\ UNCHANGED <<rem, fresh, led, copy, err, disk>>

\* The run's directory goes, or can take nothing more: a full disk, a hand, an hour on a file system without locks.
IsRobbed(s) ==
  /\ "robbed" \in Events /\ run[s].own = "there" /\ Goes(s, [run[s] EXCEPT !.own = "lost"])
  /\ UNCHANGED <<rem, fresh, clone, disk>>

\* The run is killed. Its Git is not, and goes on: with the lock where it has it (D31). In a directory of its own it touches
\* nothing that anybody looks at.
IsKilled(s) ==
  /\ "kill" \in Events /\ ~IsOver(s)
  /\ LET works == ~Apart /\ run[s].git \in {"waits", "writes", "writes plain", "names it"} IN
     /\ Goes(s, [Off EXCEPT !.pc = "dead", !.git = IF works THEN run[s].git ELSE "none", !.has = IF works THEN run[s].has ELSE {}])
     /\ IF works THEN UNCHANGED lock ELSE LetsGo(s)
  /\ rubbish' = (rubbish \/ run[s].own = "there")
  /\ UNCHANGED <<rem, fresh, clone, removal>>
IsGone(s) ==
  /\ run[s].pc = "dead" /\ run[s].git \in Ended \cup {"none"} /\ Ends(s) /\ LetsGo(s)
  /\ UNCHANGED <<rem, fresh, clone, removal, rubbish>>

Finished == (\A s \in Runs : run[s].pc = "off") /\ lock = "free" /\ UNCHANGED vars

Alone(s)    == LeavesTheKeyAlone(s) \/ AsksTheKey(s) \/ GitWrites(s) \/ ComesBack(s) \/ LastLook(s) \/ Pushes(s) \/ IsGone(s)
WithLock(s) == Looks(s) \/ BringsIn(s) \/ Takes(s)
Next ==
  \/ \E s \in Runs : Begins(s) \/ Alone(s) \/ WithLock(s) \/ KeyAnswers(s) \/ IsRobbed(s) \/ IsKilled(s)
  \/ Drains \/ RemovalBegins \/ Removes \/ AsksTheStore \/ OthersPublish \/ Beside \/ Decides \/ Finished

Spec     == Init /\ [][Next]_vars
FairSpec ==
  /\ Spec /\ WF_vars(Removes \/ AsksTheStore) /\ SF_vars(Drains)
  /\ \A s \in Runs : WF_vars(Alone(s)) /\ SF_vars(WithLock(s))

-----------------------------------------------------------------------------
(* The promises. *)

TypeOK ==
  /\ {rem, led, copy} \subseteq SUBSET Records /\ fresh \in BOOLEAN
  /\ user \in [shares : BOOLEAN, private : BOOLEAN, signs : BOOLEAN]
  /\ err \in {"none", "unsigned", "wrongly"} /\ lock \in {"free", "removal"} \cup Runs /\ rubbish \in BOOLEAN
  /\ removal \in {"over", "begins", "removes", "disturbed", "denied"}
  /\ \A s \in Runs : run[s] \in
       [pc : {"off", "dead", "look", "ask", "signs", "bring", "last", "push", "take"}, tries : 0..Tries,
        tree : SUBSET Records, adds : SUBSET Records, sig : {"none", "signed", "unsigned"},
        has : SUBSET {"tree", "commit", "tmp"},
        moved : SUBSET {"remote", "copy", "ledger", "state", "news", "purged", "swept"},
        git : {"none", "waits", "writes", "writes plain", "names it"} \cup Ended, own : {"none", "there", "lost"},
        asOf : SUBSET {"signs", "none", "private", "purged"}]

\* The push of s lands.
Lands(s) == run[s].pc = "push" /\ run'[s].pc = "take"
IsNew    == "x" \in rem' \ rem

\* 1. What is published where signing is required is signed (REQ-LEDGER-004).
NothingUnsignedLands == [][\A s \in Runs : Lands(s) /\ "signs" \in run[s].asOf => run[s].sig = "signed"]_vars
\* 2. And it is whole.
WhatLandsIsWhole == [][\A s \in Runs : Lands(s) => {"tree", "commit"} \subseteq run[s].has]_vars
\* 3. What the user decided while the key waited counts.
WhatWasDecidedMeanwhileCounts ==
  [][\A s \in Runs \ Purges : Lands(s) => "none" \notin run[s].asOf /\ (IsNew => "private" \notin run[s].asOf)]_vars
\* 4. What was purged while the key waited, here or at the remote, is not brought back there by the commit that it signed.
WhatWasPurgedMeanwhileIsNotPublished ==
  [][\A s \in Runs : Lands(s) => (IsNew => "purged" \notin run[s].asOf) /\ rem \subseteq rem']_vars
\* 5. Nor into the ledger of this clone, the store's copy or `trusted`: none of them ever loses a record, a tombstone above
\* all.
WhatWasPurgedMeanwhileIsNotTakenBack == [][led \subseteq led' /\ copy \subseteq copy']_vars
\* 6. Nobody waits for the lock because a key waits.
NobodyIsRefusedForAKey == \A s \in Runs : ~(lock = s /\ run[s].git = "waits")
\* 7. What is remembered as `unsigned` is a failure of the key.
OnlyTheKeysFailureIsRemembered == err # "wrongly"
\* 8. A No is one: it is remembered, and ends the run. (Only a run that lost its directory as well cannot know it.)
ANoIsHeeded ==
  [][\A s \in Runs : run[s].pc = "signs" /\ run[s].git = "no" /\ run[s].own # "lost" /\ run'[s].pc \notin {"signs", "dead"}
                       => run'[s].pc = "off" /\ err' = "unsigned"]_vars
\* 9. After a failure that is remembered no automatic sync asks the key, and a sync by hand can.
AnAutomaticSyncDoesNotAskAgain ==
  [][\A s \in Auto : run[s].git # "waits" /\ run'[s].git = "waits" => err = "none"]_vars
ASyncByHandAsksAgain ==
  \A s \in Runs \ (Auto \cup Purges) :
    /\ (user.shares /\ \A q \in Runs : run[q].pc = "off") => ENABLED Begins(s)
    /\ run[s].pc = "ask" => ENABLED AsksTheKey(s) /\ ~ENABLED LeavesTheKeyAlone(s)
\* 10. A removal that is finished is not denied because somebody signs.
ARemovalIsNotDenied == removal # "denied"
\* 11. The key signs no commit twice: a run that comes to the tree and the parent that it has a signature for uses that.
TheSameIsSignedOnce ==
  [][\A s \in Runs : run[s].pc = "look" /\ run'[s].pc = "ask" /\ run[s].sig = "signed"
                       => run'[s].tree # run[s].tree \/ {"remote", "news"} \cap run[s].moved # {}]_vars
\* With Again = "still" more holds: a run starts again only when its commit is out of date. What a drain adds is no reason.
WhatIsNewIsNoReason ==
  [][\A s \in Runs : run[s].pc \in {"last", "push"} /\ run'[s].pc = "look"
                       => {"remote", "state", "purged"} \cap run[s].moved # {} \/ ~Whole(s)
                          \/ (user.signs /\ run[s].sig = "unsigned")]_vars
\* 12. A run ends, unless its key waits for ever.
ARunEnds == \A s \in Runs : []<>(run[s].pc = "off") \/ <>[](run[s].git = "waits")
\* 13. What a killed run left goes.
NothingStaysOfAKilledRun == rubbish ~> ~rubbish

\* No promise, but a question: whether one answer of the key is enough for a run.
OneAnswerIsEnough == \A s \in Runs : run[s].pc = "signs" => run[s].tries = 1

=============================================================================
