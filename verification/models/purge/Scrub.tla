------------------------------- MODULE Scrub -------------------------------
(*
`scrub` in one clone and at one remote: the order of its writes, what a kill between two of them leaves for the next `scrub` or
`sync`, and a `purge` of the same session that comes at any moment.

WHAT IT MODELS. ARCHITECTURE 5.6 as of commit 2cfe32c, "Scrub" and what follows "`scrub <session> [--dry-run]` works snapshot by
snapshot"; the state file `purging` with its kind and its key `held` (FORMATS 6); DECISIONS D48, D57, D71, D75, D77, D93 point 5. Packet M4-4b. This
is the order that was decided; the order that 5.6 had before it loses the redacted transcript (docs/plan/reports/MODEL-purge.md,
and the table below).

LEFT OUT, and why that is safe. What a scrub does "as for a purge" and Purge.tla has: objects that something else holds, a
removal that fails, a clone that learns of the tombstone from another remote, a remote that moves while it is written to, and a
clone that has not learned of the tombstone and sends the old snapshot afterwards (clone B only receives here; the report has a
trial of it), with the records that then come back (D75, 4). The parts of the purge here are Purge.tla's, with its removal in
one step. A session with several current snapshots: each is replaced for itself. A snapshot that is unchanged, or whose content
nobody has: then nothing new is written that could be lost. The agent's own file: with it a lost snapshot can be made again, so
the model takes the case without it. Which remotes answered (D57): that is decided before the first write. A drain that captures
the session between the redaction and the first write: its snapshot is redacted by the current rules, and nothing takes it away.
A capture elsewhere, by other rules, that writes the text again under a new snapshot: no tombstone names that one, and `scrub`
says so.

ACQUIRING A MISSING TRANSCRIPT (D93 point 5). This refines Get in the same way as sharing/OnDemand.tla. While the lock is
held, the listing during a fetch can name the requested ID or a different one, independently of the last look. The requested
commit of a session can be served even after it is no longer advertised. The last look reads both names. Two booleans stand
for the only changes that matter to this snapshot: whether the session ref still names that ID and whether the ledger at
that look still permits the snapshot. A refusal or a retry discards the objects and returns to idle, with no note or ref
written from the discarded bytes. The remote of the rest of the model is unchanged: these are observations on the connections
of this try. The individual steps of a merge, other changes on the remote, extra pack objects, the check of a tree and the
bound of five tries belong to OnDemand. A file system without locks never fetches for redaction.

THE EXCEPTION is that of Purge.tla: a `scrub` or `sync` that is killed between the landing of its push and its question for the
purge tombstone (`cut`).

WHERE IT SAYS MORE THAN THE TEXT. NeedTree and Settle: a command that fetches the session ref of a remote to rewrite it writes
`here` into the file before the fetch, and does the removal here once more after the push. 5.6 has the removal before the
remotes and says nothing of that fetch, which is in 5.5, step 7. Without the rule a scrub of a session that this clone had
shared ends, says that it is finished, and has the old snapshot in the store (the row of NeedTree below; no kill is needed).

CONSTANTS. One snapshot "old" with a secret in it, the redacted "new" that replaces it, one remote. Clone A scrubs, and has the
transcript or only the ledger; clone B had it or not, and only receives. Two kills, so that the run that goes on is killed too.

THAT IT BITES. Changes of the model, the promise that failed, and the length of the shortest trace.
  Get fetches the session ref by name instead of by the ID of the first look           UsesOnlyCheckedContent   5
  Check asks for the ledger alone                                                      UsesOnlyCheckedContent   5
  Check asks for the session ref alone                                                 UsesOnlyCheckedContent   5
  the ledger commit comes before the session ref has the new snapshots, as before D71  NeverNowhere             8
  the file comes after the ledger commit                                               FinishedHereIsGoneHere   6
                                                                                       WhatStaysThereIsSaid     6
  Settle drops the new snapshot of `held` though this run sent it to no remote         NeverNowhere            14
  WriteNote does not ask whether the session is purged or the file is a purge's        APurgeStaysAPurge        6
  ... asks for the purge tombstone alone                                               APurgeStaysAPurge        6
  Get does not ask                                                                     PurgedStaysAway          6
  NeedTree does not write `here` before the fetch, which is the text as it is          FinishedHereIsGoneHere  14
  ... does not ask whether the session is purged or the file is a purge's              APurgeStaysAPurge       13
  Settle does not ask for the purge tombstone after the push                           WhatStaysThereIsSaid    20
  a push had no answer, and nobody asks (Ask left out)                                 WhatStaysThereIsSaid    19
  Settle changes a file that is a purge's                                              APurgeStaysAPurge       15
  the purge takes the remote out though a sender changed its entry                     WhatStaysThereIsSaid    20
  the exception is left out                                                            WhatStaysThereIsSaid    20

WHAT A PASSED RUN DOES NOT SHOW. That the code does what the model does; what the new snapshot holds; anything of time.
*)
EXTENDS Naturals

