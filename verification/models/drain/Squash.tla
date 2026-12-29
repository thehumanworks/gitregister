------------------------------ MODULE Squash ------------------------------
\* ARCHITECTURE 5.1 and 5.4, D66, REQ-LINEAGE-001, REQ-CAPTURE-009.
\* M3-21 round 3: what can happen between a look at events/, the question
\* about rebase-merge or rebase-apply and the writing of the links?
\*
\* One successful rebase, one worktree, one session. The two real commits
\* A and B have its links. The unreachable temporary commit T has its marker
\* and an unambiguous pick in the reflog. We start when its amend to the
\* final commit is queued. The rebase hook will name A and B to that same
\* commit in one event. Three events fit a round. No second worktree can
\* affect a busy answer here. Links of the final commit itself are separate
\* from origins. The data in the events, transcripts, reflog, times and
\* hashes do not change or fail to parse. Drain.tla covers other failures.
\* One crash is enough to lose the in-memory observations. Since Git's clock
\* can go back between hooks, any name can sort first for removal.
\* A failed removal leaves the file on disk. One such failure and one
\* kill in either order, then successful retries. A link that the ledger
\* already has does not change the choice of origins within a batch.
\*
\* Faults tried                                          Property            Trace (states)
\* PostRewrite moves Git to an unknown state               TypeOK                2
\* A free answer suffices, without another listing         OnlyRealOrigins       7
\* Any event goes first, crash after removing rebase       OnlyRealOrigins      13
\* No fairness on Git removing the rebase directory        EveryOriginArrives    7, back to 4
EXTENDS FiniteSets
Events == {"commit", "amend", "rebase"}
Rewrites == {"amend", "rebase"}
Real == {"A", "B"}

VARIABLES git, queue, eligible, kept, step, batch, origins, crashed, failed
vars == <<git, queue, eligible, kept, step, batch, origins, crashed, failed>>

\* A reader can have taken its first look before the final pair came.
Init == /\ git = "busy"
        /\ queue = {"commit", "amend"}
        /\ eligible \in {Events, queue}
        /\ kept = {}
        /\ step = "look"
        /\ batch = {}
        /\ origins \in {{}, {"A"}}
        /\ crashed = FALSE /\ failed = FALSE

\* The hook writes before Git removes its rebase directory (M3-21).
PostRewrite == /\ git = "busy"
               /\ git' = "posted"
               /\ queue' = queue \cup {"rebase"}
               /\ UNCHANGED <<eligible, kept, step, batch, origins, crashed, failed>>
EndRebase == /\ git = "posted"
             /\ git' = "free"
             /\ UNCHANGED <<queue, eligible, kept, step, batch, origins, crashed, failed>>

\* The lock serializes the drains. A round sees what is still eligible
\* except events that count as done in this turn (5.1).
Available == (queue \cap eligible) \ kept
Look == /\ step = "look" /\ Available # {}
        /\ batch' = Available /\ step' = "ask"
        /\ UNCHANGED <<git, queue, eligible, kept, origins, crashed, failed>>
Ask == /\ step = "ask"
       /\ step' = IF git # "free" THEN "hold"
                  ELSE IF batch \cap Rewrites # {} THEN "list" ELSE "write"
       /\ UNCHANGED <<git, queue, eligible, kept, batch, origins, crashed, failed>>

\* A missing rewrite in the same worktree makes that worktree busy.
ListAgain == /\ step = "list"
             /\ step' = IF (queue \cap Rewrites) \ batch # {} THEN "hold" ELSE "write"
             /\ UNCHANGED <<git, queue, eligible, kept, batch, origins, crashed, failed>>
Hold == /\ step = "hold" /\ kept' = kept \cup batch
        /\ step' = "look" /\ batch' = {}
        /\ UNCHANGED <<git, queue, eligible, origins, crashed, failed>>

\* The 5.4 rule for the single session. An amend taken by itself copies
\* the marker of T. With the rebase, only the real origins count.
Added == IF "rebase" \in batch THEN Real
         ELSE IF {"commit", "amend"} \subseteq batch THEN {"T"} ELSE {}
Write == /\ step = "write"
         /\ origins' = origins \cup Added /\ step' = "remove"
         /\ UNCHANGED <<git, queue, eligible, kept, batch, crashed, failed>>
\* Consume ordinary events before rebase. On a removal failure, keep the
\* failed event and any rebase in the worktree until the next drain.
Ordinary == batch \ {"rebase"}
First == IF Ordinary # {} THEN Ordinary ELSE batch
Resume(left) == /\ batch' = left
                /\ step' = IF left = {} THEN "look" ELSE "remove"
Remove == /\ step = "remove"
          /\ \E e \in First : /\ queue' = queue \ {e} /\ Resume(batch \ {e})
          /\ UNCHANGED <<git, eligible, kept, origins, crashed, failed>>
FailedRemoval == /\ step = "remove" /\ ~failed /\ failed' = TRUE
                 /\ \E e \in First :
                      LET stays == batch \cap {e, "rebase"}
                      IN /\ kept' = kept \cup stays /\ Resume(batch \ stays)
                 /\ UNCHANGED <<git, queue, eligible, origins, crashed>>

\* A later command or the drain started by post-rewrite has no cut or
\* busy answers of its predecessor. Killing a drain also forgets its batch.
Restart == /\ step' = "look" /\ batch' = {} /\ kept' = {} /\ eligible' = Events
           /\ UNCHANGED <<git, queue, origins, failed>>
NextDrain == /\ step = "look" /\ queue # {} /\ Available = {}
             /\ Restart /\ UNCHANGED crashed
Crash == /\ step # "look" /\ ~crashed /\ Restart /\ crashed' = TRUE
Finished == /\ git = "free" /\ queue = {} /\ UNCHANGED vars
Work == Look \/ Ask \/ ListAgain \/ Hold \/ Write \/ Remove \/ NextDrain
Next == PostRewrite \/ EndRebase \/ Work \/ FailedRemoval \/ Crash \/ Finished

\* For progress only, Git finishes its successful rebase and commands
\* keep coming (5.1 "A drain ends"). No such assumption is needed for safety.
Spec == Init /\ [][Next]_vars /\ WF_vars(PostRewrite) /\ WF_vars(EndRebase) /\ WF_vars(Work)

TypeOK == /\ git \in {"busy", "posted", "free"}
          /\ queue \subseteq Events /\ eligible \subseteq Events
          /\ kept \subseteq queue /\ batch \subseteq Available
          /\ step \in {"look", "ask", "list", "hold", "write", "remove"}
          /\ origins \subseteq (Real \cup {"T"}) /\ crashed \in BOOLEAN /\ failed \in BOOLEAN
OnlyRealOrigins == origins \subseteq Real
EveryOriginArrives == <>(queue = {} /\ Real \subseteq origins)
=============================================================================
