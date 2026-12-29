------------------------------ MODULE Watching ------------------------------
\* ARCHITECTURE 5.1, 5.2 "Decided again" and 5.6, FORMATS 6. M7-5 items
\* 42 and 48. One commit waits for one open session without hook news.
\* A previous capture is longer than the current file (which could be
\* empty). A single further write supplies the evidence for the commit.
\* A session's own marker names it, or the decision found the session
\* through an earlier marker. One row represents the edge of the bounded
\* set of watches. Full includes a claim on the last room in the 1 MiB
\* file. A full set must not disable the existing marker fallback.
\*
\* The words short and whole stand for distinct observations of the files
\* (path, size and mtime, never contents). An observation is an opaque tag,
\* not a path. Assume changes in those facts are visible. No other writer
\* changes a file back to the same metadata. The old capture itself is not
\* usable for a link. The only new proof of a link is the whole file.
\*
\* One turn can lose its reading of tried (including a newer format) and
\* must then leave that file alone. The observation is written with its
\* decision, after the store and before the cache. An import's invalidate
\* step also forgets the watches. Locks serialize state replacement with
\* purge and import. See Announce for the limits without locks.
\* There can be one killed turn. As for Drain, eventually a compatible
\* drain runs, its state is readable, and a pause ends. No one has to
\* enlarge the watch budget. The ordinary one-day fallback for an
\* unmarked session beyond that budget is not modelled.
\* Mutation                                      Property            First failure
\* Use an unknown phase on an unreadable turn    TypeOK              state 2
\* Reset unrelated tries on a filesystem move    RetryCountStays     state 2
\* Leave the watch on a locked purge             NoPrivateEvidence   state 7
\* Save the current, possibly unread file stat   OnlyConsidered      state 6
\* Suppress a watch despite room                 NoRepeat            state 5
\* Suppress the explicit marker fallback         NoLostMarker        state 5
\* Reset an unreadable decision                  UnknownStays        state 10
\* Ignore changes to an active watch             GrowthIsHeard       state 10, stuttering
EXTENDS FiniteSets
VARIABLES named, room, locked, tries, policy, phase, file, observed, watch, queue,
          stored, linked, stopped, blind, imported
vars == <<named, room, locked, tries, policy, phase, file, observed, watch, queue,
          stored, linked, stopped, blind, imported>>

Files == {"short", "whole"}
Tags == Files \cup {"absent"}
Allowed == policy = "open"
Init == /\ locked = TRUE /\ tries = 1
        /\ named \in BOOLEAN /\ room \in BOOLEAN
        /\ policy \in {"open", "paused", "excluded"}
        /\ phase = "idle" /\ file = "short" /\ observed = "absent"
        /\ watch = "absent" /\ queue = "new"
        /\ stored = FALSE /\ linked = FALSE
        /\ stopped = FALSE /\ blind = "possible" /\ imported = FALSE

\* The explicit marker compares with the last capture when no watch fits.
Active == locked /\ watch # "absent"
Changed == IF Active THEN file # watch ELSE named
Due == queue = "new" \/ (queue = "wait" /\ Changed)

\* A different machine can encounter a filesystem without locks. A note
\* from a previous machine then has no effect under the lock. The cheap
\* pre-lock look can still provoke a harmless round. The next ordinary
\* replacement discards the dormant row. A lockless purge never rewrites
\* another drain's counts. The unrelated failure count 1 must survive.
Move == /\ phase = "idle" /\ locked /\ locked' = FALSE
        /\ UNCHANGED <<named, room, tries, policy, phase, file, observed,
                       watch, queue, stored, linked, stopped, blind, imported>>

Grow == /\ file = "short" /\ file' = "whole"
        /\ UNCHANGED <<named, room, locked, tries, policy, phase, observed, watch,
                       queue, stored, linked, stopped, blind, imported>>

Resume == /\ policy = "paused" /\ policy' = "open"
          /\ UNCHANGED <<named, room, locked, tries, phase, file, observed, watch,
                         queue, stored, linked, stopped, blind, imported>>

\* A successful purge, including removal of the local state. There is no
\* new session event, and the marker cannot link the purged conversation.
Purge == /\ phase = "idle" /\ policy \in {"open", "paused"}
         /\ policy' = "purged" /\ stored' = FALSE /\ linked' = FALSE
         /\ watch' = IF locked THEN "absent" ELSE watch
         /\ queue' = IF queue = "done" THEN queue ELSE "new"
         /\ UNCHANGED <<named, room, locked, tries, phase, file, observed, stopped, blind, imported>>