CONSTANTS
  MaxMishaps,  \* how often a command of A is killed, or a push of it gets no answer
  StartA,      \* what clone A has at the start: "captured" or "ledger only"
  Consents,    \* whether a consent stands that lets A send transcripts to the remote: a set of booleans
  Purges       \* whether a person also purges the session in A: a set of booleans

Clones == {"A", "B"}
ASSUME MaxMishaps \in Nat /\ StartA \subseteq {"captured", "ledger only"} /\ Consents \cup Purges \subseteq BOOLEAN

VARIABLES
  ledger,   \* the ledger of each clone: the entries of the snapshots; "tomb", the tombstone of the old one; "purged", the
            \* purge tombstone of the session
  tree,     \* the snapshots below the refs of the session in the store of each clone: its session ref, and those kept of a remote
  objects,  \* the snapshots whose objects are in the store of each clone
  rledger, rtree,  \* the ledger and the session ref of the remote
  note,     \* the file purging/<session id> of clone A: its kind, whether the removal here is open (`here`), whether the remote
            \* waits (`to`), and whether A has the new snapshot only because of this scrub (`held`)
  probe,    \* how Get named the commit and what the fetch and the last look gave (D93)
  at, seen, \* where the `scrub` or `sync` of A is, the session ref that it saw at the remote, and whether it sends the new one
  pat, pseen, fresh,  \* where the `purge` of A is, what it saw, and whether the entry in the file is still what it was then
  cut,      \* no step reads it: the transcript on the remote is that of a sender that was killed before it could ask
  consent, purges, mishaps

clones == <<ledger, tree, objects>>
remote == <<rledger, rtree>>
sender == <<at, seen>>
purger == <<pat, pseen, fresh>>
given == <<consent, purges>>
protocol == <<clones, remote, note, sender, purger, cut, given, mishaps>>
vars == <<protocol, probe>>
Ids == {"requested", "other"}
Local == [listed |-> "requested", got |-> "requested", same |-> TRUE, live |-> TRUE]

NoNote == [kind |-> "none", here |-> FALSE, to |-> FALSE, held |-> FALSE]
Unseen == [tree |-> {}, send |-> FALSE]
Scrubbed(c) == "tomb" \in ledger[c]
Purged(c) == "purged" \in ledger[c]
\* "a scrub is refused while the file is a purge's, also before the tombstone is there"
ForAPurge == Purged("A") \/ note.kind = "purge"

At(l) == at' = l
PAt(l) == pat' = l
\* The steps under the lock of the store. The parts in the clone are one hold each, from the file to the objects.
LockFree == at \notin {"new ref", "ledger", "ref", "objects", "fetch", "pack", "check"} /\ pat \notin {"tombstone", "clear"}

-----------------------------------------------------------------------------
\* `scrub` in the clone.

