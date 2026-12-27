------------------------------- MODULE Sharing -------------------------------
(* How the records and the transcripts of sessions go from a clone to a remote and to other clones: `share`, `fetch`, `sync`,
   `transcript --fetch` and the automatic sync, and what `private`, `allow`, `link` and `unlink` do beside them.

   WHAT IS MODELLED. ARCHITECTURE section 5.5, all of it, and what it stands on: ledgers and their merge (4.2, 4.3; FORMATS 3.2,
   3.3 and 4), the lock and what a killed program leaves (5.1), what may go out (7.4). DECISIONS D12, D13, D18 to D21, D28, D29,
   D45 to D51, D57, D70, D72. REQ-SYNC-001, 002, 004 to 008, REQ-PRIV-004, REQ-LINK-009, REQ-LEDGER-001, 002, 005, REQ-STORE-007.
   Each clone has a ledger, what it accepted last from each remote, and what its user decided. A remote has branches, a ledger and
   one ref for the transcripts of each session. Programs take the steps of section 5.5 one at a time. Between any two steps
   another program takes one, the user decides something, a branch appears or goes, the remote loses its register (`git push
   --mirror`), or the program is killed.

   WHERE IT MEETS THE MODEL `purge`. A Tombstone is a record and merges by union like the others, so NoRecordIsLost speaks for it
   too. No session is purged in this model. The other one has who sends a tombstone, what its arrival deletes, that step 7 leaves
   a purged session alone, and that whoever writes content of a session asks for a tombstone first, in the same hold of the
   lock, the sender of a transcript once more after its push (D70, D75). Of D70 this model has the order of a merge (Merge and
   CutInMerge: the copy of the remote's ledger first) and that of a look (SelectAndGate: the session refs are not older than the
   ledger). Neither model has `--accept` and `--restore` beside a purge.

   WHAT IS LEFT OUT.
   - What ends a run early for one remote: no connection, a refusal, a signature that cannot be made, a ledger or a tree that is
     not valid, the fifth try. For everybody else that is a program that stops between two steps, which is Cut.
   - The consent with its URLs, unfit remotes, `register.<remote>.fetch`: a consent that does not stand is the level `none`.
   - Sub-sessions: they go with their root, so one session here stands for a session with all that it started.
   - Bytes, hashes, redaction, times. A withdrawal has a number where the product has a second. The model knows order, not time.
   - What a kill leaves inside a capture (D72, rule 5); see Capture. Rule 5 has no case in a merge; see Merge and SelectAndGate.
   - Not covered, and left to the tests: a transcript file that was rewritten (here a newer state continues every state that its
     clone knows), two entries for one snapshot, records and trees of a newer format, shallow clones, heads that a clone lacks.
   Taken for granted of Git, as D18 and D51 found it: a push with an expected value is taken whole or not at all, and only while
   the ref has that value; a fetch by name brings what the ref is then, whole. One look sees the branches and the ledger of one
   moment, and the session refs of a later one: a server lists its refs one after another.
   It is a model of the design: that the code takes these steps and no others, the property tests have to show (README.md).

   THE CONSTANTS are small, and every change in the table below is found with them.
   - Runs: "A" and "B" are a program in each of two clones, the least that can race. "A2" is a second one in clone A: two
     terminals, or the automatic sync beside a person's.
   - Remotes: "hub"; and "vault", which takes the records for the commits of "hub", with a level of its own.
   - Commits: "k1" and "k3" of one session, "k3" made later, so that the session can have work that is not pushed; "k2" of a
     session of the other clone, which can be of mixed scope (Mixed).
   - Resumed: a session that both clones captured. Only then do two clones have content for one session ref.
   - MaxSnapshots = 2: a state that was replaced and a current one; 3 where both clones begin with one. MaxVoids = 2: both clones
     withdraw a pair, or one does twice.
   - MaxEvents = 2: two things happen beside the steps of the programs, a kill among them. Findings 1 (a link made again), 3 (a
     transcript before its entry) and 5 need three. Two larger worlds were run once and kept every promise: that of
     Sharing.cfg with three things (9,898,045 states, 19 minutes), and that of Sharing.both.cfg with everything that can
     happen (2,273,581, 3 minutes).
   - LocalFirst = TRUE takes a step that only its own clone can see before the steps of others. Other orders end in the same
     states but pass through some that are then not looked at, so Sharing.full.cfg looks at all. It is FALSE for the temporal
     properties: it holds other programs back again and again, and weak fairness does not help a program that is held back.

   WHAT NEEDS FAIRNESS. Only the two temporal properties. ASyncEnds: a program that was started goes on. (A run starts again only
   when somebody else got something done or decided something.) ClonesSettle: besides, every clone syncs again after the last
   change. A person gives that, or the automatic sync after a push; "No other command publishes" (5.5), so a clone that nobody
   uses stays behind, and that is meant. Two programs of one clone also need that the one which waits for the lock gets it at last
   (LockSpec). In the product a command waits for it 10 seconds at most.

   THE CONFIGURATIONS, with distinct states, depth and seconds (2 workers, a busy machine).
                          gate  what for                                                                     states deep   time
     Sharing.cfg          fast  two clones, one session with two commits, everything, two things in all     340,978   56    40s
     Sharing.both.cfg     fast  a session that both clones captured, two things in all                      115,254   57    13s
     Sharing.beside.cfg   fast  two programs of one clone beside each other, two things in all              416,285   56    36s
     Sharing.ends.cfg     fast  the temporal properties, a session that both clones captured, one thing      24,599   52    16s
     Sharing.two.cfg      full  two sessions, one of mixed scope, and two remotes, each with any level    2,196,312   67   376s
     Sharing.full.cfg     full  the world of Sharing.cfg without LocalFirst                                 517,604   59    59s

   THAT IT BITES. Each line is one change of the model, made as the product could be wrong, checked and taken back: the property
   that failed, and the states in its trace.
   With Sharing.cfg:
     the pushed commit holds the selection only                           TypeOK                       22
     a withdrawal is not selected                                         NothingStaysWithoutAReason   9
     step 7 goes only to sessions with something to send                  NothingStaysWithoutAReason   20
     step 4 is skipped when the kept ref is what the remote has           AFinishedSyncLeavesNothing   13
     step 7 goes on after a push of step 6 that lost the race             ATranscriptHasItsEntry       31
     a manual link counts whichever withdrawals it names                  AWithdrawalStands            3
     step 4 takes the remote's ledger instead of the union                NoRecordIsLost               10
     the ledger is pushed without an expected value                       NoRecordIsLost               26
     no look at marks and level before the push of the ledger             NothingPrivateIsSent         7
     `--restore` does not ask for private sessions                        NothingPrivateIsSent         16
     no such look before the push of a session ref                        NothingAboveTheLevelIsSent   11
     the level is not asked for a transcript                              NothingAboveTheLevelIsSent   11
     `--restore` puts transcripts back at any level                       NothingAboveTheLevelIsSent   17
     a commit need not be on the remote                                   OnlyPublishedCommitsAreSent  7
     nobody asks for pending work                                         PendingWorkIsHeldBack        7
     all eligible records go, not only those that are lacking             NothingIsSentTwice           13
     a session ref is pushed without an expected value                    NoTranscriptIsLost           28
     a sync also sends what the store keeps of others                     OnlyOwnTranscriptsAreSent    23
     a ledger that is gone is taken for an empty one                      TrustedNeverGoesBack         11
   With Sharing.both.cfg:
     a transcript without an entry is dropped at the first look           NoTranscriptIsLost           23
     the tree of step 7 holds only what this clone sends                  NoTranscriptIsLost           20
   With Sharing.beside.cfg:
     step 6 notes nothing when the kept ref moved (as the code does)      ADoneSyncIsNoted             18
     step 6 notes its commit whatever was accepted meanwhile              TrustedNeverGoesBack         15
     step 3 judges by a look that is older than `trusted`                 NoFalseAlarm                 10
   With Sharing.ends.cfg (the trace, and what then goes on for ever):
     a program that was started need not go on                            ASyncEnds                    20 and nothing more
     nobody runs `sync` again                                             ClonesSettle                 23 and nothing more
     a push that lost the race is made again without a look               ClonesSettle                 25 and nothing more

   WHAT THE SPECIFICATION DOES NOT KEEP. Seven findings: for each the last section of this file names a promise that fails with
   the rules as they stand (Rules = {}) and holds with a proposed one. The traces and the costs are in
   docs/plan/reports/MODEL-sharing.md.
   1  A withdrawal, or a link that is made again, does not reach a remote that has the pair when the branch is gone or the
      session private. Rule: "known pairs go".
   2  After a loss, a clone that is ahead of the one that restored first is told `replaced` for ever. Rule: "restore joins".
   3  What a `--restore` that was cut short left away does not come back with the next one, and a transcript can go back
      before its entry. Rule: "restore finishes".
   4  `transcript --fetch` refuses an honest transcript that is newer than the ledger of the clone (M4-5a). Rule: "get looks
      at the ledger".
   5  A push whose automatic sync finds the lock held is followed by none, and its marker goes (M4-5b). Rule: "auto waits",
      "marker of the look".
   6  When a program was killed before it wrote `trusted`, or is about to write it, `--restore` puts back an older ledger
      than the clone has. Rule: "the newer counts".
   7  A merge that was cut short between the copy and the ledger loses what came in when `--accept` or `--restore` is next.
      Rule: "finish first".
   One rule more answers a question of the plan (M7-5, item 68): with "repair merges" the command `repair` ends a merge that was
   cut short, without the remote. Every promise holds with it.
   A rule that the architect takes over goes into Rules in every configuration, and its promise into their properties. When all
   are decided the constant can go, and the model says only what the specification says. *)
