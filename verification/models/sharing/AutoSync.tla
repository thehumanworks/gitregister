------------------------------ MODULE AutoSync ------------------------------
(* What follows a `git push`: the automatic sync, beside others of its kind and beside a `sync` that a person types, when the key
   that signs can wait for a person as long as it likes.

   WHY A MODEL OF ITS OWN. `Sharing.tla` has pushes, their markers and an automatic sync, but no `error` and no key, and is too
   large to get them. `Signing.tla` has the key and all that Git does with it, but no push and no marker. Neither has a commit that
   is pushed while it still waits in the queue. The question here needs all of that and little else: who follows a push whose own
   sync stepped back, or found a failure that is remembered? So a run has a few steps here, and the rest is taken from the two
   others: a look finds every push that the remote has and whose commit is linked, and what a run sends is taken whole or not at
   all, and only when nothing moved since its look (Sharing); the key is asked without the lock, and a No is told from a failure
   that is none of the key's (Signing).

   WHAT IS MODELLED. ARCHITECTURE section 5.5, "Auto" and "Signing", and of its seven steps what other programs can notice; of 5.1
   the drain with which a `sync` begins; of 4.5 the directory of a run that waits for a signature; FORMATS 6, `pushed` and
   `remote-error`. DECISIONS D49, D57, D78, D83, D99 with its rules 3 and 11; REQ-SYNC-005, REQ-SYNC-008, REQ-QUERY-009; packet
   M4-5b. One clone, one or two remotes, pushes one after another or at once, the automatic syncs that they start, and syncs that a
   person types. Between any two steps of one run another takes a step, something moves, or a run is cut short. A push stands for
   what became shareable by it. That can be commits that were linked long before: then no ledger moves with the push, and no other
   look of a run notices it. Or it is a commit of a moment ago, which no drain has linked yet (Fresh).

   THE WAYS. An automatic sync that finds another run waiting for the key of a remote steps back there. Who follows its push?
     marker     The next automatic sync, for which the marker stays: the packet's simpler way.
     newer      The run that waited. Its last look asks also for a marker that is newer than its selection, and it starts again
                then: the packet's other way.
     last look  The same, but it asks for a push that is over now and was not when the run read the markers.
     once       The run that waited, after its push: it reads the markers again, and does one more round for such a push.
     rounds     (proposed) The same as often as there is one, and by every run, whether it waited for a key or not.
     waits      Nobody steps back. The automatic sync waits until the other run has its answer, and then begins.

   WHO CLEARS a remembered failure, besides the sync of a person, which does when it begins:
     any        a run that finishes with the remote, whatever the failure was (FORMATS 6, and the code of M4-3)
     hand       the same, but only a person's (5.5: "and once more when it has finished with the remote")
     begin      nobody
     own        (proposed) the run that has just done what had failed: a look, a signature, a push

   WHAT IS LEFT OUT.
   - How a run looks, merges, selects and sends, its last look, transcripts, levels, `private`: the two other models. A remote that
     is unfit or not reached, a consent that is asked again, a lock that stays busy, the fifth try: the run ends and writes nothing
     into `error`, which is EndsForNow. A transcript that is refused is for the others a push that is refused.
   - A run whose directory is lost while the key waits starts again (5.5, "Signing"). With that step every promise holds as well
     (312,464 states).
   - A commit that waits for its transcript on purpose (5.2, "Decided again"). The drain came to its end then, and the marker goes.
     What a later drain records about the commit has no push that follows it, so it goes with the next one.
   - `incomplete`: it stops no automatic sync and is never written over another kind, so for everybody else it is no file.
   - `fetch` that a person types. It follows no push, and it takes away what its look disproves (5.5). A push that waited behind
     that then waits without a reason in `error` (7 states). No rule for `error` closes this: `status` has to say what to type.
   - A purge that signs at the remote. docs/plan/reports/MODEL-auto-sync.md says which of its steps touch these rules.
   - `auto` that is switched off: then there is no automatic sync and no further round, and the marker waits for a person.
   - Time. After an hour a marker without a process may go, and the model takes it that the push is over by then. A run waits 10
     seconds for the lock. When it does not get it after a No, it writes `error` first and then takes its directory away, and the
     line of the table with 13 states says what can happen in that moment.
   - A process ID that the system gives to somebody else: the push then looks as if it were under way, and its marker stays.
   - Reads that are one step here. The markers are read one file after another, but each is written before its push begins, so one
     that was missed is of a push that is not over. Between that and the drain of the run another drain can come, which can come at
     any time here. A failure is read and taken away in a hold of the lock; without locks another run can write in between.

   THE CONSTANTS are small, and every change in the table below is found with them. Pushes: one is followed, and one comes
   meanwhile; three let one run wait, one step back, and one come after that. Hands: one person. Follow: two remotes are the least
   with a second. Stops = 1: a run is cut short beside others that are not. Moves = 1 in AutoSync.follow.cfg: elsewhere the push of
   another run moves the ledger. Blind: one push of two in AutoSync.ends.cfg. Fresh: both pushes in AutoSync.fresh.cfg, where nobody
   types. Checked once besides, and nothing failed:
     two syncs by hand beside two pushes, nothing cut short    8,704,532 states  AutoSync.cfg, both pushes blind         12,886,950
     two syncs by hand beside one push, something moves           33,234         ... both pushes fresh                      598,574
     a sync by hand of both remotes, something moves              25,304         ... something moves                        480,651
     ... and the commit is fresh                                  54,374         ... two runs cut short                     187,728
     two pushes and two remotes, no sync by hand                  68,872         ... the promises over time                 185,261
     ... and both are fresh                                      146,294         AutoSync.ends.cfg, both pushes fresh        40,298
     two remotes without locks                                     6,981         AutoSync.fresh.cfg, two runs cut short      12,762

   WHAT NEEDS FAIRNESS. A run that is at work goes on, its key answers at last, and the fixed time passes. A push, a kill, a person
   and the drain of somebody else have none, so EveryRunEnds holds however long a push takes. The answer of the key comes from the
   user's own programs, and the product cannot give it: where it never comes, that run and the pushes that stepped back for it wait.

   THE CONFIGURATIONS, with distinct states, depth and seconds (2 workers, beside other work).
                            gate  what for                                                       states  deep  time
     AutoSync.cfg           fast  two pushes and a sync by hand, one remote                       185,261    35    9s
     AutoSync.follow.cfg    fast  a second remote follows the commits of the first                  6,050    27    1s
     AutoSync.unsigned.cfg  fast  as the first, for somebody who does not sign                    113,891    31    4s
     AutoSync.unlocked.cfg  fast  as the first, without locks                                     250,590    42   10s
     AutoSync.fresh.cfg     fast  two pushes whose commits no drain has linked yet                  7,913    26    1s
     AutoSync.ends.cfg      fast  two pushes, one of them blind; the promises over time            17,269    27    6s
     AutoSync.three.cfg     full  three pushes, no sync by hand                                 1,286,764    41   56s
     AutoSync.full.cfg      full  two pushes and two remotes, a sync by hand of the first       1,933,753    47   71s

   WHAT THE OTHER WAYS DO NOT KEEP, with AutoSync.cfg, and how many states the trace has. Each of them fails without a run that is
   cut short, too. EveryPushIsDecided was asked alone, with AutoSync.ends.cfg.
     marker     EveryPushIsFollowed             16: push 2 lands while the run of push 1 waits for the key, and the run of push 2
                                                    steps back; the key says yes, the run of push 1 sends and ends; nobody comes
                NothingWaitsWithoutAReason      10
                EveryPushIsDecided              18
     newer      EveryPushIsFollowed             17: the marker of push 2 is older than the selection, and its push ended after it
                EverySignatureGoes              10
                NothingWaitsWithoutAReason      10
     last look  EveryPushIsFollowed             22: push 2 ends after the last look, and its run is refused; then the push of the
                                                    first run is taken, which takes that failure away
                EverySignatureGoes              10
                NothingWaitsWithoutAReason      10
     once       EveryPushIsFollowed             21: one more run steps back during the further round
                NothingWaitsWithoutAReason      17
     waits      EveryPushIsFollowed             20: as with "last look"
                NothingWaitsWithoutAReason      10
     rounds     nothing fails
   The traces of 10 have no key in them: a look finds the ledger there invalid, its run ends, and a run that is at work takes the
   failure away with a good look of its own. "waits" with a look at the markers at the end keeps all promises too (237,416 states),
   with one process more for each push for as long as the key waits. A note that the run which steps back leaves for the one that
   waits, in the place of the markers, is as good as "waits": 20 and 10.

     any, hand  AnAutomaticSyncDoesNotAskAgain  17: a No that comes while another run is at work is gone when that one finishes
                ANoIsKept                       13
                NoFailureIsStale                10
     begin      NoFailureIsStale                10
     own        nothing fails

   WITHOUT LOCKS nobody can tell that a run waits, so nobody steps back. OneAutomaticQuestion (13) and
   AnAutomaticSyncDoesNotAskAgain (14: a No comes between the look at `error` and the question) fail there. The others hold.

   THAT IT BITES. Each line is one change of the proposed text, checked and taken back: the property that failed, and the states in
   its trace. Found by AutoSync.cfg; (u) by AutoSync.unsigned.cfg, (f) by AutoSync.follow.cfg, (e) by AutoSync.ends.cfg, (n) by
   AutoSync.fresh.cfg.
     only a run that waited for a key reads the markers again (u)           NothingWaitsWithoutAReason      10
                                                                            EveryPushIsFollowed             18
     only an automatic one does                                             NothingWaitsWithoutAReason      10
                                                                            EveryPushIsFollowed             17
     a run reads the markers after its drain (n)                            ShownAsDoneIsDone               11
                                                                            EveryPushIsFollowed             12
     ... and again before each look, without a drain (n)                    ShownAsDoneIsDone               22
                                                                            EveryPushIsFollowed             23
     a further round does not drain (n)                                     ShownAsDoneIsDone               14
                                                                            EveryPushIsFollowed             15
     a run clears its markers although its drain did not end (n)            ShownAsDoneIsDone               8
                                                                            EveryPushIsFollowed             8
     a run clears every marker of the remote                                ShownAsDoneIsDone               7
     ... those that are over when it finishes                               ShownAsDoneIsDone               8
     ... those that it read, of pushes under way too                        ShownAsDoneIsDone               7
     ... those of every remote (f)                                          ShownAsDoneIsDone               11
     ... a blind one after the fixed time (e)                               ShownAsDoneIsDone               9
     the marker names a process that ends before its push (e)               ShownAsDoneIsDone               9
                                                                            EveryPushIsFollowed             12
     a process gives up waiting for its Git, and syncs                      NothingWaitsWithoutAReason      7
                                                                            EveryPushIsFollowed             8
     a push that is still under way is a reason for a further round (e)     EveryRunEnds                    15
     a marker that the run may not clear is one again and again (e)         EveryRunEnds                    14
     an automatic sync looks for a run that waits only when it begins       OneAutomaticQuestion            12
     ... and at `error` only then                                           AnAutomaticSyncDoesNotAskAgain  13
     the further round of a person's sync is like its first                 OneAutomaticQuestion            16
                                                                            AnAutomaticSyncDoesNotAskAgain  17
     the directory of a killed run counts                                   EveryPushIsFollowed             11
     a directory counts for every remote (f)                                EveryPushIsFollowed             12
     who steps back at one remote ends (f)                                  EveryPushIsFollowed             11
     who fails at one remote ends (f)                                       EveryPushIsFollowed             9
     a person's sync steps back too                                         APersonIsNeverTurnedAway        12
     a person's sync heeds `error` too                                      APersonIsNeverTurnedAway        8
     a good look takes any failure away (the code of M4-3)                  ANoIsKept                       12
                                                                            AnAutomaticSyncDoesNotAskAgain  13
     what failed last is written over a No (the code of M4-3)               ANoIsKept                       12
                                                                            AnAutomaticSyncDoesNotAskAgain  18
     a failure is written again when the run ends (the code of M4-3)        NoFailureIsStale                10
     a refusal is written without the lock                                  NoFailureIsStale                14
                                                                            ANoIsKept                       16
     after a No the directory goes, and `error` is written later (M4-3)     ANoIsKept                       8
                                                                            AnAutomaticSyncDoesNotAskAgain  13
     ... `error` is written, and the directory goes later                   EveryPushIsFollowed             13
     after a Yes the directory goes, and it is noted later (M4-3)           ANoIsKept                       15
                                                                            AnAutomaticSyncDoesNotAskAgain  21
     the key need not answer: no fairness for it (e)                        EveryRunEnds                    13
                                                                            EveryPushIsDecided              13
   WHAT MAY DIFFER, because every promise holds with it as well: `error` is read after the hold in which the directory was made, as
   the packet has it (246,570 states); after a Yes the directory goes later than the note, but before the markers are read again
   (242,827); with two remotes, a run reads the markers and drains again for the second (16,408); a person's sync takes `error` away
   after its look (184,865); only a No is protected, and the other kinds replace each other (186,218). *)
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS
  Way,      \* who follows the push of an automatic sync that steps back; see THE WAYS
  Clears,   \* who takes a remembered failure away; see WHO CLEARS
  Pushes,   \* the pushes of the user, in the order in which they begin. Each starts an automatic sync, which has its number
  Blind,    \* those of them whose marker does not name the Git that pushes
  Fresh,    \* those of them whose commit is so new that no drain has linked it when they begin
  Hands,    \* the syncs that a person types
  Follow,   \* the remotes whose commits are those of the remote that the user pushes to, itself first. `auto` is on for each
  Typed,    \* those of them that a person names
  Signs,    \* whether commits are to be signed
  Locks,    \* whether the file system has locks
  Moves,    \* how often another clone publishes, or something comes to the ledger of this one
  Stops     \* how many runs are killed, or end for now, and how many drains do not come to their end