\* "`scrub <session>` again finishes the remotes that are unfinished, also when no snapshot changes."
StartScrub ==
  /\ at = "idle" /\ LockFree /\ ~ForAPurge /\ (~Scrubbed("A") \/ note.kind = "scrub")
  /\ At(IF Scrubbed("A") THEN "ref" ELSE "get")
  /\ UNCHANGED <<clones, remote, note, seen, purger, cut, given, mishaps>>

\* "redact every current snapshot of the session again with the current rules [...] from the stored transcript, fetching it
\* first if needed". Who fetches asks for the purge tombstone first, in the same hold of the lock. The redaction needs no lock.
Get ==
  /\ at = "get" /\ LockFree
  /\ IF ForAPurge THEN At("idle")
     ELSE At(IF "old" \in tree["A"] THEN "note" ELSE "pack")
  /\ UNCHANGED <<clones, remote, note, seen, purger, cut, given, mishaps>>

\* A fetch by ID asks for what the first look named even when the listing of this new connection has changed.
Pack ==
  /\ at = "pack" /\ At("check")
  /\ \E listed \in Ids : probe' = [Local EXCEPT !.listed = listed, !.got = "requested"]
  /\ objects' = [objects EXCEPT !["A"] = @ \cup {"old"}]
  /\ UNCHANGED <<ledger, tree, remote, note, seen, purger, cut, given, mishaps>>

\* One look at the ledger and the ref after the transfer. Who learnt of a tombstone or lost the ref cannot use the bytes.
Check ==
  /\ at = "check"
  /\ \E same, live \in BOOLEAN :
       /\ probe' = [probe EXCEPT !.same = same, !.live = live]
       /\ At(IF same /\ live THEN "note" ELSE "idle")
  /\ objects' = [objects EXCEPT !["A"] = @ \cap tree["A"]]
  /\ UNCHANGED <<ledger, tree, remote, note, seen, purger, cut, given, mishaps>>

\* "it writes, in this order [...]: the file `purging/<session id>` of kind `scrub`", and "it asks for the purge tombstone again
\* under the lock in which it writes its entries". `held`: "the new snapshots that this clone holds only because this scrub
\* fetched content to redact it".
WriteNote ==
  /\ at = "note" /\ LockFree
  /\ IF ForAPurge THEN At("idle") /\ UNCHANGED note
     ELSE /\ note' = [kind |-> "scrub", here |-> TRUE, to |-> rledger # {},
                      held |-> note.held \/ (note.kind = "none" /\ tree["A"] = {})]
          /\ At("new ref")
  /\ UNCHANGED <<clones, remote, seen, purger, cut, given, mishaps>>

\* "the session ref with the new snapshots beside the old ones": a ref leads to the new snapshot before a record says that the
\* old one is dead.
WriteNewRef ==
  /\ at = "new ref"
  /\ tree' = [tree EXCEPT !["A"] = @ \cup {"new"}]
  /\ objects' = [objects EXCEPT !["A"] = @ \cup {"new"}]
  /\ At("ledger")
  /\ UNCHANGED <<ledger, remote, note, seen, purger, cut, given, mishaps>>

\* "one ledger commit with the message `scrub` that holds the new SessionEntries (each replacing the old snapshot) and the
\* tombstones of the old snapshots"
WriteLedger ==
  /\ at = "ledger"
  /\ ledger' = [ledger EXCEPT !["A"] = @ \cup {"tomb", "new"}]
  /\ At("ref")
  /\ UNCHANGED <<tree, objects, remote, note, seen, purger, cut, given, mishaps>>

\* "the session ref without the old snapshots". This is also where a `sync` begins that has something open here: "Apply
\* tombstones: delete local snapshots that were purged or scrubbed elsewhere" (5.5, step 4).
WriteRef ==
  /\ at = "ref"
  /\ tree' = [tree EXCEPT !["A"] = @ \ {"old"}]
  /\ At("objects")
  /\ UNCHANGED <<ledger, objects, remote, note, seen, purger, cut, given, mishaps>>

