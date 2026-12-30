---------------------------- MODULE PushWitness ----------------------------
(* REQ-SYNC-008, REQ-QUERY-009, REQ-VER-007. ARCHITECTURE 5.5 "Auto",
   FORMATS 6 pushed, D103, D110. Which round may enter sync? One remote
   follows a code remote. Check a single round at the boundary of AutoSync,
   either a fresh command or any iteration after Finishes. A previous round
   can be manual or automatic. Even if its old marker survived (blind push,
   failed unlink or incomplete drain), that marker cannot authorise another
   round. Give it a perfectly matching ref and put a deletion and a record
   of an already published commit in the backlog. Even that deletion must
   stay local if a rejected push or dry run leaves no witness.

   Bounded design check. A branch and a tag let one update land without the
   other. An unrelated ref has the desired branch OID. Names and unpeeled
   OIDs are distinct strings, a tuple represents its private digest, and a
   set represents sorted unique digests. Tests must cover the Rust code,
   byte limits, encoding, hashing, peeled tag lines and Git's actual output.
   Observe chooses the visible result after any intervening pushes. A return
   to the old value looks exactly like no move. A different nonmatching
   value also fails the equality test. A concurrent identical update counts.
   The model can say nothing about which pusher made a transition.

   The second marker abstracts a changed proposal, unusable input, a legacy
   reminder or a repair replacement. The private argument and the marker
   carry the same set for the first worker's own push. Only ReadAgain uses
   the marker sets. "failed" stands for a previous snapshot in which even
   the old name could be missing. A missing current proof grants nothing.
   Observe includes the possible environment even on paths that need no
   network read. "allowed" summarises the other guards on a successful path.
   "held" includes doing nothing when there is no candidate. An admitted
   run that stops is represented by Crash, including at each write boundary.

   AutoSync checks scheduling, repetition and the signing guard. Sharing
   and Signing check selection and delivery. One change of the ledger here
   suffices to revisit a retry. Progress assumes only that an already
   deciding or executing round takes its own steps when calls return.
   Nobody has to push, enable auto, answer the key or run sync.

   SHA-256 from EXTENDS through the end, including line feeds
   ff691760c85490ab85b2cfc676af4fec04760c6f1123451717f51dbcfe85708b

   Fault injected in a separate copy              Promise violated              States
     Allow an unchanged ref as a proposal         TypeOK                        2
     Use completion of the wait as proof          OnlyAWitnessStartsAuto        5
     Give the first worker the old marker too     OnlyAWitnessStartsAuto        5
     Reuse all ended markers on a further round   OnlyAWitnessStartsAuto        6
     Trust an incomplete previous reading         OnlyAWitnessStartsAuto        6
     Omit the endpoint from the digest            OnlyAWitnessStartsAuto        5
     Clear the marker on abstention               AbstentionKeepsTheReminder    5
     Require every changed ref to match           ARealMatchGetsATurn           6
     Demand a witness on a fresh manual sync      ByHandNeedsNoWitness          6
   Temporal traces include the final stuttering state.
*)
EXTENDS Naturals

Paths == {"first", "after hand", "after auto", "hand"}
Inputs == {"pair", "noop", "delete", "unusable", "legacy", "repair"}
History == {"old", "both", "failed"}
Waits == {"live", "gone", "blind"}
Views == {"no move", "branch", "tag", "both", "new endpoint", "new remote", "unreadable"}

\* (destination, old, requested new). "zero" is the deletion sentinel.
Lines(input) ==
  CASE input = "pair" -> {<<"main","a","b">>, <<"tag","t","u">>}
    [] input = "noop" -> {<<"main","a","a">>}
    [] input = "delete" -> {<<"main","a","zero">>}
    [] OTHER -> {}
