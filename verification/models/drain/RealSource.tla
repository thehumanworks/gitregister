----------------------------- MODULE RealSource -----------------------------
\* ARCHITECTURE 5.1, 5.4, D105, REQ-LINEAGE-001, REQ-CAPTURE-009.
\* Companion to Squash. Start after the second look, with a quiet worktree
\* and one batch. Project seed 45264 (size 25) onto one session of A2 and
\* the two files that determine its origin on A0. B1 is absent, has no
\* recorded link and no reflog. The rebase A2 -> B1 brings the session.
\* A3 -> A0 makes A0 a squash target but brings no such session. A0 -> A2
\* closes the cycle. Keep this background fixed whenever the amend runs:
\* dropping an incoming edge can mask the bad origin. We check retention,
\* not graph traversal or the availability of the other pairs.
\*
\* "witness" is the rebase B1 -> B1, A2 -> A2. It contributes no link.
\* "amend" includes B1 -> A0. The first round may lack room for its old
\* commit. One process death and one failed file operation, in either
\* order, suffice to separate carried information from disk. Store
\* failures can exhaust the three tries. After a complete move to failed/
\* we also allow one full restoration. A split chain in failed/, partial
\* repair, concurrent new hooks, corruption and power loss are outside this
\* live-queue check. Drain and Squash cover scheduling and the second look.
\* Like them this checks a bounded design, not the code or Git itself.
\*
\* TLC, one worker, 631 generated, 378 distinct states, depth 33.
\* Mutation                                    Violation             Trace states
\* Count three tries for one failure             TypeOK                          3
\* Look retires the witness despite no room      OnlyAmendOrigin                 6
\* WriteFailed forgets to hold the witness       AmendHasWitness                 4
\* Move to failed/ in arbitrary order            AmendHasWitness                10
\* Wake never makes the old commit due           EveryAmendDecided       4, back to 3
\* Amend waits for the witness to retire         EveryAmendDecided       4, back to 3

EXTENDS Naturals
Events == {"amend", "witness"}
VARIABLES queue, aside, ready, carried, step, batch, tries, origins,
          crashed, failed, repaired
vars == <<queue, aside, ready, carried, step, batch, tries, origins,
          crashed, failed, repaired>>

Init == /\ queue = Events /\ aside = {}
        /\ ready \in BOOLEAN /\ carried = FALSE
        /\ step = "look" /\ batch = {} /\ tries = 0 /\ origins = {}
        /\ crashed = FALSE /\ failed = FALSE /\ repaired = FALSE

\* 5.1: plan both together when the old commit is due. A witness waits
\* with an undecided amend. This is a hold on retirement, not on copying.
Hold(done) == IF "amend" \in queue \ done THEN done \ {"witness"} ELSE done
Look == /\ step = "look" /\ queue # {}
        /\ carried' = (carried \/ "witness" \in queue)
        /\ IF ready /\ "amend" \in queue
              THEN /\ step' = "write" /\ batch' = queue
              ELSE /\ step' = "delete" /\ batch' = Hold(queue \ {"amend"})
        /\ UNCHANGED <<queue, aside, ready, tries, origins, crashed, failed, repaired>>

\* 5.4: with a known rebase input the last hop is the origin. Otherwise
\* the absent intermediate is unseen and the planner walks back to A2.
Write == /\ step = "write"
         /\ origins' = origins \cup {IF carried THEN "B1" ELSE "A2"}
         /\ step' = "delete"
         /\ UNCHANGED <<queue, aside, ready, carried, batch, tries, crashed, failed, repaired>>

\* 5.1: a late ledger failure affects the amend, not the no-op. Recheck
\* the hold after the write. On the third failure move the chain together.
WriteFailed == /\ step = "write"
               /\ IF tries < 2
                     THEN /\ tries' = tries + 1 /\ step' = "delete"
                          /\ batch' = Hold(batch \ {"amend"})
                     ELSE /\ tries' = 0 /\ step' = "move" /\ batch' = batch
               /\ UNCHANGED <<queue, aside, ready, carried, origins, crashed, failed, repaired>>

\* D105: one file per operation, amend before rebase, for both dispositions.
Removing == step \in {"delete", "move"} /\ batch # {}
First == IF "amend" \in batch THEN {"amend"} ELSE batch
Retire == /\ Removing
          /\ \E e \in First :
               /\ queue' = queue \ {e} /\ batch' = batch \ {e}
               /\ aside' = IF step = "move" THEN aside \cup {e} ELSE aside
          /\ UNCHANGED <<ready, carried, step, tries, origins, crashed, failed, repaired>>
RemovalFailed == /\ Removing /\ ~failed /\ failed' = TRUE
                 /\ batch' = {} \* keep the failed file and its witness
                 /\ UNCHANGED <<queue, aside, ready, carried, step, tries, origins, crashed, repaired>>

\* 5.1: more room or a retry. The next turn or a different drain loses the
\* old observations. Only another round under the lock can keep them.
Wake == /\ step \in {"delete", "move"} /\ batch = {} /\ queue # {}
        /\ step' = "look" /\ ready' = TRUE /\ carried' \in {FALSE, carried}
        /\ UNCHANGED <<queue, aside, batch, tries, origins, crashed, failed, repaired>>
Crash == /\ step # "look" /\ ~crashed /\ crashed' = TRUE
         /\ step' = "look" /\ batch' = {} /\ carried' = FALSE
         /\ UNCHANGED <<queue, aside, ready, tries, origins, failed, repaired>>
Repair == /\ queue = {} /\ aside = Events /\ ~repaired
          /\ queue' = aside /\ aside' = {} /\ repaired' = TRUE
          /\ step' = "look" /\ carried' = FALSE
          /\ UNCHANGED <<ready, batch, tries, origins, crashed, failed>>
Finished == /\ queue = {} /\ UNCHANGED vars

\* As in Squash, commands recur and eventually get the lock. The queue
\* stops changing from outside and the old commit eventually gets room.
\* Repair is optional. No fairness is needed for the safety checks.
Work == Look \/ Write \/ WriteFailed \/ Retire \/ Wake
Next == Work \/ Crash \/ RemovalFailed \/ Repair \/ Finished
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

TypeOK == /\ queue \subseteq Events /\ aside \subseteq Events /\ queue \cap aside = {}
          /\ ready \in BOOLEAN /\ carried \in BOOLEAN /\ tries \in 0..2
          /\ step \in {"look", "write", "delete", "move"} /\ batch \subseteq queue
          /\ origins \subseteq {"A2", "B1"}
          /\ crashed \in BOOLEAN /\ failed \in BOOLEAN /\ repaired \in BOOLEAN
AmendHasWitness == "amend" \in queue => "witness" \in queue
OnlyAmendOrigin == origins \subseteq {"B1"}
EveryAmendDecided == <>[](queue = {} /\ ("B1" \in origins \/ "amend" \in aside))
=============================================================================
