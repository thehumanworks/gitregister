---------------------------- MODULE Draft ----------------------------
\* ARCHITECTURE 5.1 Leftovers and 5.6 A clone that a tombstone reaches.
\* D70, D94, D102, D112. REQ-PRIV-002, REQ-PRIV-003, REQ-STORE-007,
\* REQ-VER-007.
\*
\* One receiving clone, one accepted remote ledger with a purge or scrub
\* tombstone for A. The look asked for A and saw no ref. The clone knows
\* nothing else of A. "A" stands for the old content to be removed. A
\* single valid temporary ref is the last one of its session. A ledger
\* draft and a second session B test the name check. B, when present,
\* has a permanent ref too. The empty subset is a fresh clone.
\*
\* Store models which refs may be tidied and what Git keeps. Here a
\* writer was killed after fast-import. With locks, prefetch or a writer
\* ahead of it tidies first. Without locks the draft may age past an hour
\* at any time, so another writer can tidy even between the two reads.
\* No new capture, other evidence, power loss or external changes. Purge
\* and Scrub cover remotes and replacement snapshots. Both kinds of
\* arriving tombstone use the same decision about local evidence here.
\* Two mishaps allow a kill and a failed retry. Bounded design check,
\* not a check of the code, bytes, ref syntax or Git itself.
\*
\* TLC with one worker. Trace lengths in states, including the start.
\* Fault                                        Violation               States
\* Mark also records a ledger draft              TypeOK                      2
\* Drop needs no marker                          EvidenceSurvives            2
\* ReadMark ignores A's marker                   NoteBeforeMerge             7
\* Read marker before refs, concurrent tidy      NoteBeforeMerge             7
\* A kill loses the note before the copy        NoteBeforeMerge             5
\* Any session's marker counts                   NoFileForNothing            5
\* Clean removes all markers                     OtherSessionStays          13
\* Collect straight after a lockless merge       OnlyRepairWithoutLocks      7
\* Clear here leaving the marker                FinishedHereIsGone         12
\* Ask assumes gc removed everything             FinishedHereIsGone         12
\* No fairness on retry                         RetryFinishes               8 (stutter)
EXTENDS Naturals

Sessions == {"A", "B"}
Names == Sessions \cup {"ledger"}
VARIABLES initial, locks, refs, marks, objects, here, ledger, step, seen,
          faults, noted, checked, unsafeGC
world == <<initial, locks>>
disk == <<refs, marks, objects, here, ledger>>
\* noted, checked and unsafeGC only observe the protocol.
history == <<faults, noted, checked, unsafeGC>>
vars == <<world, disk, step, seen, history>>

Init ==
    /\ initial \in SUBSET Names /\ locks \in BOOLEAN
    /\ refs = initial /\ marks = {} /\ objects = initial \cap Sessions
    /\ here = FALSE /\ ledger = "none"
    /\ step = "start" /\ seen = FALSE
    /\ faults = 0 /\ noted = FALSE /\ checked = FALSE /\ unsafeGC = FALSE

\* 5.1. With locks all leftovers go before fetch. A lockless
\* repair --nothing-running takes them even when they are young.
CanTidy == step = "start" \/ (~locks /\ step \in {"read", "note", "copy", "merge", "repair"})

\* D112. Write the empty state/drafts/<id> file before deleting its
\* ref. No file for a ledger. A failed write is a Stop before Mark.
Mark ==
    /\ CanTidy
    /\ \E id \in (refs \cap Sessions) \ marks : marks' = marks \cup {id}
    /\ UNCHANGED <<world, refs, objects, here, ledger, step, seen, history>>

Drop ==
    /\ CanTidy
    /\ \E id \in refs :
        /\ id = "ledger" \/ id \in marks
        /\ refs' = refs \ {id}
    /\ UNCHANGED <<world, marks, objects, here, ledger, step, seen, history>>

\* D70, D112. First list refs, then check the marker. A concurrent
\* tidy can have dropped the ref only after writing the marker.
ReadRefs ==
    /\ step = "start" /\ (refs = {} \/ ~locks)
    /\ step' = "read" /\ seen' = ("A" \in refs)
    /\ UNCHANGED <<world, disk, history>>

ReadMark ==
    /\ step = "read" /\ step' = "note"
    /\ seen' = (seen \/ ("A" \in marks))
    /\ UNCHANGED <<world, disk, history>>

\* 5.6. A cut-short removal continues from its file. An empty
\* clone has no file to write. Model only the local flag of the file.
Note ==
    /\ step = "note" /\ step' = "copy"
    /\ here' = (here \/ seen)
    /\ noted' = (noted \/ here')
    /\ UNCHANGED <<world, refs, marks, objects, ledger, seen, faults, checked, unsafeGC>>