Digest(r, url, ref, oid) == <<r, url, ref, oid>>
Key(ref, oid) == Digest("code", "here", ref, oid)
Older == {Key("older", "v")}
Proposals(input) ==
  {Key(l[1], l[3]) : l \in {line \in Lines(input) : line[2] # line[3] /\ line[3] # "zero"}}

\* The two changed destinations may land independently. A later move can
\* hide a transition again. A bad read yields no proof.
Advertised(view) ==
  LET r == IF view = "new remote" THEN "other" ELSE "code"
      url == IF view = "new endpoint" THEN "there" ELSE "here"
      branch == IF view \in {"branch","both","new remote","new endpoint"} THEN "b" ELSE "a"
      tag == IF view \in {"tag","both"} THEN "u" ELSE "t"
  IN IF view = "unreadable" THEN {}
     ELSE {Digest(r,url,"main",branch), Digest(r,url,"tag",tag),
           Digest(r,url,"unrelated","b"), Digest(r,url,"older","v")}

VARIABLES path, input, previous, wait, view, allowed, pc, evidence, marker, sent, retries
scenario == <<path, input, previous>>
observation == <<wait, view, allowed>>
work == <<marker, sent, retries>>
vars == <<scenario, observation, pc, evidence, work>>

Init ==
  /\ path \in Paths /\ input \in Inputs
  /\ previous \in IF path \in {"after hand", "after auto"} THEN History ELSE {"old"}
  /\ pc = "hook" /\ evidence = {} /\ marker = FALSE /\ sent = {} /\ retries = 0
  /\ wait = "live" /\ view = "unreadable" /\ allowed = FALSE

\* D110. The immutable file carries only the proposal set. An empty set
\* stands for a v1 reminder, including any replacement made by repair.
PrePush ==
  /\ pc = "hook" /\ marker' = TRUE /\ evidence' = Proposals(input)
  /\ pc' = "wait"
  /\ UNCHANGED <<scenario, observation, sent, retries>>

\* D103. The pusher is gone, the blind five seconds passed, or the push
\* still runs. A first worker that stops waiting early can do nothing.
EndWait ==
  /\ pc = "wait" /\ wait' \in Waits
  /\ previous = "both" => wait' # "live"
  /\ pc' = IF path = "first" /\ wait' = "live" THEN "held"
           ELSE IF path \in {"after hand", "after auto"} THEN "again" ELSE "look"
  /\ UNCHANGED <<scenario, view, allowed, evidence, work>>

\* D103/D110. A previous reading that failed may be missing an old name.
\* Only newly ended, readable files are candidates for a further round.
ReadAgain ==
  /\ pc = "again"
  /\ LET known == CASE previous = "both" -> {"old","this"}
                    [] previous = "old" -> {"old"}
                    [] OTHER -> {}
         ended == IF wait = "live" THEN {"old"} ELSE {"old","this"}
         fresh == IF previous = "failed" THEN {} ELSE ended \ known
     IN evidence' = (IF "this" \in fresh THEN evidence ELSE {})
                   \cup (IF "old" \in fresh THEN Older ELSE {})
  /\ pc' = "look"
  /\ UNCHANGED <<scenario, observation, work>>

\* §5.5. Observe the currently followed code remote after the wait. The
\* previous permission, reachability, error and signing guards still apply.
Observe ==
  /\ pc = "look" /\ view' \in Views /\ allowed' \in BOOLEAN /\ pc' = "decide"
  /\ UNCHANGED <<scenario, wait, evidence, work>>

\* D110. The first worker uses only its private arguments. Never run
\* recovery on the strength of a marker, a PID or an old eligible link.
Begin ==
  /\ pc = "decide"
  /\ pc' = IF allowed /\ (path = "hand" \/ evidence \cap Advertised(view) # {})
           THEN "recover" ELSE "held"
  /\ UNCHANGED <<scenario, observation, evidence, work>>

\* §5.5. A deletion can precede publication of the ledger.
Recover ==
  /\ pc = "recover" /\ sent' = sent \cup {"deletion"} /\ pc' = "sync"
  /\ UNCHANGED <<scenario, observation, evidence, marker, retries>>

\* §5.5 step 6. Movement within a round retries with the same evidence.
Retry ==
  /\ pc = "sync" /\ retries = 0 /\ retries' = 1
  /\ UNCHANGED <<scenario, observation, pc, evidence, marker, sent>>

Publish ==
  /\ pc = "sync" /\ sent' = sent \cup {"backlog"} /\ pc' = "finish"
  /\ UNCHANGED <<scenario, observation, evidence, marker, retries>>

\* D103. Within this short interval a blind reminder cannot be cleared.
Finish ==
  /\ pc = "finish" /\ pc' = "done" /\ marker' = (wait # "gone")
  /\ UNCHANGED <<scenario, observation, evidence, sent, retries>>

Terminal == {"done","held","crashed","before"}
Crash ==
  /\ pc \notin Terminal /\ pc' = IF pc = "hook" THEN "before" ELSE "crashed"
  /\ UNCHANGED <<scenario, observation, evidence, work>>
Finished == pc \in Terminal /\ UNCHANGED vars

Run == Begin \/ Recover \/ Retry \/ Publish \/ Finish
Next == PrePush \/ EndWait \/ ReadAgain \/ Observe \/ Run \/ Crash \/ Finished
Spec == Init /\ [][Next]_vars /\ WF_vars(Run)

TypeOK ==
  /\ path \in Paths /\ input \in Inputs /\ previous \in History
  /\ wait \in Waits /\ view \in Views /\ allowed \in BOOLEAN
  /\ pc \in Terminal \cup {"hook","wait","again","look","decide","recover","sync","finish"}
  /\ evidence \subseteq Older \cup {Key("main","b"),Key("tag","u")}
  /\ marker \in BOOLEAN /\ sent \subseteq {"deletion","backlog"} /\ retries \in 0..1

\* Independent oracle in terms of what really changed and when it ended.
Match ==
  /\ input = "pair" /\ view \in {"branch","tag","both"} /\ wait # "live"
  /\ path = "first" \/ (path \in {"after hand","after auto"} /\ previous = "old")

\* D110 applies before even the first possible effect, and after a crash.
OnlyAWitnessStartsAuto ==
  (pc \in {"recover","sync","finish","done"} \/ sent # {})
    => allowed /\ (path = "hand" \/ Match)

\* D103/D110. Once written, this reminder stays unless the round completed.
AbstentionKeepsTheReminder ==
  pc \notin {"hook","before"}
    => marker \/ (pc = "done" /\ wait = "gone")

\* REQ-SYNC-008. With a usable observation, even one matching update
\* suffices. No promise of progress if the round is interrupted.
ARealMatchGetsATurn ==
  (pc = "decide" /\ Match /\ allowed) ~> (pc \in {"crashed","done"})

\* A fresh manual sync need not wait for any push at all.
ByHandNeedsNoWitness ==
  (pc = "decide" /\ path = "hand" /\ allowed) ~> (pc \in {"crashed","done"})
============================================================================