EXTENDS Naturals, FiniteSets

CONSTANTS
  Runs,          \* the programs of gitregister that may run at one time: "A" and "A2" in clone A, "B" in clone B
  Remotes,       \* "hub" holds the code and a register; "vault" holds a register for the commits of "hub"
  Commits,       \* "k1" and "k3" are of session "s1", which clone A captured; "k2" is of "s2" of clone B
  Mixed,         \* the sessions of mixed scope
  Resumed,       \* the sessions that both clones captured, as when a conversation is gone on with in the other clone
  Does,          \* what happens in a configuration: names of commands and events
  StartLevels,   \* the levels that a clone can have for a remote at the start
  StartHeads,    \* the sets of commits that can be on the branches of a remote at the start
  MaxSnapshots,  \* how many states of a session are captured
  MaxVoids,      \* how often one pair of commit and session is withdrawn
  MaxEvents,     \* how many things happen beside the steps of the programs, a program that is killed among them
  LocalFirst,    \* whether steps that only one clone can see come before those of others (see Alone)
  Rules          \* proposed changes of the rules that the model follows; {} is the specification as it stands

VARIABLES
  led,      \* clone -> its ledger, `refs/register/ledger` (section 4.2)
  kept,     \* clone, remote -> `refs/register/remotes/<remote>/ledger`
  trust,    \* clone, remote -> the state file `remotes/<remote>/trusted`
  stood,    \* clone, remote, session -> `refs/register/remotes/<remote>/sessions/...`: the snapshots in it
  note,     \* clone, remote -> the state file `remotes/<remote>/pushed`: 0, or the time of a push that no sync followed yet
  mark,     \* clone, session -> the state file `sharing/<session>`
  level,    \* clone, remote -> the level that is agreed and in force
  branch,   \* clone -> the commits that a local branch reaches
  heads,    \* remote -> the commits that its branches and tags reach
  rl,       \* remote -> its `refs/register/ledger`
  rs,       \* remote, session -> its `refs/register/sessions/...`: the snapshots in it
  lost,     \* remote -> how often it lost its register
  unseen,   \* clone, remote -> commits that this clone pushed, with `auto`, and that no finished sync has seen there (for a
            \* property only; no program reads it)
  run,      \* program -> where it is and what it knows
  left      \* how many things may still happen

clone == <<led, kept, trust, stood, note>>
user  == <<mark, level, branch>>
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
Both(h, g) == [e \in Losses |-> h[e] \cup g[e]]                   \* the history of a commit with two parents (finding 2)

-----------------------------------------------------------------------------
(* What may go to a remote (section 5.5, "Eligible for R"). `b` is what a run knows:
     seen, now      the remote's ledger as it was seen, and as it is after the run's own push
     refs, heads    the remote's session refs (once they were read), and the commits below the heads of its `commits` remote
     level, marks   the agreed level and the sharing state of each session
     mine, work     the local ledger and the commits on local branches, after the merge *)

\* The default is to share, except for a session of mixed scope.
MayLeave(marks, s) == marks[s] = "allow" \/ (marks[s] = "default" /\ s \notin Mixed)

\* Link and Void: "Its commit is published for R, its session's sharing state is not `never`".
PairGoes(b, k) == k \in b.heads /\ MayLeave(b.marks, Of(k))

