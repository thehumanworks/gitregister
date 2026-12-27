------------------------------- MODULE Sharing -------------------------------
(* How the records and the transcripts of sessions go from a clone to a remote and to other clones: `share`, `fetch`, `sync`,
   `transcript --fetch` and the automatic sync, and what `private`, `allow`, `link`, `unlink` and `repair` do beside them.

   WHAT IS MODELLED. ARCHITECTURE section 5.5, all of it, as DECISIONS D78 left it, and what it stands on: ledgers and their
   merge (4.2, 4.3; FORMATS 3.2, 3.3 and 4), the state files `trusted` and `pushed` (FORMATS 6), the lock and what a killed
   program leaves (5.1), what may go out (7.4). DECISIONS D12, D13, D18 to D21, D28, D29, D45 to D51, D57, D70, D72, D78, D80.
   REQ-SYNC-001, 002, 004 to 008, REQ-PRIV-004, REQ-LINK-009, REQ-LEDGER-001, 002, 005, REQ-STORE-007.
   Each clone has a ledger, what it accepted last from each remote, and what its user decided. A remote has branches, a ledger and
   one ref for the transcripts of each session. Programs take the steps of section 5.5 one at a time. Between any two steps
   another program takes one, the user decides something, a branch appears or goes, the remote loses its register (`git push
   --mirror`), or the program is killed.

   WHERE IT MEETS THE MODEL `purge`. A Tombstone is a record and merges by union like the others, so NoRecordIsLost speaks for it
   too. No session is purged or scrubbed in this model. The other one has who sends a tombstone, what its arrival deletes, that
   step 7 leaves a purged session alone, that whoever writes content of a session asks for a tombstone first, in the same hold of
   the lock, the sender of a transcript once more after its push (D70, D75), and the file of 5.6 that steps 4 and 6 write before a
   ref moves (D77). For this model a program that is killed after that file and before the ref is one that is killed before the
   merge. Of D70 this model has the order of a merge (Merge and CutInMerge: the copy of the remote's ledger first) and that of a
   look (SelectAndGate: the session refs are not older than the ledger). Neither model has `--accept` and `--restore` beside a
   purge.

   WHAT IS LEFT OUT.
   - What ends a run early for one remote: no connection, a refusal, a signature that cannot be made, a ledger or a tree that is
     not valid, the fifth try. For everybody else that is a program that stops between two steps, which is Cut. So the file
     `error` is not here, nor which kind of it a `fetch` may remove.
   - The consent with its URLs, unfit remotes, `register.<remote>.fetch`: a consent that does not stand is the level `none`.
   - Sub-sessions: they go with their root, so one session here stands for a session with all that it started.
   - Bytes, hashes, redaction, times. A withdrawal has a number where the product has a second. The model knows order, not time:
     "one without it counts as ended after the fixed time" (a marker that names no process) is not here, and a push that takes
     longer than that time can lose its marker.
   - What a kill leaves inside a capture (D72, rule 5); see Capture. Rule 5 has no case in a merge; see Merge and SelectAndGate.
   - Not covered, and left to the tests: a transcript file that was rewritten (here a newer state continues every state that its
     clone knows), two entries for one snapshot, records and trees of a newer format, shallow clones, heads that a clone lacks.
   Taken for granted of Git, as D18 and D51 found it: a push with an expected value is taken whole or not at all, and only while
   the ref has that value; a fetch by name brings what the ref is then, whole. One look sees the branches and the ledger of one
   moment, and the session refs of a later one: a server lists its refs one after another.
   It is a model of the design: that the code takes these steps and no others, the property tests have to show (README.md).

   WHERE IT SAYS MORE THAN THE TEXT. Section 5.5 is looser here, or silent (docs/plan/reports/MODEL-sharing.md, round 2).
   - TakePushed: a pushed commit is taken only when the store's copy of the remote's ledger and `trusted` are still what this run
     left there. The text takes it when it continues "what is accepted from the remote now" (step 6), and that is one of the two:
     a push that comes late then overwrites the new start that an `--accept`, killed halfway, had taken (WhatCameInStays, with
     Sharing.three.cfg). To ask the copy alone is not enough either (TrustedNeverGoesBack, with Sharing.beside.cfg).
   - GoesBack: a plain run selects after its merge, so what `--restore` puts back is judged by the ledger that the remote then
     has, a joined one too, and not by the local ledger alone (ARestoredTranscriptHasItsEntry, with Sharing.join.cfg).
   - EndMerge: a merge that was cut short is ended whenever a run starts, also when it starts again, and by `transcript --fetch`
     too. `trusted` stays, as packet M2-9 has it; "as if it had just been fetched" (step 4) would move it.
   - TakeTranscript: a snapshot without an entry is refused only after a second look at the ledger. That is D78, point 4, and
     packet M4-5a; section 5.5 does not have it yet. When step 3 refuses the ledger, the command is done with that remote.
   - Merge: an `--accept` that has to start again accepts what is there then. The code does so in the first try only, which is
     less, and the text does not say.

   THE CONSTANTS are small, and every change in the table below is found with them.
   - Runs: "A" and "B" are a program in each of two clones, the least that can race. "A2" is a second one in clone A: two
     terminals, or the automatic sync beside a person's.
   - Remotes: "hub"; and "vault", which takes the records for the commits of "hub", with a level of its own.
   - Commits: "k1" and "k3" of one session, "k3" made later, so that the session can have work that is not pushed; "k2" of a
     session of the other clone, which can be of mixed scope (Mixed).
   - Resumed: a session that both clones captured. Only then do two clones have content for one session ref.
   - Auto: the remotes whose sync a push starts. {} but in Sharing.auto.cfg.
   - MaxSnapshots = 2: a state that was replaced and a current one; 3 where both clones begin with one. MaxVoids = 2: both clones
     withdraw a pair, or one does twice.
   - MaxEvents = 2: two things happen beside the steps of the programs, a kill among them. A link that is made again after its
     branch is gone, and a push with a commit of its own beside another push, need three (Sharing.again.cfg, Sharing.auto.cfg).
   - LocalFirst = TRUE takes a step that only its own clone can see before the steps of others. Other orders end in the same
     states but pass through some that are then not looked at, so Sharing.full.cfg looks at all. It is FALSE for the temporal
     properties: it holds other programs back again and again, and weak fairness does not help a program that is held back.

   WHAT NEEDS FAIRNESS. Only the two temporal properties. ASyncEnds: a program that was started goes on. (A run starts again only
   when somebody else got something done or decided something.) ClonesSettle: besides, every clone syncs again after the last
   change. A person gives that, or the automatic sync after a push; "No other command publishes" (5.5), so a clone that nobody
   uses stays behind, and that is meant. After a loss a person also runs `sync --restore` where a sync says that the history is
   missing or replaced (RestoreSpec). Two programs of one clone also need that the one which waits for the lock gets it at last
   (LockSpec). In the product a command waits for it 10 seconds at most.

   THE CONFIGURATIONS, with distinct states, depth and seconds (2 workers, a busy machine).
                          gate  what for                                                                     states deep   time
     Sharing.cfg          fast  two clones, one session with two commits, everything, two things in all     419,814   65    99s
     Sharing.both.cfg     fast  a session that both clones captured, two things in all                       91,890   61    24s
     Sharing.beside.cfg   fast  two programs of one clone beside each other, two things in all              405,115   60    38s
     Sharing.again.cfg    fast  a link that is withdrawn and made again, three things in all                145,243   50    16s
     Sharing.auto.cfg     fast  the automatic sync beside another program, three things in all               87,759   37    14s
     Sharing.ends.cfg     fast  the temporal properties, a session that both clones captured, one thing      21,134   51    23s
     Sharing.loss.cfg     fast  the temporal properties after a loss, two things in all                      53,354   60    61s
     Sharing.three.cfg    full  two programs of one clone and one of the other, at the level `ledger`     1,660,835   70   151s
     Sharing.join.cfg     full  `--restore` after another clone's new start or a kill, two things in all  1,390,721   82    96s
     Sharing.other.cfg    full  the same session on two remotes, and a loss, two things in all              851,801   90    87s
     Sharing.two.cfg      full  two sessions, one of mixed scope, and two remotes, each with any level    2,327,496   66   338s
     Sharing.full.cfg     full  the world of Sharing.cfg without LocalFirst                                 639,197   65    83s

   THAT IT BITES. Each line is one change of the model, made as the product could be wrong, checked and taken back: the property
   that failed, and the states in its trace.
   With Sharing.cfg:
     the pushed commit holds the selection only                                 TypeOK                         23
     a withdrawal is not selected                                               NothingStaysWithoutAReason     9
     step 7 goes only to sessions with something to send                        NothingStaysWithoutAReason     20
     step 4 is skipped when the copy is what the remote has                     AFinishedSyncLeavesNothing     13
     step 7 goes on after a push of step 6 that lost the race                   ATranscriptHasItsEntry         31
     a manual link counts whichever withdrawals it names                        AWithdrawalStands              3
     a withdrawal waits for its branch and for `private` like a link            AWithdrawalReachesTheOthers    18
     step 4 takes the remote's ledger instead of the union                      NoRecordIsLost                 10
     the ledger is pushed without an expected value                             NoRecordIsLost                 27
     a run does not end a merge that was cut short                              WhatCameInStays                14
     no look at marks and level before the push of the ledger                   NothingPrivateIsSent           7
     `--restore` does not ask for private sessions                              NothingPrivateIsSent           17
     no such look before the push of a session ref                              NothingAboveTheLevelIsSent     11
     the level is not asked for a transcript                                    NothingAboveTheLevelIsSent     11
     `--restore` puts transcripts back at any level                             NothingAboveTheLevelIsSent     18
     a commit need not be on the remote                                         OnlyPublishedCommitsAreSent    7
     nobody asks for pending work                                               PendingWorkIsHeldBack          7
     all eligible records go, not only those that are lacking                   NothingIsSentTwice             13
     a session ref is pushed without an expected value                          NoTranscriptIsLost             28
     a sync also sends what the store keeps of others                           OnlyOwnTranscriptsAreSent      23
     step 6 does not take the pushed commit in                                  ADoneSyncIsNoted               9
     a ledger that is gone is taken for an empty one                            TrustedNeverGoesBack           11
     a second `--restore` finds the ledger there and leaves the session refs    ARestoreLeavesNothingBehind    27
     `transcript --fetch` refuses without a second look at the ledger           NoHonestTranscriptIsRefused    27
   With Sharing.both.cfg:
     a transcript without an entry is dropped at the first look                 NoTranscriptIsLost             23
     the tree of step 7 holds only what this clone sends                        NoTranscriptIsLost             20
   With Sharing.beside.cfg:
     step 6 notes its commit whatever was accepted meanwhile                    TrustedNeverGoesBack           15
     step 6 asks whether the copy moved, and not `trusted` (as the code does)   TrustedNeverGoesBack           21
     step 3 judges by a look that is older than `trusted`                       NoFalseAlarm                   10
     `--restore` does not ask again what was accepted last                      ARestoreBringsTheNewest        22
   With Sharing.again.cfg:
     a link that is made again waits for its branch                             ALinkMadeAgainReachesTheOthers 17
   With Sharing.auto.cfg:
     the automatic sync ends when the lock is held                              EveryPushIsFollowed            6
     a run clears every marker that is there at its end                         AWaitingPushIsShown            9
     a run clears the marker of a push that is still under way at its look      AWaitingPushIsShown            9
   With Sharing.ends.cfg (the trace, and what then goes on for ever):
     a program that was started need not go on                                  ASyncEnds                      20 and nothing more
     nobody runs `sync` again                                                   ClonesSettle                   13 and nothing more
     a push that lost the race is made again without a look                     ClonesSettle                   25 and nothing more
   With Sharing.loss.cfg (the trace, and what then goes on for ever):
     `--restore` leaves a ledger alone that is there and does not descend       ClonesSettle                   24 and back to 23
   With Sharing.three.cfg:
     step 6 asks only what was accepted last, not the copy (as the text says)   WhatCameInStays                30
   With Sharing.join.cfg:
     `--restore` goes by the file `trusted` alone                               ARestoreBringsTheNewest        21
     `--restore` judges a transcript by the local ledger, not by the joined one ARestoredTranscriptHasItsEntry 32
   With Sharing.other.cfg:
     `--restore` does not ask the remote's ledger for the entry of a transcript ARestoredTranscriptHasItsEntry 50

   WHAT WAITS FOR A DECISION. Questions 14, 15 and 16 (D78, point 9). For each the last section of this file has a promise that
   fails with the rules as they stand (Rules = {}) and holds with a proposed one, beside every other promise.
   14  A push to a remote starts no sync for another remote that takes the records for its commits, and leaves no marker for it.
       Rule: "a push is for each remote of its commits".
   15  Every `sync` fetches the transcripts of sessions that only others captured (REQ-SYNC-007). Rule: "own refs only". With it
       NothingStaysWithoutAReason says less of one clone (see Reads there), and ASettledRemoteIsClean says the rest of all.
   16  Work that only a branch of another remote has holds no transcript back. Rule: "work elsewhere counts".
   A rule that is taken over goes into the configurations with its promise. When all three are decided the constant can go. *)
EXTENDS Naturals, FiniteSets

CONSTANTS
  Runs,          \* the programs of gitregister that may run at one time: "A" and "A2" in clone A, "B" in clone B
  Remotes,       \* "hub" holds the code and a register; "vault" holds a register for the commits of "hub"
  Commits,       \* "k1" and "k3" are of session "s1", which clone A captured; "k2" is of "s2" of clone B
  Mixed,         \* the sessions of mixed scope
  Resumed,       \* the sessions that both clones captured, as when a conversation is gone on with in the other clone
  Does,          \* what happens in a configuration: names of commands and events
  Auto,          \* the remotes with `register.<remote>.auto`
  StartLevels,   \* the levels that a clone can have for a remote at the start
  StartHeads,    \* the sets of commits that can be on the branches of a remote at the start
  MaxSnapshots,  \* how many states of a session are captured
  MaxVoids,      \* how often one pair of commit and session is withdrawn
  MaxEvents,     \* how many things happen beside the steps of the programs, a program that is killed among them
  LocalFirst,    \* whether steps that only one clone can see come before those of others (see Alone)
  Rules          \* rules that are proposed and not decided (see the header); {} is the specification as it stands

VARIABLES
  led,      \* clone -> its ledger, `refs/register/ledger` (section 4.2)
  kept,     \* clone, remote -> `refs/register/remotes/<remote>/ledger`: the store's copy of the remote's ledger
  trust,    \* clone, remote -> the state file `remotes/<remote>/trusted`
  stood,    \* clone, remote, session -> `refs/register/remotes/<remote>/sessions/...`: the snapshots in it
  note,     \* clone, remote -> its `pushed` markers, each a number: a push that no sync followed yet (events of the queue,
            \* FORMATS 6)
  mark,     \* clone, session -> the state file `sharing/<session>`
  level,    \* clone, remote -> the level that is agreed and in force
  branch,   \* clone -> the commits that a local branch reaches
  away,     \* clone -> the commits that a remote-tracking branch of some other remote reaches, as of a fork
  heads,    \* remote -> the commits that its branches and tags reach
  rl,       \* remote -> its `refs/register/ledger`
  rs,       \* remote, session -> its `refs/register/sessions/...`: the snapshots in it
  lost,     \* remote -> how often it lost its register
  unseen,   \* clone, remote -> commits that this clone pushed and that no finished sync has seen since, for a remote in Auto,
            \* each with whether its automatic sync was cut short (for two promises only; no program reads it)
  run,      \* program -> where it is and what it knows
  left      \* how many things may still happen

clone == <<led, kept, trust, stood, note>>
user  == <<mark, level, branch, away>>
there == <<heads, rl, rs, lost, unseen>>
vars  == <<clone, user, there, run, left>>

-----------------------------------------------------------------------------
(* The world of names. *)

Home(p)   == IF p = "B" THEN "B" ELSE "A"
Clones    == {Home(p) : p \in Runs}
Of(k)     == IF k = "k2" THEN "s2" ELSE "s1"
Sessions  == {Of(k) : k \in Commits}
Owner(s)  == IF s = "s2" THEN "B" ELSE "A"         \* the clone with its commits
CodeOf(r) == IF r = "vault" THEN "hub" ELSE r      \* `register.<remote>.commits`
Levels    == {"none", "ledger", "all"}
Marks     == {"default", "never", "allow"}
Numbers   == 1..MaxVoids
Snapshots == 1..MaxSnapshots
Losses    == 0..(IF "lose" \in Does THEN MaxEvents ELSE 0)

-----------------------------------------------------------------------------
(* Records and ledgers (section 4.3, FORMATS section 3). A record is its content, so the merge of two ledgers is the
   union of two sets. *)

Link(k)           == <<"link", k>>            \* an observation: the session made the commit
Void(k, n)        == <<"void", k, n>>         \* the n-th withdrawal of the pair
Manual(k, V)      == <<"manual", k, V>>       \* a person's link; `after` names the withdrawals V that it answers
Entry(s, n, c, V) == <<"entry", s, n, c, V>>  \* the SessionEntry of the n-th snapshot; `replaces` names the snapshots V. (An
                                              \* entry of the product does not say that clone c captured it. Here it tells who
                                              \* has the content.)

Records == {Link(k) : k \in Commits}
           \cup {Void(k, n) : k \in Commits, n \in Numbers}
           \cup {Manual(k, V) : k \in Commits, V \in SUBSET Numbers}
           \cup {Entry(s, n, c, V) : s \in Sessions, n \in Snapshots, c \in Clones, V \in SUBSET Snapshots}

SessionOf(rec) == IF rec[1] = "entry" THEN rec[2] ELSE Of(rec[2])

VoidsOf(L, k)   == {n \in Numbers : Void(k, n) \in L}
ManualsOf(L, k) == {V \in SUBSET Numbers : Manual(k, V) \in L}
HasLink(L, k)   == Link(k) \in L \/ ManualsOf(L, k) # {}

\* FORMATS 3.2: a Void is answered "when some `manual` Link of the same pair lists the Void's record ID in `after`"; otherwise it
\* is open, and an open Void withdraws every link of the pair.
Withdrawn(L, k) == VoidsOf(L, k) \ UNION ManualsOf(L, k) # {}
IsLinked(L, k)  == HasLink(L, k) /\ ~Withdrawn(L, k)

\* FORMATS 3.3: "A snapshot is current when it has a SessionEntry, no SessionEntry of the same session lists it in `replaces`".
\* With more than one the session has diverged.
Entries(L, s)       == {rec \in L : rec[1] = "entry" /\ rec[2] = s}
Described(L, s)     == {rec[3] : rec \in Entries(L, s)}
Current(L, s)       == Described(L, s) \ UNION {rec[5] : rec \in Entries(L, s)}
CapturedBy(c, L, s) == {rec[3] : rec \in {rec \in Entries(L, s) : rec[4] = c}}

(* A commit of a remote's ledger is known by its history. Every push names the value that it replaces, so between two losses of
   the remote the pushes make one line of commits, each with more records than the one before, and on one line the records tell
   the commit. A commit is therefore a function: for each line (0 before the first loss, 1 after it, ...) the records of the
   last commit of that line in its history, and {} for a line that it knows nothing of. *)
Nothing == [e \in Losses |-> {}]                                  \* no ledger
Tree(h) == UNION {h[e] : e \in Losses}                            \* the records of the commit
Child(h, tree, line) == [h EXCEPT ![line] = tree]                 \* a commit made now, with `h` as its parent
Descends(h, old) == \A e \in Losses : old[e] \subseteq h[e]       \* `old` is `h`, a commit before it, or no ledger
Both(h, g) == [e \in Losses |-> h[e] \cup g[e]]                   \* the history of a commit with two parents

-----------------------------------------------------------------------------
(* What may go to a remote (section 5.5, "Eligible for R"). `b` is what a run knows:
     seen, now      the remote's ledger as it was seen, and as it is after the run's own push
     refs, heads    the remote's session refs (once they were read), and the commits below the heads of its `commits` remote
     level, marks   the agreed level and the sharing state of each session
     mine           the local ledger, after the merge
     work, away     the commits on local branches, and on remote-tracking branches of other remotes, after the merge *)

\* The default is to share, except for a session of mixed scope.
MayLeave(marks, s) == marks[s] = "allow" \/ (marks[s] = "default" /\ s \notin Mixed)

\* Link and Void: "Its commit is published for R and its session's sharing state is not `never` [...]. Or R already has a link of
\* the same commit and session: then a Void goes wherever its commit is now and whatever the sharing state is, `never` included,
\* [...] and a Link goes unless the state is `never`". R is the ledger that this run saw.
IsThere(b, k) == HasLink(Tree(b.seen), k)
PairGoes(b, rec) ==
  \/ (rec[2] \in b.heads \/ IsThere(b, rec[2])) /\ MayLeave(b.marks, Of(rec[2]))
  \/ rec[1] = "void" /\ IsThere(b, rec[2])

\* "A session has *pending work* for R when one of its links that is not void names a commit that the code repository has, that is
\* reachable from a local branch [...], and that is not published for R." Proposed (question 16): or from a remote-tracking
\* branch of a remote other than R's `commits` remote.
LinkedBy(b, s)   == {k \in Commits : Of(k) = s /\ IsLinked(b.mine, k)}
Work(b)          == b.work \cup (IF "work elsewhere counts" \in Rules THEN b.away ELSE {})
HasPending(b, s) == (LinkedBy(b, s) \cap Work(b)) \ b.heads # {}

\* SessionEntry: "Its session's sharing state is not `never` [...]; some link of the session that is not void is on R or
\* eligible; and the session has no pending work, unless its state is `allow`".
EntryGoes(b, s) ==
  /\ MayLeave(b.marks, s)
  /\ \E k \in LinkedBy(b, s) : k \in b.heads \/ IsThere(b, k)
  /\ b.marks[s] = "allow" \/ ~HasPending(b, s)

\* Step 5: "the eligible records that the remote lacks".
Selected(b) ==
  IF b.level = "none" THEN {}
  ELSE {rec \in b.mine \ Tree(b.seen) : IF rec[1] = "entry" THEN EntryGoes(b, rec[2]) ELSE PairGoes(b, rec)}

\* Step 5: "with `share` = `all`, each current snapshot whose SessionEntry is on the remote or selected, whose session may be
\* shared now [...], whose content is local and that the remote's session ref does not hold"; and "`sync` publishes only from the
\* clone's own session refs", which hold what the clone captured.
ToSend(b, c, s) ==
  IF b.level = "all" /\ EntryGoes(b, s)
  THEN (Current(b.mine, s) \cap CapturedBy(c, b.mine, s) \cap Described(Tree(b.now), s)) \ b.refs[s]
  ELSE {}

\* Which session refs a run fetches: today that of every session with a ref that the store does not know. Proposed (question 15):
\* only that of a session which this clone captured itself, and it sends no other.
Reads(b, c, s) == "own refs only" \in Rules => CapturedBy(c, b.mine, s) # {}

\* Step 7: "For each session with a snapshot to send, and each session whose ref on the remote holds a snapshot that the
\* remote's ledger no longer calls current (replaced, scrubbed or purged), also when nothing is selected".
Replaced(b, s) == (b.refs[s] \cap Described(Tree(b.now), s)) \ Current(Tree(b.now), s)
ToWrite(b, c)  ==
  IF b.level = "none" THEN {}
  ELSE {s \in Sessions : ToSend(b, c, s) # {} \/ (Reads(b, c, s) /\ Replaced(b, s) # {})}

\* "build the tree of the snapshots that are current by the remote's ledger and that the remote's ref holds or step 5 selected".
\* A tree without a snapshot is no ref.
NewRef(b, c, s) == (b.refs[s] \cap Current(Tree(b.now), s)) \cup ToSend(b, c, s)

\* Step 7, first case: "The remote's tree holds a snapshot that the ledger, as fetched in this run, has no entry for at all."
MustLook(b, c) == ~b.twice /\ \E s \in ToWrite(b, c) : ~(b.refs[s] \subseteq Described(Tree(b.now), s))

-----------------------------------------------------------------------------
(* The programs. A run is a record; `pc` says which step it has done:
     idle, over (starts, or starts again), looked, merged, trusted, open (the gate let the ledger through), pushed, took,
     refs (step 7), refopen (the gate let one session ref through),
     back (`--restore` has something to put back), backopen (the gate let that ledger through), backrefs,
     pushing (waits for the user's `git push`), refused (a transcript that was fetched did not pass), draining
   `cmd` is what was asked for (sync, accept, restore, get, auto), `how` what this pass does, `at` the session at hand, `more`
   the remotes that the run goes on to after this one. *)

Idle   == [pc |-> "idle"]
NoLook == [level |-> "none", marks |-> <<>>, last |-> Nothing]

\* "The store's lock is held while a fetch writes and while a merge is written, never during the first look or a push".
HasLock == {"merged", "took", "draining"}
Free(p) == \A q \in Runs \ {p} : Home(q) = Home(p) => run[q].pc \notin HasLock

\* What was accepted last from a remote "is the copy where it continues the commit that `trusted` names, and that commit
\* otherwise"; without the file it is the copy (FORMATS 6).
Accepted(file, copy) == IF Descends(copy, file) THEN copy ELSE file
Last(c, r)           == Accepted(trust[c][r], kept[c][r])

\* Step 4: "A copy that has a record which the local ledger lacks is a merge that was cut short: a comparison of the two trees,
\* not of the commits" (D80).
IsCutShort(c, r) == ~(Tree(kept[c][r]) \subseteq led[c])

(* A step that reads and writes only what its own clone has can be taken before the steps of others: the order between them
   makes no difference to either. With LocalFirst that is the only order looked at. It is not used for a clone with two
   programs, which see each other's writes. *)
Alone(p) ==
  /\ LocalFirst
  /\ \/ run[p].pc \in {"merged", "pushed", "took", "back"}
     \/ run[p].pc = "over" /\ IsCutShort(Home(p), run[p].r)
     \/ run[p].pc = "refs" /\ ~MustLook(run[p], Home(p))
  /\ \A q \in Runs \ {p} : Home(q) # Home(p)

At(p, pc) == run[p].pc = pc /\ \A q \in Runs \ {p} : ~Alone(q)

Go(p, new) == run' = [run EXCEPT ![p] = new]
End(p)     == Go(p, Idle)
Start(how, cmd, r, s, more) == [pc |-> "over", how |-> how, cmd |-> cmd, r |-> r, at |-> s, more |-> more]
StartOver(p, how) ==
  LET b == run[p] IN Go(p, Start(how, b.cmd, b.r, IF b.cmd = "get" THEN b.at ELSE "", b.more))
\* The run is done with this remote, or cannot go on with it. "One remote that fails does not stop the others."
Leave(p) ==
  LET b == run[p] IN
  IF b.more = {} THEN End(p) ELSE \E r \in b.more : Go(p, Start("sync", b.cmd, r, "", b.more \ {r}))

\* The run finished for this remote: it "clears the markers that it read before its look at the remote".
Finish(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ Leave(p)
  /\ note' = [note EXCEPT ![c][b.r] = @ \ b.noted]
  /\ unseen' = [unseen EXCEPT ![c][b.r] = {u \in @ : u[1] \notin b.heads}]

\* What a run would know that began now and had nothing to merge.
Basis(c, r) ==
  [seen |-> rl[r], now |-> rl[r], refs |-> rs[r], heads |-> heads[CodeOf(r)],
   level |-> level[c][r], marks |-> mark[c], mine |-> led[c], work |-> branch[c], away |-> away[c]]

\* A sync of this clone would change nothing.
AtRest(c, r) ==
  /\ trust[c][r] = rl[r] /\ kept[c][r] = rl[r]
  /\ Tree(rl[r]) \subseteq led[c]
  /\ Selected(Basis(c, r)) = {}
  /\ ToWrite(Basis(c, r), c) = {}

\* The markers that a run may clear when it finishes: "the markers that it read before its look at the remote, and of those only
\* the ones whose push had ended by then". (Reading them and the look are one step here. The order counts: a marker that is read
\* after the look can be of a push that the look did not see.)
Ended(c, r) == note[c][r] \ {run[q].no : q \in {q \in Runs : Home(q) = c /\ run[q].pc = "pushing"}}

\* Step 1, Look: "`ls-remote` the remote for `refs/register/ledger` and [...] its branch and tag heads". What the user agreed to
\* and set for each session is read at the same time; the gates before the pushes compare it again.
Look(p, r, how, cmd, s, more) ==
  LET c == Home(p) IN
  Go(p, [pc |-> "looked", how |-> how, cmd |-> cmd, r |-> r, at |-> s, more |-> more,
         seen |-> rl[r], now |-> rl[r], heads |-> heads[CodeOf(r)], refs |-> [x \in Sessions |-> {}],
         level |-> level[c][r], marks |-> mark[c], mine |-> {}, work |-> {}, away |-> {},
         known |-> <<trust[c][r], kept[c][r]>>, noted |-> Ended(c, r), asof |-> NoLook, twice |-> FALSE])

\* A run begins with its look, unless there is a merge to end first.
Begins(p, r, cmd, s) ==
  /\ IF IsCutShort(Home(p), r) THEN Go(p, Start(cmd, cmd, r, s, {})) ELSE Look(p, r, cmd, cmd, s, {})
  /\ UNCHANGED <<clone, user, there, left>>

\* The user runs `sync`, `sync --accept` or `sync --restore`. With the level `none` a sync is a `fetch`: "a remote without a
\* consent that stands gets steps 1 to 4". The last three lines leave out runs that can do nothing: nothing happens any more
\* and nothing is left to do; nothing to accept; the remote never lost anything.
Begin(p, r, cmd) ==
  /\ At(p, "idle") /\ cmd \in Does
  /\ left > 0 \/ ~AtRest(Home(p), r)
  /\ cmd = "accept" => ~Descends(rl[r], Last(Home(p), r))
  /\ cmd = "restore" => lost[r] > 0
  /\ Begins(p, r, cmd, "")

LookAgain(p) ==
  LET b == run[p] IN
  /\ At(p, "over") /\ ~IsCutShort(Home(p), b.r)
  /\ Look(p, b.r, b.how, b.cmd, b.at, b.more)
  /\ UNCHANGED <<clone, user, there, left>>

\* "`fetch`, `sync` (with `--accept` and `--restore` too) and `repair` end it before anything else that they do with that remote,
\* from the store alone: the copy goes through this step as if it had just been fetched". With the lock, and each time that a run
\* starts, also when it starts again: another program of the clone can be killed at any time. `trusted` does not move (packet
\* M2-9), and need not: see Accepted. (A tombstone in the copy gets its file first: the model `purge`.)
EndMerge(p) ==
  LET c == Home(p)
      r == run[p].r IN
  /\ At(p, "over") /\ Free(p) /\ IsCutShort(c, r)
  /\ led' = [led EXCEPT ![c] = @ \cup Tree(kept[c][r])]
  /\ UNCHANGED <<kept, trust, stood, note, user, there, run, left>>

\* `--restore` has something to put back: it "pushes what was accepted last from that remote (step 4) to a remote whose ledger is
\* missing; to a remote whose ledger is there and does not descend from it, it pushes a commit with both as parents and the union
\* of both as its tree".
PutsBack(b, last) == b.how = "restore" /\ last # Nothing /\ ~Descends(b.seen, last)

\* "It also sends nothing while the ledger that it would put back has a record of a session whose sharing state is `never` here".
Barred(b, last) == \E rec \in Tree(last) : ~MayLeave(b.marks, SessionOf(rec))

\* Steps 2 to 4 up to the refs: fetch, validate, "Write `refs/register/remotes/<remote>/ledger`. Union the fetched tree into the
\* local ledger". "The copy of the remote's ledger moves first, in a transaction of its own, and the local ledger after it". The
\* two are one step here, because the run has the lock for both, and still when it is at "merged"; who is killed between them does
\* CutInMerge. A merge adds no session ref, so rule 5 of D72 (session refs before the ledger) has no case here. The first case is
\* that of an old look: another program of the clone accepted something since, or the fetch by name brings another commit.
\* A `--restore` that finds no ledger there has nothing to fetch, and decides without the lock.
Merge(p) ==
  LET b    == run[p]
      c    == Home(p)
      r    == b.r
      last == Last(c, r) IN
  /\ At(p, "looked") /\ (~Free(p) => PutsBack(b, last) /\ b.seen = Nothing)
  /\ UNCHANGED <<trust, stood, note, user, there, left>>
  /\ IF b.known # <<trust[c][r], kept[c][r]>> \/ (b.seen \notin {Nothing, kept[c][r]} /\ rl[r] # b.seen)
     THEN StartOver(p, b.how) /\ UNCHANGED <<led, kept>>
     ELSE IF PutsBack(b, last)
     THEN /\ UNCHANGED <<led, kept>>
          /\ IF b.level = "none" \/ Barred(b, last) THEN Leave(p)
             ELSE Go(p, [b EXCEPT !.pc = "back", !.mine = led[c], !.work = branch[c], !.away = away[c]])
     \* Step 3: "The fetched ledger must descend from `remotes/<remote>/trusted`", here from what was accepted last. "Otherwise
     \* nothing is merged, no ref is written, the error is recorded"; and "A remote whose ledger is gone although one was trusted
     \* is reported as *missing*, not treated as empty".
     ELSE IF b.how # "accept" /\ ~Descends(b.seen, last)
     THEN Leave(p) /\ UNCHANGED <<led, kept>>
     ELSE /\ led' = [led EXCEPT ![c] = @ \cup Tree(b.seen)]
          /\ kept' = [kept EXCEPT ![c][r] = b.seen]
          /\ Go(p, [b EXCEPT !.pc = "merged", !.mine = led'[c], !.work = branch[c], !.away = away[c], !.known = <<>>,
                             !.refs = IF b.how = "get" THEN rs[r] ELSE @])

\* Step 4: "Move `trusted`", a file, written after the refs. (`--accept` of a ledger that is gone removes it.)
Trust(p) ==
  LET b == run[p] IN
  /\ At(p, "merged")
  /\ trust' = [trust EXCEPT ![Home(p)][b.r] = b.seen]
  /\ Go(p, [b EXCEPT !.pc = "trusted"])
  /\ UNCHANGED <<led, kept, stood, note, user, there, left>>

\* "Whether anything may be sent (the consent with its URLs, the level, the `commits` remote, each session's state, and the
\* local ledger that the selection was made from) is asked again just before each push [...]; when the answer changed, nothing
\* is pushed and the run starts again."
Changed(p) ==
  LET b == run[p]
      c == Home(p) IN
  level[c][b.r] # b.level \/ mark[c] # b.marks \/ led[c] # b.mine

\* What was accepted last, said once more without Accepted: for a promise about `--restore`.
Newest(c, r) == IF Descends(kept[c][r], trust[c][r]) THEN kept[c][r] ELSE trust[c][r]
\* What the last look before a push found: for the promises only.
AsOf(p) ==
  LET c == Home(p)
      r == run[p].r IN
  [level |-> level[c][r], marks |-> mark[c], last |-> IF run[p].pc = "back" THEN Newest(c, r) ELSE Nothing]

\* Step 5, and the look before the push of step 6. Without a level the run is finished here. "[T]he state of each session ref on
\* the remote is known before the selection", and step 1 allows both ways to know it: "both come from one answer, or the refs from
\* a later one than the ledger". The code does the first. Here it is the second, which can see more: a transcript whose entry
\* this run has not seen. At the level `all` the refs are fetched, and the store keeps what it could check. That is a write of
\* its own, after the merge, because the check asks the merged ledger for each entry; and it moves no ledger (D72, rule 5, has no
\* case). (That the ledger is asked for a tombstone in the hold that writes these refs is a matter of the model `purge`.)
SelectAndGate(p) ==
  LET b == [run[p] EXCEPT !.refs = rs[run[p].r]]
      c == Home(p)
      isKept(s) == Reads(b, c, s) /\ b.refs[s] # {} /\ b.refs[s] \subseteq Described(b.mine, s) IN
  /\ At(p, "trusted") /\ b.how # "get"
  /\ stood' = IF b.level # "all" THEN stood
              ELSE [stood EXCEPT ![c][b.r] = [s \in Sessions |-> IF isKept(s) THEN b.refs[s] ELSE @[s]]]
  /\ UNCHANGED <<led, kept, trust, user, heads, rl, rs, lost, left>>
  /\ IF b.level = "none" THEN Finish(p)
     ELSE /\ UNCHANGED <<note, unseen>>
          /\ IF Selected(b) = {} THEN Go(p, [b EXCEPT !.pc = "refs"])
             ELSE IF Changed(p) THEN StartOver(p, "sync")
             ELSE Go(p, [b EXCEPT !.pc = "open", !.asof = AsOf(p)])

\* Step 6: "make a commit whose parent is the remote's ledger and whose tree is the remote's records plus the selection [...].
\* Push it to `refs/register/ledger` with the fetched commit as the expected old value. If the remote moved [...], go back to
\* step 1". Between the gate and this step lies the window that the specification names as a known limit.
PushLedger(p) ==
  LET b   == run[p]
      new == Child(b.seen, Tree(b.seen) \cup Selected(b), lost[b.r]) IN
  /\ At(p, "open")
  /\ UNCHANGED <<clone, user, heads, rs, lost, unseen, left>>
  /\ IF rl[b.r] = b.seen
     THEN /\ rl' = [rl EXCEPT ![b.r] = new]
          /\ Go(p, [b EXCEPT !.pc = "pushed", !.now = new, !.asof = NoLook])
     ELSE UNCHANGED rl /\ StartOver(p, "sync")

\* Step 6: "On success, merge the pushed commit into the local ledger and move `trusted`, as step 4 does [...]. The pushed
\* commit is taken only when it continues what is accepted from the remote now; when another program of this clone accepted
\* something else meanwhile, nothing is written and that program's result stands." Here that is so as soon as the copy or
\* `trusted` is not any more what this run left there (see the header).
TakePushed(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "pushed") /\ Free(p)
  /\ UNCHANGED <<trust, stood, note, user, there, left>>
  /\ IF kept[c][b.r] = b.seen /\ trust[c][b.r] = b.seen
     THEN /\ led' = [led EXCEPT ![c] = @ \cup Tree(b.now)]
          /\ kept' = [kept EXCEPT ![c][b.r] = b.now]
          /\ Go(p, [b EXCEPT !.pc = "took"])
     ELSE Go(p, [b EXCEPT !.pc = "refs"]) /\ UNCHANGED <<led, kept>>

TrustPushed(p) ==
  LET b == run[p] IN
  /\ At(p, "took")
  /\ trust' = [trust EXCEPT ![Home(p)][b.r] = b.now]
  /\ Go(p, [b EXCEPT !.pc = "refs"])
  /\ UNCHANGED <<led, kept, stood, note, user, there, left>>

\* Step 7, first case: "An entry is on a remote before its transcript, so the ledger has moved since step 1: go back to step 1
\* [...]. Only when the remote's ledger has not moved is such a snapshot described by nothing, and dropped at this write."
LookOnceMore(p) ==
  LET b == run[p] IN
  /\ At(p, "refs") /\ MustLook(b, Home(p))
  /\ IF rl[b.r] # b.now THEN StartOver(p, "sync") ELSE Go(p, [b EXCEPT !.twice = TRUE])
  /\ UNCHANGED <<clone, user, there, left>>

\* Step 7 begins "only after step 6 succeeded or had nothing to do". The look before the push of one session ref.
GateRef(p, s) ==
  LET b == run[p] IN
  /\ At(p, "refs") /\ ~MustLook(b, Home(p))
  /\ s \in ToWrite(b, Home(p))
  /\ UNCHANGED <<clone, user, there, left>>
  /\ IF Changed(p) THEN StartOver(p, "sync")
     ELSE Go(p, [b EXCEPT !.pc = "refopen", !.asof = AsOf(p), !.at = s])

\* Step 7: "push it with the remote's value as the expected old value [...] a ref with nothing left to hold is deleted." Then the
\* store keeps the ref as it is there now, here in the same step: a program that is killed between the two leaves an older copy,
\* as a clone has that did not look since. (In that hold `sync` looks once more for a tombstone: the model `purge`.)
PushRef(p) ==
  LET b   == run[p]
      c   == Home(p)
      s   == b.at
      new == NewRef(b, c, s) IN
  /\ At(p, "refopen")
  /\ UNCHANGED <<led, kept, trust, note, user, heads, rl, lost, unseen, left>>
  /\ IF rs[b.r][s] = b.refs[s]
     THEN /\ rs' = [rs EXCEPT ![b.r][s] = new]
          /\ stood' = [stood EXCEPT ![c][b.r][s] = new]
          /\ Go(p, [b EXCEPT !.pc = "refs", !.refs[s] = new, !.asof = NoLook, !.at = ""])
     ELSE UNCHANGED <<rs, stood>> /\ StartOver(p, "sync")

\* `--restore`: "each session ref that the store knows of that remote and that the remote lacks". "A session ref goes back only
\* when the plain run's selection holds all of it and the remote's ledger has the entry of every snapshot in it". A plain run
\* selects after its merge. So what the remote's ledger says of a session counts here too, also right after a join: replaced, and
\* in the product scrubbed or purged.
GoesBack(p) ==
  LET b == [run[p] EXCEPT !.mine = @ \cup Tree(run[p].now)]
      c == Home(p) IN
  {s \in Sessions : /\ b.level = "all" /\ b.refs[s] = {} /\ stood[c][b.r][s] # {}
                    /\ stood[c][b.r][s] \subseteq Current(b.mine, s) /\ EntryGoes(b, s)
                    /\ stood[c][b.r][s] \subseteq Described(Tree(b.now), s)}

\* "Just before its push of the ledger it asks once more what was accepted last, with the lock, since another program of this
\* clone can have accepted something newer"; and what every push asks.
GateBack(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "back") /\ Free(p)
  /\ UNCHANGED <<clone, user, there, left>>
  /\ IF Changed(p) \/ b.known # <<trust[c][b.r], kept[c][b.r]>> THEN StartOver(p, "restore")
     ELSE Go(p, [b EXCEPT !.pc = "backopen", !.asof = AsOf(p)])

\* The commit that was accepted last goes to a remote without a ledger as it is; one that is there again is joined with it, "with
\* the value it saw as the expected one". When the remote moved, the run starts again.
RestoreLedger(p) ==
  LET b    == run[p]
      last == Accepted(b.known[1], b.known[2])
      new  == IF b.seen = Nothing THEN last
              ELSE Child(Both(last, b.seen), Tree(last) \cup Tree(b.seen), lost[b.r]) IN
  /\ At(p, "backopen")
  /\ UNCHANGED <<clone, user, heads, rs, lost, unseen, left>>
  /\ IF rl[b.r] = b.seen
     THEN /\ rl' = [rl EXCEPT ![b.r] = new]
          /\ Go(p, [b EXCEPT !.pc = "backrefs", !.seen = new, !.now = new, !.known = <<>>, !.asof = NoLook])
     ELSE UNCHANGED rl /\ StartOver(p, "restore")

\* "each with "absent" as the expected value, and then goes on as a plain `sync`". The gate and the push of one ref are one step
\* here. (After each the run asks for the purge tombstone: the model `purge`.)
RestoreRef(p, s) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "backrefs") /\ s \in GoesBack(p)
  /\ UNCHANGED <<clone, user, heads, rl, lost, unseen, left>>
  /\ IF Changed(p)
     THEN UNCHANGED rs /\ Go(p, [b EXCEPT !.level = level[c][b.r], !.marks = mark[c], !.mine = led[c]])
     ELSE /\ rs' = IF rs[b.r][s] = {} THEN [rs EXCEPT ![b.r][s] = stood[c][b.r][s]] ELSE rs
          /\ Go(p, [b EXCEPT !.refs[s] = stood[c][b.r][s]])

RestoreEnds(p) ==
  /\ At(p, "backrefs") /\ GoesBack(p) = {}
  /\ StartOver(p, "sync")
  /\ UNCHANGED <<clone, user, there, left>>

\* The run has done all steps. "[A] `--restore` then still puts back, at the end of the run and with level `all`, each session
\* ref that the store knows of that remote and that the remote lacks".
Ends(p) ==
  LET b == run[p] IN
  /\ At(p, "refs") /\ ToWrite(b, Home(p)) = {}
  /\ IF b.cmd = "restore" /\ GoesBack(p) # {}
     THEN Go(p, [b EXCEPT !.pc = "backrefs"]) /\ UNCHANGED <<note, unseen>>
     ELSE Finish(p)
  /\ UNCHANGED <<led, kept, trust, stood, user, heads, rl, rs, lost, left>>

-----------------------------------------------------------------------------
(* A transcript that is not here (section 5.5, D49, D78 point 4; packet M4-5a). *)

\* "The content of a snapshot *is here* when the session ref of this clone or a store's ref of a remote names a tree that holds
\* it and the local ledger calls the snapshot current."
Here(c, s) == Current(led[c], s) \cap (CapturedBy(c, led[c], s) \cup UNION {stood[c][r][s] : r \in Remotes})

\* `transcript <session> --fetch` "asks with one `ls-remote` for the ledger and the session's ref". The clone knows the session
\* from its ledger and has no current content of it. Then "steps 2 to 4 of §5.5 come first": Merge and Trust, which change
\* nothing when the ledger has not moved. In one answer the ref can be from a later moment than the ledger: Merge reads it.
Ask(p, r, s) ==
  LET c == Home(p) IN
  /\ At(p, "idle") /\ "get" \in Does /\ left > 0
  /\ Entries(led[c], s) # {} /\ Here(c, s) = {}
  /\ Begins(p, r, "get", s)

\* "asks the ledger for the purge tombstone again in the hold of the lock in which that one ref is fetched into the store [...],
\* and checks the tree [...]: [...] each snapshot's SessionEntry in the local ledger being the manifest's projection. A tree that
\* passes is kept as the store's ref of that remote [...]; one that fails gets no ref". "A fetch by name can bring a newer commit
\* than the look saw: start again". A snapshot without an entry: the run looks at the ledger again, "starts over if the ledger has
\* moved, and refuses only if it has not". (The tombstone: the model `purge`.)
TakeTranscript(p) ==
  LET b    == run[p]
      c    == Home(p)
      held == rs[b.r][b.at] IN
  /\ At(p, "trusted") /\ b.how = "get" /\ Free(p)
  /\ UNCHANGED <<led, kept, trust, note, user, there, left>>
  /\ IF held # b.refs[b.at] THEN UNCHANGED stood /\ StartOver(p, "get")
     ELSE IF held \subseteq Described(led[c], b.at)
     THEN End(p) /\ stood' = IF held = {} THEN stood ELSE [stood EXCEPT ![c][b.r][b.at] = held]
     ELSE UNCHANGED stood /\ IF rl[b.r] # b.seen THEN StartOver(p, "get") ELSE Go(p, [b EXCEPT !.pc = "refused"])

SaysRefused(p) == At(p, "refused") /\ End(p) /\ UNCHANGED <<clone, user, there, left>>

-----------------------------------------------------------------------------
(* What happens beside the steps of the programs. Everything uses up one of MaxEvents. *)

Happens(c, name) == name \in Does /\ left > 0 /\ left' = left - 1 /\ \A q \in Runs : Alone(q) => Home(q) = c
Event(c, name)   == Happens(c, name) /\ UNCHANGED <<run, kept, trust, stood, note, unseen>>

(* The automatic sync (section 5.5, "Auto"; packet M4-5b). It waits for the lock like every other program (D78 point 5). *)

\* The remotes for which a push to `r` writes a marker, and of those the ones whose sync it starts. Proposed (question 14): each
\* remote whose `commits` is `r`.
Marked(r) == {x \in Remotes : CodeOf(x) = r /\ (x = r \/ "a push is for each remote of its commits" \in Rules)}
Needs(r)  == {x \in Auto : CodeOf(x) = r}      \* the remotes for which something can be shared now

\* "`pre-push` writes a `pushed` event and, when `register.<remote>.auto` is true, starts `gitregister sync --after-push
\* <remote>` detached. That process waits until the pushing Git process is gone". The marker names that process.
PushBegins(p, k, r) ==
  LET c == Home(p) IN
  /\ At(p, "idle") /\ Happens(c, "auto")
  /\ CodeOf(r) = r /\ Owner(Of(k)) = c /\ k \in branch[c] \ heads[r]
  /\ note' = [note EXCEPT ![c] = [x \in Remotes |-> IF x \in Marked(r) THEN @[x] \cup {left} ELSE @[x]]]
  /\ Go(p, [pc |-> "pushing", r |-> r, at |-> k, no |-> left])
  /\ UNCHANGED <<led, kept, trust, stood, user, there>>

\* The user's `git push` ends; "a rejected or dry-run push publishes nothing new". Then the run goes on as any sync does.
PushEnds(p, lands) ==
  LET b == run[p]
      c == Home(p)
      starts == Marked(b.r) \cap Auto IN
  /\ At(p, "pushing")
  /\ heads'  = IF lands THEN [heads EXCEPT ![b.r] = @ \cup {b.at}] ELSE heads
  /\ unseen' = [unseen EXCEPT ![c] = [x \in Remotes |-> IF lands /\ x \in Needs(b.r) THEN @[x] \cup {<<b.at, FALSE>>} ELSE @[x]]]
  /\ IF starts = {} THEN End(p) ELSE \E x \in starts : Go(p, Start("sync", "auto", x, "", starts \ {x}))
  /\ UNCHANGED <<clone, user, rl, rs, lost, left>>

\* Another program of the clone that is no sync holds the lock: the drain that a hook started, `link`, `gc`.
Drain(p) ==
  /\ At(p, "idle") /\ Happens(Home(p), "drain") /\ Free(p)
  /\ Go(p, [pc |-> "draining"])
  /\ UNCHANGED <<clone, user, there>>
DrainEnds(p) == At(p, "draining") /\ End(p) /\ UNCHANGED <<clone, user, there, left>>

-----------------------------------------------------------------------------

Step(p) ==
  \/ LookAgain(p) \/ EndMerge(p) \/ Merge(p) \/ Trust(p) \/ SelectAndGate(p)
  \/ PushLedger(p) \/ TakePushed(p) \/ TrustPushed(p)
  \/ LookOnceMore(p) \/ PushRef(p) \/ Ends(p)
  \/ GateBack(p) \/ RestoreLedger(p) \/ RestoreEnds(p)
  \/ TakeTranscript(p) \/ SaysRefused(p) \/ DrainEnds(p)
  \/ \E s \in Sessions : GateRef(p, s) \/ RestoreRef(p, s)
  \/ \E lands \in BOOLEAN : PushEnds(p, lands)

\* The pushes that the run will not follow at these remotes any more, if it is an automatic one (for `unseen` only).
GivenUp(p, those) ==
  IF Auto = {} \/ run[p].pc = "draining" \/ run[p].cmd # "auto" THEN unseen
  ELSE [unseen EXCEPT ![Home(p)] = [x \in Remotes |-> IF x \in those THEN {<<u[1], TRUE>> : u \in @[x]} ELSE @[x]]]

\* A program is killed between two steps, or gives up waiting for the lock, or the user ends it; or a remote does not answer any
\* more, and the run goes on with the next one.
Cut(p) ==
  LET b == run[p] IN
  /\ b.pc \notin {"idle", "pushing"} /\ Happens(Home(p), "cut")
  /\ UNCHANGED <<clone, user, heads, rl, rs, lost>>
  /\ \/ End(p) /\ unseen' = GivenUp(p, {b.r} \cup b.more)
     \/ b.pc # "draining" /\ b.more # {} /\ Leave(p) /\ unseen' = GivenUp(p, {b.r})

\* A program that is killed between the two transactions of step 4: the copy of the remote's ledger has moved and the local ledger
\* has not. (In TakePushed the local ledger has every record already.)
CutInMerge(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "looked") /\ Free(p) /\ Happens(c, "cut")
  /\ b.known = <<trust[c][b.r], kept[c][b.r]>>
  /\ b.seen \notin {Nothing, kept[c][b.r]} /\ rl[b.r] = b.seen
  /\ b.how = "accept" \/ Descends(b.seen, Last(c, b.r))
  /\ kept' = [kept EXCEPT ![c][b.r] = b.seen]
  /\ End(p) /\ unseen' = GivenUp(p, {b.r} \cup b.more)
  /\ UNCHANGED <<led, trust, stood, note, user, heads, rl, rs, lost>>

\* `repair` ends such a merge from the store alone, with the lock, for every remote (D78 point 7; packet M2-9). It asks no remote,
\* and moves neither the copy nor `trusted`. (With a tombstone in the copy it writes the file first: the model `purge`.)
Repair(c) ==
  /\ "repair" \in Does /\ \E r \in Remotes : IsCutShort(c, r)
  /\ \A q \in Runs : IF Home(q) = c THEN run[q].pc \notin HasLock ELSE ~Alone(q)
  /\ led' = [led EXCEPT ![c] = @ \cup UNION {Tree(kept[c][r]) : r \in Remotes}]
  /\ UNCHANGED <<kept, trust, stood, note, user, there, run, left>>

-----------------------------------------------------------------------------
(* The user, the agent and other people. *)

Knows(c, s) == \E rec \in led[c] : SessionOf(rec) = s

\* Section 5.3: a drain stored a newer state of the session, its entry and its content. "The new snapshot replaces each current
\* snapshot that it continues", which is each one that this clone knows: a conversation only grows. (One step here. The product
\* moves the session ref first and then the ledger: D72, rule 5. A kill between the two leaves the new content without its entry
\* and the older entry without its content. No step of a sync sends content before it has asked the ledger for the entry, and an
\* entry whose content is not here goes without it, as ever. The next drain or `repair` completes it.)
Capture(c, s) ==
  LET all == UNION {Described(led[d], s) : d \in Clones} IN
  /\ Event(c, "capture")
  /\ CapturedBy(c, led[c], s) # {}
  /\ \E n \in Snapshots : n = Cardinality(all) + 1 /\ led' = [led EXCEPT ![c] = @ \cup {Entry(s, n, c, Current(led[c], s))}]
  /\ UNCHANGED <<user, heads, rl, rs, lost>>

\* Section 5.2: the session made a commit, and a drain linked it.
Commit(k) ==
  LET c == Owner(Of(k)) IN
  /\ Event(c, "commit")
  /\ Link(k) \notin led[c]
  /\ led' = [led EXCEPT ![c] = @ \cup {Link(k)}]
  /\ branch' = [branch EXCEPT ![c] = @ \cup {k}]
  /\ UNCHANGED <<mark, level, away, heads, rl, rs, lost>>

\* `git push`: the commit is on a branch of the remote.
PushCode(k, r) ==
  /\ Event("", "push")
  /\ CodeOf(r) = r /\ k \in branch[Owner(Of(k))] \ heads[r]
  /\ heads' = [heads EXCEPT ![r] = @ \cup {k}]
  /\ UNCHANGED <<led, user, rl, rs, lost>>

\* The branch is deleted on the remote, as after a merge that squashes it.
DropBranch(k, r) ==
  /\ Event("", "drop")
  /\ k \in heads[r]
  /\ heads' = [heads EXCEPT ![r] = @ \ {k}]
  /\ UNCHANGED <<led, user, rl, rs, lost>>

\* The local branch is deleted.
DropLocal(k) ==
  LET c == Owner(Of(k)) IN
  /\ Event(c, "forget")
  /\ k \in branch[c]
  /\ branch' = [branch EXCEPT ![c] = @ \ {k}]
  /\ UNCHANGED <<led, mark, level, away, heads, rl, rs, lost>>

\* `git push fork`: a remote-tracking branch of another remote has the commit from then on, until it is pruned.
PushElsewhere(k) ==
  LET c == Owner(Of(k)) IN
  /\ Event(c, "fork")
  /\ k \in branch[c] \ away[c]
  /\ away' = [away EXCEPT ![c] = @ \cup {k}]
  /\ UNCHANGED <<led, mark, level, branch, heads, rl, rs, lost>>
Prune(k) ==
  LET c == Owner(Of(k)) IN
  /\ Event(c, "prune")
  /\ k \in away[c]
  /\ away' = [away EXCEPT ![c] = @ \ {k}]
  /\ UNCHANGED <<led, mark, level, branch, heads, rl, rs, lost>>

\* `unlink` (REQ-LINK-009). Two withdrawals in one second are one record; here each has its own number.
Unlink(c, k) ==
  LET made == UNION {VoidsOf(led[d], k) : d \in Clones} IN
  /\ Event(c, "unlink")
  /\ IsLinked(led[c], k)
  /\ \E n \in Numbers : n = Cardinality(made) + 1 /\ led' = [led EXCEPT ![c] = @ \cup {Void(k, n)}]
  /\ UNCHANGED <<user, heads, rl, rs, lost>>

\* `link` by a person (section 4.3) "is not written when the pair already has a `manual` link that counts; on a withdrawn pair it
\* writes the `manual` links that answer the open Voids": those that this clone knows.
LinkByHand(c, k) ==
  LET open == VoidsOf(led[c], k) \ UNION ManualsOf(led[c], k) IN
  /\ Event(c, "link")
  /\ HasLink(led[c], k) /\ (open # {} \/ ManualsOf(led[c], k) = {})
  /\ led' = [led EXCEPT ![c] = @ \cup {Manual(k, open)}]
  /\ UNCHANGED <<user, heads, rl, rs, lost>>

\* `private` and `allow` (REQ-PRIV-004): a mark of this clone. They take no lock.
Private(c, s) ==
  /\ Event(c, "private")
  /\ Knows(c, s) /\ mark[c][s] # "never"
  /\ mark' = [mark EXCEPT ![c][s] = "never"]
  /\ UNCHANGED <<led, level, branch, away, heads, rl, rs, lost>>

Allow(c, s) ==
  /\ Event(c, "allow")
  /\ Knows(c, s) /\ mark[c][s] # "allow"
  /\ mark' = [mark EXCEPT ![c][s] = "allow"]
  /\ UNCHANGED <<led, level, branch, away, heads, rl, rs, lost>>

\* `share <remote> <level>`, and everything that makes a consent stand no more (other URLs, another `commits` remote, a level
\* that is raised in the configuration), which is the level `none` until `share` is run again. A `share` that is cut short
\* leaves the level it had, a lower one or none.
Share(c, r, l) ==
  /\ Event(c, "share")
  /\ level[c][r] # l
  /\ level' = [level EXCEPT ![c][r] = l]
  /\ UNCHANGED <<led, mark, branch, away, heads, rl, rs, lost>>

\* `git push --mirror` by anybody "deletes every ref on the remote that the code repository does not have".
Lose(r) ==
  /\ Event("", "lose")
  /\ rl[r] # Nothing
  /\ rl' = [rl EXCEPT ![r] = Nothing]
  /\ rs' = [rs EXCEPT ![r] = [s \in Sessions |-> {}]]
  /\ lost' = [lost EXCEPT ![r] = @ + 1]
  /\ UNCHANGED <<led, user, heads>>

World ==
  \/ \E c \in Clones, s \in Sessions : Capture(c, s)
  \/ \E k \in Commits : Commit(k) \/ DropLocal(k) \/ PushElsewhere(k) \/ Prune(k)
  \/ \E k \in Commits, r \in Remotes : PushCode(k, r) \/ DropBranch(k, r)
  \/ \E c \in Clones, k \in Commits : Unlink(c, k) \/ LinkByHand(c, k)
  \/ \E c \in Clones, s \in Sessions : Private(c, s) \/ Allow(c, s)
  \/ \E c \in Clones, r \in Remotes, l \in Levels : Share(c, r, l)
  \/ \E r \in Remotes : Lose(r)

\* Nothing happens any more, and every clone has what it can have.
Finished ==
  /\ left = 0
  /\ \A p \in Runs : run[p].pc = "idle"
  /\ \A c \in Clones, r \in Remotes : AtRest(c, r)
  /\ UNCHANGED vars

Commands == {"sync", "accept", "restore"}

Next ==
  \/ \E p \in Runs, r \in Remotes, cmd \in Commands : Begin(p, r, cmd)
  \/ \E p \in Runs, r \in Remotes, s \in Sessions : Ask(p, r, s)
  \/ \E p \in Runs, r \in Remotes, k \in Commits : PushBegins(p, k, r)
  \/ \E p \in Runs : Step(p) \/ Cut(p) \/ CutInMerge(p) \/ Drain(p)
  \/ \E c \in Clones : Repair(c)
  \/ World
  \/ Finished

\* At the start each clone has what it captured: "k1" and "k2" are linked, "k3" is made later. Of a session in Resumed the
\* other clone has a state too, and neither knows of the other's. Nothing is on a remote.
First(c) == {k \in Commits \ {"k3"} : Owner(Of(k)) = c}

Init ==
  /\ led = [c \in Clones |-> {Link(k) : k \in First(c)} \cup {Entry(s, 1, c, {}) : s \in {s \in Sessions : Owner(s) = c}}
                                                          \cup {Entry(s, 2, c, {}) : s \in {s \in Resumed : Owner(s) # c}}]
  /\ kept = [c \in Clones |-> [r \in Remotes |-> Nothing]]
  /\ trust = [c \in Clones |-> [r \in Remotes |-> Nothing]]
  /\ stood = [c \in Clones |-> [r \in Remotes |-> [s \in Sessions |-> {}]]]
  /\ note = [c \in Clones |-> [r \in Remotes |-> {}]]
  /\ mark = [c \in Clones |-> [s \in Sessions |-> "default"]]
  /\ level \in [Clones -> [Remotes -> StartLevels]]
  /\ branch = [c \in Clones |-> First(c)]
  /\ away = [c \in Clones |-> {}]
  /\ heads \in [Remotes -> StartHeads]
  /\ rl = [r \in Remotes |-> Nothing]
  /\ rs = [r \in Remotes |-> [s \in Sessions |-> {}]]
  /\ lost = [r \in Remotes |-> 0]
  /\ unseen = [c \in Clones |-> [r \in Remotes |-> {}]]
  /\ run = [p \in Runs |-> Idle]
  /\ left = MaxEvents

Spec == Init /\ [][Next]_vars

\* A program that has begun goes on until it ends; and a person runs `sync` again as long as that has something to do. Nothing
\* in the product starts one, beside the automatic sync after a push.
Fair ==
  /\ \A p \in Runs : WF_vars(Step(p))
  /\ \A p \in Runs, r \in Remotes : WF_vars(Begin(p, r, "sync"))
FairSpec == Spec /\ Fair
\* After a loss a person runs `sync --restore` too, which the message about a missing or replaced ledger names.
RestoreSpec == FairSpec /\ \A p \in Runs, r \in Remotes : SF_vars(Begin(p, r, "restore"))
\* For two programs of one clone, which wait for each other's lock. With FairSpec one can wait for ever while a person runs `sync`
\* again and again. In the product a wait ends after 10 seconds. Here the one that waits gets the lock at last.
LockSpec == FairSpec /\ \A p \in Runs : SF_vars(Step(p))

-----------------------------------------------------------------------------
(* The promises. *)

\* A commit has every record of its history.
IsHistory(h) ==
  /\ Tree(h) \subseteq Records
  /\ \E e \in Losses : h[e] = Tree(h) /\ \A f \in Losses : f > e => h[f] = {}

TypeOK ==
  /\ \A c \in Clones :
       /\ led[c] \subseteq Records /\ branch[c] \subseteq Commits /\ away[c] \subseteq Commits
       /\ \A s \in Sessions : mark[c][s] \in Marks
       /\ \A r \in Remotes :
            /\ level[c][r] \in Levels /\ note[c][r] \subseteq 1..MaxEvents
            /\ unseen[c][r] \subseteq Commits \X BOOLEAN
            /\ IsHistory(kept[c][r]) /\ IsHistory(trust[c][r])
            /\ \A s \in Sessions : stood[c][r][s] \subseteq Snapshots
  /\ \A r \in Remotes :
       /\ heads[r] \subseteq Commits /\ IsHistory(rl[r]) /\ lost[r] \in Losses
       /\ \A s \in Sessions : rs[r][s] \subseteq Snapshots
  /\ \A p \in Runs : run[p].pc \in {"idle", "over", "looked", "merged", "trusted", "open", "pushed", "took", "refs", "refopen",
                                    "back", "backopen", "backrefs", "pushing", "refused", "draining"}
  /\ left \in 0..MaxEvents

\* Why a record of a clone may stay away from a remote: the reasons that `sync --dry-run` gives (REQ-SYNC-003). Of a pair that the
\* remote knows only a link of a private session stays.
MayStay(c, r, rec) ==
  LET s         == SessionOf(rec)
      mine      == {k \in Commits : Of(k) = s /\ IsLinked(led[c], k)}
      published == heads[CodeOf(r)]
      known     == {k \in Commits : HasLink(Tree(rl[r]), k)}
      isPrivate == ~MayLeave(mark[c], s)                       \* or of mixed scope and not allowed
      work      == branch[c] \cup (IF "work elsewhere counts" \in Rules THEN away[c] ELSE {}) IN
  CASE rec[1] = "entry" -> \/ isPrivate
                           \/ mark[c][s] # "allow" /\ (mine \cap work) \ published # {}   \* it has work that is not pushed
                           \/ mine \cap (published \cup known) = {}                       \* no link of it is shared
    [] rec[1] = "void"  -> rec[2] \notin known /\ (isPrivate \/ rec[2] \notin published)
    [] OTHER            -> isPrivate \/ rec[2] \notin known \cup published

\* (1) and (7): where a sync has nothing to do, the clone has all that the remote has, and the remote all that nobody has a
\* reason to hold back. So two clones at rest differ only in what one of them holds back.
NothingStaysWithoutAReason ==
  \A c \in Clones, r \in Remotes : AtRest(c, r) /\ level[c][r] # "none" =>
    /\ Tree(rl[r]) \subseteq led[c]
    /\ \A rec \in led[c] \ Tree(rl[r]) : MayStay(c, r, rec)
    /\ \A s \in Sessions :
         /\ Reads(Basis(c, r), c, s) => rs[r][s] \cap Described(Tree(rl[r]), s) \subseteq Current(Tree(rl[r]), s)
         /\ level[c][r] = "all" =>
              \A rec \in Entries(led[c], s) :
                rec[4] = c /\ rec[3] \in Current(led[c], s) => rec[3] \in rs[r][s] \/ MayStay(c, r, rec)

\* A run that comes to its end, while the world is as it saw it and no other program works in the clone.
Finishing(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ b.pc = "refs" /\ ToWrite(b, c) = {}
  /\ rl[b.r] = b.now /\ rs[b.r] = b.refs /\ heads[CodeOf(b.r)] = b.heads
  /\ level[c][b.r] = b.level /\ mark[c] = b.marks /\ led[c] = b.mine /\ branch[c] = b.work /\ away[c] = b.away
  /\ \A q \in Runs \ {p} : Home(q) # c

\* (7) Whatever a run that was cut short left behind: one that comes to its end undisturbed leaves nothing to do.
AFinishedSyncLeavesNothing == \A p \in Runs : Finishing(p) => AtRest(Home(p), run[p].r)

\* REQ-SYNC-002: "A transcript is only ever sent to a remote that also has its ledger entry." After a loss a push of a ref that
\* was under way can still land, where no ledger is; for what `--restore` sends see ARestoredTranscriptHasItsEntry.
ATranscriptHasItsEntry ==
  \A r \in Remotes, s \in Sessions : lost[r] = 0 => rs[r][s] \subseteq Described(Tree(rl[r]), s)

\* (5) REQ-LINK-009: "When two clones disagree without knowing of each other, the withdrawal stands until someone links again":
\* a ledger with a withdrawal calls the pair linked only when somebody who knew of that withdrawal made the link again.
AWithdrawalStands ==
  \A L \in {led[c] : c \in Clones} \cup {Tree(rl[r]) : r \in Remotes} :
    \A k \in Commits : IsLinked(L, k) =>
      \A n \in VoidsOf(L, k) : \E c \in Clones : \E V \in ManualsOf(led[c], k) : n \in V

\* Every clone synced with the remote and has nothing more to do there.
Settled(r) ==
  /\ \A p \in Runs : run[p].pc = "idle"
  /\ \A c \in Clones : AtRest(c, r) /\ level[c][r] # "none"

\* (5) REQ-SYNC-004: "A correction arrives where the link did". A pair that a clone withdrew is withdrawn wherever its link was
\* sent, whatever became of the branch and of the session's sharing state.
AWithdrawalReachesTheOthers ==
  \A r \in Remotes : Settled(r) =>
    \A c \in Clones, k \in Commits : Withdrawn(led[c], k) /\ HasLink(Tree(rl[r]), k) => Withdrawn(Tree(rl[r]), k)

\* (5) And one that was linked again is linked there again, unless the session is private.
ALinkMadeAgainReachesTheOthers ==
  \A r \in Remotes : Settled(r) =>
    \A c \in Clones, k \in Commits :
      IsLinked(led[c], k) /\ HasLink(Tree(rl[r]), k) /\ MayLeave(mark[c], Of(k)) => IsLinked(Tree(rl[r]), k)

\* D49: everything on the remote was written by a conforming client here, so a tree that `transcript --fetch` refuses is a false
\* alarm. (After a loss a transcript can be there without its entry.)
NoHonestTranscriptIsRefused == \A p \in Runs : run[p].pc = "refused" => lost[run[p].r] > 0

(* The following are about steps. A push is a step of the run that made it. *)
Pushes(p, r)      == run'[p] # run[p] /\ run[p].pc \in {"open", "backopen"} /\ run[p].r = r /\ rl'[r] # rl[r]
Uploads(p, r, s)  == run'[p] # run[p] /\ run[p].pc \in {"refopen", "backrefs"} /\ run[p].r = r /\ rs'[r][s] # rs[r][s]
NewRecords(r)     == Tree(rl'[r]) \ Tree(rl[r])
NewContent(r, s)  == rs'[r][s] \ rs[r][s]
\* What the user wanted when the run looked for the last time before the push. The refs of `--restore` have both in one step.
Wanted(p)         == IF run[p].pc = "backrefs" THEN AsOf(p) ELSE run[p].asof
\* The run is done with its remote: all steps, and nobody cut it short.
IsDone(p)         == run[p].pc = "refs" /\ left' = left /\ (run'[p] = Idle \/ (run'[p].pc = "over" /\ run'[p].r # run[p].r))

\* (1), (6) No ledger loses a record, whoever pushes at the same time; only a mirror push takes records from a remote.
NoRecordIsLost ==
  [][/\ \A c \in Clones : led[c] \subseteq led'[c]
     /\ \A r \in Remotes : lost'[r] = lost[r] => Tree(rl[r]) \subseteq Tree(rl'[r])]_vars

\* (1), (7) What a clone took from a remote stays in it, in its ledger or in a copy of a remote's ledger: a merge that is cut
\* short, whatever the next command is, loses no record.
InStore(c, l, k) == l[c] \cup UNION {Tree(k[c][r]) : r \in Remotes}
WhatCameInStays == [][\A c \in Clones : InStore(c, led, kept) \subseteq InStore(c, led', kept')]_vars

\* (2) REQ-PRIV-004: `private` "keeps everything about one session (its links and its transcript) from ever being shared", from
\* the moment that the last look before a push sees it. "What withdraws or deletes something that a remote already has (a void, a
\* tombstone) still goes there."
NothingPrivateIsSent ==
  [][\A p \in Runs, r \in Remotes :
       /\ Pushes(p, r) => \A rec \in NewRecords(r) :
            MayLeave(Wanted(p).marks, SessionOf(rec)) \/ (rec[1] = "void" /\ HasLink(Tree(rl[r]), rec[2]))
       /\ \A s \in Sessions : Uploads(p, r, s) /\ NewContent(r, s) # {} => MayLeave(Wanted(p).marks, s)]_vars

\* (3) REQ-SYNC-001, REQ-SYNC-002: nothing goes to a remote at `none`, no transcript to one at `ledger`.
NothingAboveTheLevelIsSent ==
  [][\A p \in Runs, r \in Remotes :
       /\ Pushes(p, r) => Wanted(p).level # "none"
       /\ \A s \in Sessions : Uploads(p, r, s) =>
            Wanted(p).level # "none" /\ (NewContent(r, s) # {} => Wanted(p).level = "all")]_vars

\* (4) REQ-SYNC-004: "Only records about published commits are sent", as the remote advertised its branches in this run. "Two
\* things go wherever the commit is now: the withdrawal of a link that the remote already has, and what `sync --restore` puts
\* back". The table of 5.5 has a third: a link of a pair that the remote knows, made again.
OnlyPublishedCommitsAreSent ==
  [][\A p \in Runs, r \in Remotes : Pushes(p, r) /\ run[p].pc = "open" =>
       \A rec \in NewRecords(r) :
         IF rec[1] = "entry"
         THEN \E k \in Commits : Of(k) = rec[2] /\ (k \in run[p].heads \/ HasLink(Tree(rl[r]), k))
         ELSE rec[2] \in run[p].heads \/ HasLink(Tree(rl[r]), rec[2])]_vars

\* (4) REQ-SYNC-004: "a session that has other, unpushed commits keeps its newer transcript local until they are pushed or the
\* user allows it": work that a local branch has.
PendingWorkIsHeldBack ==
  [][\A p \in Runs, r \in Remotes :
       LET waits(s) == (LinkedBy(run[p], s) \cap run[p].work) \ run[p].heads # {} IN
       /\ Pushes(p, r) /\ run[p].pc = "open" => \A rec \in NewRecords(r) :
            rec[1] = "entry" /\ waits(rec[2]) => Wanted(p).marks[rec[2]] = "allow"
       /\ \A s \in Sessions : Uploads(p, r, s) /\ NewContent(r, s) # {} /\ waits(s) =>
            Wanted(p).marks[s] = "allow"]_vars

\* (6) A push that is taken has something to say and says nothing that the remote knows.
NothingIsSentTwice ==
  [][\A p \in Runs, r \in Remotes : Pushes(p, r) /\ run[p].pc = "open" =>
       Selected(run[p]) # {} /\ Selected(run[p]) \cap Tree(rl[r]) = {}]_vars

\* (6) Every clone writes the ref of a session when something in it was replaced. None takes away what the remote's ledger calls
\* current: the content that another clone has just sent. (After a loss `--restore` can put an older ledger back while a push is
\* under way.)
NoTranscriptIsLost ==
  [][\A r \in Remotes, s \in Sessions :
       lost'[r] = 0 => (rs[r][s] \ rs'[r][s]) \cap Current(Tree(rl[r]), s) = {}]_vars

\* D49: "`sync` publishes only from the clone's own session refs". What `--restore` puts back the remote had.
OnlyOwnTranscriptsAreSent ==
  [][\A p \in Runs, r \in Remotes, s \in Sessions :
       Uploads(p, r, s) /\ run[p].pc = "refopen" => NewContent(r, s) \subseteq CapturedBy(Home(p), led[Home(p)], s)]_vars

\* Steps 4 and 6 "move `trusted`": when a run has done all steps, what the clone accepted last is what this run saw or pushed, or
\* something later, whatever other programs of the clone did or left half done. (After a loss, "later" has no meaning.)
ADoneSyncIsNoted ==
  [][\A p \in Runs : IsDone(p) /\ lost[run[p].r] = 0 => Descends(Last(Home(p), run[p].r), run[p].now)]_vars

\* REQ-LEDGER-005: a remote's ledger that "does not descend from the last ledger accepted from that remote, or that is gone, is
\* not merged and not treated as empty", unless the user accepts it: neither the kept ref nor `trusted` moves to it. (What
\* `--restore` joins with it descends from what was accepted.)
TrustedNeverGoesBack ==
  [][\A c \in Clones, r \in Remotes :
       \/ /\ kept'[c][r] # kept[c][r] => Descends(kept'[c][r], Newest(c, r))
          /\ trust'[c][r] # trust[c][r] => Descends(trust'[c][r], trust[c][r])
       \/ \E p \in Runs : Home(p) = c /\ run[p].pc \in {"looked", "merged"} /\ run[p].r = r /\ run[p].how = "accept"]_vars

\* REQ-LEDGER-005: a sync that stops at step 3 says "replaced or missing history", and asks the user to accept it. It says so
\* only when the remote did lose its register.
NoFalseAlarm ==
  [][\A p \in Runs :
       /\ run[p].pc = "looked" /\ run'[p] # run[p] /\ left' = left /\ (run'[p] = Idle \/ run'[p].r # run[p].r)
       => lost[run[p].r] > 0]_vars

\* What `--restore` puts back is the last that this clone took from the remote, as of the look just before the push: also when a
\* program was killed before it noted that in `trusted`, or another one noted something newer.
ARestoreBringsTheNewest ==
  [][\A p \in Runs, r \in Remotes : Pushes(p, r) /\ run[p].pc = "backopen" => Descends(rl'[r], run[p].asof.last)]_vars

\* A `--restore` that comes to its end, undisturbed and while nobody else is at it, leaves no session ref away that it could put
\* back, whatever was cut short before it.
ARestoreLeavesNothingBehind ==
  [][\A p \in Runs :
       /\ Finishing(p) /\ IsDone(p) /\ run[p].cmd = "restore"
       /\ \A q \in Runs \ {p} : run[q].pc = "idle"
       => GoesBack(p) = {}]_vars

\* REQ-SYNC-002 for what `--restore` sends: the ledger that the run saw or put there has the entry of the transcript, and calls it
\* current. (REQ-SYNC-005: what was replaced leaves the remote, and does not come back for a moment either.)
ARestoredTranscriptHasItsEntry ==
  [][\A p \in Runs, r \in Remotes, s \in Sessions :
       Uploads(p, r, s) /\ run[p].pc = "backrefs" => rs'[r][s] \subseteq Current(Tree(run[p].now), s)]_vars

\* REQ-SYNC-008: "a push to that remote is followed by a background `sync` for it": a commit that this clone pushed is seen by a
\* sync that finishes, unless the automatic sync itself was cut short, whatever other programs do. For a remote in Auto that is
\* its own `commits`. (After a loss every sync stops at step 3 until a person answers: not in the worlds with Auto.)
IsQuiet(c) == \A p \in Runs : Home(p) = c => run[p].pc = "idle"
IsFollowed(c, r) == \A u \in unseen[c][r] : u[2]
EveryPushIsFollowed ==
  \A c \in Clones, r \in Remotes : IsQuiet(c) /\ CodeOf(r) = r => IsFollowed(c, r)
\* Whatever is killed: `status` shows "a push that no sync followed", because the marker is there.
AWaitingPushIsShown ==
  \A c \in Clones, r \in Remotes : IsQuiet(c) /\ CodeOf(r) = r /\ unseen[c][r] # {} => note[c][r] # {}

\* A sync ends (with FairSpec).
ASyncEnds == \A p \in Runs : run[p].pc # "idle" ~> run[p].pc = "idle"
\* (1) Once nothing new happens, every clone comes to rest (with FairSpec; after a loss with RestoreSpec).
ClonesSettle == <>[](\A c \in Clones, r \in Remotes : AtRest(c, r))

-----------------------------------------------------------------------------
(* Promises that wait for a decision (questions 14, 15 and 16 in the header). The specification as it stands keeps none of them,
   so no configuration that the gate runs names them. Each holds with the rule that is named beside it. *)

\* Question 14; holds with "a push is for each remote of its commits". The two promises about pushes for every remote in Auto,
\* also for one that takes the records for the commits of another.
EveryPushIsFollowedEverywhere ==
  \A c \in Clones, r \in Remotes : IsQuiet(c) => IsFollowed(c, r)
AWaitingPushIsShownEverywhere ==
  \A c \in Clones, r \in Remotes : IsQuiet(c) /\ unseen[c][r] # {} => note[c][r] # {}

\* Question 15; holds with "own refs only". REQ-SYNC-007: "Transcripts are fetched on demand, one session at a time, when a
\* command needs one": the store gets a transcript of a session that only others captured by `transcript --fetch` and in no other
\* way.
ATranscriptIsAskedFor ==
  [][\A c \in Clones, r \in Remotes, s \in Sessions :
       stood'[c][r][s] # stood[c][r][s] =>
         \/ CapturedBy(c, led[c], s) # {}
         \/ \E p \in Runs : Home(p) = c /\ run[p].pc = "trusted" /\ run[p].cmd = "get" /\ run'[p] # run[p]]_vars
\* What is left of the second half of NothingStaysWithoutAReason with that rule: no clone alone, but all of them together leave
\* nothing on the remote that its ledger calls replaced.
ASettledRemoteIsClean ==
  \A r \in Remotes, s \in Sessions : Settled(r) =>
    rs[r][s] \cap Described(Tree(rl[r]), s) \subseteq Current(Tree(rl[r]), s)

\* Question 16; holds with "work elsewhere counts". Work that this clone knows of from another remote's branch waits too.
WorkElsewhereIsHeldBack ==
  [][\A p \in Runs, r \in Remotes :
       LET waits(s) == (LinkedBy(run[p], s) \cap run[p].away) \ run[p].heads # {} IN
       /\ Pushes(p, r) /\ run[p].pc = "open" => \A rec \in NewRecords(r) :
            rec[1] = "entry" /\ waits(rec[2]) => Wanted(p).marks[rec[2]] = "allow"
       /\ \A s \in Sessions : Uploads(p, r, s) /\ NewContent(r, s) # {} /\ waits(s) =>
            Wanted(p).marks[s] = "allow"]_vars
=============================================================================