VARIABLES
  push,     \* each push: "none", "under way", "taken" (the remote has it and its Git is still at work), "landed", "rejected"
  waited,   \* the blind ones whose fixed time is over
  queued,   \* the fresh ones whose commit is still in the queue, so that this clone has no link of it
  mark,     \* the `pushed` markers, each a remote and a push
  ledger,   \* of which pushes each remote has the records
  error,    \* remotes/<remote>/error
  run,      \* the runs, each with
            \*   pc     its next step
            \*   todo   the remotes that it still has to do; it is at the first
            \*   known  the pushes that were over when it read the markers, before its drain
            \*   mine   those of them whose markers it may clear
            \*   seen   the pushes that it found at the remote
            \*   moved  whether something has moved since its look
            \*   more   whether this is a further round at the remote, where that matters
  moves,    \* what Moves counts
  stops,    \* what Stops counts
  stands,   \* for the promises only: the failures at a remote that nothing has disproved yet
  excused,  \* for the promises only: the markers that waited for a run or a drain which was cut short
  late      \* for the promises only: the blind pushes that were still under way when their fixed time was over

ghosts == <<stands, excused, late>>
vars   == <<push, waited, queued, mark, ledger, error, run, moves, stops, ghosts>>

-----------------------------------------------------------------------------
\* For the configurations, which can hold no sequence.
One == <<"origin">>
Two == <<"origin", "mirror">>

