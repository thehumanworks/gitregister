---------------------------- MODULE Workspaces ----------------------------
\* ARCHITECTURE 5.1, FORMATS 5.5 and 6, D66, D107, REQ-PRIV-004, REQ-CAPTURE-004, REQ-CAPTURE-009.
\* One Antigravity call, two common Git directories. A relative edit is
\* excluded only from the second directory of the first repository.
\* Replace two file publications by one. A concurrent drain can see no
\* event for that repository or the entire set of directories.
\*
\* Paths stand for distinct validated paths. There is no need to model
\* text, names, byte lengths or hashes. "large" is the outcome of the
\* size check on the first event, "lost" a failed publication, "full"
\* an overflow when the new directories are folded into existing state.
\* A file whose name is still temporary is invisible to the queue.
\* "count" is over the hook's global discovery bound. Before discovery
\* nothing can be known about which repositories those paths belonged to.
\* The directories counted here have been identified successfully.
\* No other call, changes to exclusion rules or earlier stored text.
\* The ordinary queue and drain models cover collisions, duplicate
\* deliveries, locks and state writes. Here publication and settlement
\* each move a single file. A reader too old for the new version leaves
\* the event alone. A kill before or after an atomic action suffices.
\* A running hook gets to finish unless killed. Eventually a compatible
\* drain runs, as when somebody asks a question. At most one crash of
\* that drain, including after the capture but before the event goes.
\*
\* Mutation                         Property                           States
\* Hook ends in an unknown state    TypeOK                              2
\* Publish just the first path      OnlyWholeEvents                      3
\* Ignore an excluded edit          NoExcludedCapture                    5
\* Use a state missing a directory  NoExcludedCapture                    5
\* End loop after a refused write   OtherRepositoryStillGetsItsEvent     2 + stutter
\* Drop WF_vars(Run) (in isolation) EveryPublishedEventSettles            8 + stutter
EXTENDS FiniteSets

Repos == {"first", "second"}
Names == {"ordinary", "private", "other"}
Paths(r) == IF r = "first" THEN {"ordinary", "private"} ELSE {"other"}
Kinds == {"ok", "excluded", "large", "lost", "full", "count"}

VARIABLES kind, hook, published, drain, stored, settled, killed
vars == <<kind, hook, published, drain, stored, settled, killed>>

Init == /\ kind \in Kinds
        /\ hook = "first"
        /\ published = [r \in Repos |-> {}]
        /\ drain = "looking"
        /\ stored = {} /\ settled = {} /\ killed = FALSE

Eligible(r) == /\ kind # "count"
               /\ r = "second" \/ kind \notin {"large", "lost"}

\* A refused write in one repository does not break the hook's loop.
Prepare == /\ hook \in Repos
           /\ hook' = IF Eligible(hook)
                          THEN IF hook = "first" THEN "one" ELSE "two"
                          ELSE IF hook = "first" THEN "second" ELSE "done"
           /\ UNCHANGED <<kind, published, drain, stored, settled, killed>>

\* The hook makes one fully encoded file visible under the final name.
Publish == /\ hook \in {"one", "two"}
           /\ LET r == IF hook = "one" THEN "first" ELSE "second" IN
                published' = [published EXCEPT ![r] = Paths(r)]
           /\ hook' = IF hook = "one" THEN "second" ELSE "done"
           /\ UNCHANGED <<kind, drain, stored, settled, killed>>

StopHook == /\ hook \notin {"gone", "done"}
            /\ hook' = "gone"
            /\ UNCHANGED <<kind, published, drain, stored, settled, killed>>

Queue == {r \in Repos : published[r] # {}} \ settled

\* A drain takes an event from one repository. That file never changes.
Read == /\ drain = "looking"
        /\ drain' \in Queue
        /\ UNCHANGED <<kind, hook, published, stored, settled, killed>>

\* A relative path must pass the exclusion test from every directory.
\* A state that had to forget a directory cannot establish this.
Permitted(r) == /\ kind # "excluded" \/ "private" \notin published[r]
                /\ kind # "full" \/ r # "first"

Capture == /\ drain \in Repos
           /\ stored' = IF Permitted(drain) THEN stored \cup {drain} ELSE stored
           /\ drain' = IF drain = "first" THEN "took-one" ELSE "took-two"
           /\ UNCHANGED <<kind, hook, published, settled, killed>>

Settle == /\ drain \in {"took-one", "took-two"}
          /\ settled' = settled \cup {IF drain = "took-one" THEN "first" ELSE "second"}
          /\ drain' = "looking"
          /\ UNCHANGED <<kind, hook, published, stored, killed>>

StopDrain == /\ ~killed /\ drain # "looking"
             /\ killed' = TRUE /\ drain' = "looking"
             /\ UNCHANGED <<kind, hook, published, stored, settled>>

Finished == /\ hook \in {"done", "gone"} /\ Queue = {}
            /\ UNCHANGED vars

Write == Prepare \/ Publish
Run == Read \/ Capture \/ Settle
Next == Write \/ StopHook \/ Run \/ StopDrain \/ Finished
Spec == Init /\ [][Next]_vars /\ WF_vars(Write) /\ WF_vars(Run)

TypeOK == /\ kind \in Kinds
          /\ hook \in Repos \cup {"one", "two", "gone", "done"}
          /\ published \in [Repos -> SUBSET Names]
          /\ drain \in Repos \cup {"looking", "took-one", "took-two"}
          /\ stored \subseteq Repos /\ settled \subseteq Repos /\ killed \in BOOLEAN

OnlyWholeEvents == \A r \in Repos :
    published[r] = {} \/ (Eligible(r) /\ published[r] = Paths(r))
NoExcludedCapture == kind \in {"excluded", "full"} => "first" \notin stored
OtherRepositoryStillGetsItsEvent == <>(hook = "gone" \/ kind = "count" \/ "second" \in stored)
EveryPublishedEventSettles == \A r \in Repos : (published[r] # {}) ~> (r \in settled)
=============================================================================
