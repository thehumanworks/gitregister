--------------------------- MODULE SourceBatches -----------------------------
\* ARCHITECTURE 5.1, 5.4, D105, REQ-LINEAGE-001, REQ-CAPTURE-009.
\* Extend RealSource to the cut through the ordered list of rewrite pairs.
\* W is a rebase T -> T and x -> X, M an amend T -> N. For one session
\* a -> T feeds the missing T and b -> N makes N a squash target. Only a
\* brings this session. Losing W changes the origin from T to a. These
\* background edges are fixed as in RealSource. C follows the first event
\* (X -> Y for W, N -> Y for M). U is unrelated. W or M sorts first, the
\* other in any later position. A slot stands for enough pairs to fill one
\* or half a batch, including any padding files.
\* In particular with one slot even the two partners never fit at once
\* unless held events give up their places. This is not a new file limit.
\*
\* Start with two failures on the first event, or its neighbor C. The old
\* failed write and a later hook are before the first look here. The
\* worktree is now quiet. Both sides are known through the full listing,
\* even beyond the extra file the host gives to core. An eligible partner
\* wakes the other (ordinary resting can expire after 60 s). A crash can
\* lose a place or interrupt moves. Only one crash and one last failure:
\* RealSource checks repeated writes, file errors and retry after repair.
\* We check the bounded design, not Git, byte sizes or the Rust code.
\*
\* TLC, one worker, 6,680 generated, 4,286 distinct states, depth 25.
\* Mutation                                   Violation             Trace states
\* Leave three attempts on a last failure       TypeOK                          3
\* Ignore an overflow rebase                    OnlyJointAttempts               2
\* Rest one file without its chain              OnlyJointAttempts               2
\* Clear the count on a held event              KeepTheCount                    3
\* No hold on W and force the third failure     OnlyRealOrigin                  7
\* Charge waiting files against the limit       EveryBatchDrains        3, back to 1

EXTENDS Naturals, FiniteSets
Pair == {"W", "M"}
Chain == Pair \cup {"C"}
Events == Chain \cup {"U"}
VARIABLES first, last, cap, risk, queue, free, stale, step, idle, left,
          aside, counted, failed, crashed, origins
params == <<first, last, cap, risk>>
vars == <<params, queue, free, stale, step, idle, left, aside, counted,
          failed, crashed, origins>>

Init == /\ first \in Pair /\ last \in 2..4 /\ cap \in {1, 2}
        /\ risk \in {first, "C"}
        /\ queue = Events /\ free = {} /\ stale = {}
        /\ step = "look" /\ idle = {} /\ left = {} /\ aside = {}
        /\ counted = 2 /\ failed = FALSE /\ crashed = FALSE /\ origins = {}

\* 5.1: an event that already waited does not take a place on either
\* listing. Stop at the first charged event that does not fit.
\* Put U beside the cut too, so that resting the whole batch is observable.
Neighbor == IF risk = first /\ last = 4 THEN "U" ELSE "C"
Rank(e) == CASE e = first -> 1
             [] e \in Pair -> last
             [] e = Neighbor -> IF last = 2 THEN 3 ELSE 2
             [] OTHER -> IF last = 4 THEN 3 ELSE 4
Before(e) == {f \in queue \ free : Rank(f) < Rank(e)}
Batch == {e \in queue : Cardinality(Before(e)) + (IF e \in free THEN 0 ELSE 1) <= cap}
Beyond == queue \ Batch
Connected(s) == IF s # {} THEN Chain \cap Batch ELSE {}

\* The host remembers replacements it read past the extra file while
\* holding the lock. An old summary alone cannot hold a complete batch.
Outside == Beyond \cup stale
Barred == {e \in Pair \cap Batch : (Pair \ {e}) \cap Outside # {}}
Rest == IF Beyond # {} THEN Connected(Barred) ELSE {}
Look == /\ step = "look" /\ queue # {}
        /\ step' = "plan" /\ idle' = Rest
        /\ stale' = stale \cup {e \in Beyond : Cardinality(Before(e)) > cap}
        /\ UNCHANGED <<params, queue, free, left, aside, counted, failed, crashed, origins>>

\* 5.1: an idle chain costs no attempt, including when its neighbor has
\* already failed twice. Other admitted events take their normal turn.
\* Counted tracks the attempts until the last failure. Its value after
\* a successful retirement has no effect on later scheduling.
Active == Batch \ idle
Plan == /\ step = "plan"
        /\ \E bad \in BOOLEAN :
             /\ bad => (risk \in Active /\ counted = 2)
             /\ failed' = (failed \/ bad)
             /\ counted' = IF bad THEN 0 ELSE counted
             /\ aside' = IF bad THEN Active \cap Chain ELSE {}
             /\ origins' = IF ~bad /\ "M" \in Active
                              THEN origins \cup {IF "W" \in queue THEN "T" ELSE "a"}
                              ELSE origins
        /\ left' = Active /\ step' = "retire" /\ free' = idle
        /\ UNCHANGED <<params, queue, stale, idle, crashed>>

\* D105 and RealSource: delete or move the amend before the rebase.
\* The live queue loses one file at a time. A set-aside is terminal here.
FirstOut == IF "M" \in left THEN {"M"} ELSE left
Retire == /\ step = "retire" /\ left # {}
          /\ \E e \in FirstOut :
               /\ queue' = queue \ {e} /\ left' = left \ {e} /\ aside' = aside \ {e}
          /\ UNCHANGED <<params, free, stale, step, idle, counted, failed, crashed, origins>>

\* 5.1: same lock or a cooperative turn. Only the place has to survive.
Again == /\ step = "retire" /\ left = {} /\ queue # {}
         /\ step' = "look" /\ stale' \in {stale, {}} /\ idle' = {}
         /\ UNCHANGED <<params, queue, free, left, aside, counted, failed, crashed, origins>>
Crash == /\ step # "look" /\ ~crashed /\ crashed' = TRUE
         /\ step' = "look" /\ free' = {} /\ stale' = {} /\ idle' = {}
         /\ left' = {} /\ aside' = {}
         /\ UNCHANGED <<params, queue, counted, failed, origins>>
Finished == /\ queue = {} /\ UNCHANGED vars

\* A later drain takes up interrupted work. No fairness for safety.
Work == Look \/ Plan \/ Retire \/ Again
Next == Work \/ Crash \/ Finished
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

TypeOK == /\ first \in Pair /\ last \in 2..4 /\ cap \in {1, 2}
          /\ risk \in {first, "C"} /\ queue \subseteq Events /\ free \subseteq queue
          /\ stale \subseteq Events /\ step \in {"look", "plan", "retire"}
          /\ idle \subseteq queue /\ left \subseteq queue /\ aside \subseteq left
          /\ counted \in {0, 2} /\ failed \in BOOLEAN /\ crashed \in BOOLEAN
          /\ origins \subseteq {"T", "a"}
OnlyJointAttempts ==
    step = "plan" =>
      /\ "U" \notin idle
      /\ Pair \subseteq queue => (Pair \subseteq Active \/ Pair \cap Active = {})
      /\ (Pair \subseteq queue /\ ~(Pair \subseteq Batch)) =>
            (Active \cap Chain = {})
KeepTheCount == ~failed => counted = 2
OnlyRealOrigin == origins \subseteq {"T"}
EveryBatchDrains == <>(queue = {} /\ (failed \/ "T" \in origins))
=============================================================================