\* "then it removes the unreferenced objects as purge does", and the file says no longer that something is open here.
RemoveObjects ==
  /\ at = "objects"
  /\ objects' = [objects EXCEPT !["A"] = @ \cap tree["A"]]
  /\ note' = IF note.to THEN [note EXCEPT !.here = FALSE] ELSE NoNote
  /\ At(IF note.to THEN "look" ELSE "idle")
  /\ UNCHANGED <<ledger, tree, remote, seen, purger, cut, given, mishaps>>

-----------------------------------------------------------------------------
\* `scrub` at the remote, and `sync`.

\* A `sync` does not redact: "A `sync` or `fetch` that finds a scrub's file without its tombstones cannot redact: it says to run
\* `scrub <session>` again and leaves the file." A purge's file is gone on from in the steps of the purge.
StartSync ==
  /\ at = "idle" /\ LockFree /\ Scrubbed("A") /\ ~ForAPurge
  /\ \/ (note.here \/ "old" \in tree["A"]) /\ At("ref")
     \/ ~note.here /\ "old" \notin tree["A"] /\ (note.to \/ (consent /\ rledger # {} /\ "tomb" \notin rledger)) /\ At("look")
  /\ UNCHANGED <<clones, remote, note, seen, purger, cut, given, mishaps>>

\* Steps 1 to 5 of 5.5. What is sent is decided here: "The new snapshots are *sent* only where a consent stands at level `all`", and
\* "A session with a purge tombstone is never pushed".
Look ==
  /\ at = "look" /\ LockFree
  /\ seen' = [tree |-> rtree, send |-> consent /\ "new" \in tree["A"] /\ ~Purged("A")]
  /\ ledger' = [ledger EXCEPT !["A"] = @ \cup rledger]
  /\ At("publish")
  /\ UNCHANGED <<tree, objects, remote, note, purger, cut, given, mishaps>>

\* "the tombstones are published, with the new entries"
Publish ==
  /\ at = "publish"
  /\ rledger' = rledger \cup ledger["A"]
  /\ At("tree")
  /\ UNCHANGED <<clones, rtree, note, seen, purger, cut, given, mishaps>>

\* What is rewritten is the tree that the remote has: "fetch the remote's session ref if it differs from what was last seen (never
\* that of a session with a purge tombstone, which is deleted unseen), build the tree of the snapshots that are current by the
\* remote's ledger and present on either side" (5.5, step 7). RemoveObjects took the old snapshot away here, and this fetch brings
\* it back; what is in the tree is not known before it. So the file says `here` before the fetch, in the same hold of the lock, and
\* the removal is done once more after the push (Settle). The text does not say this, see the header.
NeedTree ==
  /\ at = "tree" /\ LockFree
  /\ IF ForAPurge THEN At("idle") /\ UNCHANGED note
     ELSE \/ seen.tree \subseteq objects["A"] /\ At("rewrite") /\ UNCHANGED note
          \/ seen.tree # {} /\ At("fetch") /\ note' = [kind |-> "scrub", here |-> TRUE, to |-> TRUE, held |-> note.held]
  /\ UNCHANGED <<clones, remote, seen, purger, cut, given, mishaps>>
Fetch ==
  /\ at = "fetch"
  /\ objects' = [objects EXCEPT !["A"] = @ \cup seen.tree]
  /\ At("rewrite")
  /\ UNCHANGED <<ledger, tree, remote, note, seen, purger, cut, given, mishaps>>

\* "and the session ref is rewritten without the old snapshots", with the value that was seen as the expected one.
Rewritten == (seen.tree \ {"old"}) \cup (IF seen.send THEN {"new"} ELSE {})
Rewrite ==
  /\ at = "rewrite"
  /\ IF rtree = seen.tree
     THEN /\ rtree' = Rewritten
          /\ cut' = FALSE
          /\ At("settle")
     ELSE At("look") /\ UNCHANGED <<rtree, cut>>
  /\ UNCHANGED <<clones, rledger, note, seen, purger, given, mishaps>>

\* The sender asks after its push (D70, rule 6): a purge that came in between gets this remote back into its file (Late), and a file
\* that is a purge's is not this command's to end. Otherwise "a remote is done when a last look finds no old snapshot in the
\* session's tree"; the file goes, "and with it a snapshot of `held` is dropped here when a remote took it; one that this scrub sent
\* to no remote is kept" (FORMATS 6).
Late ==
  /\ note' = [kind |-> "purge", here |-> note.here \/ note.kind = "none", to |-> TRUE, held |-> FALSE]
  /\ fresh' = FALSE
  /\ UNCHANGED <<tree, objects>>
Settle ==
  /\ at = "settle" /\ LockFree
  /\ IF Purged("A") THEN Late
     ELSE IF note.kind # "scrub" THEN UNCHANGED <<note, fresh, tree, objects>>
     ELSE /\ note' = IF note.here THEN [note EXCEPT !.to = FALSE, !.held = FALSE] ELSE NoNote
          /\ IF note.held /\ seen.send
             THEN /\ tree' = [tree EXCEPT !["A"] = @ \ {"new"}]
                  /\ objects' = [objects EXCEPT !["A"] = @ \ {"new"}]
             ELSE UNCHANGED <<tree, objects>>
          /\ UNCHANGED fresh
  /\ At(IF note.kind = "scrub" /\ note.here /\ ~Purged("A") THEN "ref" ELSE "idle")
  /\ UNCHANGED <<ledger, remote, seen, pat, pseen, cut, given, mishaps>>

\* The push of the session ref ended without an answer (Unanswered). "It asks in the same way, because the push can have landed." It
\* does not know what the remote has, so the remote stays in the file and what `held` names stays here.
Ask ==
  /\ at = "ask" /\ LockFree
  /\ IF Purged("A") THEN Late ELSE UNCHANGED <<note, fresh, tree, objects>>
  /\ At("idle")
  /\ UNCHANGED <<ledger, remote, seen, pat, pseen, cut, given, mishaps>>

-----------------------------------------------------------------------------
\* `purge` in clone A, and what goes on from its file: the steps of Purge.tla for one remote.

\* The file comes first, and "a purge takes a waiting scrub's file over, with its remotes".
StartPurge ==
  /\ pat = "idle" /\ LockFree /\ (note.kind = "purge" \/ (purges /\ ~Purged("A")))
  /\ note' = [kind |-> "purge", here |-> TRUE, to |-> note.to \/ rledger # {}, held |-> FALSE]
  /\ PAt("tombstone")
  /\ UNCHANGED <<clones, remote, sender, pseen, fresh, cut, given, mishaps>>

WriteTombstone ==
  /\ pat = "tombstone"
  /\ ledger' = [ledger EXCEPT !["A"] = @ \cup {"purged"}]
  /\ PAt("clear")
  /\ UNCHANGED <<tree, objects, remote, note, sender, pseen, fresh, cut, given, mishaps>>

Clear ==
  /\ pat = "clear"
  /\ tree' = [tree EXCEPT !["A"] = {}]
  /\ objects' = [objects EXCEPT !["A"] = {}]
  /\ note' = IF note.to THEN [note EXCEPT !.here = FALSE] ELSE NoNote
  /\ PAt(IF note.to THEN "look" ELSE "idle")
  /\ UNCHANGED <<ledger, remote, sender, pseen, fresh, cut, given, mishaps>>

PurgeLooks ==
  /\ pat = "look"
  /\ pseen' = rtree /\ fresh' = TRUE
  /\ PAt(IF rtree = {} /\ (rledger = {} \/ "purged" \in rledger) THEN "settle"
         ELSE IF "purged" \notin rledger THEN "publish" ELSE "delete")
  /\ UNCHANGED <<clones, remote, note, sender, cut, given, mishaps>>

PurgePublishes ==
  /\ pat = "publish"
  /\ rledger' = rledger \cup {"purged"}
  /\ PAt("look")
  /\ UNCHANGED <<clones, rtree, note, sender, pseen, fresh, cut, given, mishaps>>

PurgeDeletes ==
  /\ pat = "delete"
  /\ IF rtree = pseen THEN rtree' = {} /\ cut' = FALSE /\ PAt("settle") ELSE PAt("look") /\ UNCHANGED <<rtree, cut>>
  /\ UNCHANGED <<clones, rledger, note, sender, pseen, fresh, given, mishaps>>

PurgeSettles ==
  /\ pat = "settle" /\ LockFree
  /\ IF fresh THEN note' = (IF note.here THEN [note EXCEPT !.to = FALSE] ELSE NoNote) /\ PAt("idle")
     ELSE PAt("look") /\ UNCHANGED note
  /\ UNCHANGED <<clones, remote, sender, pseen, fresh, cut, given, mishaps>>

-----------------------------------------------------------------------------
\* `fetch` in clone B, in one step: Purge.tla has what can go wrong in it. It has the new snapshot when the remote has it.
FetchB ==
  /\ ~(rledger \subseteq ledger["B"])
  /\ ledger' = [ledger EXCEPT !["B"] = @ \cup rledger]
  /\ LET now == IF "purged" \in rledger THEN {} ELSE IF "tomb" \in rledger THEN tree["B"] \ {"old"} ELSE tree["B"] IN
     /\ tree' = [tree EXCEPT !["B"] = now]
     /\ objects' = [objects EXCEPT !["B"] = now]
  /\ UNCHANGED <<remote, note, sender, purger, cut, given, mishaps>>

\* A command of A is killed between two of its writes, or the remote does not answer, which ends it in the same way, but for the
\* push of the session ref (Unanswered). Killed after its push landed and before it asked: the exception.
Kill ==
  /\ mishaps < MaxMishaps /\ mishaps' = mishaps + 1
  /\ \/ /\ at # "idle" /\ At("idle") /\ UNCHANGED pat
        /\ cut' = (cut \/ (at \in {"settle", "ask"} /\ Purged("A") /\ seen.send /\ "new" \in rtree))
     \/ pat # "idle" /\ PAt("idle") /\ UNCHANGED <<at, cut>>
  /\ UNCHANGED <<clones, remote, note, seen, pseen, fresh, given>>

\* The push of Rewrite ends without an answer, and the remote took it or not.
Unanswered ==
  /\ mishaps < MaxMishaps /\ mishaps' = mishaps + 1
  /\ at = "rewrite" /\ At("ask")
  /\ \/ UNCHANGED <<rtree, cut>>
     \/ rtree = seen.tree /\ rtree' = Rewritten /\ cut' = FALSE
  /\ UNCHANGED <<clones, rledger, note, seen, purger, given>>

-----------------------------------------------------------------------------
\* A captured the session, or has only its records. The remote knows nothing of it (`shared`), or its records, or has the
\* transcript too (`there`); B has it or not. What A has to fetch, the remote has.
Init ==
  /\ probe = Local
  /\ consent \in Consents /\ purges \in Purges
  /\ \E a \in StartA, b \in {{}, {"old"}}, shared \in BOOLEAN, there \in BOOLEAN :
       /\ (a = "ledger only" => there) /\ (there \/ b # {} => shared)
       /\ ledger = [c \in Clones |-> IF c = "A" \/ shared THEN {"old"} ELSE {}]
       /\ rledger = IF shared THEN {"old"} ELSE {}
       /\ rtree = IF there THEN {"old"} ELSE {}
       /\ tree = [c \in Clones |-> IF c = "B" THEN b ELSE IF a = "ledger only" THEN {} ELSE {"old"}]
       /\ objects = tree
  /\ note = NoNote /\ at = "idle" /\ seen = Unseen /\ pat = "idle" /\ pseen = {} /\ fresh = TRUE /\ cut = FALSE /\ mishaps = 0

Nobody == at = "idle" /\ pat = "idle"
Finished == Nobody /\ UNCHANGED protocol
Other ==
  \/ StartScrub \/ Get \/ WriteNote \/ WriteNewRef \/ WriteLedger \/ WriteRef \/ RemoveObjects
  \/ StartSync \/ Look \/ Publish \/ NeedTree \/ Fetch \/ Rewrite \/ Settle \/ Ask
  \/ StartPurge \/ WriteTombstone \/ Clear \/ PurgeLooks \/ PurgePublishes \/ PurgeDeletes \/ PurgeSettles
  \/ FetchB \/ Kill \/ Unanswered \/ Finished
Next ==
  \/ Pack \/ Check
  \/ Other /\ probe' = IF at' = "check" THEN probe ELSE Local
Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
Snapshots == {"old", "new"}
TypeOK ==
  /\ probe \in [listed : Ids, got : Ids, same : BOOLEAN, live : BOOLEAN]
  /\ ledger \in [Clones -> SUBSET {"old", "new", "tomb", "purged"}] /\ rledger \subseteq {"old", "new", "tomb", "purged"}
  /\ tree \in [Clones -> SUBSET Snapshots] /\ rtree \subseteq Snapshots
  /\ objects \in [Clones -> SUBSET Snapshots]
  /\ \A c \in Clones : tree[c] \subseteq objects[c]
  /\ note \in [kind : {"none", "scrub", "purge"}, here : BOOLEAN, to : BOOLEAN, held : BOOLEAN]
  /\ note.kind = "none" => note = NoNote
  /\ at \in {"idle", "get", "pack", "check", "note", "new ref", "ledger", "ref", "objects", "look", "publish", "tree", "fetch", "rewrite", "settle",
             "ask"}
  /\ pat \in {"idle", "tombstone", "clear", "look", "publish", "delete", "settle"}
  /\ seen \in [tree : SUBSET Snapshots, send : BOOLEAN] /\ pseen \subseteq Snapshots
  /\ {fresh, cut, consent, purges} \subseteq BOOLEAN /\ mishaps \in 0..MaxMishaps

\* A replacement never starts from the wrong commit, a withdrawn ref or a tombstone seen at the last look.
UsesOnlyCheckedContent == at = "note" => probe.got = "requested" /\ probe.same /\ probe.live

\* "so that the redacted transcript never exists nowhere": as long as nobody asked to purge the session, a ref in a clone or on the
\* remote leads to the transcript, redacted or not yet.
NeverNowhere == ForAPurge \/ rtree # {} \/ \E c \in Clones : tree[c] # {}

\* A clone that has a tombstone, no file and no command at work has nothing of what the tombstone names.
FinishedHereIsGoneHere ==
  /\ Nobody /\ note.kind = "none" => /\ Scrubbed("A") => "old" \notin objects["A"]
                                     /\ Purged("A") => objects["A"] = {}
  /\ Scrubbed("B") => "old" \notin objects["B"]
  /\ Purged("B") => objects["B"] = {}

\* The old snapshot that is still on the remote, or after a purge any, is in the file, but for the exception.
WhatStaysThereIsSaid ==
  /\ Nobody /\ Scrubbed("A") /\ "old" \in rtree => note.to \/ cut
  /\ Nobody /\ Purged("A") /\ rtree # {} => note.to \/ cut

\* "A session has one file": what a person ordered with `purge` is not forgotten for a scrub, also before the tombstone is there,
\* and only the purge itself takes the remote out of its file.
APurgeStaysAPurge ==
  [][note.kind = "purge" => \/ note'.kind = "purge" /\ (note.to => note'.to \/ pat = "settle")
                            \/ note'.kind = "none" /\ Purged("A")]_vars

\* Nothing of the session comes into a clone that purged it.
PurgedStaysAway == [][Purged("A") => tree'["A"] \subseteq tree["A"] /\ objects'["A"] \subseteq objects["A"]]_vars
=============================================================================