Runs    == Pushes \cup Hands
Remotes == {Follow[i] : i \in 1 .. Len(Follow)}

Off        == [pc |-> "off", todo |-> <<>>, known |-> {}, mine |-> {}, seen |-> {}, moved |-> FALSE, more |-> FALSE]
Over       == [Off EXCEPT !.pc = "over"]
On(pc, to) == [Off EXCEPT !.pc = pc, !.todo = to]

At(s)   == Head(run[s].todo)
Left(s) == {run[s].todo[i] : i \in 1 .. Len(run[s].todo)}

\* A further round is the automatic sync of the push that it follows, whoever began the run.
IsAutomatic(s) == s \in Pushes \/ run[s].more

Landed(p) == push[p] \in {"taken", "landed"}
Gone(p)   == push[p] \in {"landed", "rejected"}          \* the Git that pushed is gone
\* "one without it counts as ended after the fixed time that the automatic sync waits" (5.5, "Auto")
IsOver(p) == IF p \in Blind THEN p \in waited ELSE Gone(p)

Marked(r) == {p \in Pushes : <<r, p>> \in mark}

\* A run waits for the key of this remote, and another one can see it: its directory names the remote, and it has the lock of
\* the operating system on the file in it. Without locks nobody can tell.
Sign(s, r) == run[s].pc = "key" /\ At(s) = r
SomebodyWaits(s, r) == Locks /\ \E t \in Runs \ {s} : Sign(t, r)

