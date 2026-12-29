------------------------------- MODULE Purge -------------------------------
(*
The deletion of one session, in two clones and on the remotes between them: `purge`, `purge --give-up`, and what `sync`,
`fetch`, the drain and a transcript that is fetched on demand do with a session that was purged.

WHAT IT MODELS. ARCHITECTURE 5.6 as far as it is about purge; the state file `purging` (FORMATS 6); of 5.5 the steps 1 to 7 as
far as they touch one session, and "A transcript that is not here"; of 5.1 the lock, and what a Git leaves that is killed inside
a ref transaction. DECISIONS D29, D31, D48, D49, D70, D72, D75. Packets M4-4a and M4-5a. All of it as of commit 2cfe32c. This is
the design as it was decided. How it came to that, with a trace for each rule, is in docs/plan/reports/MODEL-purge.md. To see a
rule at work, make the change that the table below names for it.

THE SEVEN RULES of D70, with what D75 added to them, and the steps that have them.
  1  the file first, and every command goes on from it   WriteNote before WriteTombstone and before Merge; StartAgain
  2  the file stays until a removal ended well           `whole` in AskTheStore
  3  absence                                             AskTheStore
  4  a clone that a tombstone reaches visits too         Arrives, WriteNote, MayDelete
     and so for records that come back (D75, 4)          ComesBack, for the merge of step 4 and for that of step 6
  5  a last look                                         Seen, Clean, Record, Settle
     and the entry has the stamp that was read (D75, 1)  Renew, Settle
  6  ask first, in the hold that writes (D75, 2)         Bring, Make
     and the sender of a push asks after it,             Keep
     also when nobody answered (D75, 3)                  Unanswered
  7  the copy first                                      HalfTaken

THE EXCEPTION. A sender that is killed between the landing of its push and its question for the tombstone, after a purge of the
same clone looked for the last time, leaves the transcript on the remote with no file that says so (5.6, "Two things stay open").
So WhatStaysThereIsSaid and FinishedEverywhereIsNowhere are not true for it. It is written as an exception in both, `Exempt`, and
nowhere else. ALatePushIsUndone needs none: the next `sync` of a clone with a consent for that remote deletes the transcript.

THE OTHER THING THAT STAYS OPEN there is in the promise itself, WhatStaysThereIsSaid: a clone that has not learned of the purge can
send the transcript to a remote that has the tombstone. Nobody says so until that clone runs again, or until the clone that purged
does a `sync` with a consent there; a `fetch` of that one finds nothing new.

WHAT "FINISHED" MEANS.
  In a clone: its ledger has the tombstone, no file purging/<session id> is there, and no command is at work (`SaysFinished`).
  At a remote, for the clone that visits it: `done`, its ledger has the tombstone and it has no ref of the session; or
  `nothing there`, it knows nothing of the session. That is true for the moment of the look, which comes after the tombstone is in
  this clone: a clone that has not learned of the purge can still send the session.
  Everywhere: every clone says that it is finished. Then no clone has the content, and no remote but one that was given up and
  the exception.

LEFT OUT, and why that is safe.
  - Scrub: see Scrub.tla.
  - Bytes and sizes. What Git does inside one command, but a transaction and a removal of objects can stop halfway (`Kill`,
    `Fail`).
  - A file that is damaged or of a newer version. The first is replaced by `purge`, or written anew by a tombstone that arrives,
    with the remotes looked up again; the second stops the command before it writes, and a sender that meets it deletes at once
    what it sent (D75, 5). The report has a trial of each.
  - The order in which writes reach the disk when the power goes. The model takes the order in which they were made. The state
    that 5.6 keeps a net for (a tombstone, a ref, no file) is a start here, "old purge".
  - A Git that a person starts in the store, and a pack without its index: the model of the store has them (D72). What they mean
    for a purge is here: an index that cannot be made is something "hidden" that holds content, and a removal whose own gc Git
    refuses is one that failed (`Fail`).
  - A Git that goes on after its program was killed. It has the program's locks (D31), so here its fetch or push ends before the
    kill. A server that applies a push only after the sender without an answer has asked is not here; D70 names it as open.
  - File systems without locks (5.1). There, "ask under the lock" has to be the ledger's old value in the ref transaction.
  - A remote that refuses, cannot be reached, keeps moving or is unfit: for the clone that is a command that ends there, as after
    a kill, and the remote stays in the file. A tombstone that cannot be signed is modelled (`Fail`).
  - The ordinary worlds assume the remote history is not replaced from outside. LossSpec below tests the separate
    question of D86 point 6. A clone that never heard of a purge can restore its old copy after a loss. A plain
    sync refuses replaced history. Only explicit acceptance crosses the loss here. After that the clone that
    purged must name that remote even when every record of that session also appeared in the old history.
    Purge.loss.cfg and Purge.loss.shared.cfg (one mishap each) checked 552 and 572 distinct states respectively.
    Removing the acceptance branch of ComesBack violated KnownThereIsSaid in 18 states in the first configuration.
  - Names. `purge` looks digits up once and the file has the key, so nothing later depends on them. There is one session here.
  - A second tombstone of the session, from a purge in another clone, with another time. It writes the file again and changes
    nothing else.
  - Events that a hook writes after the purge. They hold names and no content, and the next drain drops them.
  - Another session, but for its objects, which must stay. No step of purge names anything of it.
  - A third clone. It can only send or learn, as the second does. One condition of 5.6 is only of use with a third: that the look
    which brought a tombstone saw no ref of the session, for a clone that has nothing.
  - A consent that comes or goes on the way.

CONSTANTS. One session: sessions share nothing but objects. Two clones: one that purges, one that still has the session and
learns. Two programs in a clone, because the lock is not held while a program looks or pushes; two at work at one time show every
pair, and three in one clone are for the entry in the file, which two senders and a purge meet at. One mishap shows every point
at which a command can stop, two show a run that goes on after a kill and is killed as well.
  Purge.cfg          one program in each clone, one remote, `purge` in both, one mishap
  Purge.pair.cfg     two programs in one clone, one mishap
  Purge.here.cfg     one clone, everything that it can have of the session at the start, two mishaps
  Purge.back.cfg     records that come back to a clone without a consent: the remote had nothing when it purged, and B shares then
  Purge.remotes.cfg  a second remote that only B uses, without a consent there; `purge` in both clones
  Purge.senders.cfg  three programs at work in one clone
  Purge.fair.cfg     the promises that need fairness, one program in each clone
  Purge.push.cfg     the same, two programs in one clone that shares: the sender that asks afterwards
  Purge.starts.cfg   as Purge.here.cfg with a second clone; the agent goes on with the session in both
  Purge.full.cfg     two programs in A and one in B; `purge`, readers and the agent in both

FAIRNESS. No promise that starts with "never" needs any. The five at the end (`CommandsEnd` to `ALatePushIsUndone`) need:
  CommandsGoOn  a command that was started goes on until it ends or is killed. The operating system gives that.
  SyncAgain     somebody runs `sync` again in every clone, by hand or by the automatic sync after a push. The product cannot give
                it: `status` counts the files and names the command. The automatic sync does not try again after a refusal. The
                configurations with fairness have one remote; with more, each of them needs its runs.
  FetchAgain    somebody runs `fetch` again in every clone. Needed by a clone that shares nothing.
  PeopleAnswer  a person runs `purge` in a clone whose file names a remote that needs that person's order. The message says it.
  HoldersGo     a person removes what else holds an object of the session. The message names it.
Mishaps are bounded: at last a command runs without one. And nobody starts for ever a command that changes nothing
(`WithReason`).

THAT IT BITES. Each line is a change of the model, the promise that failed, and the length of the shortest trace that TLC printed
(with two workers it can be one step longer; for a promise that needs fairness the trace need not be the shortest).
  1  `purge` writes the tombstone and then the file                              WhatStaysThereIsSaid          3
     a clone that a tombstone reaches merges and then writes the file            FinishedHereIsGoneHere       14
     a file without its tombstone, and the remotes are not looked up again       WhatStaysThereIsSaid         20
  2  AskTheStore forgets that a step of the removal failed                       FinishedHereIsGoneHere       15
  3  AskTheStore asks for the commits of the session only                        FinishedHereIsGoneHere       15
     ... only whether a ref of somebody else holds something                     FinishedHereIsGoneHere       16
                                                                                 WhatIsHeldIsSaid             15
     ... and takes a ref that gitregister does not know for one of its own       FinishedHereIsGoneHere       15
     ... only when this run had a ref to drop                                    FinishedHereIsGoneHere       14
  4  a clone that a tombstone reaches names no remote, with one remote           WhatStaysThereIsSaid         29
                                                 with a second that only B uses  FinishedEverywhereIsNowhere  23
     a clone asks its own ledger alone whether it has something of the session   FinishedHereIsGoneHere       20
     `sync` deletes without a consent what a tombstone brought                   NothingUnasked               22
     the file does not say that a person ordered the deletion                    OwedIsRemembered              4
     a merge that brings records back writes no file                             KnownThereIsSaid             13
                                                                                 WhatStaysThereIsSaid         17
                                                                                 ALatePushIsUndone            18
     ... writes it after the store's copy has moved                              KnownThereIsSaid             14
     ... that of step 6 does not, which takes in what a `sync` pushed            KnownThereIsSaid             12
  5  no look after the tombstone was published                                   DoneThereIsGoneThere         17
     a remote without a ref is done, also without the tombstone there            WhatStaysThereIsSaid         16
     `nothing there` counts from a look before the tombstone is in this clone    WhatStaysThereIsSaid         16
     a look reads the refs of the remote first and its ledger after that         DoneThereIsGoneThere         28
     the store's copy of the remote's ledger is not compared                     KnownThereIsSaid             23
     the entry of the remote is not compared                                     WhatStaysThereIsSaid         20
     the entry is compared by its `ref`                                          WhatStaysThereIsSaid         20
     ... and by a word that flips when a note would change nothing, two senders  WhatStaysThereIsSaid         24
     ... and by a number that each note raises, with two senders                 WhatStaysThereIsSaid         27
     ... and by the time of the last note, which an entry that is put back lacks WhatStaysThereIsSaid         24
     ... and by its stamp, which is read after the look                          WhatStaysThereIsSaid         20
  6  Bring does not ask for the tombstone                                        PurgedStaysAway              10
                                                                                 FinishedHereIsGoneHere       17
     Bring fetches and then asks, in one hold of the lock                        FinishedHereIsGoneHere       17
     Make does not ask for the tombstone                                         PurgedStaysAway              11
                                                                                 FinishedHereIsGoneHere       19
     Keep does not ask for the tombstone                                         WhatStaysThereIsSaid         20
     a sender whose push had no answer does not ask                              WhatStaysThereIsSaid         19
  7  a merge moves the local ledger before the store's copy                      OwedIsRemembered             10
     no net for a tombstone and a ref without a file                             FinishedHereIsGoneHere        1
     the exception is left out                                                   WhatStaysThereIsSaid         20
                                                                                 FinishedEverywhereIsNowhere  22
     DropObjects takes the blob that both sessions have                          OtherSessionStays             7
     Settle leaves the mark of a remote that it takes out                        TypeOK                       15
     FairSpec without CommandsGoOn                                               CommandsEnd                  15
     FairSpec without SyncAgain                                                  OwedIsDone                   10
     FairSpec without FetchAgain, in clones that share nothing                   EveryCloneLearns             15
     FairSpec without HoldersGo                                                  APurgeIsFinished             22
     FairSpec without PeopleAnswer                                               APurgeIsFinished             25
     Clean: the tombstone alone makes a remote `done`, whatever ref it has       ALatePushIsUndone            26

WHAT A PASSED RUN DOES NOT SHOW. That the code does what the model does; anything beyond these constants; how long anything
takes; that copies which nobody of the two clones knows of are gone.
*)
EXTENDS Naturals, FiniteSets