\* Proposed (finding 1): a record of a pair that R already knows goes there whatever became of the branch, and a Void also
\* whatever the sharing state is.
Follows(b, rec) ==
  /\ "known pairs go" \in Rules /\ rec[1] # "entry"
  /\ HasLink(Tree(b.seen), rec[2])
  /\ rec[1] = "void" \/ MayLeave(b.marks, Of(rec[2]))

\* SessionEntry: "Its session's sharing state is not `never` [...]; some link of the session that is not void is on R or
\* eligible; and the session has no pending work, unless its state is `allow`".
LinkedBy(b, s)    == {k \in Commits : Of(k) = s /\ IsLinked(b.mine, k)}
HasPending(b, s)  == \E k \in LinkedBy(b, s) : k \in b.work /\ k \notin b.heads
EntryGoes(b, s) ==
  /\ MayLeave(b.marks, s)
  /\ \E k \in LinkedBy(b, s) : HasLink(Tree(b.seen), k) \/ PairGoes(b, k)
  /\ b.marks[s] = "allow" \/ ~HasPending(b, s)

\* Step 5: "the eligible records that the remote lacks".
Selected(b) ==
  IF b.level = "none" THEN {}
  ELSE {rec \in b.mine \ Tree(b.seen) :
          IF rec[1] = "entry" THEN EntryGoes(b, rec[2]) ELSE PairGoes(b, rec[2]) \/ Follows(b, rec)}

\* Step 5: "with `share` = `all`, each current snapshot whose SessionEntry is on the remote or selected, whose session may be
\* shared now [...], whose content is local and that the remote's session ref does not hold"; and "`sync` publishes only from the
\* clone's own session refs", which hold what the clone captured.
ToSend(b, c, s) ==
  IF b.level = "all" /\ EntryGoes(b, s)
  THEN (Current(b.mine, s) \cap CapturedBy(c, b.mine, s) \cap Described(Tree(b.now), s)) \ b.refs[s]
  ELSE {}