\* A push is over that was not when this run read the markers.
Another(s) == \E p \in Marked(At(s)) : IsOver(p) /\ p \notin run[s].known

Init ==
  /\ push = [p \in Pushes |-> "none"] /\ waited = {} /\ queued = {} /\ mark = {}
  /\ ledger = [r \in Remotes |-> {}] /\ error = [r \in Remotes |-> "none"]
  /\ run = [s \in Runs |-> Off]
  /\ moves = 0 /\ stops = 0
  /\ stands = [r \in Remotes |-> {}] /\ excused = {} /\ late = {}

-----------------------------------------------------------------------------
(* What a step does to the runs and to `error`. *)

Goes(s, new) == run' = [run EXCEPT ![s] = new]
\* It keeps what it knows of the markers until it reads them again.
Keeps(s, new) == Goes(s, [new EXCEPT !.known = run[s].known, !.mine = run[s].mine])
\* It has done this remote, and goes on with the next one.
GoesOn(s) == IF Len(run[s].todo) = 1 THEN Goes(s, Over) ELSE Keeps(s, On("begins", Tail(run[s].todo)))
\* One of its five tries: "back to step 1" (step 6).
LooksAgain(s) == Keeps(s, [On("looks", run[s].todo) EXCEPT !.more = run[s].more])
\* A round of its own at this remote.
BeginsAgain(s, more) == Goes(s, [On("reads", run[s].todo) EXCEPT !.more = more])

\* The ledger of a remote moved, or that of this clone, which counts for every remote: whoever has looked before it and not pushed
\* yet has to look again.
Moved(remotes, by) ==
  [t \in Runs |-> IF t # by /\ run[t].pc \in {"makes", "checked", "key", "sends", "pushes"} /\ At(t) \in remotes
                  THEN [run[t] EXCEPT !.moved = TRUE] ELSE run[t]]

