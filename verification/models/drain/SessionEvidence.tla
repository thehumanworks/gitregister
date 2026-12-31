------------------------- MODULE SessionEvidence -------------------------
\* M7-5 items 106 and 107. ARCHITECTURE 5.1, 5.2 and 5.3, FORMATS 6,
\* D66, REQ-CAPTURE-009 and REQ-LINK-008.
\*
\* Two projections of one round under the register lock. A marker has
\* identified a child. A SubagentStop of it or a confirmed parent end can
\* close it. Or a commit is made by hand in a second worktree. The session's
\* hook knows only the first. A redacted edit or shell working directory
\* identifies the second without adding a directory to session state.
\*
\* One child, one parent and an unrelated parent suffice for the equality
\* test. Old and newer stand for times on either side of the end. One
\* failed state write or kill, then a later drain, shows a stale retry. A
\* purge and a newer event can take place before the lock, or after a
\* retry. Drain.tla covers scheduling, failures elsewhere and late events.
\* Here the files, once chosen, are usable. A parent link is established
\* by the child's redacted facts. No parent relation is guessed.
\*
\* Two worktrees and an outside path distinguish candidate scope. The
\* model uses a path classification, not path parsing, and a single
\* available cache slot to show an over-budget entry. In the product the
\* facts, input and number of candidates are bounded. The candidate here
\* is in the time window and fits the limit. A candidate alone is no link.
\*
\* TLC, one worker, 220 generated, 144 distinct states, depth 6.
\* Mutation                                   Violation             Trace states
\* Notify enters an unknown phase              TypeOK                          2
\* Write never checks the child's state        OnlyKnownChildEnds              3
\* ReadFacts also takes stale entries          OnlyDirectEvidence              2
\* Commit keeps the inferred directory         NoAdditionalScope               3
\* Write ignores a confirmed parent end        EveryCaseIsDecided              6 (stutter)
EXTENDS Naturals, FiniteSets

Ends == {"hook", "parent", "unrelated"}
Facts == {"live", "cache", "stale", "excluded", "overBudget"}
Routes == {"sideEdit", "sideCall", "ambiguous", "outside"}
Children == {"old", "gone", "newer", "moved"}
VARIABLES source, path, child, step, queued, closed, retried, dirs, inferred
vars == <<source, path, child, step, queued, closed, retried, dirs, inferred>>

Init ==
    /\ \/ /\ source \in Ends /\ path = "outside"
          /\ child \in {"old", "gone"} /\ step = "notify"
       \/ /\ source \in Facts /\ path \in Routes
          /\ child = "gone" /\ step = "read"
    /\ queued = FALSE /\ closed = FALSE /\ retried = FALSE
    /\ dirs = {"main"} /\ inferred = {}

\* A hook always queues the parent's Stop. Its child-end is conditional
\* on the child state file being present. An ordinary parent End carries
\* no separate child event. The next decision looks at the known family.
Notify ==
    /\ step = "notify" /\ step' = "lock"
    /\ queued' = (source = "hook" /\ child # "gone")
    /\ UNCHANGED <<source, path, child, closed, retried, dirs, inferred>>

\* A purge removes the file, the child resumes, or the path changes,
\* between the hook and this decision. A stale event can still be queued.
Change ==
    /\ step = "lock" /\ child = "old"
    /\ child' \in {"gone", "newer", "moved"} /\ closed' = FALSE
    /\ UNCHANGED <<source, path, step, queued, retried, dirs, inferred>>

\* The lock covers the check and the state write. A child-end needs its
\* own known session, path and time. A parent end needs a positive relation
\* to the version of the child being examined, and the time check.
Write ==
    /\ step = "lock" /\ step' = "retire"
    /\ closed' = (child = "old" /\ (queued \/ source = "parent"))
    /\ UNCHANGED <<source, path, child, queued, retried, dirs, inferred>>

\* Before a successful write, a retry has the same file. After a kill
\* following the write, the repeated end is idempotent.
Retry ==
    /\ step \in {"lock", "retire"} /\ ~retried
    /\ retried' = TRUE /\ step' = "lock"
    /\ UNCHANGED <<source, path, child, queued, closed, dirs, inferred>>
Retire ==
    /\ step = "retire" /\ step' = "done" /\ queued' = FALSE
    /\ UNCHANGED <<source, path, child, retried, closed, dirs, inferred>>

\* Current facts only. A cache entry can be stale, excluded, or beyond
\* this round's allowance. Only explicit paths in the innermost worktree
\* are evidence. There is no filesystem lookup of such a path here.
ReadFacts ==
    /\ step = "read" /\ step' = "commit"
    /\ inferred' = IF source \in {"live", "cache"} /\ path \in {"sideEdit", "sideCall"}
                  THEN {"side"} ELSE {}
    /\ UNCHANGED <<source, path, child, queued, closed, retried, dirs>>
\* A real hook can still use the last directory slot. The inferred set
\* is transient and is never written to the state or used for sharing.
Commit ==
    /\ step = "commit" /\ step' = "done"
    /\ dirs' = dirs \cup {"last"}
    /\ UNCHANGED <<source, path, child, queued, closed, retried, inferred>>

Work == Notify \/ Write \/ Retire \/ ReadFacts \/ Commit
Finished == step = "done" /\ UNCHANGED vars
Next == Work \/ Retry \/ Change \/ Finished
\* A successful later drain eventually runs. No fairness on failures.
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

TypeOK ==
    /\ source \in Ends \cup Facts /\ path \in Routes /\ child \in Children
    /\ step \in {"notify", "lock", "retire", "read", "commit", "done"}
    /\ queued \in BOOLEAN /\ closed \in BOOLEAN /\ retried \in BOOLEAN
    /\ dirs \subseteq {"main", "side", "last"} /\ inferred \subseteq {"side"}
OnlyKnownChildEnds == closed => child = "old" /\ source \in {"hook", "parent"}
OnlyDirectEvidence == "side" \in inferred => source \in {"live", "cache"} /\ path \in {"sideEdit", "sideCall"}
NoAdditionalScope == "side" \notin dirs /\ Cardinality(dirs) <= 2
Decided ==
    /\ step = "done"
    /\ (source \in {"hook", "parent"} /\ child = "old" => closed)
    /\ (source \in {"live", "cache"} /\ path \in {"sideEdit", "sideCall"} => "side" \in inferred)
EveryCaseIsDecided == <>Decided
=============================================================================