\* D70. Copy first, then the local ledger. On retry an already
\* installed tombstone stays installed.
Copy ==
    /\ step = "copy" /\ step' = "merge"
    /\ ledger' = IF ledger = "none" THEN "copy" ELSE ledger
    /\ UNCHANGED <<world, refs, marks, objects, here, seen, history>>
Merge ==
    /\ step = "merge" /\ ledger' = "local"
    /\ step' = IF ~here THEN "done" ELSE IF locks THEN "gc" ELSE "repair"
    /\ UNCHANGED <<world, refs, marks, objects, here, seen, history>>

\* D94. Here stays after a lockless fetch. Only the person's repair
\* with nobody running may collect. Its leftovers go before the gc.
Repair ==
    /\ step = "repair" /\ refs = {} /\ step' = "repair gc"
    /\ UNCHANGED <<world, disk, seen, history>>

\* 5.6. Git can leave the object behind even on success. A temporary
\* obstacle costs one mishap. Ask the store afterwards in either case.
\* Only the old content of A can be beyond the register's refs here.
Collect ==
    /\ step \in {"gc", "repair gc"} /\ step' = "ask"
    /\ unsafeGC' = (unsafeGC \/ (~locks /\ step # "repair gc"))
    /\ \/ /\ objects' = objects \ {"A"} /\ UNCHANGED faults
       \/ /\ faults < 2 /\ "A" \in objects
          /\ faults' = faults + 1 /\ UNCHANGED objects
    /\ UNCHANGED <<world, refs, marks, here, ledger, seen, noted, checked>>

Ask ==
    /\ step = "ask"
    /\ IF "A" \in objects
       THEN /\ step' = "start" /\ UNCHANGED checked
       ELSE /\ step' = "clean" /\ checked' = TRUE
    /\ UNCHANGED <<world, disk, seen, faults, noted, unsafeGC>>

\* D112. Remove the marker after the check and before clearing here.
Clean ==
    /\ step = "clean" /\ marks' = marks \ {"A"} /\ step' = "clear"
    /\ UNCHANGED <<world, refs, objects, here, ledger, seen, history>>
Clear ==
    /\ step = "clear" /\ here' = FALSE /\ step' = "done"
    /\ UNCHANGED <<world, refs, marks, objects, ledger, seen, history>>

\* A kill or failed step before any write leaves the preceding writes
\* intact. Retry from disk, including after a kill in repair.
Stop ==
    /\ step # "done" /\ faults < 2 /\ faults' = faults + 1
    /\ step' = "start" /\ seen' = FALSE
    /\ UNCHANGED <<world, disk, noted, checked, unsafeGC>>

Work == Mark \/ Drop \/ ReadRefs \/ ReadMark \/ Note \/ Copy \/ Merge
        \/ Repair \/ Collect \/ Ask \/ Clean \/ Clear
Finished == step = "done" /\ UNCHANGED vars
Next == Work \/ Stop \/ Finished
\* After finite failures the user retries the removal (including a scrub
\* when requested) and runs repair --nothing-running if locks are absent.
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

TypeOK ==
    /\ initial \subseteq Names /\ locks \in BOOLEAN /\ refs \subseteq initial
    /\ marks \subseteq (initial \cap Sessions) /\ objects \subseteq Sessions
    /\ here \in BOOLEAN /\ ledger \in {"none", "copy", "local"}
    /\ step \in {"start", "read", "note", "copy", "merge", "repair",
                "gc", "repair gc", "ask", "clean", "clear", "done"}
    /\ seen \in BOOLEAN /\ faults \in 0..2
    /\ noted \in BOOLEAN /\ checked \in BOOLEAN /\ unsafeGC \in BOOLEAN

EvidenceSurvives == "A" \in initial /\ ~checked => "A" \in refs \cup marks
NoteBeforeMerge == (noted \/ (ledger # "none" /\ "A" \in initial)) /\ ~checked => here
NoFileForNothing == "A" \notin initial => ~here /\ "A" \notin marks
OtherSessionStays == "B" \in initial => "B" \in objects /\ "B" \in refs \cup marks
OnlyRepairWithoutLocks == ~unsafeGC
FinishedHereIsGone ==
    ledger = "local" /\ ~here =>
        /\ "A" \notin objects \cup refs \cup marks
        /\ "A" \in initial => checked
RetryFinishes == <>(step = "done" /\ ledger = "local" /\ ~here)
=======================================================================