\* There is one file for a remote, so the failure that matters more stays in it: that the key said no before that a push was
\* refused, and that before what a look found. `invalid` stands for `invalid`, `replaced` and `missing`.
Rank(kind) == CASE kind = "none" -> 0 [] kind = "invalid" -> 1 [] kind = "refused" -> 2 [] kind = "unsigned" -> 3
Remembers(r, kind) ==
  /\ stands' = [stands EXCEPT ![r] = @ \cup {kind}]
  /\ error' = IF Rank(kind) < Rank(error[r]) THEN error ELSE [error EXCEPT ![r] = kind]
\* What has just worked disproves the failure of this kind.
Disproves(r, kind) ==
  /\ stands' = [stands EXCEPT ![r] = @ \ {kind}]
  /\ error' = IF Clears = "own" /\ error[r] = kind THEN [error EXCEPT ![r] = "none"] ELSE error

-----------------------------------------------------------------------------
(* The user pushes. *)

\* "`pre-push` to a remote R writes one `pushed` event for each remote whose `commits` remote is R [...], and starts one
\* detached `gitregister sync --after-push`" (5.5, "Auto"). The hook of a fresh commit has written its event before.
PushBegins(p) ==
  /\ push[p] = "none" /\ \A q \in Pushes : q < p => push[q] # "none"
  /\ push' = [push EXCEPT ![p] = "under way"]
  /\ queued' = queued \cup ({p} \cap Fresh)
  /\ mark' = mark \cup (Remotes \X {p})
  /\ Goes(p, On("git", Follow))
  /\ UNCHANGED <<waited, ledger, error, moves, stops, ghosts>>

\* The remote takes the push, or not; then its Git ends. A push may take as long as it likes.
PushMoves(p) ==
  /\ \/ push[p] = "under way" /\ push' = [push EXCEPT ![p] = "taken"]
     \/ push[p] = "under way" /\ push' = [push EXCEPT ![p] = "rejected"]
     \/ push[p] = "taken" /\ push' = [push EXCEPT ![p] = "landed"]
  /\ UNCHANGED <<waited, queued, mark, ledger, error, run, moves, stops, ghosts>>

\* "if it cannot observe the process it waits a fixed time" (5.5, "Auto").
TimePasses(p) ==
  /\ p \in Blind \ waited /\ push[p] # "none"
  /\ waited' = waited \cup {p}
  /\ late' = IF Gone(p) THEN late ELSE late \cup {p}
  /\ UNCHANGED <<push, queued, mark, ledger, error, run, moves, stops, stands, excused>>

\* The drain that the hook of a commit started (5.1), or that of another command. It may come at any time, or never.
SomebodyDrains ==
  /\ queued # {} /\ queued' = {} /\ run' = Moved(Remotes, 0)
  /\ UNCHANGED <<push, waited, mark, ledger, error, moves, stops, ghosts>>

-----------------------------------------------------------------------------
(* A run. *)

\* A `sync` "first drains" (5.5), and so does a further round. Before that it reads the markers of its remotes: what a push that is
\* over had in the queue is then linked before the look. It clears later "only that remote's markers, those that it read before its
\* look at the remote, and of those only the ones whose push had ended by then" (5.5, "Auto"). A blind one it may clear when the
\* marker is older than an hour; this model takes it that the push is over by then. A run goes on when its drain does not come to
\* its end, as when the lock stays busy (5.1). It clears no marker then.
ReadsTheMarkersAndDrains(s) ==
  /\ \/ run[s].pc = "off" /\ s \in Hands
     \/ run[s].pc = "git" /\ IsOver(s)
     \/ run[s].pc = "reads"
  /\ LET todo    == IF run[s].pc = "off" THEN Typed ELSE run[s].todo
         remotes == {todo[i] : i \in 1 .. Len(todo)}
         marked  == UNION {Marked(r) : r \in remotes}
         over    == {p \in marked : IsOver(p)}
         new     == [On("begins", todo) EXCEPT !.known = IF Way = "newer" THEN marked ELSE over, !.more = run[s].more] IN
     \/ /\ \E old \in SUBSET {p \in over \cap Blind : Gone(p)} :
             run' = [(IF queued = {} THEN run ELSE Moved(Remotes, s)) EXCEPT ![s] = [new EXCEPT !.mine = (over \ Blind) \cup old]]
        /\ queued' = {} /\ UNCHANGED <<stops, excused>>
     \/ /\ queued # {} /\ stops < Stops
        /\ stops' = stops + 1 /\ excused' = excused \cup {m \in mark : m[1] \in remotes /\ m[2] \in over}
        /\ Goes(s, new) /\ UNCHANGED queued
  /\ UNCHANGED <<push, waited, mark, ledger, error, moves, stands, late>>

