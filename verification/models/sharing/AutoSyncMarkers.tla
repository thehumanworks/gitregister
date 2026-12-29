-------------------------- MODULE AutoSyncMarkers --------------------------
(* D103, ARCHITECTURE 5.1 ("The order of repair"), 5.5 ("Auto"), M7-5 item 141.
   REQ-QUERY-009, REQ-SYNC-008, REQ-STORE-007. A repair combines clearable pushed
   markers of an unshared or absent remote. It cannot know what a sync read
   before its drain. A new name must be in the queue before any original goes.

   One remote suffices: all decisions, borrowed from AutoSync.tla, are per name.
   Count = 3 lets a push finish during the replacement of the first two, with a
   sync that might already have read some of the originals and with settings
   changing in either direction. An unknown setting counts as shared. A name
   represents a distinct immutable file, with 0 reserved for a fresh name.
   Existing files can themselves stand for earlier repairs. A failed write or
   crash can leave a duplicate, whose next repair sees the same initial shape.

   The only pushes a repair can touch are those a successful sync may clear.
   A pusher that is gone, or a passed age limit in D103, makes a marker eligible.
   Starting a push later has the same effect as making one eligible later:
   until then its marker cannot be touched. The rules for the time and who
   pushes are in AutoSync. Its rule for a successful drain and completion is
   the only one that authorises a sync to delete. Thus publications, failures,
   retries, kills of the sync and deaths of a remote need no action here:
   a successful run sees any subset of eligible names before its drain and
   removes any subset of those after success. We check every prefix, including
   between file deletions. Progress is conditional on a run completing: there
   is no fairness assumption on the person ever running repair or sync.

   One worker, Count = 3. 124,052 generated, 28,620 distinct states, depth 13.
   In individual copies each injection violates the named invariant in this many states:
     Create a name outside the set             TypeOK                     3
     Choose all names, even live ones          LivePushesStay             4
     Ignore the sharing setting                SharedIsUntouched          3
     Allow only one original                   ASingletonIsNotRewritten   3
     Remove before publishing                  AWaitingPushIsShown        4
     Stop after one unlink                     OneFileSuffices            5
     Keep a copy if every original went        NoDuplicateAfterASync      6
*)
EXTENDS Naturals, FiniteSets

CONSTANT Count
Pushes == 1 .. Count
Fresh == 0
Names == Pushes \cup {Fresh}

VARIABLES eligible, shared, mark, pc, seen, chosen, todo, failed, made, claimed,
          reads, clear, handled
profile == <<eligible, shared>>
repair == <<pc, seen, chosen, todo, failed, made, claimed>>
sync == <<reads, clear, handled>>
vars == <<profile, mark, repair, sync>>

Init ==
  /\ eligible \in SUBSET Pushes /\ shared \in BOOLEAN /\ mark = Pushes
  /\ pc = "look" /\ seen = FALSE /\ chosen = {} /\ todo = {}
  /\ failed = {} /\ made = FALSE /\ claimed = FALSE
  /\ reads = FALSE /\ clear = {} /\ handled = {}

\* The pusher is gone or the wait in D103 has elapsed.
Ready(p) ==
  /\ p \notin eligible /\ eligible' = eligible \cup {p}
  /\ UNCHANGED <<shared, mark, repair, sync>>

\* Sharing can be turned on or off between any two calls.
Change ==
  /\ shared' = ~shared
  /\ UNCHANGED <<eligible, mark, repair, sync>>

\* Only eligible names that repair itself read, only an unshared remote
\* and only when there are at least two. The settings apply at this look.
Look ==
  /\ pc = "look" /\ seen' = shared /\ chosen' = mark \cap eligible
  /\ pc' = IF ~shared /\ Cardinality(chosen') >= 2 THEN "write" ELSE "done"
  /\ UNCHANGED <<profile, mark, todo, failed, made, claimed, sync>>

\* Create without replacing. Nobody who started earlier can have seen this name.
Write ==
  /\ pc = "write" /\ pc' = "taking" /\ todo' = chosen /\ made' = TRUE
  /\ mark' = mark \cup {Fresh}
  /\ UNCHANGED <<profile, seen, chosen, failed, claimed, sync>>

\* One original goes. It may already be gone after a successful sync, or deletion can fail.
Take(p) ==
  /\ pc = "taking" /\ p \in todo /\ todo' = todo \ {p}
  /\ \/ /\ claimed' = (claimed \/ p \in mark) /\ mark' = mark \ {p}
        /\ UNCHANGED failed
     \/ /\ failed' = failed \cup {p}
        /\ UNCHANGED <<mark, claimed>>
  /\ UNCHANGED <<profile, pc, seen, chosen, made, sync>>

\* No original was taken by us: a successful sync already cleared every one.
Finish ==
  /\ pc = "taking" /\ todo = {} /\ pc' = "done"
  /\ mark' = IF claimed THEN mark ELSE mark \ {Fresh}
  /\ UNCHANGED <<profile, seen, chosen, todo, failed, made, claimed, sync>>

\* Includes a failed create and a crash at any boundary, also after the final unlink.
Kill ==
  /\ pc \notin {"done", "killed"} /\ pc' = "killed"
  /\ UNCHANGED <<profile, mark, seen, chosen, todo, failed, made, claimed, sync>>

\* AutoSync.ReadsTheMarkersAndDrains. A sync that could not drain cannot clear.
Read ==
  /\ ~reads /\ reads' = TRUE
  /\ clear' \in SUBSET (mark \cap (eligible \cup {Fresh}))
  /\ UNCHANGED <<profile, mark, repair, handled>>

\* AutoSync.Finishes. The push is handled before its marker is removed.
Clear(m) ==
  /\ m \in clear /\ clear' = clear \ {m} /\ mark' = mark \ {m}
  /\ handled' = handled \cup (IF m = Fresh THEN chosen ELSE {m})
  /\ UNCHANGED <<profile, repair, reads>>

Finished == pc \in {"done", "killed"} /\ UNCHANGED vars
Next == \/ Look \/ Write \/ Finish \/ Kill \/ Read \/ Finished \/ Change
        \/ \E p \in Pushes : Ready(p) \/ Take(p)
        \/ \E m \in Names : Clear(m)
Spec == Init /\ [][Next]_vars

TypeOK ==
  /\ eligible \subseteq Pushes /\ chosen \subseteq Pushes /\ todo \subseteq chosen /\ failed \subseteq chosen
  /\ mark \subseteq Names /\ handled \subseteq Pushes /\ clear \subseteq Names
  /\ {shared, seen, made, claimed, reads} \subseteq BOOLEAN
  /\ pc \in {"look", "write", "taking", "done", "killed"}

\* A push that is still under way retains its original, not just its remote's marker.
LivePushesStay == (Pushes \ eligible) \subseteq mark
SharedIsUntouched == seen => ~made
ASingletonIsNotRewritten == made => Cardinality(chosen) >= 2

\* What an earlier sync did not handle stays visible to status and the next sync.
AWaitingPushIsShown ==
  (Pushes \ handled) \subseteq (mark \cup (IF Fresh \in mark THEN chosen ELSE {}))

OneFileSuffices == pc = "done" /\ made => mark \cap chosen \subseteq failed
NoDuplicateAfterASync == pc = "done" /\ ~claimed => Fresh \notin mark
============================================================================