Tell == /\ locked /\ ~imported /\ phase = "idle" /\ Allowed /\ queue = "wait"
        /\ imported' = TRUE /\ watch' = "absent" /\ queue' = "new"
        /\ UNCHANGED <<named, room, locked, tries, policy, phase, file, observed,
                       stored, linked, stopped, blind>>

Begin == /\ phase = "idle" /\ policy # "paused" /\ Due
         /\ phase' = "read"
         /\ UNCHANGED <<named, room, locked, tries, policy, file, observed, watch,
                        queue, stored, linked, stopped, blind, imported>>

\* A failed read may run a drain but grants no right to change tried.
Unreadable == /\ queue # "done" /\ phase = "idle" /\ policy # "paused" /\ blind = "possible"
              /\ phase' = "read" /\ blind' = "now"
              /\ UNCHANGED <<named, room, locked, tries, policy, file, observed, watch,
                             queue, stored, linked, stopped, imported>>

Read == /\ phase = "read" /\ phase' = "store"
        /\ observed' = IF Allowed THEN file ELSE "absent"
        /\ UNCHANGED <<named, room, locked, tries, policy, file, watch, queue, stored,
                       linked, stopped, blind, imported>>

Store == /\ phase = "store" /\ phase' = "save"
         /\ stored' = (stored \/ observed = "whole")
         /\ linked' = (linked \/ observed = "whole")
         /\ UNCHANGED <<named, room, locked, tries, policy, file, observed, watch, queue,
                        stopped, blind, imported>>

\* A short or only-begun file was considered, but there is no capture to
\* replace. The marker check uses the observed facts, never a later stat.
Save == /\ phase = "save" /\ phase' = "cache"
        /\ IF blind = "now"
              THEN UNCHANGED <<watch, queue>>
              ELSE /\ queue' = IF observed = "short" THEN "wait" ELSE "done"
                   /\ watch' = IF observed = "short" /\ room /\ locked THEN observed ELSE "absent"
        /\ UNCHANGED <<named, room, locked, tries, policy, file, observed, stored, linked,
                       stopped, blind, imported>>

\* Whether or not the cache is written, it still describes a previous
\* capture when the file was short. It is not the observation of a turn.
Return == /\ phase' = "idle" /\ observed' = "absent"
          /\ blind' = IF blind = "now" THEN "spent" ELSE blind
          /\ UNCHANGED <<named, room, locked, tries, policy, file, watch, queue,
                         stored, linked, imported>>
Finish == /\ phase = "cache" /\ Return /\ UNCHANGED stopped
Crash == /\ ~stopped /\ phase # "idle" /\ Return /\ stopped' = TRUE
Run == Begin \/ Read \/ Store \/ Save \/ Finish
Next == Move \/ Grow \/ Resume \/ Purge \/ Tell \/ Unreadable \/ Crash \/ Run
        \/ (phase = "idle" /\ ~Due /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars /\ WF_vars(Run) /\ WF_vars(Resume)

TypeOK == /\ locked \in BOOLEAN /\ tries \in {0,1,2}
          /\ named \in BOOLEAN /\ room \in BOOLEAN
          /\ policy \in {"open", "paused", "excluded", "purged"}
          /\ phase \in {"idle", "read", "store", "save", "cache"}
          /\ file \in Files /\ observed \in Tags /\ watch \in Tags
          /\ queue \in {"new", "wait", "done"}
          /\ stored \in BOOLEAN /\ linked \in BOOLEAN
          /\ stopped \in BOOLEAN /\ blind \in {"possible", "now", "spent"}
          /\ imported \in BOOLEAN

RetryCountStays == tries = 1
NoPrivateEvidence == ~Allowed => ~linked /\ ~stored /\ ~Active
OnlyConsidered == Active => room /\ queue = "wait" /\ watch = "short"
NoRepeat == (locked /\ room /\ Allowed /\ queue = "wait" /\ file = "short") => ~Due
NoLostMarker == (named /\ queue = "wait" /\ ~Active) => Due
UnknownStays == [][(phase = "save" /\ blind = "now") => UNCHANGED <<watch,queue>>]_vars
Covered == (locked /\ room) \/ named
GrowthIsHeard == (Allowed /\ Covered /\ file = "whole") ~> (linked \/ ~Allowed \/ ~Covered)
=============================================================================