\* An automatic sync "does nothing when `remotes/<remote>/error` exists with a kind other than `incomplete`"; a plain `sync`
\* "removes a remembered refusal [...] before it tries" (5.5). An automatic one may step back here already, which saves a look.
Begins(s) ==
  /\ run[s].pc = "begins"
  /\ LET r == At(s) IN
     IF IsAutomatic(s)
     THEN /\ \/ error[r] = "none" /\ Goes(s, [run[s] EXCEPT !.pc = "looks"])
             \/ (error[r] # "none" \/ (Way # "waits" /\ SomebodyWaits(s, r))) /\ GoesOn(s)
          /\ UNCHANGED <<error, stands>>
     ELSE /\ Goes(s, [run[s] EXCEPT !.pc = "looks"])
          /\ error' = [error EXCEPT ![r] = "none"] /\ stands' = [stands EXCEPT ![r] = {}]
  /\ UNCHANGED <<push, waited, queued, mark, ledger, moves, stops, excused, late>>

\* Steps 1 to 5: what the remote has, and what became shareable there. A commit that is still in the queue has no link to send.
\* With nothing to send no key is asked. A ledger there that is not valid, was replaced or is missing ends the run at this remote:
\* "the error is recorded" (step 3).
Looks(s) ==
  /\ run[s].pc = "looks"
  /\ \/ /\ LET there == {p \in Pushes : Landed(p)} \ queued IN
           Goes(s, IF there \subseteq ledger[At(s)] THEN [run[s] EXCEPT !.pc = "ends"]
                   ELSE [run[s] EXCEPT !.pc = "makes", !.seen = there])
        /\ Disproves(At(s), "invalid")
     \/ GoesOn(s) /\ Remembers(At(s), "invalid")
  /\ UNCHANGED <<push, waited, queued, mark, ledger, moves, stops, excused, late>>

\* "In the hold of `lock` in which it makes the tree, the run makes a directory of its own" (5.5, "Signing"). In that hold an
\* automatic sync first asks whether somebody waits for the key of this remote (rule 11 of D99), and then for a remembered
\* failure (rule 3). Without locks nobody is kept out between the questions and the directory.
Makes(s) ==
  /\ run[s].pc = "makes"
  /\ LET r == At(s) IN
     CASE ~Signs                                        -> Goes(s, [run[s] EXCEPT !.pc = "sends"])
       [] Signs /\ ~IsAutomatic(s)                      -> Goes(s, [run[s] EXCEPT !.pc = "key"])
       [] Signs /\ IsAutomatic(s) /\ SomebodyWaits(s, r) ->
            IF Way = "waits" THEN Goes(s, On("waits", run[s].todo)) ELSE GoesOn(s)
       [] Signs /\ IsAutomatic(s) /\ ~SomebodyWaits(s, r) ->
            IF error[r] # "none" THEN GoesOn(s)
            ELSE Goes(s, [run[s] EXCEPT !.pc = IF Locks THEN "key" ELSE "checked"])
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, moves, stops, ghosts>>

AsksTheKey(s) ==
  /\ run[s].pc = "checked"
  /\ Goes(s, [run[s] EXCEPT !.pc = "key"])
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, moves, stops, ghosts>>

\* Way = "waits" only.
HasWaited(s) ==
  /\ run[s].pc = "waits" /\ ~SomebodyWaits(s, At(s))
  /\ IF error[At(s)] = "none" THEN BeginsAgain(s, FALSE) ELSE GoesOn(s)
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, moves, stops, ghosts>>

\* The key answers when it likes. "In a hold of `lock` of its own" (5.5, "Signing") the run notes the answer: it brings the
\* commit in, or writes `unsigned`. In the same hold its directory goes, and with it the sign.
TheKeySaysYes(s) ==
  /\ run[s].pc = "key"
  /\ Goes(s, [run[s] EXCEPT !.pc = "sends"])
  /\ Disproves(At(s), "unsigned")
  /\ UNCHANGED <<push, waited, queued, mark, ledger, moves, stops, excused, late>>

TheKeySaysNo(s) ==
  /\ run[s].pc = "key"
  /\ GoesOn(s)
  /\ Remembers(At(s), "unsigned")
  /\ UNCHANGED <<push, waited, queued, mark, ledger, moves, stops, excused, late>>

\* The last look, in the ways in which it asks for markers. What else it asks is in Signing.tla.
LooksOnceMore(s) ==
  /\ run[s].pc = "sends" /\ Way \in {"newer", "last look"}
  /\ IF Another(s) THEN BeginsAgain(s, run[s].more) ELSE Goes(s, [run[s] EXCEPT !.pc = "pushes"])
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, moves, stops, ghosts>>

\* Steps 6 and 7, with the expected old value. The remote takes the push or refuses it. A remembered `refused` goes in the hold
\* in which the run takes what it pushed.
Sends(s) ==
  /\ run[s].pc = IF Way \in {"newer", "last look"} THEN "pushes" ELSE "sends"
  /\ LET r == At(s) IN
     IF run[s].moved THEN LooksAgain(s) /\ UNCHANGED <<ledger, error, stands>>
     ELSE \/ /\ ledger' = [ledger EXCEPT ![r] = @ \cup run[s].seen]
             /\ run' = [Moved({r}, s) EXCEPT ![s] = [@ EXCEPT !.pc = "ends", !.seen = {}]]
             /\ Disproves(r, "refused")
          \/ /\ GoesOn(s) /\ Remembers(r, "refused") /\ UNCHANGED ledger
  /\ UNCHANGED <<push, waited, queued, mark, moves, stops, excused, late>>

\* Nothing is left to send there. The run clears its markers and reads those of the remote once more. For a push that is over
\* and that it did not know of, it does what an automatic sync does.
Finishes(s) ==
  /\ run[s].pc = "ends"
  /\ LET r == At(s) IN
     /\ mark' = mark \ ({r} \X run[s].mine)
     /\ excused' = excused \ ({r} \X run[s].mine)
     /\ IF Another(s) /\ (Way = "rounds" \/ (Way = "once" /\ ~run[s].more))
        THEN BeginsAgain(s, s \in Hands \/ Way = "once")
        ELSE GoesOn(s)
     /\ error' = IF Clears = "any" \/ (Clears = "hand" /\ s \in Hands) THEN [error EXCEPT ![r] = "none"] ELSE error
  /\ UNCHANGED <<push, waited, queued, ledger, moves, stops, stands, late>>

-----------------------------------------------------------------------------
(* What goes wrong, and what others do. *)

\* What waited for a run that is cut short at these remotes: its own push, and those that are over and whose own run has left
\* the remote already.
Leaves(s, remotes) ==
  excused' = excused \cup {m \in mark : m[1] \in remotes /\ (m[2] = s \/ (Gone(m[2]) /\ m[1] \notin Left(m[2])))}

\* The run ends at this remote for a reason that is not remembered: the remote was not reached or is unfit, `share` has to be
\* run again, the lock stayed busy, Git or its directory was lost, or others moved the remote at each of the five tries.
EndsForNow(s) ==
  /\ run[s].pc \in {"looks", "makes", "key", "sends", "pushes"} /\ stops < Stops
  /\ stops' = stops + 1 /\ Leaves(s, {At(s)}) /\ GoesOn(s)
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, moves, stands, late>>

\* Killed at any moment, also while it still waits for the Git that pushes. A process that gives up waiting for it, and one
\* that could not be started, are the same to the others.
IsKilled(s) ==
  /\ run[s].pc \notin {"off", "over"} /\ stops < Stops
  /\ stops' = stops + 1 /\ Leaves(s, Left(s)) /\ Goes(s, Over)
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, moves, stands, late>>

SomethingMoves(r) ==
  /\ moves < Moves /\ moves' = moves + 1 /\ run' = Moved({r}, 0)
  /\ UNCHANGED <<push, waited, queued, mark, ledger, error, stops, ghosts>>

\* No program is at work. Nobody has to push or to type anything again.
Quiet ==
  /\ \A p \in Pushes : push[p] \in {"none", "landed", "rejected"}
  /\ \A s \in Runs : run[s].pc \in {"off", "over"}

Finished == Quiet /\ UNCHANGED vars

OwnStep(s) ==
  \/ ReadsTheMarkersAndDrains(s) \/ Begins(s) \/ Looks(s) \/ Makes(s) \/ AsksTheKey(s) \/ HasWaited(s)
  \/ TheKeySaysYes(s) \/ TheKeySaysNo(s) \/ LooksOnceMore(s) \/ Sends(s) \/ Finishes(s)

Next ==
  \/ \E p \in Pushes : PushBegins(p) \/ PushMoves(p) \/ TimePasses(p)
  \/ \E s \in Runs : OwnStep(s) \/ EndsForNow(s) \/ IsKilled(s)
  \/ \E r \in Remotes : SomethingMoves(r)
  \/ SomebodyDrains
  \/ Finished

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* The promises. *)