CONSTANTS
  Remotes,      \* the remotes
  OnlyB,        \* those of them that only clone B uses
  Programs,     \* the gitregister processes there can be: a1, a2 and a3 in clone A, b1 and b2 in clone B
  AtOnce,       \* how many of them are at work at one time
  MaxMishaps,   \* how often a program is killed or a step of it fails, in all
  Purgers,      \* the clones in which a person runs `purge`
  Readers,      \* the clones in which a transcript that is not here is fetched
  Captures,     \* the clones in which the agent goes on with the session
  ConsentsA, ConsentsB,  \* the remotes for which a consent stands in each clone, at level `all`
  StartA, StartB,  \* what each clone can have of the session at the start, see Kind
  StartR        \* and each remote: "nothing", its records ("ledger"), or the transcript as well ("all")

Clones == {"A", "B"}
Home(p) == IF p \in {"a1", "a2", "a3"} THEN "A" ELSE "B"
Uses(c) == IF c = "A" THEN Remotes \ OnlyB ELSE Remotes
Consent(c, r) == r \in IF c = "A" THEN ConsentsA ELSE ConsentsB

ASSUME /\ Programs \subseteq {"a1", "a2", "a3", "b1", "b2"} /\ OnlyB \subseteq Remotes /\ Remotes # OnlyB
       /\ AtOnce \in Nat /\ MaxMishaps \in Nat /\ Purgers \cup Readers \cup Captures \subseteq Clones
       /\ ConsentsA \subseteq Remotes \ OnlyB /\ ConsentsB \subseteq Remotes

\* The objects of the session: its commit; and the tree, the manifests and the transcripts below it. And those of another
\* session: its own, and a blob that both sessions have.
Mine == {"commit", "content"}
Theirs == {"theirs", "shared"}

VARIABLES
  \* In each clone.
  ledger,     \* the local ledger: "entry" for the records that name the session, "tomb" for its purge tombstone
  copy,       \* the store's copy of each remote's ledger, refs/register/remotes/<remote>/ledger
  refs,       \* the refs of the session in the store: "own", "draft", and the name of a remote for the ref kept of it
  objects,    \* the objects in the store
  files,      \* whether state files of the session, or events of it that wait, are there
  holder,     \* what else in the store holds something of the session: a ref of somebody else on its "commit", one on its
              \* "content" alone, or something "hidden", which is no ref: HEAD, a reflog, an index, a pack that Git keeps
              \* whole, a pack without its index whose index cannot be made
  note,       \* the file purging/<session id>
  \* On each remote.
  rledger,    \* refs/register/ledger
  rref,       \* whether it has the session ref, and with it the transcript
  \* The programs, and how often something went wrong.
  run, mishaps,
  \* What happened. No step reads these four, only the properties do.
  asked,      \* whether a person ran `purge` in a clone
  order,      \* what became of the deletion that this ordered, for each remote
  met,        \* the remotes that a clone ever saw to have records of the session, and those to which it sent a transcript
  from        \* where the session ref of each remote comes from: the program that sent it, whether it landed after the
              \* tombstone, and whether its sender was killed before it could ask (the exception of 5.6, see Exempt)

here == <<ledger, copy, refs, objects, files, holder, note>>
there == <<rledger, rref>>
ghosts == <<asked, order, met, from>>
vars == <<here, there, run, mishaps, ghosts>>

\* The file: `here`, the removal in this clone is not known to be finished; `to`, its `remotes`; `by`, those of them that have
\* `isOrdered`. "The file goes when neither `here` nor a remote is left in it." The stamp `noted` of an entry is not a value here:
\* what it is for is that a program sees whether the entry is still the one that it read, which is `fresh` below.
NoNote == [here |-> FALSE, to |-> {}, by |-> {}]
Nowhere == [by |-> "none", late |-> FALSE, cut |-> FALSE]

\* A program: where it is; the command; which work in its clone it does ("purge"; "again": what is not finished comes first, in
\* `sync` and `fetch`; "merge": a tombstone arrives); how it goes to a remote ("deletion" or "plain"); the remote; the ledger and
\* the session ref that it saw there; whether the entry of that remote in the file is still what it was at that look (see Renew);
\* whether nothing failed so far; and the remotes that `purge` still goes to.
Idle == [at |-> "idle", cmd |-> "none", part |-> "none", pass |-> "none", r |-> "none",
         led |-> {}, ref |-> FALSE, fresh |-> TRUE, whole |-> TRUE, todo |-> {}]