\* Step 7: "For each session with a snapshot to send, and each session whose ref on the remote holds a snapshot that the
\* remote's ledger no longer calls current (replaced, scrubbed or purged), also when nothing is selected".
Replaced(b, s) == (b.refs[s] \cap Described(Tree(b.now), s)) \ Current(Tree(b.now), s)
ToWrite(b, c)  ==
  IF b.level = "none" THEN {} ELSE {s \in Sessions : ToSend(b, c, s) # {} \/ Replaced(b, s) # {}}

\* "build the tree of the snapshots that are current by the remote's ledger and present on either side"; of ours only those that
\* were selected, since "nothing is added" for a session that is `never`. A tree without a snapshot is no ref.
NewRef(b, c, s) == (b.refs[s] \cap Current(Tree(b.now), s)) \cup ToSend(b, c, s)

\* Step 7, first case: "The remote's tree holds a snapshot that the ledger, as fetched in this run, has no entry for at all."
MustLook(b, c) == ~b.twice /\ \E s \in ToWrite(b, c) : ~(b.refs[s] \subseteq Described(Tree(b.now), s))

-----------------------------------------------------------------------------
(* The programs. A run is a record; `pc` says which step it has done:
     idle, over (starts, or starts again), looked, merged, trusted, open (the gate let the ledger through), pushed, took,
     refs (step 7), refopen (the gate let one session ref through), back and backrefs (`--restore`),
     pushing (waits for the user's `git push`), refused (a transcript that was fetched did not pass), draining
   `cmd` is what was asked for (sync, accept, restore, get, auto), `how` what this pass does, `at` the session at hand. *)

Idle   == [pc |-> "idle"]
NoLook == [level |-> "none", marks |-> <<>>]

\* "The store's lock is held while a fetch writes and while a merge is written, never during the first look or a push".
HasLock == {"merged", "took", "draining"}
Free(p) == \A q \in Runs \ {p} : Home(q) = Home(p) => run[q].pc \notin HasLock

(* A step that reads and writes only what its own clone has can be taken before the steps of others: the order between them
   makes no difference to either. With LocalFirst that is the only order looked at. It is not used for a clone with two
   programs, which see each other's writes. *)
Alone(p) ==
  /\ LocalFirst
  /\ \/ run[p].pc \in {"merged", "pushed", "took"}
     \/ run[p].pc = "refs" /\ ~MustLook(run[p], Home(p))
  /\ \A q \in Runs \ {p} : Home(q) # Home(p)

At(p, pc) == run[p].pc = pc /\ \A q \in Runs \ {p} : ~Alone(q)

Go(p, new)        == run' = [run EXCEPT ![p] = new]
End(p)            == Go(p, Idle)
StartOver(p, how) == Go(p, [pc |-> "over", how |-> how, cmd |-> run[p].cmd, r |-> run[p].r,
                            at |-> IF run[p].cmd = "get" THEN run[p].at ELSE ""])

\* What was accepted last from a remote: the commit in the file `trusted`, and "No file means that nothing was accepted yet,
\* unless the store has `refs/register/remotes/<remote>/ledger`: then that commit is the trusted one" (FORMATS 6). Proposed
\* (finding 6): that ref also where it continues the commit in the file.
Accepted(file, ref) == IF file = Nothing \/ ("the newer counts" \in Rules /\ Descends(ref, file)) THEN ref ELSE file
Last(c, r)          == Accepted(trust[c][r], kept[c][r])

\* A merge that was cut short leaves records that only the store's copy of the remote's ledger has. Proposed (finding 7): whoever
\* moves that copy, or finds that the remote has nothing to merge, first takes what the copy has into the local ledger, as step 4
\* does it. (A tombstone among it gets its file first; that is a matter of the model `purge`.)
Rest(c, r) == IF "finish first" \in Rules THEN Tree(kept[c][r]) ELSE {}

\* What a run would know that began now and had nothing to merge.
Basis(c, r) ==
  [seen |-> rl[r], now |-> rl[r], refs |-> rs[r], heads |-> heads[CodeOf(r)],
   level |-> level[c][r], marks |-> mark[c], mine |-> led[c], work |-> branch[c]]

\* A sync of this clone would change nothing.
AtRest(c, r) ==
  /\ trust[c][r] = rl[r] /\ kept[c][r] = rl[r]
  /\ Tree(rl[r]) \subseteq led[c]
  /\ Selected(Basis(c, r)) = {}
  /\ ToWrite(Basis(c, r), c) = {}

\* The marker of a push, as a run reads it before it looks. Proposed (finding 5): one whose push has not ended yet is not taken.
Noted(c, r) ==
  IF "marker of the look" \in Rules /\ \E q \in Runs : Home(q) = c /\ run[q].pc = "pushing" /\ run[q].r = r
  THEN 0 ELSE note[c][r]

\* Step 1, Look: "`ls-remote` the remote for `refs/register/ledger` and [...] its branch and tag heads". What the user agreed to
\* and set for each session is read at the same time; SelectAndGate and GateRef compare it again.
Look(p, r, how, cmd, s) ==
  LET c == Home(p) IN
  /\ Go(p, [pc |-> "looked", how |-> how, cmd |-> cmd, r |-> r, at |-> s,
            seen |-> rl[r], now |-> rl[r], heads |-> heads[CodeOf(r)],
            refs |-> IF how = "get" THEN rs[r] ELSE [x \in Sessions |-> {}],
            level |-> level[c][r], marks |-> mark[c], mine |-> {}, work |-> {},
            known |-> <<trust[c][r], kept[c][r]>>, noted |-> Noted(c, r), asof |-> NoLook, twice |-> FALSE])
  /\ UNCHANGED <<clone, user, there, left>>

\* The user runs `sync`, `sync --accept` or `sync --restore`. With the level `none` a sync is a `fetch`: "a remote without a
\* consent that stands gets steps 1 to 4". The last three lines leave out runs that can do nothing: nothing happens any more
\* and nothing is left to do; nothing to accept; the remote never lost anything.
Begin(p, r, cmd) ==
  /\ At(p, "idle") /\ cmd \in Does
  /\ left > 0 \/ ~AtRest(Home(p), r)
  /\ cmd = "accept" => ~Descends(rl[r], Last(Home(p), r))
  /\ cmd = "restore" => lost[r] > 0
  /\ Look(p, r, cmd, cmd, "")

LookAgain(p) == At(p, "over") /\ Look(p, run[p].r, run[p].how, run[p].cmd, run[p].at)

\* "[--restore] also sends nothing while the ledger that it would put back has a record of a session whose sharing state is
\* `never` here".
Barred(b, c) == \E rec \in Tree(Last(c, b.r)) : ~MayLeave(b.marks, SessionOf(rec))

\* `--restore` has something to put back: "a remote whose ledger is missing". Proposed (finding 2): also one whose ledger is
\* there again and does not descend from the trusted one.
PutsBack(b, last) ==
  b.how = "restore" /\ last # Nothing
  /\ (b.seen = Nothing \/ ("restore joins" \in Rules /\ ~Descends(b.seen, last)))

\* Steps 2 to 4 up to the refs: fetch, validate, "Write `refs/register/remotes/<remote>/ledger`. Union the fetched tree into the
\* local ledger". "The copy of the remote's ledger moves first, in a transaction of its own, and the local ledger after it" (D70).
\* The two are one step here, because the run has the lock for both, and still when it is at "merged"; who is killed between them
\* does CutInMerge. "A run that finds the copy ahead of the local ledger merges it, also when the remote has nothing new": the
\* union does not ask what `kept` was. A merge adds no session ref, so rule 5 of D72 (session refs before the ledger) has no case
\* here. A `--restore` that has something to put back decides without the lock: the specification does not say that it takes it,
\* and the code does not.
Merge(p) ==
  LET b    == run[p]
      c    == Home(p)
      r    == b.r
      last == Last(c, r)
      gone == b.seen = Nothing /\ last # Nothing IN
  /\ At(p, "looked") /\ (~Free(p) => PutsBack(b, last))
  /\ b.how = "get" => "get looks at the ledger" \in Rules
  /\ UNCHANGED <<trust, stood, note, user, there, left>>
  /\ IF \/ b.known # <<trust[c][r], kept[c][r]>>              \* another program accepted something since the look
        \/ b.seen \notin {Nothing, kept[c][r]} /\ rl[r] # b.seen  \* the fetch by name brings another commit
     THEN StartOver(p, b.how) /\ UNCHANGED <<led, kept>>
     ELSE IF PutsBack(b, last)
     THEN /\ UNCHANGED <<led, kept>>
          /\ IF b.level = "none" \/ Barred(b, c) THEN End(p)
             ELSE Go(p, [b EXCEPT !.pc = "back", !.mine = led[c], !.work = branch[c]])
     \* Step 3: "The fetched ledger must descend from `remotes/<remote>/trusted` [...]. Otherwise nothing is merged, no ref is
     \* written, the error is recorded"; "A remote whose ledger is gone although one was trusted is reported as *missing*".
     ELSE IF b.how # "accept" /\ (gone \/ ~Descends(b.seen, last))
     THEN End(p) /\ led' = [led EXCEPT ![c] = @ \cup Rest(c, r)] /\ UNCHANGED kept
     ELSE /\ led' = [led EXCEPT ![c] = @ \cup Rest(c, r) \cup Tree(b.seen)]
          /\ kept' = [kept EXCEPT ![c][r] = b.seen]
          /\ Go(p, [b EXCEPT !.pc = "merged", !.mine = led'[c], !.work = branch[c]])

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

\* What the last look before a push found: for the properties only.
AsOf(p) == [level |-> level[Home(p)][run[p].r], marks |-> mark[Home(p)]]

\* Step 5, and the look before the push of step 6. Without a level the run ends here. "[T]he state of each session ref on the
\* remote is known before the selection", and step 1 allows both ways to know it: "both come from one answer, or the refs from a
\* later one than the ledger". The code does the first. Here it is the second, which can see more: a transcript whose entry this
\* run has not seen. At the level `all` the refs are fetched, and the store keeps what it could check. That is a write of its own,
\* after the merge, because the check asks the merged ledger for each entry; and it moves no ledger (D72, rule 5, has no case).
\* (That the ledger is asked for a tombstone in the hold that writes these refs is a matter of the model `purge`: D70. No session
\* is purged here.)
SelectAndGate(p) ==
  LET b == [run[p] EXCEPT !.refs = rs[run[p].r]]
      c == Home(p) IN
  /\ At(p, "trusted") /\ b.how # "get"
  /\ stood' = IF b.level # "all" THEN stood
              ELSE [stood EXCEPT ![c][b.r] = [s \in Sessions |->
                      IF b.refs[s] # {} /\ b.refs[s] \subseteq Described(b.mine, s) THEN b.refs[s] ELSE @[s]]]
  /\ UNCHANGED <<led, kept, trust, note, user, there, left>>
  /\ IF b.level = "none" THEN End(p)
     ELSE IF Selected(b) = {} THEN Go(p, [b EXCEPT !.pc = "refs"])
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

\* Step 6: "On success, merge the pushed commit into the local ledger and move `trusted`, as step 4 does." The specification does
\* not say what happens when another program of the clone accepted something from the remote meanwhile. Here the check of step 3
\* is made again: when the pushed commit does not continue what is accepted now, that program has it already, or the user
\* accepted another history, and nothing is written.
TakePushed(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "pushed") /\ Free(p)
  /\ UNCHANGED <<trust, stood, note, user, there, left>>
  /\ IF Descends(b.now, Last(c, b.r))
     THEN /\ led' = [led EXCEPT ![c] = @ \cup Rest(c, b.r) \cup Tree(b.now)]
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

\* `--restore`: the refs that the store knows of the remote and that the remote lacks. "A session ref goes back only when the
\* plain run's selection holds all of it." Proposed (finding 3): and only when the ledger there has the entry of all of it.
GoesBack(p) ==
  LET b == run[p]
      c == Home(p) IN
  {s \in Sessions : /\ b.level = "all" /\ b.refs[s] = {} /\ stood[c][b.r][s] # {}
                    /\ stood[c][b.r][s] \subseteq Current(b.mine, s) /\ EntryGoes(b, s)
                    /\ "restore finishes" \in Rules => stood[c][b.r][s] \subseteq Described(Tree(b.now), s)}

\* "`--restore` pushes the last trusted ledger commit to a remote whose ledger is missing, and with level `all` each session ref
\* that the store knows of that remote [...], each with "absent" as the expected value, and then goes on as a plain `sync`." The
\* commit is the one that the run found when it decided, whatever another program of the clone accepted since. Proposed (finding
\* 6): the look before the push asks for that again.
RestoreLedger(p) ==
  LET b    == run[p]
      last == Accepted(b.known[1], b.known[2])
      new  == IF b.seen = Nothing THEN last
              ELSE Child(Both(last, b.seen), Tree(last) \cup Tree(b.seen), lost[b.r]) IN
  /\ At(p, "back")
  /\ UNCHANGED <<clone, user, heads, rs, lost, unseen, left>>
  /\ IF Changed(p) \/ ("the newer counts" \in Rules /\ b.known # <<trust[Home(p)][b.r], kept[Home(p)][b.r]>>)
     THEN UNCHANGED rl /\ StartOver(p, "restore")
     ELSE IF rl[b.r] # b.seen THEN UNCHANGED rl /\ StartOver(p, IF "restore joins" \in Rules THEN "restore" ELSE "sync")
     ELSE /\ rl' = [rl EXCEPT ![b.r] = new]
          /\ Go(p, [b EXCEPT !.pc = "backrefs", !.seen = new, !.now = new])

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

\* The run has done all steps. "[A] `pushed` marker that nothing handled is [...] cleared by the next `sync` that finishes for
\* that remote." Proposed (finding 5): only the marker that the run found before it looked. Proposed (finding 3): `--restore`
\* puts back session refs also when the ledger is there already.
Ends(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "refs") /\ ToWrite(b, c) = {}
  /\ IF "restore finishes" \in Rules /\ b.cmd = "restore" /\ GoesBack(p) # {}
     THEN Go(p, [b EXCEPT !.pc = "backrefs"]) /\ UNCHANGED <<note, unseen>>
     ELSE /\ End(p)
          /\ unseen' = [unseen EXCEPT ![c][b.r] = @ \ b.heads]
          /\ note' = IF "marker of the look" \in Rules /\ note[c][b.r] # b.noted THEN note ELSE [note EXCEPT ![c][b.r] = 0]
  /\ UNCHANGED <<led, kept, trust, stood, user, heads, rl, rs, lost, left>>

-----------------------------------------------------------------------------
(* A transcript that is not here (section 5.5, D49; packet M4-5a). *)

\* "The content of a snapshot *is here* when the session ref of this clone or a store's ref of a remote names a tree that holds
\* it and the local ledger calls the snapshot current."
Here(c, s) == Current(led[c], s) \cap (CapturedBy(c, led[c], s) \cup UNION {stood[c][r][s] : r \in Remotes})

\* `transcript <session> --fetch`: "it looks for the session's ref (one `ls-remote` for one name)". The clone knows the session
\* from its ledger and has no current content of it.
Ask(p, r, s) ==
  LET c == Home(p) IN
  /\ At(p, "idle") /\ "get" \in Does /\ left > 0
  /\ Entries(led[c], s) # {} /\ Here(c, s) = {}
  /\ Look(p, r, "get", "get", s)

\* "asks the ledger for the purge tombstone again in the hold of the lock in which that one ref is fetched into the store [...],
\* and checks the tree [...]: [...] each snapshot's SessionEntry in the local ledger being the manifest's projection. A tree that
\* passes is kept as the store's ref of that remote [...]; one that fails gets no ref". (The tombstone: the model `purge`.)
\* Proposed (finding 4): the run looks at the remote's ledger before the session's ref and does steps 2 to 4 first; a snapshot
\* without an entry is refused only when the ledger has not moved since, as in the first case of step 7.
TakeTranscript(p) ==
  LET b    == run[p]
      c    == Home(p)
      both == "get looks at the ledger" \in Rules
      held == rs[b.r][b.at] IN
  /\ At(p, IF both THEN "trusted" ELSE "looked") /\ b.how = "get" /\ Free(p)
  /\ UNCHANGED <<led, kept, trust, note, user, there, left>>
  /\ IF ~both /\ held # b.refs[b.at] THEN UNCHANGED stood /\ StartOver(p, "get")   \* the fetch by name brings another commit
     ELSE IF held \subseteq Described(led[c], b.at)
     THEN End(p) /\ stood' = IF held = {} THEN stood ELSE [stood EXCEPT ![c][b.r][b.at] = held]
     ELSE IF both /\ rl[b.r] # b.seen THEN UNCHANGED stood /\ StartOver(p, "get")
     ELSE UNCHANGED stood /\ Go(p, [b EXCEPT !.pc = "refused"])

SaysRefused(p) == At(p, "refused") /\ End(p) /\ UNCHANGED <<clone, user, there, left>>

-----------------------------------------------------------------------------
(* What happens beside the steps of the programs. Everything uses up one of MaxEvents. *)

Happens(c, name) == name \in Does /\ left > 0 /\ left' = left - 1 /\ \A q \in Runs : Alone(q) => Home(q) = c
Event(c, name)   == Happens(c, name) /\ UNCHANGED <<run, kept, trust, stood, note, unseen>>

(* The automatic sync (section 5.5, "Auto"; packet M4-5b). *)

\* "`pre-push` writes a `pushed` event and, when `register.<remote>.auto` is true, starts `gitregister sync --after-push
\* <remote>` detached. That process waits until the pushing Git process is gone".
PushBegins(p, k, r) ==
  LET c == Home(p) IN
  /\ At(p, "idle") /\ Happens(c, "auto")
  /\ CodeOf(r) = r /\ Owner(Of(k)) = c /\ k \in branch[c] \ heads[r]
  /\ note' = [note EXCEPT ![c][r] = left]
  /\ Go(p, [pc |-> "pushing", how |-> "sync", cmd |-> "auto", r |-> r, at |-> k])
  /\ UNCHANGED <<led, kept, trust, stood, user, there>>

\* The user's `git push` ends; "a rejected or dry-run push publishes nothing new". Then the run goes on as any sync does.
PushEnds(p, lands) ==
  LET b == run[p] IN
  /\ At(p, "pushing")
  /\ heads'  = IF lands THEN [heads EXCEPT ![b.r] = @ \cup {b.at}] ELSE heads
  /\ unseen' = IF lands THEN [unseen EXCEPT ![Home(p)][b.r] = @ \cup {b.at}] ELSE unseen
  /\ Go(p, [b EXCEPT !.pc = "over", !.at = ""])
  /\ UNCHANGED <<clone, user, rl, rs, lost, left>>

\* "when another sync holds the lock it ends, because that one does the work." The lock does not say who has it. `sync` "first
\* drains", so the lock is asked for before the look as well. Proposed (finding 5): it waits, as a command of a person does.
GivesUp(p) ==
  /\ \E pc \in {"over", "looked", "pushed"} : At(p, pc)
  /\ run[p].cmd = "auto" /\ ~Free(p) /\ "auto waits" \notin Rules
  /\ End(p)
  /\ UNCHANGED <<clone, user, there, left>>

\* Another program of the clone that is no sync holds the lock: the drain that a hook started, `link`, `gc`.
Drain(p) ==
  /\ At(p, "idle") /\ Happens(Home(p), "drain") /\ Free(p)
  /\ Go(p, [pc |-> "draining"])
  /\ UNCHANGED <<clone, user, there>>
DrainEnds(p) == At(p, "draining") /\ End(p) /\ UNCHANGED <<clone, user, there, left>>

-----------------------------------------------------------------------------

Step(p) ==
  \/ LookAgain(p) \/ Merge(p) \/ Trust(p) \/ SelectAndGate(p)
  \/ PushLedger(p) \/ TakePushed(p) \/ TrustPushed(p)
  \/ LookOnceMore(p) \/ PushRef(p) \/ Ends(p)
  \/ RestoreLedger(p) \/ RestoreEnds(p)
  \/ TakeTranscript(p) \/ SaysRefused(p) \/ GivesUp(p) \/ DrainEnds(p)
  \/ \E s \in Sessions : GateRef(p, s) \/ RestoreRef(p, s)
  \/ \E lands \in BOOLEAN : PushEnds(p, lands)

\* A program is killed between two steps, or the remote does not answer any more; the user can also end it.
Cut(p) ==
  /\ run[p].pc \notin {"idle", "pushing"} /\ Happens(Home(p), "cut")
  /\ End(p)
  /\ UNCHANGED <<clone, user, there>>

\* A program that is killed between the two transactions of step 4: the copy of the remote's ledger has moved and the local ledger
\* has not. (In TakePushed the local ledger has every record already. The model `purge` needs this order. Here every promise that
\* the gate checks holds with either order; with the local ledger first finding 7 cannot come up.)
CutInMerge(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ At(p, "looked") /\ Free(p) /\ b.how # "get" /\ Happens(c, "cut")
  /\ b.known = <<trust[c][b.r], kept[c][b.r]>>
  /\ b.seen \notin {Nothing, kept[c][b.r]} /\ rl[b.r] = b.seen
  /\ b.how = "accept" \/ Descends(b.seen, Last(c, b.r))
  /\ led' = [led EXCEPT ![c] = @ \cup Rest(c, b.r)]
  /\ kept' = [kept EXCEPT ![c][b.r] = b.seen]
  /\ End(p)
  /\ UNCHANGED <<trust, stood, note, user, there>>

\* Proposed (M7-5, item 68): `repair` ends such a merge from the store alone, with the lock, for every remote. It asks no remote,
\* and moves neither the copy nor `trusted`: the clone is then where a run leaves it that was killed before it wrote `trusted`.
\* (With a tombstone in the copy `repair` has to go through step 4 as well: the bare union breaks a promise of the model `purge`.)
Repair(c) ==
  LET all == UNION {Tree(kept[c][r]) : r \in Remotes} IN
  /\ "repair merges" \in Rules /\ ~(all \subseteq led[c])
  /\ \A q \in Runs : IF Home(q) = c THEN run[q].pc \notin HasLock ELSE ~Alone(q)
  /\ led' = [led EXCEPT ![c] = @ \cup all]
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
  /\ UNCHANGED <<mark, level, heads, rl, rs, lost>>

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
  /\ UNCHANGED <<led, mark, level, heads, rl, rs, lost>>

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
  /\ UNCHANGED <<led, level, branch, heads, rl, rs, lost>>

Allow(c, s) ==
  /\ Event(c, "allow")
  /\ Knows(c, s) /\ mark[c][s] # "allow"
  /\ mark' = [mark EXCEPT ![c][s] = "allow"]
  /\ UNCHANGED <<led, level, branch, heads, rl, rs, lost>>

\* `share <remote> <level>`, and everything that makes a consent stand no more (other URLs, another `commits` remote, a level
\* that is raised in the configuration), which is the level `none` until `share` is run again. A `share` that is cut short
\* leaves the level it had, a lower one or none.
Share(c, r, l) ==
  /\ Event(c, "share")
  /\ level[c][r] # l
  /\ level' = [level EXCEPT ![c][r] = l]
  /\ UNCHANGED <<led, mark, branch, heads, rl, rs, lost>>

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
  \/ \E k \in Commits : Commit(k) \/ DropLocal(k)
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
  /\ note = [c \in Clones |-> [r \in Remotes |-> 0]]
  /\ mark = [c \in Clones |-> [s \in Sessions |-> "default"]]
  /\ level \in [Clones -> [Remotes -> StartLevels]]
  /\ branch = [c \in Clones |-> First(c)]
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
\* After a loss a person runs `sync --restore` too, which the message about a missing ledger names.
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
       /\ led[c] \subseteq Records /\ branch[c] \subseteq Commits
       /\ \A s \in Sessions : mark[c][s] \in Marks
       /\ \A r \in Remotes :
            /\ level[c][r] \in Levels /\ note[c][r] \in 0..MaxEvents /\ unseen[c][r] \subseteq Commits
            /\ IsHistory(kept[c][r]) /\ IsHistory(trust[c][r])
            /\ \A s \in Sessions : stood[c][r][s] \subseteq Snapshots
  /\ \A r \in Remotes :
       /\ heads[r] \subseteq Commits /\ IsHistory(rl[r]) /\ lost[r] \in Losses
       /\ \A s \in Sessions : rs[r][s] \subseteq Snapshots
  /\ \A p \in Runs : run[p].pc \in {"idle", "over", "looked", "merged", "trusted", "open", "pushed", "took", "refs", "refopen",
                                    "back", "backrefs", "pushing", "refused", "draining"}
  /\ left \in 0..MaxEvents

\* Why a record of a clone may stay away from a remote: the reasons that `sync --dry-run` gives (REQ-SYNC-003).
MayStay(c, r, rec) ==
  LET s         == SessionOf(rec)
      mine      == {k \in Commits : Of(k) = s /\ IsLinked(led[c], k)}
      published == heads[CodeOf(r)] IN
  \/ ~MayLeave(mark[c], s)                                           \* private, or of mixed scope and not allowed
  \/ IF rec[1] = "entry"
     THEN \/ mark[c][s] # "allow" /\ (mine \cap branch[c]) \ published # {}               \* it has work that is not pushed
          \/ mine \cap (published \cup {k \in Commits : HasLink(Tree(rl[r]), k)}) = {}   \* no link of it is shared
     ELSE rec[2] \notin published                                    \* its commit is on no branch of the remote

\* (1) and (7): where a sync has nothing to do, the clone has all that the remote has, and the remote all that nobody has a
\* reason to hold back. So two clones at rest differ only in what one of them holds back.
NothingStaysWithoutAReason ==
  \A c \in Clones, r \in Remotes : AtRest(c, r) /\ level[c][r] # "none" =>
    /\ Tree(rl[r]) \subseteq led[c]
    /\ \A rec \in led[c] \ Tree(rl[r]) : MayStay(c, r, rec)
    /\ \A s \in Sessions :
         /\ rs[r][s] \cap Described(Tree(rl[r]), s) \subseteq Current(Tree(rl[r]), s)
         /\ level[c][r] = "all" =>
              \A rec \in Entries(led[c], s) :
                rec[4] = c /\ rec[3] \in Current(led[c], s) => rec[3] \in rs[r][s] \/ MayStay(c, r, rec)

\* A run that comes to its end, while the world is as it saw it and no other program works in the clone.
Finishing(p) ==
  LET b == run[p]
      c == Home(p) IN
  /\ b.pc = "refs" /\ ToWrite(b, c) = {}
  /\ rl[b.r] = b.now /\ rs[b.r] = b.refs /\ heads[CodeOf(b.r)] = b.heads
  /\ level[c][b.r] = b.level /\ mark[c] = b.marks /\ led[c] = b.mine /\ branch[c] = b.work
  /\ \A q \in Runs \ {p} : Home(q) # c

\* (7) Whatever a run that was cut short left behind: one that comes to its end undisturbed leaves nothing to do.
AFinishedSyncLeavesNothing == \A p \in Runs : Finishing(p) => AtRest(Home(p), run[p].r)

\* REQ-SYNC-002: "A transcript is only ever sent to a remote that also has its ledger entry." After a loss a push of a ref that
\* was under way can still land, where no ledger is; and for what `--restore` sends see finding 3 in the last section.
ATranscriptHasItsEntry ==
  \A r \in Remotes, s \in Sessions : lost[r] = 0 => rs[r][s] \subseteq Described(Tree(rl[r]), s)

\* (5) REQ-LINK-009: "When two clones disagree without knowing of each other, the withdrawal stands until someone links again":
\* a ledger with a withdrawal calls the pair linked only when somebody who knew of that withdrawal made the link again.
AWithdrawalStands ==
  \A L \in {led[c] : c \in Clones} \cup {Tree(rl[r]) : r \in Remotes} :
    \A k \in Commits : IsLinked(L, k) =>
      \A n \in VoidsOf(L, k) : \E c \in Clones : \E V \in ManualsOf(led[c], k) : n \in V

(* The following are about steps. A push is a step of the run that made it. *)
Pushes(p, r)      == run'[p] # run[p] /\ run[p].pc \in {"open", "back"} /\ run[p].r = r /\ rl'[r] # rl[r]
Uploads(p, r, s)  == run'[p] # run[p] /\ run[p].pc \in {"refopen", "backrefs"} /\ run[p].r = r /\ rs'[r][s] # rs[r][s]
NewRecords(r)     == Tree(rl'[r]) \ Tree(rl[r])
NewContent(r, s)  == rs'[r][s] \ rs[r][s]
\* What the user wanted when the run looked for the last time before the push. The pushes of `--restore` look in the same step.
Wanted(p)         == IF run[p].pc \in {"open", "refopen"} THEN run[p].asof ELSE AsOf(p)

\* (1), (6) No ledger loses a record, whoever pushes at the same time; only a mirror push takes records from a remote.
NoRecordIsLost ==
  [][/\ \A c \in Clones : led[c] \subseteq led'[c]
     /\ \A r \in Remotes : lost'[r] = lost[r] => Tree(rl[r]) \subseteq Tree(rl'[r])]_vars

\* (2) REQ-PRIV-004: `private` "keeps everything about one session (its links and its transcript) from ever being shared", from
\* the moment that the last look before a push sees it. (Finding 1 proposes to let the withdrawal of a pair through that the
\* remote knows.)
NothingPrivateIsSent ==
  [][\A p \in Runs, r \in Remotes :
       /\ Pushes(p, r) => \A rec \in NewRecords(r) :
            MayLeave(Wanted(p).marks, SessionOf(rec)) \/ (rec[1] = "void" /\ Follows(run[p], rec))
       /\ \A s \in Sessions : Uploads(p, r, s) /\ NewContent(r, s) # {} => MayLeave(Wanted(p).marks, s)]_vars

\* (3) REQ-SYNC-001, REQ-SYNC-002: nothing goes to a remote at `none`, no transcript to one at `ledger`.
NothingAboveTheLevelIsSent ==
  [][\A p \in Runs, r \in Remotes :
       /\ Pushes(p, r) => Wanted(p).level # "none"
       /\ \A s \in Sessions : Uploads(p, r, s) =>
            Wanted(p).level # "none" /\ (NewContent(r, s) # {} => Wanted(p).level = "all")]_vars

\* (4) REQ-SYNC-004: "Only records about published commits are sent", as the remote advertised its branches in this run.
\* (`--restore` puts back what the remote had, whatever became of its branches: D50.)
OnlyPublishedCommitsAreSent ==
  [][\A p \in Runs, r \in Remotes : Pushes(p, r) /\ run[p].pc = "open" =>
       \A rec \in NewRecords(r) :
         IF rec[1] = "entry"
         THEN \E k \in Commits : Of(k) = rec[2] /\ (k \in run[p].heads \/ HasLink(Tree(rl[r]), k))
         ELSE rec[2] \in run[p].heads \/ Follows(run[p], rec)]_vars

\* (4) REQ-SYNC-004: "a session that has other, unpushed commits keeps its newer transcript local until they are pushed or the
\* user allows it".
PendingWorkIsHeldBack ==
  [][\A p \in Runs, r \in Remotes :
       /\ Pushes(p, r) /\ run[p].pc = "open" => \A rec \in NewRecords(r) :
            rec[1] = "entry" /\ HasPending(run[p], rec[2]) => Wanted(p).marks[rec[2]] = "allow"
       /\ \A s \in Sessions : Uploads(p, r, s) /\ NewContent(r, s) # {} /\ HasPending(run[p], s) =>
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
  [][\A p \in Runs :
       run[p].pc = "refs" /\ run'[p] = Idle /\ left' = left /\ lost[run[p].r] = 0
       => Descends(Last(Home(p), run[p].r), run[p].now)]_vars

\* REQ-LEDGER-005: a remote's ledger that "does not descend from the last ledger accepted from that remote, or that is gone, is
\* not merged and not treated as empty", unless the user accepts it: neither the kept ref nor `trusted` moves to it.
TrustedNeverGoesBack ==
  [][\A c \in Clones, r \in Remotes :
       \/ /\ kept'[c][r] # kept[c][r] => Descends(kept'[c][r], Last(c, r))
          /\ trust'[c][r] # trust[c][r] => Descends(trust'[c][r], trust[c][r])
       \/ \E p \in Runs : Home(p) = c /\ run[p].pc \in {"looked", "merged"} /\ run[p].r = r /\ run[p].how = "accept"]_vars

\* REQ-LEDGER-005: a sync that stops at step 3 says "replaced or missing history", and asks the user to accept it. It says so
\* only when the remote did lose its register.
NoFalseAlarm ==
  [][\A p \in Runs :
       /\ run[p].pc = "looked" /\ run[p].how = "sync" /\ run[p].cmd # "auto" /\ run'[p] = Idle /\ left' = left
       => lost[run[p].r] > 0]_vars

\* A sync ends (with FairSpec).
ASyncEnds == \A p \in Runs : run[p].pc # "idle" ~> run[p].pc = "idle"
\* (1) Once nothing new happens, every clone comes to rest (with FairSpec).
ClonesSettle == <>[](\A c \in Clones, r \in Remotes : AtRest(c, r))

-----------------------------------------------------------------------------
(* Promises that the specification as it stands does not keep. No configuration that the gate runs names them; each holds with
   the rule that is named beside it. *)

Settled(r) ==
  /\ \A p \in Runs : run[p].pc = "idle"
  /\ \A c \in Clones : AtRest(c, r) /\ level[c][r] # "none"

\* Finding 1; holds with "known pairs go". A pair that a clone withdrew is withdrawn wherever its link was sent.
AWithdrawalReachesTheOthers ==
  \A r \in Remotes : Settled(r) =>
    \A c \in Clones, k \in Commits : Withdrawn(led[c], k) /\ HasLink(Tree(rl[r]), k) => Withdrawn(Tree(rl[r]), k)

\* Finding 1; holds with "known pairs go".
ALinkMadeAgainReachesTheOthers ==
  \A r \in Remotes : Settled(r) =>
    \A c \in Clones, k \in Commits :
      IsLinked(led[c], k) /\ HasLink(Tree(rl[r]), k) /\ MayLeave(mark[c], Of(k)) => IsLinked(Tree(rl[r]), k)

\* Finding 2 needs no promise of its own: ClonesSettle with RestoreSpec and "lose" in Does (LocalFirst = FALSE) fails, and holds
\* with "restore joins".

\* Finding 3; holds with "restore finishes". A `--restore` that comes to its end, undisturbed and while nobody else is at it,
\* leaves no session ref away that it could put back.
ARestoreLeavesNothingBehind ==
  [][\A p \in Runs :
       /\ Finishing(p) /\ run'[p] = Idle /\ left' = left /\ run[p].cmd = "restore"
       /\ \A q \in Runs \ {p} : run[q].pc = "idle"
       => GoesBack(p) = {}]_vars

\* Finding 3; holds with "restore finishes". REQ-SYNC-002 for what `--restore` sends: the ledger that went back has the entry.
ARestoredTranscriptHasItsEntry ==
  [][\A p \in Runs, r \in Remotes, s \in Sessions :
       Uploads(p, r, s) /\ run[p].pc = "backrefs" => rs'[r][s] \subseteq Described(Tree(run[p].now), s)]_vars

\* Finding 6; holds with "the newer counts". What `--restore` puts back is the last that this clone took from the remote, also
\* when a program was killed before it noted that in `trusted`.
ARestoreBringsTheNewest ==
  [][\A p \in Runs, r \in Remotes :
       Pushes(p, r) /\ run[p].pc = "back" /\ Descends(kept[Home(p)][r], trust[Home(p)][r])
       => Descends(rl'[r], kept[Home(p)][r])]_vars

\* Finding 7; holds with "finish first". What a clone took from a remote stays in it, in its ledger or in a copy of a remote's
\* ledger: a merge that is cut short, whatever the next command is, loses no record.
InStore(c, l, k) == l[c] \cup UNION {Tree(k[c][r]) : r \in Remotes}
WhatCameInStays == [][\A c \in Clones : InStore(c, led, kept) \subseteq InStore(c, led', kept')]_vars

\* Finding 4; holds with "get looks at the ledger". Everything on the remote was written by a conforming client, so a tree that
\* does not pass is a false alarm.
NoHonestTranscriptIsRefused == \A p \in Runs : run[p].pc = "refused" => lost[run[p].r] > 0

\* Finding 5; the first holds with "auto waits", the second needs "marker of the look" too. REQ-SYNC-008: "a push to that remote
\* is followed by a background `sync` for it", unless one was cut short; and then `status` shows "a push that no sync followed".
IsQuiet(c) == \A p \in Runs : Home(p) = c => run[p].pc = "idle"
EveryPushIsFollowed == "cut" \notin Does => \A c \in Clones, r \in Remotes : IsQuiet(c) => unseen[c][r] = {}
AWaitingPushIsShown == \A c \in Clones, r \in Remotes : IsQuiet(c) /\ unseen[c][r] # {} => note[c][r] # 0
=============================================================================