TypeOK ==
  /\ push \in [Pushes -> {"none", "under way", "taken", "landed", "rejected"}]
  /\ waited \subseteq Blind /\ late \subseteq waited /\ queued \subseteq Fresh
  /\ mark \subseteq Remotes \X Pushes /\ excused \subseteq mark
  /\ ledger \in [Remotes -> SUBSET Pushes] /\ error \in [Remotes -> {"none", "unsigned", "refused", "invalid"}]
  /\ stands \in [Remotes -> SUBSET {"unsigned", "refused", "invalid"}] /\ moves \in 0 .. Moves /\ stops \in 0 .. Stops
  /\ \A s \in Runs :
       /\ run[s].pc \in {"off", "git", "reads", "begins", "looks", "makes", "checked", "waits", "key", "sends", "pushes",
                         "ends", "over"}
       /\ run[s].pc \in {"off", "over"} <=> run[s].todo = <<>>
       /\ run[s].mine \subseteq run[s].known /\ run[s].known \subseteq Pushes /\ run[s].seen \subseteq Pushes
       /\ run[s].moved \in BOOLEAN /\ run[s].more \in BOOLEAN

\* A marker goes only when the remote has the records of its push, or did not take the push (REQ-SYNC-008; 5.5, "Auto").
ShownAsDoneIsDone ==
  \A r \in Remotes, p \in Pushes : Landed(p) /\ <<r, p>> \notin mark => p \in ledger[r]