-----------------------------------------------------------------------------
Purged(c) == "tomb" \in ledger[c]
\* "A remote may hold something when the store's copy of its ledger has a record that names the session, or the store has a
\* ref of the session for it."
MayHold(c) == {r \in Uses(c) : copy[c][r] # {} \/ r \in refs[c]}
\* "One state is kept as a net: a purge tombstone in the ledger, a ref of the session in the store, and no file. The order above
\* cannot leave it." A store of an earlier version can, and so can a power loss.
Leftover(c) == Purged(c) /\ note[c] = NoNote /\ refs[c] # {}
\* "The next `purge` of the session, every `sync` and every `fetch` do the removal here again before anything else". A file
\* without its tombstone always has `here`: only a removal takes it away, and that comes after the tombstone.
Unfinished(c) == note[c].here \/ Leftover(c)

\* Steps in which a program has the lock of its store. A removal is one hold of it, from the first to the last, and so is the
\* fetch of a transcript with the write of its ref.
Locked == {"note", "tombstone", "refs", "merge", "files", "objects", "ask", "store"}
Busy(p) == run[p].at # "idle"
Working(c) == \E p \in Programs : Home(p) = c /\ Busy(p)
Nobody == \A p \in Programs : ~Busy(p)
LockFree(c) == \A p \in Programs : Home(p) = c => run[p].at \notin Locked
\* What a program does under its lock touches nothing of the other clone and nothing of a remote. So the other clone may as
\* well wait: this leaves out orders of steps that lead to the same states.
Turn(p) == \A q \in Programs : Home(q) # Home(p) => run[q].at \notin Locked
\* The programs of a clone are alike: the first that is idle starts.
MayStart(p) ==
  /\ ~Busy(p) /\ Turn(p) /\ Cardinality({q \in Programs : Busy(q)}) < AtOnce
  /\ \A q \in Programs : <<q, p>> \in {<<"a1", "a2">>, <<"a1", "a3">>, <<"a2", "a3">>, <<"b1", "b2">>} => Busy(q)

Go(p, new) == run' = [run EXCEPT ![p] = new]
At(p, l) == Go(p, [run[p] EXCEPT !.at = l])
\* p goes on as `new`, and the entries of these remotes have a new stamp: "every entry has a stamp, `noted` [...], that is new
\* whenever the remote is put into the file and whenever a `sync` notes a push there, and the purge compares the stamp". An earlier
\* look of this clone went with the old stamp, so it does not count any more.
Renew(p, new, those) ==
  run' = [o \in Programs |->
            IF o = p THEN new
            ELSE IF Home(o) = Home(p) /\ run[o].pass = "deletion" /\ run[o].r \in those THEN [run[o] EXCEPT !.fresh = FALSE]
            ELSE run[o]]