\* Why no automatic sync will come for a push: a failure is remembered, or what it waited for was cut short.
HasAReason(r, p) == error[r] # "none" \/ <<r, p>> \in excused

\* When every program has ended, what a push made shareable is on the remote, unless there is such a reason, or nobody could see
\* that the push took longer than the fixed time (REQ-SYNC-008).
EveryPushIsFollowed ==
  Quiet => \A r \in Remotes, p \in Pushes : Landed(p) => p \in ledger[r] \/ HasAReason(r, p) \/ p \in late

\* ... and `status` shows no push as waiting without such a reason, but for a blind one, whose marker stays for an hour
\* (REQ-QUERY-009; FORMATS 8, `hasPushWaiting`).
NothingWaitsWithoutAReason == Quiet => \A m \in mark : HasAReason(m[1], m[2]) \/ m[2] \in Blind

\* That the key said no is remembered until it signs or a person tries again (REQ-SYNC-005; 5.5, "Signing").
ANoIsKept == \A r \in Remotes : "unsigned" \in stands[r] => error[r] = "unsigned"

\* No failure stays remembered that something has disproved: it would stop the automatic syncs of a remote that takes them.
NoFailureIsStale == Quiet => \A r \in Remotes : error[r] # "none" => error[r] \in stands[r]

BeginsToWait(s, r) == run[s].pc # "key" /\ run'[s].pc = "key" /\ At(s) = r

\* An automatic sync asks the key for a remote only when no other run of the clone waits for it there (rule 11 of D99).
OneAutomaticQuestion ==
  [][\A s \in Runs, r \in Remotes : IsAutomatic(s) /\ BeginsToWait(s, r) => \A t \in Runs \ {s} : ~Sign(t, r)]_vars

\* "after one failure the `error` file keeps it from trying again" (5.5, "Signing"; rule 3 of D99).
AnAutomaticSyncDoesNotAskAgain ==
  [][\A s \in Runs, r \in Remotes : IsAutomatic(s) /\ BeginsToWait(s, r) => "unsigned" \notin stands[r]]_vars

\* A sync that a person typed neither steps back nor heeds what is remembered (rules 3 and 11 of D99). It leaves a remote before it
\* has asked for what it needs only when it is cut short or its own look finds something wrong.
APersonIsNeverTurnedAway ==
  [][\A s \in Hands : run'[s] # run[s] /\ ~run[s].more /\ run[s].pc \in {"begins", "looks", "makes"}
                      /\ run'[s].pc \in {"begins", "over"}
                      => stops' # stops \/ (run[s].pc = "looks" /\ "invalid" \in stands'[At(s)])]_vars

\* What the key has signed is pushed, unless something moved: a push of the user is no reason to throw it away.
EverySignatureGoes ==
  [][\A s \in Runs : run[s].pc \in {"sends", "pushes"} /\ run'[s].pc \in {"reads", "looks"} /\ run'[s].todo = run[s].todo
                     => run[s].moved]_vars

-----------------------------------------------------------------------------
(* The promises over time. *)

Fair == /\ \A s \in Runs : WF_vars(OwnStep(s) /\ run[s].pc # "off")
        /\ \A p \in Blind : WF_vars(TimePasses(p))
Live == Spec /\ Fair

\* A run that is at work ends, however long somebody else's push takes.
EveryRunEnds == \A s \in Runs : (run[s].pc \notin {"off", "git", "over"}) ~> (run[s].pc = "over")

\* A push that landed is followed at last, or there is a reason why not.
EveryPushIsDecided ==
  \A r \in Remotes, p \in Pushes : (push[p] = "landed") ~> (p \in ledger[r] \/ HasAReason(r, p) \/ p \in late)
=============================================================================