\* The objects that something in the store leads to.
Reach(c) == Theirs \cup (IF refs[c] # {} \/ holder[c] = "commit" THEN Mine ELSE {})
                   \cup (IF holder[c] \in {"content", "hidden"} THEN {"content"} ELSE {})

-----------------------------------------------------------------------------
\* What a program does at a remote after step 4 of section 5.5. L and held: the ledger and the refs of its clone.

\* Step 5. The row Tombstone of the table: "Its session has any record on R".
Selected(L, led) == IF "tomb" \in L THEN IF led # {} /\ "tomb" \notin led THEN {"tomb"} ELSE {}
                    ELSE L \ led

\* Step 7. "A session with a purge tombstone is never pushed, and a ref with nothing left to hold is deleted."
StepSeven(q, L, held) ==
  IF "tomb" \in L THEN IF q.ref THEN [q EXCEPT !.at = "delete"] ELSE Idle
  ELSE IF "own" \in held /\ "entry" \in q.led /\ ~q.ref THEN [q EXCEPT !.at = "make"]
  ELSE Idle

\* What was seen says that nothing is left to do there: `done`, or `nothing there`.
Clean(q) == ~q.ref /\ (q.led = {} \/ "tomb" \in q.led)

\* "`fetch` looks at its remote and takes it out of the file when nothing is left to do there; it sends nothing. `sync` also
\* deletes. But a deletion that a tombstone brought is carried to another remote only where a consent stands for that remote".
\* "`purge <session>` by a person in such a clone orders the deletion for every remote of the file [...], and from then on it
\* needs no consent there".
MayDelete(q, c) == q.cmd = "purge" \/ (q.cmd = "sync" /\ (q.r \in note[c].by \/ Consent(c, q.r)))

AfterStepFour(q, c, L, held) ==
  IF q.pass = "deletion" THEN
    IF Clean(q) THEN [q EXCEPT !.at = "settle"]
    ELSE IF ~MayDelete(q, c) THEN Idle
    ELSE IF "tomb" \notin q.led THEN [q EXCEPT !.at = "publish"]
    ELSE [q EXCEPT !.at = "delete"]
  ELSE IF q.cmd = "fetch" \/ ~Consent(c, q.r) THEN Idle
  ELSE IF Selected(L, q.led) # {} THEN [q EXCEPT !.at = "publish"]
  ELSE StepSeven(q, L, held)

\* `purge` goes to each remote of the file, `sync` and `fetch` are at one.
NextRemote(todo) ==
  IF todo = {} THEN {Idle}
  ELSE {[Idle EXCEPT !.at = "look", !.cmd = "purge", !.r = r, !.todo = todo \ {r}] : r \in todo}
Onward(q) == IF q.cmd = "purge" THEN NextRemote(q.todo) ELSE {Idle}

-----------------------------------------------------------------------------
\* The part of `purge` in its clone, and what `sync` and `fetch` do again of it. (5.6, "In order")

StartPurge(p) ==
  LET c == Home(p) IN
  /\ MayStart(p) /\ c \in Purgers /\ LockFree(c)
  /\ Go(p, [Idle EXCEPT !.at = "note", !.cmd = "purge", !.part = "purge"])
  /\ UNCHANGED <<here, there, mishaps, ghosts>>

\* From here on the deletion is owed at these remotes.
Owed(c, those) == [order EXCEPT ![c] = [r \in Remotes |-> IF r \in those THEN "owed" ELSE @[r]]]
\* The tombstone is in the ledger. When a person ordered that, the clone owes the deletion to each remote of the file, and to
\* those that it knew of, whether the file has them or not.
Ordered(c) == IF asked[c] THEN Owed(c, met[c] \cup note[c].to) ELSE order

\* A person ran `purge` for the session in this clone, as far as the file knows: an entry of it has `isOrdered`; or it has no
\* tombstone yet and names no remote, which only a `purge` leaves (a tombstone that arrives comes from a remote).
ByAPerson(c) == note[c].by # {} \/ (note[c] # NoNote /\ ~Purged(c) /\ note[c].to = {})

\* The file comes first: "write `purging/<session id>` with [...] the mark that the removal here is not finished (`here`), and every
\* remote that may hold something of the session". A clone that a tombstone reaches writes it "after step 3 of 5.5 has accepted the
\* ledger and before step 4 moves a ref", with "the remote that it came from, and every other remote that may hold something". For
\* records that come back (ComesBack) it is written in the same way. A file without its tombstone: "the command first looks up again
\* which remotes may hold something, because a `sync` that was at work can have sent the session since, adds them to the file, and
\* writes the tombstone". Only a `sync` or `fetch` that goes on from a file with its tombstone takes the remotes as they are there.
\* An entry that is added is ordered when a person ran `purge` here.
WriteNote(p) ==
  LET c == Home(p)
      q == run[p]
      old == note[c]
      to == old.to \cup (IF q.part = "again" /\ Purged(c) /\ old # NoNote THEN {} ELSE MayHold(c))
                   \cup (IF q.part = "merge" THEN {q.r} ELSE {})
      ordered == q.part = "purge" \/ ByAPerson(c)
  IN
  /\ q.at = "note"
  /\ note' = [note EXCEPT ![c] = [here |-> TRUE, to |-> to, by |-> IF ordered THEN to ELSE {}]]
  /\ IF q.part = "purge" THEN asked' = [asked EXCEPT ![c] = TRUE] /\ order' = Owed(c, to) ELSE UNCHANGED <<asked, order>>
  /\ LET next == IF q.part = "merge" THEN "merge" ELSE IF Purged(c) THEN "refs" ELSE "tombstone"
     IN Renew(p, [q EXCEPT !.at = next], to \ old.to)
  /\ UNCHANGED <<ledger, copy, refs, objects, files, holder, there, mishaps, met, from>>

\* "write the tombstone (a ledger commit with the message `purge`)", "with the `session` and `at` of the file: a second run writes
\* the same record". The drafts of a killed writer go in the same transaction.
WriteTombstone(p) ==
  LET c == Home(p) IN
  /\ run[p].at = "tombstone"
  /\ ledger' = [ledger EXCEPT ![c] = @ \cup {"tomb"}]
  /\ refs' = [refs EXCEPT ![c] = @ \ {"draft"}]
  /\ order' = Ordered(c)
  /\ At(p, "refs")
  /\ UNCHANGED <<copy, objects, files, holder, note, there, mishaps, asked, met, from>>

\* "delete the local session ref, the store's refs of the session under `refs/register/remotes/`": one transaction.
DropRefs(p) ==
  LET c == Home(p) IN
  /\ run[p].at = "refs"
  /\ refs' = [refs EXCEPT ![c] = {}]
  /\ At(p, "files")
  /\ UNCHANGED <<ledger, copy, objects, files, holder, note, there, mishaps, ghosts>>

\* "the session's state files and its events that wait"
DropFiles(p) ==
  LET c == Home(p) IN
  /\ run[p].at = "files"
  /\ files' = [files EXCEPT ![c] = FALSE]
  /\ At(p, "objects")
  /\ UNCHANGED <<ledger, copy, refs, objects, holder, note, there, mishaps, ghosts>>

\* "remove the objects from the store that nothing refers to any more, also from packs"
DropObjects(p) ==
  LET c == Home(p) IN
  /\ run[p].at = "objects"
  /\ objects' = [objects EXCEPT ![c] = @ \cap Reach(c)]
  /\ At(p, "ask")
  /\ UNCHANGED <<ledger, copy, refs, files, holder, note, there, mishaps, ghosts>>

\* `here` "leaves it only when two things hold: the removal here ended without a failure [...]; and the store, asked afterwards,
\* has no object that no ref of gitregister reaches". Then `purge` goes "to each remote of the file", `sync` and `fetch` to
\* theirs: the look that brought a tombstone was made before this clone had it, so that remote is looked at again.
AskTheStore(p) ==
  LET c == Home(p)
      q == run[p]
      gone == q.whole /\ objects[c] \cap Mine = {}
  IN
  /\ q.at = "ask"
  /\ note' = [note EXCEPT ![c].here = @ /\ ~gone]
  /\ IF q.part = "purge" THEN \E new \in NextRemote(note[c].to) : Go(p, new) ELSE At(p, "look")
  /\ UNCHANGED <<ledger, copy, refs, objects, files, holder, there, mishaps, ghosts>>

\* "`purge <session> --give-up <remote>` takes that one remote out of the file of that session without contacting it". It goes on
\* from the file first, as every command does: with the tombstone still missing the remote would be looked up again.
GiveUp(p, r) ==
  LET c == Home(p) IN
  /\ MayStart(p) /\ c \in Purgers /\ LockFree(c) /\ Purged(c) /\ r \in note[c].to
  /\ note' = [note EXCEPT ![c].to = @ \ {r}, ![c].by = @ \ {r}]
  /\ order' = [order EXCEPT ![c][r] = "given up"]
  /\ UNCHANGED <<ledger, copy, refs, objects, files, holder, there, run, mishaps, asked, met, from>>

\* The drain captures the session: 5.3, step 1, "If the ledger has a purge tombstone for the session, stop: a purged session
\* is never captured again." It asks and writes in one hold of the lock. What a kill between its two transactions leaves is a
\* start here, "ref alone", and the next drain captures the session again.
Capture(p) ==
  LET c == Home(p) IN
  /\ MayStart(p) /\ c \in Captures /\ LockFree(c) /\ ~Purged(c) /\ ("own" \notin refs[c] \/ ~files[c] \/ "entry" \notin ledger[c])
  /\ ledger' = [ledger EXCEPT ![c] = @ \cup {"entry"}]
  /\ refs' = [refs EXCEPT ![c] = (@ \cup {"own"}) \ {"draft"}]
  /\ objects' = [objects EXCEPT ![c] = @ \cup Mine]
  /\ files' = [files EXCEPT ![c] = TRUE]
  /\ UNCHANGED <<copy, holder, note, there, run, mishaps, ghosts>>

-----------------------------------------------------------------------------
\* At a remote: section 5.5, steps 1 to 7, for `sync`, `fetch` and `purge`.

\* What a `sync` or `fetch` does first when something is not finished here, on its way to the remote r.
Again(cmd, r) == [Idle EXCEPT !.at = "note", !.cmd = cmd, !.part = "again", !.r = r]
StartAgain(p, cmd, r) ==
  LET c == Home(p) IN
  /\ MayStart(p) /\ r \in Uses(c) /\ Unfinished(c) /\ LockFree(c)
  /\ Go(p, Again(cmd, r))
  /\ UNCHANGED <<here, there, mishaps, ghosts>>

\* Step 1. "both come from one answer, or the refs from a later one than the ledger". A remote that the file names is visited for
\* the deletion: "`purge <session>` again, and every `sync` that goes to a remote named in a `purging/` file (also one that is not
\* shared), try that remote again first", and `fetch` "looks at its remote and takes it out". Such a look counts only when it comes
\* after the tombstone is in this clone. The stamp of the remote's entry is read before the look. Both are one step here: a note
\* that comes between them only leads to one more look.
Seen(q, c, r) ==
  [q EXCEPT !.at = "take in", !.part = "none", !.whole = TRUE, !.fresh = TRUE, !.r = r,
            !.pass = IF Purged(c) /\ (q.cmd = "purge" \/ r \in note[c].to) THEN "deletion" ELSE "plain",
            !.led = rledger[r], !.ref = rref[r]]

\* `sync` or `fetch` at one remote. A run that would change nothing is left out, but for one that begins while another program is
\* at work in the clone: what that one does can still give it something to do.
Useful(q, c) == ~(q.led \subseteq ledger[c] \cap copy[c][q.r]) \/ AfterStepFour(q, c, ledger[c], refs[c]) # Idle
StartLook(p, cmd, r) ==
  LET c == Home(p)
      q == Seen([Idle EXCEPT !.cmd = cmd], c, r)
  IN
  /\ MayStart(p) /\ r \in Uses(c) /\ ~Unfinished(c)
  /\ cmd = "sync" => (Consent(c, r) \/ r \in note[c].to)
  /\ Useful(q, c) \/ Working(c)
  /\ Go(p, q)
  /\ UNCHANGED <<here, there, mishaps, ghosts>>

Look(p) ==
  LET c == Home(p)
      q == Seen(run[p], c, run[p].r)
  IN
  /\ run[p].at = "look" /\ Turn(p)
  /\ Go(p, q)
  /\ UNCHANGED <<here, there, mishaps, ghosts>>

Meets(c, r, led) == IF led # {} THEN [met EXCEPT ![c] = @ \cup {r}] ELSE met

\* "A clone needs no file when it has nothing of the session at all: neither its ledger nor the store's copy of any remote's ledger
\* has a record of the session, the store has no ref and no file of it", and "the look that brought the tombstone saw no ref of
\* the session on that remote."
HasSomething(c) == ledger[c] # {} \/ (\E r \in Uses(c) : copy[c][r] # {}) \/ refs[c] # {} \/ files[c] \/ note[c] # NoNote
\* A purge arrives with what was seen, and there may be something to remove, here or there.
Arrives(c, q) ==
  "tomb" \in ledger[c] \cup q.led /\ (~Purged(c) \/ refs[c] # {}) /\ (HasSomething(c) \/ q.ref)
\* "The other way round, a merge that brings records of a session which is purged here, from a remote whose ledger has no tombstone
\* of it, writes the file for that remote as for a tombstone that arrives (DECISIONS D75)". The store's copy of that remote's ledger
\* did not have them; a merge that brings nothing new writes nothing, so a remote that was given up does not come back with every
\* `fetch`.
\* An explicit --accept replaces the trusted history. All records in the new history count as arriving now, including one
\* that was already in the old copy (D86, 6). Keep the tombstone here while moving the trusted copy to what was observed.
ComesBack(c, q) ==
  /\ Purged(c) /\ "tomb" \notin q.led /\ q.r \notin note[c].to
  /\ IF q.pass = "accept" THEN q.led # {} ELSE ~(q.led \subseteq copy[c][q.r])
NewCopy(old, q) == IF q.pass = "accept" THEN q.led ELSE old \cup q.led
FileFirst(c, q) == Arrives(c, q) \/ ComesBack(c, q)

\* Steps 2 to 4 when no file has to be written before them, and the way to it otherwise. "A run that finds the copy ahead of the
\* local ledger merges it, also when the remote has nothing new."
TakeIn(p) ==
  LET c == Home(p)
      q == run[p]
      L == ledger[c] \cup q.led
  IN
  /\ q.at = "take in" /\ Turn(p) /\ LockFree(c)
  /\ IF FileFirst(c, q)
     THEN /\ Go(p, [q EXCEPT !.at = "note", !.part = "merge"])
          /\ UNCHANGED <<here, met>>
     ELSE /\ ledger' = [ledger EXCEPT ![c] = L]
          /\ copy' = [copy EXCEPT ![c][q.r] = NewCopy(@, q)]
          /\ met' = Meets(c, q.r, q.led)
          /\ Go(p, AfterStepFour(q, c, L, refs[c]))
          /\ UNCHANGED <<refs, objects, files, holder, note>>
  /\ UNCHANGED <<there, mishaps, asked, order, from>>

\* Step 4 after the file was written. "The copy of the remote's ledger moves first, in a transaction of its own, and the local
\* ledger after it", and "Apply tombstones: delete local snapshots that were purged or scrubbed elsewhere". A kill between the two
\* is in HalfTaken. What follows is the removal of 5.6: a clone that a tombstone reaches "does what the purging clone does here".
Merge(p) ==
  LET c == Home(p)
      q == run[p]
  IN
  /\ q.at = "merge"
  /\ ledger' = [ledger EXCEPT ![c] = @ \cup q.led]
  /\ copy' = [copy EXCEPT ![c][q.r] = NewCopy(@, q)]
  /\ refs' = [refs EXCEPT ![c] = {}]
  /\ met' = Meets(c, q.r, q.led)
  /\ order' = IF Purged(c) THEN order ELSE Ordered(c)
  /\ At(p, "files")
  /\ UNCHANGED <<objects, files, holder, note, there, mishaps, asked, from>>

\* Step 6. "Push it to `refs/register/ledger` with the fetched commit as the expected old value. If the remote moved [...], go
\* back to step 1".
Publish(p) ==
  LET c == Home(p)
      q == run[p]
      sent == IF q.pass = "deletion" THEN {"tomb"} ELSE Selected(ledger[c], q.led)
  IN
  /\ q.at = "publish" /\ Turn(p)
  /\ IF rledger[q.r] = q.led /\ sent # {}
     THEN /\ rledger' = [rledger EXCEPT ![q.r] = @ \cup sent]
          /\ Go(p, [q EXCEPT !.at = "record", !.led = @ \cup sent])
     ELSE /\ At(p, "look")
          /\ UNCHANGED rledger
  /\ UNCHANGED <<here, rref, mishaps, ghosts>>

\* "On success, merge the pushed commit into the local ledger and move `trusted`, as step 4 does." So this merge writes the file
\* first as well: when the session was purged here since step 5, the remote has its records now, which that purge could not know.
\* Then `purge` "deletes the session ref with the value just seen as the expected one", when it saw one. When it saw none it looks
\* for the last time: "A look from before the tombstone proves nothing: another clone that merged the same ledger can push the
\* transcript after it".
Record(p) ==
  LET c == Home(p)
      q == run[p]
      L == ledger[c] \cup q.led
  IN
  /\ q.at = "record" /\ Turn(p) /\ LockFree(c)
  /\ IF FileFirst(c, q)
     THEN /\ Go(p, [q EXCEPT !.at = "note", !.part = "merge"])
          /\ UNCHANGED <<ledger, copy, met>>
     ELSE /\ ledger' = [ledger EXCEPT ![c] = L]
          /\ copy' = [copy EXCEPT ![c][q.r] = NewCopy(@, q)]
          /\ met' = Meets(c, q.r, q.led)
          /\ Go(p, IF q.pass = "plain" THEN StepSeven(q, L, refs[c]) ELSE [q EXCEPT !.at = IF q.ref THEN "delete" ELSE "look"])
  /\ UNCHANGED <<refs, objects, files, holder, note, there, mishaps, asked, order, from>>

\* Step 7: "build the tree of the snapshots that are current by the remote's ledger and present on either side". "Whoever writes
\* content of a session into the store (a fetch, the tree for a push, a ref) asks for the purge tombstone first, in the hold of the
\* lock in which it writes (the tree for a push is written in a hold of its own and no ref leads to it: a purge that ended before
\* has asked the store already [...])".
Make(p) ==
  LET c == Home(p) IN
  /\ run[p].at = "make" /\ Turn(p) /\ LockFree(c)
  /\ IF Purged(c) THEN At(p, "look") /\ UNCHANGED objects
     ELSE At(p, "push") /\ objects' = [objects EXCEPT ![c] = @ \cup {"commit"}]
  /\ UNCHANGED <<ledger, copy, refs, files, holder, note, there, mishaps, ghosts>>

\* Step 7, the transcript, "with the remote's value as the expected old value". When another sender was first, the remote has
\* other snapshots and the push is refused, or it has this very commit and Git answers that it is there, which counts as taken.
Push(p) ==
  LET q == run[p] IN
  /\ q.at = "push" /\ Turn(p)
  /\ IF rref[q.r] = q.ref
     THEN /\ rref' = [rref EXCEPT ![q.r] = TRUE]
          /\ from' = [from EXCEPT ![q.r] = [by |-> p, late |-> "tomb" \in rledger[q.r], cut |-> FALSE]]
          /\ met' = [met EXCEPT ![Home(p)] = @ \cup {q.r}]
          /\ At(p, "keep")
     ELSE /\ \E next \in {"look", "keep"} : At(p, next)
          /\ UNCHANGED <<rref, from, met>>
  /\ UNCHANGED <<here, rledger, mishaps, asked, order>>

\* The sender asks after its push. "In the hold of the lock in which a `sync` keeps what it pushed [...], it looks for the purge
\* tombstone of the session. When there is one, it keeps nothing, writes into the file at that remote the commit that it sent (a
\* file that the purge had finished is written anew), and deletes the ref on the remote in the same run, or the next command
\* does. When the push ended without an answer it asks in the same way, because the push can have landed" (Unanswered). Without a
\* tombstone such a sender keeps nothing either: it does not know what the remote has.
Keep(p) ==
  LET c == Home(p)
      q == run[p]
      to == note[c].to \cup {q.r}
      noted == [here |-> note[c].here \/ note[c] = NoNote, to |-> to, by |-> IF ByAPerson(c) THEN to ELSE {}]
      goesOn == IF noted.here THEN Again("sync", q.r) ELSE [Idle EXCEPT !.at = "look", !.cmd = "sync", !.r = q.r]
  IN
  /\ q.at = "keep" /\ Turn(p) /\ LockFree(c)
  /\ IF Purged(c)
     THEN /\ note' = [note EXCEPT ![c] = noted]
          /\ \E new \in {Idle, goesOn} : Renew(p, new, {q.r})
          /\ UNCHANGED refs
     ELSE /\ refs' = IF q.whole /\ "commit" \in objects[c] THEN [refs EXCEPT ![c] = @ \cup {q.r}] ELSE refs
          /\ Go(p, Idle)
          /\ UNCHANGED note
  /\ UNCHANGED <<ledger, copy, objects, files, holder, there, mishaps, ghosts>>

\* Step 7 for a purged session, and the last step of `purge` at a remote. It goes unseen: nothing is fetched of it.
Delete(p) ==
  LET q == run[p] IN
  /\ q.at = "delete" /\ Turn(p)
  /\ IF rref[q.r] = q.ref
     THEN /\ rref' = [rref EXCEPT ![q.r] = FALSE]
          /\ from' = [from EXCEPT ![q.r] = Nowhere]
          /\ IF q.pass = "deletion" /\ q.whole THEN At(p, "settle") ELSE \E new \in Onward(q) : Go(p, new)
     ELSE /\ At(p, "look")
          /\ UNCHANGED <<rref, from>>
  /\ UNCHANGED <<here, rledger, mishaps, asked, order, met>>

\* "When a remote leaves the file. After the deletion of the session's ref there was taken; or after a look that finds nothing left
\* to do". It counts "when the store's copy of the remote's ledger has not moved between the look and the write of the file", and "a
\* purge takes a remote out of the file only when the remote's entry is the one that it read before its last look". Records that
\* come back while the remote is in the file move the copy and leave the entry, so the one does not do the work of the other.
Settle(p) ==
  LET c == Home(p)
      q == run[p]
  IN
  /\ q.at = "settle" /\ Turn(p) /\ LockFree(c)
  /\ IF copy[c][q.r] \subseteq q.led /\ q.fresh
     THEN /\ note' = [note EXCEPT ![c].to = @ \ {q.r}, ![c].by = @ \ {q.r}]
          /\ order' = [order EXCEPT ![c][q.r] = IF @ # "owed" THEN @ ELSE IF "tomb" \in q.led THEN "done" ELSE "nothing there"]
          /\ \E new \in Onward(q) : Go(p, new)
     ELSE At(p, "look") /\ UNCHANGED <<note, order>>
  /\ UNCHANGED <<ledger, copy, refs, objects, files, holder, there, mishaps, asked, met, from>>

-----------------------------------------------------------------------------
\* A transcript that is not here is fetched: `transcript --fetch` (5.5, M4-5a), and step 7 when the remote's ref differs from
\* what was last seen.

Want(p, r) ==
  LET c == Home(p) IN
  /\ MayStart(p) /\ c \in Readers /\ r \in Uses(c)
  /\ ~Purged(c) /\ "entry" \in copy[c][r] /\ {"own", r} \cap refs[c] = {} /\ rref[r] /\ "commit" \notin objects[c]
  /\ Go(p, [Idle EXCEPT !.at = "want", !.cmd = "read", !.r = r])
  /\ UNCHANGED <<here, there, mishaps, ghosts>>

\* The command "asks the ledger for the purge tombstone again in the hold of the lock in which that one ref is fetched into the
\* store, and before anything of it is written there".
Bring(p) ==
  LET c == Home(p)
      q == run[p]
  IN
  /\ q.at = "want" /\ Turn(p) /\ LockFree(c)
  /\ IF ~rref[q.r] \/ Purged(c)
     THEN Go(p, Idle) /\ UNCHANGED objects
     ELSE /\ objects' = [objects EXCEPT ![c] = @ \cup Mine]
          /\ At(p, "store")
  /\ UNCHANGED <<ledger, copy, refs, files, holder, note, there, mishaps, ghosts>>

\* "A tree that passes is kept as the store's ref of that remote". A `sync --dry-run` writes none: "the objects that its fetch
\* brought stay in the store without a ref".
Store(p) ==
  LET c == Home(p)
      q == run[p]
  IN
  /\ q.at = "store"
  /\ refs' \in {refs, [refs EXCEPT ![c] = @ \cup {q.r}]}
  /\ Go(p, Idle)
  /\ UNCHANGED <<ledger, copy, objects, files, holder, note, there, mishaps, ghosts>>

-----------------------------------------------------------------------------
\* What goes wrong, MaxMishaps times in all.

Mishap == mishaps < MaxMishaps /\ mishaps' = mishaps + 1

\* A run that takes q.led into the copy and the ledger, killed in its middle: "The copy of the remote's ledger moves first, in a
\* transaction of its own, and the local ledger after it".
HalfTaken(c, q) ==
  LET inCopy == [copy EXCEPT ![c][q.r] = NewCopy(@, q)] IN
  \/ UNCHANGED <<ledger, copy, met>>
  \/ ledger' = ledger /\ copy' = inCopy /\ met' = Meets(c, q.r, q.led)
  \/ ledger' = [ledger EXCEPT ![c] = @ \cup q.led] /\ copy' = inCopy /\ met' = Meets(c, q.r, q.led)

\* A program is killed, or the machine stops. The cases have what a step can leave that is more than one write: "a Git that is
\* killed while it carries a transaction out: it moves the refs one after another" (5.1, D29). An answer that is lost, a remote that
\* refuses or cannot be reached and a store that cannot be written end the command in the same way, but after the push of a
\* transcript it asks first (Unanswered). A sender that is killed between the landing of its push and its question is the exception
\* of 5.6.
Kill(p) ==
  LET c == Home(p)
      q == run[p]
  IN
  /\ Busy(p) /\ Turn(p) /\ Mishap
  /\ Go(p, Idle)
  /\ from' = IF q.at = "keep" /\ Purged(c) /\ from[q.r].by = p THEN [from EXCEPT ![q.r].cut = TRUE] ELSE from
  /\ CASE q.at = "tombstone" ->
            /\ refs' \in {refs, [refs EXCEPT ![c] = @ \ {"draft"}]}
            /\ \/ UNCHANGED <<ledger, order>>
               \/ ledger' = [ledger EXCEPT ![c] = @ \cup {"tomb"}] /\ order' = Ordered(c)
            /\ UNCHANGED <<copy, objects, met>>
       [] q.at = "refs" ->
            /\ \E left \in SUBSET refs[c] : refs' = [refs EXCEPT ![c] = left]
            /\ UNCHANGED <<ledger, copy, objects, order, met>>
       [] q.at = "merge" ->
            /\ \E left \in SUBSET refs[c] : refs' = [refs EXCEPT ![c] = left]
            /\ HalfTaken(c, q)
            /\ order' = IF Purged(c) \/ ledger' = ledger THEN order ELSE Ordered(c)
            /\ UNCHANGED objects
       [] q.at = "take in" /\ LockFree(c) /\ ~FileFirst(c, q) ->
            /\ HalfTaken(c, q)
            /\ UNCHANGED <<refs, objects, order>>
       [] q.at = "objects" ->
            /\ objects' \in {objects, [objects EXCEPT ![c] = @ \cap (Reach(c) \cup {"content"})]}
            /\ UNCHANGED <<ledger, copy, refs, order, met>>
       [] OTHER -> UNCHANGED <<ledger, copy, refs, objects, order, met>>
  /\ UNCHANGED <<files, holder, note, there, asked>>

\* A step fails and the command goes on: "a run in which one of them could not be removed does all of it again next time". The
\* removal of the objects also fails when Git refuses to pack, "while a `git gc` that a person started lives". And at a remote the
\* tombstone cannot be signed: "the session ref is deleted all the same", and the remote stays in the file.
Fail(p) ==
  LET c == Home(p)
      q == run[p]
  IN
  /\ Mishap
  /\ \/ q.at = "refs" /\ Go(p, [q EXCEPT !.at = "files", !.whole = FALSE]) /\ UNCHANGED objects
     \/ q.at = "files" /\ Go(p, [q EXCEPT !.at = "objects", !.whole = FALSE]) /\ UNCHANGED objects
     \/ /\ q.at = "objects"
        /\ objects' \in {objects, [objects EXCEPT ![c] = @ \cap (Reach(c) \cup {"content"})]}
        /\ Go(p, [q EXCEPT !.at = "ask", !.whole = FALSE])
     \/ /\ q.at = "publish" /\ q.pass = "deletion" /\ q.ref /\ Turn(p)
        /\ Go(p, [q EXCEPT !.at = "delete", !.whole = FALSE])
        /\ UNCHANGED objects
  /\ UNCHANGED <<ledger, copy, refs, files, holder, note, there, ghosts>>

\* The push of a transcript ends without an answer: the remote has it or not, and the sender does not know. It goes on to its
\* question.
Unanswered(p) ==
  LET q == run[p] IN
  /\ q.at = "push" /\ Turn(p) /\ Mishap
  /\ Go(p, [q EXCEPT !.at = "keep", !.whole = FALSE])
  /\ \/ UNCHANGED <<rref, from, met>>
     \/ /\ rref[q.r] = q.ref
        /\ rref' = [rref EXCEPT ![q.r] = TRUE]
        /\ from' = [from EXCEPT ![q.r] = [by |-> p, late |-> "tomb" \in rledger[q.r], cut |-> FALSE]]
        /\ met' = [met EXCEPT ![Home(p)] = @ \cup {q.r}]
  /\ UNCHANGED <<here, rledger, asked, order>>

\* A person removes what else holds something of the session, which the message named.
HolderGoes(c) ==
  /\ holder[c] # "nobody"
  /\ holder' = [holder EXCEPT ![c] = "nobody"]
  /\ UNCHANGED <<ledger, copy, refs, objects, files, note, there, run, mishaps, ghosts>>

-----------------------------------------------------------------------------
\* What a clone can have of the session, r1 being the remote that it was fetched from. l: the ledger; o: the objects; h: what
\* else holds something of it.
Has(l, held, o, f, h) == [l |-> l, refs |-> held, o |-> o, f |-> f, h |-> h]
Kind(kind, r1) ==
  CASE kind = "captured"      -> Has({"entry"}, {"own"}, Mine, TRUE, "nobody")
    [] kind = "with a draft"  -> Has({"entry"}, {"own", "draft"}, Mine, TRUE, "nobody")
    [] kind = "draft alone"   -> Has({}, {"draft"}, Mine, TRUE, "nobody")   \* the first capture was killed
    [] kind = "ref alone"     -> Has({}, {"own", "draft"}, Mine, TRUE, "nobody")   \* ... between its two transactions (D72)
    [] kind = "sent"          -> Has({"entry"}, {"own", r1}, Mine, TRUE, "nobody")
    [] kind = "fetched"       -> Has({"entry"}, {r1}, Mine, FALSE, "nobody")
    [] kind = "ledger only"   -> Has({"entry"}, {}, {}, FALSE, "nobody")
    [] kind = "no ref"        -> Has({"entry"}, {}, Mine, FALSE, "nobody")
    [] kind = "files only"    -> Has({"entry"}, {}, {}, TRUE, "nobody")
    [] kind = "nothing"       -> Has({}, {}, {}, FALSE, "nobody")
    [] kind = "held commit"   -> Has({"entry"}, {"own"}, Mine, TRUE, "commit")
    [] kind = "held content"  -> Has({"entry"}, {"own"}, Mine, TRUE, "content")
    [] kind = "held unseen"   -> Has({"entry"}, {"own"}, Mine, TRUE, "hidden")
    [] kind = "unseen, no ref" -> Has({"entry"}, {}, Mine, FALSE, "hidden")
    [] kind = "old purge"     -> Has({"entry", "tomb"}, {"own"}, Mine, TRUE, "nobody")   \* see Leftover

\* A remote knows nothing of the session, or has its records, or the transcript too. What a remote knows of it, one of the two
\* clones knows: who else sent it is a clone that has not learned of the purge.
Init ==
  \E kind \in {k \in [Clones -> StartA \cup StartB] : k["A"] \in StartA /\ k["B"] \in StartB},
     kr \in [Remotes -> StartR], r1 \in Remotes \ OnlyB :
    LET K(c) == Kind(kind[c], r1) IN
    /\ \A c \in Clones : kind[c] \in {"sent", "fetched", "ledger only", "no ref", "files only", "unseen, no ref"}
                         => kr[r1] # "nothing"
    /\ \A r \in Remotes : kr[r] # "nothing" => \E c \in Clones : r \in Uses(c) /\ K(c).l # {}
    /\ rledger = [r \in Remotes |-> IF kr[r] = "nothing" THEN {} ELSE {"entry"}]
    /\ rref = [r \in Remotes |-> kr[r] = "all"]
    /\ ledger = [c \in Clones |-> K(c).l]
    /\ copy = [c \in Clones |-> [r \in Remotes |-> IF K(c).l # {} /\ r \in Uses(c) THEN rledger[r] ELSE {}]]
    /\ refs = [c \in Clones |-> K(c).refs]
    /\ objects = [c \in Clones |-> Theirs \cup K(c).o]
    /\ files = [c \in Clones |-> K(c).f]
    /\ holder = [c \in Clones |-> K(c).h]
    /\ note = [c \in Clones |-> NoNote]
    /\ run = [p \in Programs |-> Idle]
    /\ mishaps = 0
    /\ asked = [c \in Clones |-> FALSE]
    /\ order = [c \in Clones |-> [r \in Remotes |-> "none"]]
    /\ met = [c \in Clones |-> {r \in Remotes : copy[c][r] # {}}]
    /\ from = [r \in Remotes |-> IF kr[r] = "all" THEN [by |-> "another", late |-> FALSE, cut |-> FALSE] ELSE Nowhere]

Step(p) ==
  \/ WriteTombstone(p) \/ WriteNote(p) \/ DropRefs(p) \/ DropFiles(p) \/ DropObjects(p) \/ AskTheStore(p)
  \/ Look(p) \/ TakeIn(p) \/ Merge(p) \/ Publish(p) \/ Record(p) \/ Make(p) \/ Push(p) \/ Keep(p) \/ Delete(p) \/ Settle(p)
  \/ Bring(p) \/ Store(p)

Runs(p, cmd) == \E r \in Remotes : StartAgain(p, cmd, r) \/ StartLook(p, cmd, r)

Finished == Nobody /\ UNCHANGED vars

Next ==
  \/ \E p \in Programs :
       \/ StartPurge(p) \/ Runs(p, "sync") \/ Runs(p, "fetch") \/ Capture(p)
       \/ \E r \in Remotes : Want(p, r) \/ GiveUp(p, r)
       \/ Step(p) \/ Kill(p) \/ Fail(p) \/ Unanswered(p)
  \/ \E c \in Clones : HolderGoes(c)
  \/ Finished

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
\* A second safety world, for D86, 6. One remote. A finishes its purge and knows the remote had the tombstone. The
\* remote loses its register and B, which never heard of the purge, restores its older copy. This can happen again.
\* The previous world's guarantees about the actual contents of a remote rely on nobody replacing its history.
\* KnownThereIsSaid concerns A's knowledge and must still hold. Sharing.loss covers the choice of --restore itself.
Lose(r) ==
  /\ Nobody /\ Purged("A") /\ note["A"] = NoNote
  /\ "tomb" \in copy["A"][r] /\ "tomb" \in rledger[r] /\ ~rref[r]
  /\ rledger' = [rledger EXCEPT ![r] = {}]
  /\ UNCHANGED <<here, rref, run, mishaps, ghosts>>

Replaced(r) == "tomb" \in copy["A"][r] /\ "tomb" \notin rledger[r]

\* Stop after the ledger, or include the transcript. No run of A is active at either boundary.
Restore(r) ==
  /\ Nobody /\ rledger[r] = {} /\ copy["B"][r] = {"entry"} /\ ~Purged("B")
  /\ rledger' = [rledger EXCEPT ![r] = copy["B"][r]]
  /\ \E restoreRef \in BOOLEAN :
      /\ restoreRef => r \in refs["B"]
      /\ rref' = [rref EXCEPT ![r] = restoreRef]
      /\ from' = [from EXCEPT ![r] = IF restoreRef THEN [Nowhere EXCEPT !.by = "another"] ELSE Nowhere]
  /\ UNCHANGED <<here, run, mishaps, asked, order, met>>

\* Plain sync cannot cross the loss. After an explicit acceptance use the same write, merge and cut points as step 4.
\* If killed before the copy moves, this same explicit choice is still required. After it moves ordinary runs resume.
Accept(p, r) ==
  /\ Nobody /\ Home(p) = "A" /\ rledger[r] # {}
  /\ Go(p, [Seen([Idle EXCEPT !.cmd = "sync"], "A", r) EXCEPT !.pass = "accept"])
  /\ UNCHANGED <<here, there, mishaps, ghosts>>

LossNext ==
  IF \E r \in Remotes : Replaced(r)
  THEN \E r \in Remotes :
         /\ Replaced(r)
         /\ \/ Restore(r)
            \/ \E p \in Programs : Accept(p, r) \/ Step(p) \/ Kill(p)
  ELSE Next \/ \E r \in Remotes : Lose(r)
LossSpec == Init /\ [][LossNext]_vars

-----------------------------------------------------------------------------
\* Fairness.
SomebodyRuns(c, cmd) == \E p \in Programs : Home(p) = c /\ Runs(p, cmd)

\* A command that was started goes on until it ends or is killed.
CommandsGoOn == \A p \in Programs : WF_vars(Step(p))
\* A person removes what else holds something of the session and what a message named.
HoldersGo == \A c \in Clones : WF_vars(HolderGoes(c))
\* In every clone somebody runs `sync` again.
SyncAgain == \A c \in Clones : WF_vars(SomebodyRuns(c, "sync"))
\* In every clone somebody runs `fetch` again.
FetchAgain == \A c \in Clones : WF_vars(SomebodyRuns(c, "fetch"))
\* "Without a consent `sync` looks, leaves the remote in the file when it holds the session, and says that `purge <session>` deletes
\* it there." A person does that.
WaitsForAPerson(c) == \E r \in note[c].to : r \notin note[c].by /\ ~Consent(c, r)
PeopleAnswer == \A c \in Clones : WF_vars(WaitsForAPerson(c) /\ \E p \in Programs : Home(p) = c /\ StartPurge(p))
\* Nobody starts for ever what changes nothing: `purge` for a session that is purged when nothing asks for it, or a `sync` or
\* `fetch` that finds nothing to do.
WithReason ==
  \A p \in Programs : ~Busy(p) /\ run'[p] # run[p] =>
    /\ run'[p].part = "purge" => ~Purged(Home(p)) \/ WaitsForAPerson(Home(p))
    /\ run'[p].at = "take in" => Useful(run'[p], Home(p))

FairSpec == Init /\ [][Next /\ WithReason]_vars /\ CommandsGoOn /\ HoldersGo /\ SyncAgain /\ FetchAgain /\ PeopleAnswer

-----------------------------------------------------------------------------
\* The promises. The numbers are those of the task that this model was made for.
Places == Locked \cup {"idle", "look", "take in", "publish", "record", "make", "push", "keep", "delete", "settle", "want"}
TypeOK ==
  /\ ledger \in [Clones -> SUBSET {"entry", "tomb"}]
  /\ copy \in [Clones -> [Remotes -> SUBSET {"entry", "tomb"}]]
  /\ refs \in [Clones -> SUBSET ({"own", "draft"} \cup Remotes)]
  /\ objects \in [Clones -> SUBSET (Mine \cup Theirs)]
  /\ files \in [Clones -> BOOLEAN]
  /\ holder \in [Clones -> {"nobody", "commit", "content", "hidden"}]
  /\ note \in [Clones -> [here : BOOLEAN, to : SUBSET Remotes, by : SUBSET Remotes]]
  /\ \A c \in Clones : note[c].by \subseteq note[c].to /\ note[c].to \subseteq Uses(c)
  /\ \A c \in Clones : note[c] # NoNote /\ ~Purged(c) => note[c].here
  /\ rledger \in [Remotes -> SUBSET {"entry", "tomb"}]
  /\ rref \in [Remotes -> BOOLEAN]
  /\ \A p \in Programs : run[p].at \in Places
  /\ mishaps \in 0..MaxMishaps
  /\ asked \in [Clones -> BOOLEAN]
  /\ order \in [Clones -> [Remotes -> {"none", "owed", "done", "nothing there", "given up"}]]
  /\ met \in [Clones -> SUBSET Remotes]
  /\ from \in [Remotes -> [by : Programs \cup {"none", "another"}, late : BOOLEAN, cut : BOOLEAN]]

Content(c) == objects[c] \cap Mine # {} \/ files[c]
SaysFinished(c) == Purged(c) /\ note[c] = NoNote /\ ~Leftover(c) /\ ~Working(c)
GivenUp(r) == \E c \in Clones : order[c][r] = "given up"
\* The exception that 5.6 names: "A `sync` that is killed between the landing of its push and that note, after a purge of the same
\* clone looked there for the last time (that purge can have ended long before)." It lasts as long as that transcript is there.
Exempt(r) == from[r].cut

\* (1), (3) A clone that says that a purge is finished has nothing of the session: no ref, no object, no state file.
FinishedHereIsGoneHere == \A c \in Clones : SaysFinished(c) => ~Content(c) /\ refs[c] = {}

\* (1) When every clone says so, no clone and no remote has it, but for a remote that was given up and for the exception.
FinishedEverywhereIsNowhere ==
  (\A c \in Clones : SaysFinished(c)) =>
    /\ \A c \in Clones : ~Content(c)
    /\ \A r \in Remotes : rref[r] => GivenUp(r) \/ Exempt(r)

\* (1) A remote that `purge` called `done` has no ref of the session, but for a push that landed after the tombstone.
DoneThereIsGoneThere ==
  \A c \in Clones, r \in Remotes : order[c][r] = "done" => "tomb" \in rledger[r] /\ (~rref[r] \/ from[r].late)

\* (3) Whatever a purge was cut short by, the remotes that it still has to visit are not forgotten, nor is it that a person
\* ordered it.
OwedIsRemembered ==
  \A c \in Clones, r \in Remotes : ~Working(c) /\ order[c][r] = "owed" => r \in note[c].to /\ r \in note[c].by

Remembered(c) == note[c].to \cup (IF Leftover(c) THEN MayHold(c) ELSE {})

\* (1), (2) A remote that has records of a session which is purged here, and no tombstone of it, as far as the store's copy of its
\* ledger shows: the file of this clone names it, or it was given up. Without that nobody brings the tombstone there, and a clone
\* that has not learned of the purge goes on to share the session with it.
KnownThereIsSaid ==
  \A c \in Clones, r \in Remotes :
    ~Working(c) /\ Purged(c) /\ copy[c][r] # {} /\ "tomb" \notin copy[c][r] => r \in Remembered(c) \/ order[c][r] = "given up"

\* (1), (2) A transcript that is still, or again, on a remote which a clone that purged the session ever saw to have records of it:
\* a file names the remote, or it was given up, or the clone that sent it has not learned of the purge and the tombstone waits for
\* it on that remote, or it is the exception.
WhatStaysThereIsSaid ==
  \A r \in Remotes :
    rref[r] /\ Nobody /\ (\E c \in Clones : Purged(c) /\ r \in met[c]) =>
      \/ GivenUp(r)
      \/ \E c \in Clones : r \in Remembered(c)
      \/ from[r].by \in Programs /\ ~Purged(Home(from[r].by)) /\ "tomb" \in rledger[r]
      \/ Exempt(r)

\* (4) What something else holds keeps the purge unfinished.
WhatIsHeldIsSaid == \A c \in Clones : Purged(c) /\ holder[c] # "nobody" => ~SaysFinished(c)

\* (5) Nothing of another session goes, also not what both have.
OtherSessionStays == \A c \in Clones : Theirs \subseteq objects[c]

\* A clone writes to a remote only where a consent stands, or when a person ran `purge` for the session in that clone: "whoever may
\* push to one remote must not make this clone delete on another that its user never agreed to write to".
NothingUnasked ==
  \A p \in Programs : run[p].at \in {"publish", "push", "delete"} => Consent(Home(p), run[p].r) \/ asked[Home(p)]

\* (2) Nothing of the session comes into a clone that purged it.
PurgedStaysAway ==
  [][\A c \in Clones : Purged(c) => refs'[c] \subseteq refs[c] /\ objects'[c] \subseteq objects[c]]_vars

\* With FairSpec.
Gone(c) == Purged(c) /\ note[c] = NoNote /\ refs[c] = {} /\ ~Content(c)
GoneHere(c) == Purged(c) /\ ~note[c].here /\ refs[c] = {} /\ ~Content(c)

\* A command ends: no program waits for ever for a lock, or looks for ever.
CommandsEnd == \A p \in Programs : Busy(p) ~> ~Busy(p)
\* (3) A purge that was begun is finished, here and at its remotes.
APurgeIsFinished == \A c \in Clones : (note[c] # NoNote \/ Purged(c)) ~> Gone(c)
\* (3) Each remote that a purge has to visit is done or given up.
OwedIsDone == \A c \in Clones, r \in Remotes : order[c][r] = "owed" ~> order[c][r] # "owed"
\* (6) A clone learns of a purge from any remote that it uses, and removes its copy.
EveryCloneLearns == \A c \in Clones, r \in Remotes : (r \in Uses(c) /\ "tomb" \in rledger[r]) ~> GoneHere(c)
\* (2) A transcript that a push brings to a remote goes again when a clone that uses the remote has purged the session, whether the
\* tombstone was there before it or not.
ALatePushIsUndone ==
  \A c \in Clones, r \in Remotes : (rref[r] /\ Purged(c) /\ r \in Uses(c)) ~> (~rref[r] \/ GivenUp(r))
=============================================================================
