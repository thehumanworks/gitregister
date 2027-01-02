------------------------------ MODULE Rewrites ------------------------------
(***************************************************************************)
(* A rebase that goes on, and ends, while a drain works: what becomes of   *)
(* the pairs that Git tells of.                                            *)
(***************************************************************************)
\* WHAT IT MODELS. How drains carry out ARCHITECTURE 5.4 "Rewrites" by what 5.1 says of a `rewrite` event: which sessions a new commit gets,
\* and from which old commits. Git works in one worktree, and each of its steps is an action: a rebase begins, moves its branch or ends, or
\* a hook writes an event, or is killed before it did. A round lists the queue, reads transcripts, asks whether the worktree is busy, asks
\* what is reached, plans, and writes in the order of 5.1. `Drain.tla` beside this file does all of that but the writing in one step. Here
\* Git can go on between any two of them, and that is where packet M3-21, round 3, found its fault. With it: the 60 seconds of D55 and the
\* notes of `unreached`, a queue that is longer than a batch, drains that give way to each other or are killed, a question without an
\* answer, a commit that cannot be decided yet and one that never can, a round without room for a transcript, a pause, a command that reads.
\* Requirements: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-LINEAGE-001.
\*
\* HOW TO READ IT. `Table` says what Git does in each shape, step by step, and what it leaves. `links` is the ledger, and `d[p]` what the
\* drain `p` does and remembers. `CountsAsBusy` says whether a round leaves the worktree alone. `Leaves` is the plan of a round that does,
\* and `Handles` that of any other. A, B and C are the commits that are squashed, each of a session of its own. T, P and U are temporary
\* commits, which the rebase makes on its way, and S and V those that it leaves. X and Z are the commits of an amend before the rebase, or
\* after it.
\*
\* WHAT GIT DOES (tried with 2.56.1 and 2.34.8). For a `fixup` or `squash` it amends: `post-commit` runs, then `post-rewrite amend`. When
\* its list is done, the branch moves, and `post-rewrite rebase` runs. Git waits for that hook, and only then it removes `rebase-merge`
\* (`rebase-apply`). So when a worktree is free again, the event of the whole rebase is in the queue. A new listing shows it, and one
\* that the round made before may not. `--quit` and `--abort` remove the directory and run no hook.
\*
\* THE RULES THAT CAN BE SWITCHED OFF. These are the names in `Rules`. Without them the model is ARCHITECTURE 5.1 as it was before packet
\* M3-21, round 3. With all seven, as in every configuration, it is that section with the text that this packet brings. This is what TLC
\* finds without one of them, in one shape after the other. The number is the length of the trace, and with two workers it can differ by a
\* step or two. A drain that a hook started works. For `later-counts` it is a command that reads, and so it is for `squash-stays`, with a
\* queue that is longer than a batch. The first three are needed without any fault, and for the other four there is one.
\*   list-again     When Git has said how the commits stand, a round that has a rewrite lists the queue once more. When a rewrite is there
\*                  that the round's own listing did not have, the worktree counts as busy in this round. So it does for the own event of
\*                  a commit that a rewrite of the round names: a listing that ran while Git went on can have missed that one alone.
\*                  NoTemporaryOrigin     Squash 15, ByAgent 15, ByAnother 15, Chain 16, Stop 15, StopByAgent 15, Onto 14, Again 15, Before
\*                                        16, Fresh 15, FreshByAgent 15, FreshByOther 15, HandedOver 15
\*                  NoTemporaryIsLinked   ByAgent 15, ByAnother 15, Chain 16, Onto 14, FreshByAgent 15, FreshByOther 15, HandedOver 15
\*                  NoSessionIsLost       Stop 20, StopByAgent 20, Exec 19, Again 32, Before 18, Quit 25
\*   turn-ends      After a round that left something alone, because the worktree was busy or because an event failed, the drain of a hook
\*                  gives the lock back and begins again. Else a later round of the turn takes the event of the rebase alone, because the
\*                  amends were put aside. (In `Drain.tla` some events would wait for the end of a turn that never comes.)
\*                  NoTemporaryOrigin     Squash 33, ByAgent 33, ByAnother 33, Chain 34, Onto 32, Again 33, Before 41, Fresh 42,
\*                                        FreshByAgent 42, FreshByOther 42, HandedOver 41
\*                  NoTemporaryIsLinked   ByAgent 33, ByAnother 33, Chain 34, Onto 32, FreshByAgent 42, FreshByOther 42, HandedOver 41
\*   later-counts   For a command that reads, the worktree counts as busy while the queue has a rewrite of it, or such an own event, that
\*                  came after the first look of that command. The command leaves it alone, and so it would have a part of the rebase only.
\*                  NoTemporaryOrigin     ByAgent 28, ByAnother 29, Chain 29, Onto 28, FreshByAgent 29, FreshByOther 29, HandedOver 16
\*                  NoTemporaryIsLinked   ByAgent 16, ByAnother 16, Chain 17, Onto 15, FreshByAgent 16, FreshByOther 16, HandedOver 16
\*                  NoSessionIsLost       Stop 21, StopByAgent 21, Exec 20, Again 26, Before 19, Quit 19
\*   unsure-stays   A worktree of which nobody could say whether it is busy counts as busy for the rest of the drain, because what failed
\*                  is not tried again in it. Else a later round takes the event of the rebase alone here, too.
\*                  NoTemporaryOrigin     Squash 34, ByAgent 34, ByAnother 34, Chain 35, Onto 33
\*                  NoTemporaryIsLinked   ByAgent 34, ByAnother 34, Chain 35, Onto 33
\*   own-event      A pair whose new commit is gone stays also as long as that commit's own event stays in the queue, because it failed,
\*                  waits for a transcript or had no room. Before, it stayed only for a note. This is no matter of a rebase that ends in a
\*                  round.
\*                  NoSessionIsLost       Quit 26
\*                  EachIsAnOrigin        Quit 41
\*   squash-stays   A pair that stays only because it leads to the same commit as one that is held stays for the whole drain like that
\*                  one. Before, a later round took it again without the other, and then nothing says any more which commits are
\*                  temporary. (The drain of a hook does not need it with `turn-ends` and `copied-at-once`: after a round that holds
\*                  something its next one belongs to a new turn, and has all the pairs again.)
\*                  NoTemporaryOrigin     Squash 43, Again 43, Before 43, Fresh 50
\*   copied-at-once What is known is copied at once, whatever keeps the old commit from being decided, and the pair stays as long as that
\*                  commit's own event. Before, a pair whose old commit failed, had no room or was kept by a pause was not copied yet.
\*                  The new commit then seems to lack the session that this pair brings, and a temporary commit that has it gets a link
\*                  of its own. With that it is no temporary one any more by 5.4, and becomes an origin.
\*                  NoTemporaryOrigin     Chain 28, FreshByAgent 28, FreshByOther 25, HandedOver 15
\*                  NoTemporaryIsLinked   Chain 16, FreshByAgent 15, FreshByOther 15, HandedOver 15
\*                  SessionsComeAtOnce    StopByAgent 15, FreshByAgent 15, FreshByOther 15
\*   Without any    (as the program was; no fault)
\*                  NoTemporaryOrigin     Squash 15, ByAgent 15, ByAnother 15, Chain 16, Stop 15, StopByAgent 15, Onto 14, Again 15, Before
\*                                        16, Fresh 15, FreshByAgent 15, FreshByOther 15, HandedOver 15
\*                  NoTemporaryIsLinked   ByAgent 15, ByAnother 15, Chain 16, Onto 14, FreshByAgent 15, FreshByOther 15, HandedOver 15
\*                  NoSessionIsLost       Stop 20, StopByAgent 20, Exec 19, Again 28, Before 18, Quit 24
\* Other rules that were tried, the first two in an earlier version of this file, with eleven shapes. A worktree that was busy in one round
\* counts as busy for the rest of the turn: that keeps the same promises, and its events then wait until the turn is over. Or each later
\* round takes again what an earlier one left, together with what came: every promise holds with that, too, and there is more to change.
\* Or, in the place of `copied-at-once`, the own event of a temporary commit is decided last, after all that says what the new commit will
\* have. Then it is never an origin when a real one is known in the end, but the new commit lacks a session for up to a day meanwhile:
\* SessionsComeAtOnce fails (`a step is decided last`, below).
\*
\* EVERY WAIT ENDS, also when what it waits for never comes: `EveryWaitEnds`, with a hook that is killed before it writes its event, a
\* commit that can never be decided, a drain that is killed. What waits, and until when:
\*   - A pair, for the own event of its new commit (`own-event`): only while that event is in the queue. When `post-commit` was killed there
\*     is none, and the pair goes when it is a minute old.
\*   - A commit, for a transcript: a day. For room: until it is the first that no round has judged (`Drain.tla`), here one round. For the
\*     end of a pause: until a person ends it, here one turn. One that fails: three drains, and then it is set aside. Whatever is held
\*     because of it ends with it: its pair, those that lead on from it, the others of the squash (`squash-stays`), and a pair that
\*     leads to it (`own-event`). For an event that is not there nobody waits.
\*   - A worktree that counts as busy: one round, because the next one belongs to another turn and has all its events again (`turn-ends`).
\*     For a command that reads it is the rounds of this command, and when nobody could say, those of this drain. Here Git comes to an end,
\*     and so does every drain. While commits keep coming in another worktree a drain goes on, and `Drain.tla` shows that its turns end all
\*     the same (scenarios `RebaseOver`, `RoomOver`, `BrokenOver`).
\*   - For the event of a rebase nobody waits. When `post-rewrite` was killed, the amends are all that Git said, and T is a commit like any
\*     other then. So no promise names a temporary commit there (`Temps`).
\*
\* THREE LIMITS THAT ARE ACCEPTED.
\*   1. An old pair without a note (5.1, "Known limits of the 60 seconds"): `IsKnownLimit`. Without that condition NoSessionIsLost fails
\*      (Quit 25). A drain comes to a pair a minute late, in the moment between the two hooks of an amend. 5.1 says that this takes a
\*      drain that did not run or was killed. A round that lasts longer than a minute does it as well, as in that trace. And a commit "has
\*      no event of its own any more" also for a command whose first look missed it (with `Torn`).
\*   2. A rebase that has no room in one round (D56, point 6). When a batch ends between its commits and its rewrites (`Cuts` is "between"),
\*      a temporary commit can be decided for itself and become an origin (NoTemporaryOrigin: ByAgent 23, Onto 22; NoTemporaryIsLinked:
\*      ByAgent 15, Onto 14). When it ends between its rewrites ("anywhere"), a session can be lost for good (NoSessionIsLost: Stop 20,
\*      StopByAgent 20, Exec 19). It takes a rebase that begins some 10,000 events or pairs into the queue. So the configurations with full
\*      batches have "between". The one with all shapes does not promise NoTemporaryOrigin and NoTemporaryIsLinked. The other one does, for
\*      shapes in which no temporary commit has a session of its own. With one rule more no session was lost by "anywhere" either, in that
\*      earlier version: a rewrite waits while another one that leads to its old commit had no room, and keeps a place beside the batch
\*      meanwhile.
\*   3. A temporary commit that is decided while nobody can say yet that the new one has the session itself, or that the only real commit
\*      does that brings it (one of the "Known limits" of 5.4). It gets a link and is an origin, so that the new commit has the session at
\*      once. The two promises about temporary commits say "by then" for it. In the end the same session can come from a real one as well.
\*      Said of the end of every run, NoTemporaryOrigin fails with one fault (ByAnother 16, Chain 17).
\*
\* LEFT OUT, AND WHY THAT IS SAFE.
\*   - Why a commit cannot be decided, who gets the room for bytes, a drain that stalls: `Drain.tla`. Here one commit fails, as when Git
\*     has no answer for it, or waits for a transcript, and then the later ones of the same session wait as well. While it waits nothing is
\*     known of it. (The program links it at once when its marker names the session, and then less can go wrong.) Or one round has no room
\*     for the transcript that it needs, or a pause holds that back for one turn, and so for all commits of that session (`Delays`).
\*   - A second worktree. All events of one rebase are of one worktree, and of another one a round needs nothing but room. `Cuts` takes
\*     the room in the batch away. A commit of another one that has no room for its transcripts gives a turn one more round, and here a turn
\*     has one whenever something new came. (That a busy worktree keeps no other out of a batch: `Drain.tla`, scenario `RebaseFull`.) Only
\*     a chain can lead from one worktree to another: an amend here, and later a rebase of the same branch there. What leads to a pair that
\*     stays, stays in any worktree. A pair that is older than a minute, and whose next one came in another worktree after the listing, can
\*     go: the first limit.
\*   - What `repair` puts back. A commit that was set aside comes back without its pairs, which went meanwhile: nothing is promised for it.
\*   - A rebase that nobody ends. Its worktree is busy for as long, and its events wait (5.1).
\*   - The wait of the drain that `post-rewrite` starts (5.1). After its 10 seconds it can find the worktree busy, as every drain here can.
\*   - The words of the reflog: `temps` says which commits the rebase made as a step. 5.4 names the cases in which the reflog says less.
\*   - `git am` and cherry-pick sequences: their directories go like that of a rebase, but at the end no hook tells of pairs.
\*   - A power cut (D39), file systems without locks (`Announce.tla`).
\*
\* SMALL NUMBERS, AND WHY THEY STILL SHOW THE FAULTS. A rebase squashes two or three commits and has one temporary commit, or two in a row
\* (`Chain`); `Twice` is a rebase of what another one left. A fault needs an amend that a round takes without the event of its rebase, or
\* the other way round, and more commits give more of the same. Every order of the steps of Git and of the drains is looked at. Two drains
\* at once: the lock lets one work. One fault: a hook or a drain that is killed between any two steps, a question without an answer, a
\* commit that fails or waits, once or for good, or has no room in one round, or is kept by a pause. A queue that is longer than a batch is
\* one of which a round takes any first part (in the product 10,000 events, 10,000 pairs). Minutes pass at any moment, except between two
\* hook calls of one amend or at the end of one rebase, and in a listing.
\*
\* CHANGES THAT BITE. Each was made in a copy of this file (never here), and TLC found the counterexample; the number is its length.
\*   The second listing comes before the question whether the worktree
\*   is busy                                                             Onto NoTemporaryOrigin 15; Before NoSessionIsLost 19
\*   It comes after that question and before the one what is reached     Before NoSessionIsLost 19
\*   Only the event of a rebase counts in it, and no amend (the second
\*   with `Torn`)                                                        Before NoSessionIsLost 18; ByAnother NoTemporaryOrigin 16
\*   Only rewrites count in it, and not the own event of a commit that
\*   one of the round names (`Torn`)                                     ByAnother NoTemporaryIsLinked 16, NoTemporaryOrigin 16
\*   Of these only the event of a new commit counts, and not that of an
\*   old one (`Torn`)                                                    Amended NoSessionIsLost 15
\*   For a reader only later rewrites count, and no such event (`Torn`)  ByAnother NoTemporaryIsLinked 17
\*   It is compared with what the round takes, and not with its first
\*   listing (a reader, `Cuts`)                                          Quit QuietQueueIsDecided 26
\*   It is made only for a rewrite that the round takes itself           Quit NoSessionIsLost 33
\*   A round that leaves the worktree alone lets go, by age, of what
\*   was handled before                                                  Quit NoSessionIsLost 32
\*   A question without an answer makes the worktree busy for the turn,
\*   and not for the drain (`unsure-stays`)                              Onto NoTemporaryOrigin 33
\*   For a reader a later rewrite counts only in a round that has
\*   rewrites                                                            Onto NoTemporaryIsLinked 15
\*   For a reader only the later event of a rebase counts                Quit NoSessionIsLost 19; Onto NoTemporaryOrigin 27
\*   Git removes the directory before it runs `post-rewrite rebase`      Onto NoTemporaryOrigin 13; Exec NoSessionIsLost 19
\*   What a turn left has no place beside the next batch (`Cuts`)        Abort ADrainIsBounded 27
\*   Events are deleted before the ledger is written                     Amended NoSessionIsLost 11
\*   The events of a round are deleted in the other order                Onto NoTemporaryOrigin 24
\*   A round goes on as if the ledger had been written                   Amended NoSessionIsLost 13
\*   A commit that nothing reaches is dropped at once                    Amended NoSessionIsLost 14
\*   It is never dropped                                                 Abort QuietQueueIsDecided 26
\*   A pair whose new commit is gone is done at once                     Quit NoSessionIsLost 16
\*   It does not stay for a note of that commit                          Quit NoSessionIsLost 17
\*   It stays whatever its age                                           Abort QuietQueueIsDecided 27
\*   What leads to a pair that stays does not stay with it               Again NoSessionIsLost 21, EachIsAnOrigin 36
\*   A pair is copied, and goes, although the event of its old commit
\*   failed                                                              Amended NoSessionIsLost 15
\*   It goes although its old commit waits for a transcript              Amended NoSessionIsLost 15
\*   It goes although its old commit had no room in the round            Amended NoSessionIsLost 15
\*   It stays, and the others that lead to the same commit go            Onto NoTemporaryIsLinked 24; Exec NoTemporaryOrigin 22
\*   A pair is copied at once when its old commit failed, and not when
\*   it had no room                                                      FreshByOther NoTemporaryIsLinked 15;
\*                                                                       HandedOver NoTemporaryOrigin 15
\*   The other way round                                                 FreshByAgent NoTemporaryIsLinked 15;
\*                                                                       HandedOver NoTemporaryOrigin 15
\*   The own event of a temporary commit waits for that of the commit
\*   that it leads to (a step is decided last)                           ByAnother SessionsComeAtOnce 15
\*   What only a temporary commit has of its own is not recorded         StopByAgent SessionsComeAtOnce 15, NoSessionIsLost 18
\*   No commit counts as temporary                                       Onto NoTemporaryIsLinked 14, NoTemporaryOrigin 14
\*   A temporary commit is an origin also when a real one is known       Exec NoTemporaryOrigin 14
\*   Only a commit that a pair names directly is an origin               Exec EachIsAnOrigin 22
\*   A chain is not followed inside a batch                              Quit NoSessionIsLost 18
\*   A drain goes on while it has left something of a busy worktree      Abort ADrainIsBounded 27
\*   A drain works without the lock                                      Before OneWriter 6
\*   An event that is gone is still known to be old                      Before TypeOK 10
\* Ways out that are taken away. Then something waits for good, for what never comes: `EveryWaitEnds`, with one fault.
\*   A pair whose new commit is gone waits until that commit's own
\*   event has come, and not only while it is there                      Quit EveryWaitEnds 60
\*   An event that fails is never set aside                              Squash EveryWaitEnds 39
\*   A commit waits for its transcript without an end                    Squash EveryWaitEnds 33
\*   The pairs of a squash stay while there is another one of them, and
\*   not only while one is held                                          Squash EveryWaitEnds 31
\*   A commit that a step of a rebase made stays until the pair of its
\*   amend has come                                                      Squash EveryWaitEnds 41
\*   The amend of such a step waits for the event of the whole rebase    Squash EveryWaitEnds 31
\*   A worktree of which nobody could say whether it is busy counts as
\*   busy in the next drains, too                                        Squash EveryWaitEnds 38
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS
  Shapes,   \* what Git does: names of `Table`
  Rules,    \* the rules of the header that are switched on
  Who,      \* who drains, perhaps at once: "hook" and "other", drains that hooks started, and "reader", a command that reads
  Faults,   \* how often at most a hook or a drain is killed, a drain gets no answer, or something keeps a commit from being decided
  Cuts,     \* where a round can run out of room: "nowhere", "between" (never inside one rebase), "anywhere"
  Torn      \* TRUE: a listing can miss what came while it ran

None == "-"
Own == "own"

(***************************************************************************)
(* What Git does                                                           *)
(***************************************************************************)
Commit(c) == [kind |-> "commit", commit |-> c, pairs |-> {}]
Amend(old, new) == [kind |-> "amend", commit |-> None, pairs |-> {<<old, new>>}]
Rebase(pairs) == [kind |-> "rebase", commit |-> None, pairs |-> pairs]
\* One step of Git: a rebase begins, moves its branch or ends, or a hook writes the event of this name. `here`: which of the commits that
\* matter here `HEAD` or a ref reaches from then on.
Step(does, here) == [does |-> does, here |-> here]

Olds == {"A", "B", "C"}
Plain ==
  [ has |-> {<<"A", "a">>, <<"B", "b">>, <<"C", "c">>},   \* the links that the ledger has at first
    own |-> {},         \* what a commit's own event brings it: here the session that its marker names
    queue |-> {},       \* the events that are there at first, older than a minute
    temps |-> {"T"} ]   \* the commits that a step of the rebase made and that only ever were on the way, as the reflog of `HEAD` says

\* `pick A`, `fixup B`, `fixup C`. T is A with B, and S is T with C.
OfSquash == [ cT |-> Commit("T"), a1 |-> Amend("A", "T"), cS |-> Commit("S"), a2 |-> Amend("T", "S"), r1 |-> Rebase(Olds \X {"S"}) ]
Squash ==
  [ events |-> OfSquash, names |-> <<"cT", "a1", "cS", "a2", "r1">>,
    git |-> << Step("begins", Olds), Step("cT", Olds \cup {"T"}), Step("a1", Olds \cup {"T"}), Step("cS", Olds \cup {"S"}),
               Step("a2", Olds \cup {"S"}), Step("moves", {"S"}), Step("r1", {"S"}), Step("ends", {"S"}) >> ] @@ Plain
\* The same with a stop after `fixup B`. Git names T as what A and B became.
Stop == [ events |-> [ r1 |-> Rebase({<<"A", "T">>, <<"B", "T">>, <<"C", "S">>}) ] @@ OfSquash ] @@ Squash
\* The same when agents made A and B a moment ago, and no drain has decided them yet. After the rebase a person goes on with D.
Fresh ==
  [ has |-> {<<"C", "c">>}, own |-> {<<"A", "a">>, <<"B", "b">>}, queue |-> {"cA", "cB"},
    events |-> [ cA |-> Commit("A"), cB |-> Commit("B"), cD |-> Commit("D") ] @@ OfSquash,
    names |-> <<"cA", "cB">> \o Squash.names \o <<"cD">>, git |-> Append(Squash.git, Step("cD", {"S", "D"})) ] @@ Squash
\* `pick A`, `fixup B` onto another base. P is A there, and S is P with B.
OfOnto == [ cP |-> Commit("P"), cS |-> Commit("S"), a1 |-> Amend("P", "S"), r1 |-> Rebase({"A", "B"} \X {"S"}) ]
Onto ==
  [ has |-> {<<"A", "a">>, <<"B", "b">>}, temps |-> {"P"}, events |-> OfOnto, names |-> <<"cP", "cS", "a1", "r1">>,
    git |-> << Step("begins", {"A", "B"}), Step("cP", {"A", "B", "P"}), Step("cS", {"A", "B", "S"}), Step("a1", {"A", "B", "S"}),
               Step("moves", {"S"}), Step("r1", {"S"}), Step("ends", {"S"}) >> ] @@ Plain
\* `pick A`, `fixup B`, `fixup C` onto another base, by an agent that made none of them. P is A there, T is P with B, and S is T with C.
OfChain == [ cP |-> Commit("P"), cT |-> Commit("T"), a1 |-> Amend("P", "T"), cS |-> Commit("S"), a2 |-> Amend("T", "S"),
             r1 |-> Rebase(Olds \X {"S"}) ]
Chain ==
  [ own |-> {<<"P", "x">>, <<"T", "x">>, <<"S", "x">>}, temps |-> {"P", "T"}, events |-> OfChain,
    names |-> <<"cP", "cT", "a1", "cS", "a2", "r1">>,
    git |-> << Step("begins", Olds), Step("cP", Olds \cup {"P"}), Step("cT", Olds \cup {"T"}), Step("a1", Olds \cup {"T"}),
               Step("cS", Olds \cup {"S"}), Step("a2", Olds \cup {"S"}), Step("moves", {"S"}), Step("r1", {"S"}), Step("ends", {"S"}) >> ]
  @@ Plain

Table ==
  [ Squash |-> Squash,
    ByAgent |->      \* an agent runs the rebase, so its marker is in the event of each commit that Git makes
      [ own |-> {<<"T", "a">>, <<"S", "a">>} ] @@ Squash,
    ByAnother |->    \* the same by an agent that made none of the three
      [ own |-> {<<"T", "x">>, <<"S", "x">>} ] @@ Squash,
    Chain |-> Chain,
    Stop |-> Stop,
    StopByAgent |->  \* an agent came as far as the stop, and a person went on: only the event of T brings that session
      [ own |-> {<<"T", "x">>} ] @@ Stop,
    Onto |->         \* by an agent
      [ own |-> {<<"P", "a">>, <<"S", "a">>} ] @@ Onto,
    Exec |->         \* `pick A`, `exec true`, `fixup B` onto another base, or `--exec` with an amend: Git says that A became P
      [ events |-> [ r1 |-> Rebase({<<"A", "P">>, <<"B", "S">>}) ] @@ OfOnto ] @@ Onto,
    Again |->        \* a person amends the squash when the rebase has ended
      [ events |-> [ cZ |-> Commit("Z"), a3 |-> Amend("S", "Z") ] @@ OfSquash, names |-> Squash.names \o <<"cZ", "a3">>,
        git |-> Squash.git \o << Step("cZ", {"Z"}), Step("a3", {"Z"}) >> ] @@ Squash,
    Before |->       \* A took the place of X before the rebase, and no drain has handled that pair yet
      [ has |-> {<<"X", "x">>, <<"B", "b">>, <<"C", "c">>}, queue |-> {"a0"},
        events |-> [ a0 |-> Amend("X", "A") ] @@ OfSquash, names |-> <<"a0">> \o Squash.names ] @@ Squash,
    Fresh |-> Fresh,
    FreshByAgent |-> \* and the agent that made A runs the rebase
      [ own |-> {<<"A", "a">>, <<"B", "b">>, <<"T", "a">>, <<"S", "a">>} ] @@ Fresh,
    FreshByOther |-> \* or the one that made B
      [ own |-> {<<"A", "a">>, <<"B", "b">>, <<"T", "b">>, <<"S", "b">>} ] @@ Fresh,
    HandedOver |->   \* no drain has decided C yet. The agent that made B runs it as far as a conflict in `fixup C`, and a person goes on
      [ has |-> {<<"A", "a">>, <<"B", "b">>}, own |-> {<<"C", "c">>, <<"T", "b">>}, queue |-> {"cC"},
        events |-> [ cC |-> Commit("C") ] @@ OfSquash, names |-> <<"cC">> \o Squash.names ] @@ Squash,
    Amended |->      \* no rebase: an agent commits A on X, and a person amends it to Z
      [ has |-> {}, own |-> {<<"X", "x">>, <<"A", "a">>}, queue |-> {"cX"}, temps |-> {}, names |-> <<"cX", "cA", "cZ", "a1">>,
        events |-> [ cX |-> Commit("X"), cA |-> Commit("A"), cZ |-> Commit("Z"), a1 |-> Amend("A", "Z") ],
        git |-> << Step("cA", {"X", "A"}), Step("cZ", {"X", "Z"}), Step("a1", {"X", "Z"}) >> ],
    Quit |->         \* `rebase --quit` after `fixup B`, and a person goes on from T and amends it
      [ temps |-> {}, names |-> <<"cT", "a1", "cZ", "a2">>,
        events |-> [ cT |-> Commit("T"), a1 |-> Amend("A", "T"), cZ |-> Commit("Z"), a2 |-> Amend("T", "Z") ],
        git |-> << Step("begins", Olds), Step("cT", Olds \cup {"T"}), Step("a1", Olds \cup {"T"}), Step("ends", Olds \cup {"T"}),
                   Step("cZ", Olds \cup {"Z"}), Step("a2", Olds \cup {"Z"}) >> ] @@ Plain,
    Abort |->        \* `rebase --abort` there: nothing reaches T any more
      [ events |-> [ cT |-> Commit("T"), a1 |-> Amend("A", "T") ], names |-> <<"cT", "a1">>,
        git |-> << Step("begins", Olds), Step("cT", Olds \cup {"T"}), Step("a1", Olds \cup {"T"}), Step("ends", Olds) >> ] @@ Plain,
    Twice |->        \* a second rebase, which squashes D and E into the squash: `pick S`, `fixup D`, `fixup E`
      [ temps |-> {"T", "U"},
        events |-> [ cU |-> Commit("U"), a3 |-> Amend("S", "U"), cV |-> Commit("V"), a4 |-> Amend("U", "V"),
                     r2 |-> Rebase({"S", "D", "E"} \X {"V"}) ] @@ OfSquash,
        names |-> Squash.names \o <<"cU", "a3", "cV", "a4", "r2">>,
        git |-> Squash.git \o << Step("begins", {"S"}), Step("cU", {"S", "U"}), Step("a3", {"S", "U"}), Step("cV", {"S", "V"}),
                                 Step("a4", {"S", "V"}), Step("moves", {"V"}), Step("r2", {"V"}), Step("ends", {"V"}) >> ] @@ Squash ]

\* A name that is written wrong in a configuration is an error, and not a run that looks at less.
ASSUME Shapes # {} /\ Shapes \subseteq DOMAIN Table
ASSUME Rules \subseteq {"list-again", "turn-ends", "unsure-stays", "later-counts", "own-event", "squash-stays", "copied-at-once"}
ASSUME Who # {} /\ Who \subseteq {"hook", "other", "reader"} /\ Cuts \in {"nowhere", "between", "anywhere"}
ASSUME Faults \in Nat /\ Torn \in BOOLEAN

VARIABLES
  shape,   \* the shape of this run
  step,    \* how many steps Git has done
  queue,   \* the names of the events in `events/`
  aged,    \* those that are older than a minute
  links,   \* the links in the ledger: the commit, the session, and the commit from which the link was copied, or `Own`
  noted,   \* `unreached` in `state/tried`: the commits that nothing reached when a drain looked, by the names of their events
  stale,   \* those of the notes that are older than a minute
  lost,    \* the events that no drain gets: a hook was killed before it wrote one, or one was set aside when it had failed three times
  bad,     \* the commit that cannot be decided yet, if there is one: its event, why, and in how many drains it failed
  lock,    \* who has it, or "free"
  d,       \* what each drain does and remembers
  faults,  \* how many more there can be
  calm     \* TRUE: since the last minute passed, a drain has begun after Git was done and has come to its end

vars == <<shape, step, queue, aged, links, noted, stale, lost, bad, lock, d, faults, calm>>

It == Table[shape]
Names == DOMAIN It.events
IsCommit(e) == It.events[e].kind = "commit"
Of(e) == It.events[e].commit
Rewrites(E) == {e \in E : ~IsCommit(e)}
Linked == {<<l[1], l[2]>> : l \in links}
Commits(E) == {e \in E : IsCommit(e)}
IsReader(p) == p = "reader"

Here == It.git[IF step = 0 THEN 1 ELSE step].here
IsDone == step = Len(It.git)
NextOfGit == IF IsDone THEN None ELSE It.git[step + 1].does
\* The directory of the rebase is there.
IsBusy == \E i \in 1..step : It.git[i].does = "begins" /\ \A j \in i..step : It.git[j].does # "ends"

(***************************************************************************)
(* What the pairs say (5.4)                                                *)
(***************************************************************************)
PairsOf(R) == UNION {It.events[e].pairs : e \in R}
OldsOf(R) == {p[1] : p \in PairsOf(R)}
NewsOf(R) == {p[2] : p \in PairsOf(R)}
Amends(R) == {e \in R : It.events[e].kind = "amend"}
Rebases(R) == {e \in R : It.events[e].kind = "rebase"}

\* "A temporary commit is one that nothing reaches, that no `rebase` pair of the batch names as old, from which an `amend` pair of the batch
\* leads to a commit that a `rebase` pair of the batch leads to, or to another temporary commit, and that Git's own rebase made as a step"
\* (`made`: the commits of which the reflog says so). "of the batch": of the rewrites that the drain has listed so far.
RECURSIVE OnTheWay(_, _, _, _)
OnTheWay(found, R, here, made) ==
  LET more == {p[1] : p \in {p \in PairsOf(Amends(R)) :
                 /\ p[2] \in NewsOf(Rebases(R)) \cup found
                 /\ p[1] \in made \ (OldsOf(Rebases(R)) \cup here)}} \ found
  IN IF more = {} THEN found ELSE OnTheWay(found \cup more, R, here, made)

\* "A chain inside one batch (A became B, B became C) is followed to its end": the sessions of commits, when they go along these pairs.
RECURSIVE Spread(_, _)
Spread(has, pairs) ==
  LET more == UNION {{<<p[2], h[2]>> : p \in {p \in pairs : p[1] = h[1]}} : h \in has} \ has
  IN IF more = {} THEN has ELSE Spread(has \cup more, pairs)

\* These rewrites, with those of `R` that lead on from them, and also with those that lead to the same commit when `isSquash`.
RECURSIVE WithLater(_, _, _)
WithLater(E, R, isSquash) ==
  LET more == {e \in R \ E : OldsOf({e}) \cap NewsOf(E) # {} \/ (isSquash /\ NewsOf({e}) \cap NewsOf(E) # {})}
  IN IF more = {} THEN E ELSE WithLater(E \cup more, R, isSquash)
\* The same with those that lead to them.
RECURSIVE WithEarlier(_, _)
WithEarlier(E, R) ==
  LET more == {e \in R \ E : NewsOf({e}) \cap OldsOf(E) # {}}
  IN IF more = {} THEN E ELSE WithEarlier(E \cup more, R)

\* From which commits session `s` comes to `new`. "a commit that nobody ever saw is no origin when a real one is known", and "a real old
\* commit whose pairs lead to the new commit through a temporary one is an origin like any other". `unseen`: the commits that the pairs
\* alone would call temporary. One that something reaches, or that has a link of its own, comes before the others all the same.
RECURSIVE Through(_, _, _, _, _)
Through(open, new, s, bringers, unseen) ==
  LET more == {p[1] : p \in {p \in bringers : p[2] \in open /\ p[1] # new /\ p[1] \in unseen}} \ open
  IN IF more = {} THEN open ELSE Through(open \cup more, new, s, bringers, unseen)
Origins(new, s, pairs, linked, recorded, here, unseen) ==
  LET known(c) == IF c \in here \/ <<c, s>> \in recorded THEN 2 ELSE IF c \in unseen THEN 0 ELSE 1
      bringers  == {p \in pairs : <<p[1], s>> \in linked}
      before(c) == {p[1] : p \in {p \in bringers : p[2] = c /\ p[1] # new}}
      dark      == {c \in unseen : known(c) = 0}
      through   == Through(before(new) \cap dark, new, s, bringers, dark)
      all       == before(new) \cup {o \in UNION {before(c) : c \in through} : known(o) # 0}
      most      == IF \E o \in all : known(o) = 2 THEN 2 ELSE IF \E o \in all : known(o) = 1 THEN 1 ELSE 0
  IN {o \in all : known(o) = most}

\* "A session that only the waiting event of such a commit would bring to the new commit ... is linked there as if the commit were real":
\* the sessions in `found` that have to be recorded, so that nobody in `open` lacks one.
RECURSIVE Needed(_, _, _, _, _)
Needed(open, seen, pairs, with, found) ==
  LET hits == open \cap found
      more == UNION {{<<p[1], o[2]>> : p \in {p \in pairs : p[2] = o[1] /\ <<p[1], o[2]>> \in with}} : o \in open \ hits} \ seen
  IN IF more = {} THEN hits ELSE hits \cup Needed(more, seen \cup more, pairs, with, found)

(***************************************************************************)
(* The state of a drain                                                    *)
(***************************************************************************)
\* What it remembers from round to round.
NoMemory ==
  [ given |-> {},     \* the events of its rounds, so that it knows what is new
    unsure |-> FALSE, \* nobody could say whether the worktree is busy, or what is reached
    failed |-> {},    \* what it left because it got no answer: it "does not try again in a later turn what failed in an earlier one"
    held |-> {},      \* those that it left because the worktree was busy, and what is held with one of these or those
    waits |-> {},     \* the rewrites that were handled and stay with a commit or with another rewrite: each round takes them again
    slow |-> {},      \* the commits that waited for a transcript, or for the end of a pause, in one of its rounds
    placed |-> {},    \* what the turn before this one left
    known |-> {},     \* the rewrites that it has listed
    had |-> {},       \* those of them that a round took
    passed |-> {},    \* the sessions that came to commits which are not there
    passing |-> {} ]  \* the rewrites that brought them: no other round of the turn takes them, and each looks whether they can go
\* What a round writes and deletes. `brings` says nothing to the drain. It is there for the promise SessionsComeAtOnce.
NoPlan == [ links |-> {}, goes |-> <<>>, noted |-> {}, more |-> FALSE, brings |-> {} ]
NoDrain ==
  [ pc |-> "none", isAfter |-> FALSE, rounds |-> 0, first |-> {}, base |-> {}, list |-> {}, old |-> {}, over |-> {},
    hasFailed |-> FALSE, isFree |-> FALSE, here |-> {}, memory |-> NoMemory, plan |-> NoPlan ]

\* `Past`: there was one, and it is over.
NotBad == [event |-> None, kind |-> None, tries |-> 0]
Past == [NotBad EXCEPT !.kind = "past"]

Init ==
  /\ shape \in Shapes /\ step = 0 /\ queue = It.queue /\ aged = It.queue
  /\ links = {<<h[1], h[2], Own>> : h \in It.has}
  /\ noted = {} /\ stale = {} /\ lost = {} /\ bad = NotBad
  /\ lock = "free" /\ d = [p \in Who |-> NoDrain] /\ faults = Faults /\ calm = FALSE

(***************************************************************************)
(* Git, and time                                                           *)
(***************************************************************************)
GitGoes ==
  /\ ~IsDone
  /\ step' = step + 1
  /\ \/ queue' = queue \cup ({NextOfGit} \cap Names) /\ UNCHANGED <<lost, faults>>
     \/ \* The hook is killed before it has written its event, or it cannot write one. Nobody tells of this commit or of this pair again.
        faults > 0 /\ faults' = faults - 1 /\ NextOfGit \in Names /\ lost' = lost \cup {NextOfGit} /\ UNCHANGED queue
  /\ UNCHANGED <<shape, aged, links, noted, stale, bad, lock, d, calm>>

\* A minute is over for all that is there. "60 seconds is far more than two hook calls need" (D55), so none passes between `post-commit`
\* and `post-rewrite` of one amend, nor between the moment in which a rebase moves its branch and its `post-rewrite`. A listing takes less.
MinutePasses ==
  /\ NextOfGit \notin Rewrites(Names)
  /\ \A p \in Who : d[p].pc \notin {"first", "lists", "looks"}
  /\ aged # queue \/ stale # noted
  /\ aged' = queue /\ stale' = noted /\ calm' = FALSE
  /\ d' = [p \in Who |-> [d[p] EXCEPT !.isAfter = FALSE]]
  /\ UNCHANGED <<shape, step, queue, links, noted, lost, bad, lock, faults>>
\* A commit waits for a transcript "for one day at most". Then it is decided, and "in that decision nobody is waited for".
DayEnds ==
  /\ bad.kind = "waits" /\ bad' = [bad EXCEPT !.kind = "over"]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, lock, d, faults, calm>>

(***************************************************************************)
(* A round, up to its plan                                                 *)
(***************************************************************************)
\* What a listing can have that began when `base` was there.
Listings(base) == {(base \cap queue) \cup came : came \in IF Torn THEN SUBSET (queue \ base) ELSE {queue \ base}}

\* A hook has started a drain, or somebody a command that reads. That one "does what the queue had at its first look".
Begins(p) ==
  /\ d[p].pc = "none" /\ queue # {}
  /\ d' = [d EXCEPT ![p] =
       [NoDrain EXCEPT !.pc = IF IsReader(p) THEN "first" ELSE "wait", !.isAfter = IsDone, !.base = IF IsReader(p) THEN queue ELSE {}]]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, lock, faults, calm>>
LooksFirst(p) ==
  /\ d[p].pc = "first"
  /\ \E list \in Listings(d[p].base) : d' = [d EXCEPT ![p].pc = "wait", ![p].first = list, ![p].base = {}]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, lock, faults, calm>>

\* "Take `lock`".
TakesLock(p) ==
  /\ d[p].pc = "wait" /\ lock = "free"
  /\ lock' = p
  /\ d' = [d EXCEPT ![p].pc = "lists", ![p].base = queue]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, faults, calm>>

\* It lists the queue, and reads the clock once for the whole round.
WithList(drain, list) == [drain EXCEPT !.pc = "asks", !.list = list, !.base = {}, !.old = aged, !.over = stale, !.plan = NoPlan]
Lists(p) ==
  /\ d[p].pc = "lists"
  /\ \E list \in Listings(d[p].base) : d' = [d EXCEPT ![p] = WithList(@, list)]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, lock, faults, calm>>

\* "Events of a worktree that is in the middle of a rebase ... wait until it ends." The drain reads the transcripts before it asks, so
\* seconds can lie between the listing and this step, and Git goes on meanwhile. When it gets no answer, the events fail.
AsksWhetherBusy(p) ==
  /\ d[p].pc = "asks"
  /\ \/ d' = [d EXCEPT ![p].pc = "stands", ![p].isFree = ~IsBusy] /\ UNCHANGED faults
     \/ faults > 0 /\ faults' = faults - 1 /\ d' = [d EXCEPT ![p].pc = "plans", ![p].hasFailed = TRUE]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, lock, calm>>
\* "no longer reachable from `HEAD` or any ref": a Git of its own, after that question.
AsksWhatIsReached(p) ==
  /\ d[p].pc = "stands"
  /\ d' = [d EXCEPT ![p].pc = "plans", ![p].here = IF d[p].isFree THEN Here ELSE {}]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, lock, faults, calm>>

\* "the rounds that it does start leave those events alone too".
Mine(p, list) == IF IsReader(p) THEN list \cap d[p].first ELSE list
\* What an earlier round left: no other round of the turn takes it, and none of the whole drain what failed.
IsLeftAlone(p, e) == e \in d[p].memory.passing \cup d[p].memory.held \cup d[p].memory.failed
MineNow(p) == {e \in Mine(p, d[p].list) : ~IsLeftAlone(p, e)}

\* Git told of both in one rebase.
InOneRebase(e, f) ==
  \E i \in 1..Len(It.git) : /\ It.git[i].does = "begins"
                           /\ \A g \in {e, f} : \E j \in i..Len(It.git) : It.git[j].does = g /\ \A k \in i..j : It.git[k].does # "ends"

\* The events that a round takes: "`commit`, then `rewrite`, each kind in name order" (FORMATS 6), up to 10,000 commits and rewrites with
\* 10,000 pairs. While a commit has no room no rewrite is taken. What is `beside` was counted in an earlier round. So a queue that is longer
\* than a batch is one of which a round takes any first part that has at least one event more.
InOrder(E) == SelectSeq(It.names, LAMBDA e : e \in E)
Batches(mine, beside) ==
  LET commits  == InOrder(Commits(mine))
      rewrites == InOrder(Rewrites(mine))
      upto(seq, n) == {seq[i] : i \in 1..n}
      cuts(seq) == {n \in 1..(Len(seq) - 1) : seq[n + 1] \notin beside /\ upto(seq, n) \ beside # {}}
      between  == {n \in cuts(rewrites) : Cuts = "anywhere" \/ ~InOneRebase(rewrites[n], rewrites[n + 1])}
      hasNone  == rewrites # <<>> /\ rewrites[1] \notin beside /\ Commits(mine) \ beside # {}
  IN {mine} \cup
     IF Cuts = "nowhere" THEN {}
     ELSE {upto(commits, n) \cup (Commits(mine) \cap beside) : n \in cuts(commits)}
          \cup {Commits(mine) \cup upto(rewrites, n) : n \in between \cup (IF hasNone THEN {0} ELSE {})}

\* The plan of a round in which the worktree counts as busy: every event of it waits, also those that an earlier round handled and that
\* could go by their age. "The note goes when ... a rewrite names it".
Leaves(p, batch) ==
  LET me    == d[p].memory
      known == me.known \cup Rewrites(d[p].list)
  IN [ plan |-> [ links |-> {}, goes |-> <<>>, more |-> MineNow(p) # batch, brings |-> {},
                  noted |-> {e \in noted \cap queue : Of(e) \notin OldsOf(known)} ],
       memory |-> [ me EXCEPT !.given = @ \cup MineNow(p), !.waits = {}, !.known = known, !.had = @ \cup Rewrites(batch),
                              !.unsure = @ \/ d[p].hasFailed,
                              !.held = IF d[p].hasFailed THEN @ ELSE @ \cup batch,
                              !.failed = IF d[p].hasFailed THEN @ \cup batch ELSE @ ] ]

\* The commits that a round decides. One that is reached is decided, and so is "a commit that a `rewrite` event in the queue names as its
\* old commit".
Judged(p, batch) == {e \in Commits(batch) : Of(e) \in d[p].here \cup OldsOf(d[p].memory.known \cup Rewrites(d[p].list))}
\* The commits that wait when this one does: an agent has not yet written its transcript as far as this commit, and so not as far as the
\* later ones of the same session.
IsBefore(e, f) == \E i, j \in 1..Len(It.names) : i < j /\ It.names[i] = e /\ It.names[j] = f
SameSession(e) == {f \in Commits(Names) : \E h \in It.own : h[1] = Of(e) /\ <<Of(f), h[2]>> \in It.own}
WaitsWith(e) == {e} \cup {f \in SameSession(e) : IsBefore(e, f)}
\* What can keep a commit from being decided. It "waits for a transcript", perhaps in later rounds and drains too, and then perhaps only a
\* later one does. Or it fails, because Git has no answer for it, and perhaps it fails again in the next drains. Both can end at any time.
\* Or the round has no room for a transcript that it needs, and the next round has. Or it "needs a capture that the pause holds back", and
\* the next turn does not.
Nothing == [event |-> None, kind |-> None]
Delays(p, batch) ==
  LET judged == Judged(p, batch)
      still  == IF bad.kind = "waits" THEN {e \in WaitsWith(bad.event) \cap (judged \cup {bad.event}) : WaitsWith(e) \cap judged # {}}
                ELSE IF bad.kind = "fails" THEN {bad.event} \cap judged ELSE {}
  IN {Nothing} \cup {[event |-> e, kind |-> bad.kind] : e \in still}
               \cup (IF faults > 0 /\ bad.event = None THEN [event : judged, kind : {"waits", "fails", "room", "pause"}] ELSE {})

\* The plan of any other round.
Handles(p, batch, delay) ==
  LET me       == d[p].memory
      list     == d[p].list
      here     == d[p].here
      rewrites == Rewrites(batch)
      known    == me.known \cup Rewrites(list)
      had      == me.had \cup rewrites
      all      == {Of(e) : e \in Commits(Names)} \cup OldsOf(Rewrites(Names)) \cup NewsOf(Rewrites(Names))
      temps    == OnTheWay({}, known, here, It.temps)
      unseen   == OnTheWay({}, known, here, all)
      \* The commits. Any that is not judged gets a note and stays, and "a drain that finds the commit still so 60 seconds or more after
      \* that time drops the event".
      judged   == Judged(p, batch)
      fails    == IF delay.kind = "fails" THEN {delay.event} ELSE {}
      slow     == IF delay.kind = "waits" THEN WaitsWith(delay.event) \cap judged ELSE {}
      ofAll    == ({delay.event} \cup SameSession(delay.event)) \cap judged
      noRoom   == IF delay.kind = "room" THEN ofAll ELSE {}
      paused   == IF delay.kind = "pause" THEN ofAll ELSE {}
      more     == MineNow(p) # batch \/ noRoom # {}
      drops    == (Commits(batch) \ judged) \cap d[p].over
      notes    == Commits(batch) \ (judged \cup drops)
      sessions(E) == UNION {{h \in It.own : h[1] = Of(e)} : e \in E}
      \* The rewrites. One stays as long as the own event of its old commit does, and so do those that lead on from it: for the drain
      \* (`stuck`), for the next round (`later`), or while that commit "waits for a transcript". `copied-at-once`: "what the ledger has is
      \* copied at once", whatever keeps that event. Before, a pair in `stuck` or `later` was not copied yet.
      left     == ((me.held \cup me.failed) \cap list) \cup fails \cup paused
      open     == {Of(e) : e \in Commits(left)} \cup NewsOf(Rewrites(left))
      from(commits) == WithLater({e \in rewrites : OldsOf({e}) \cap commits # {}}, rewrites, FALSE)
      stuck    == from(open)
      later    == from({Of(e) : e \in noRoom}) \ stuck
      taken    == IF "copied-at-once" \in Rules THEN rewrites ELSE rewrites \ (stuck \cup later)
      pairs    == PairsOf(taken)
      ahead    == (known \cap (list \cup left)) \ taken
      \* `squash-stays`: what leads to the same commit as one that is held stays with it for the drain. Only together they say which commits
      \* are temporary.
      mates(E) == WithLater(E, rewrites, "squash-stays" \in Rules) \cap taken
      held     == mates(stuck)
      waits    == WithLater(stuck \cup later \cup from({Of(e) : e \in slow}), rewrites, TRUE) \cap taken
      decided  == judged \ (left \cup noRoom \cup slow)
      said     == Linked \cup sessions({e \in decided : Of(e) \notin temps})
      found    == sessions({e \in decided : Of(e) \in temps})
      without  == Spread(me.passed \cup said, pairs)
      with     == Spread(me.passed \cup said \cup found, pairs)
      lacks    == {h \in with \ without : h[1] \notin temps \/ h[1] \in OldsOf(ahead)}
      recorded == said \cup (IF found = {} THEN {} ELSE Needed(lacks, lacks, pairs, with, found))
      linked   == Spread(me.passed \cup recorded, pairs)
      brought  == {h \in linked : \E q \in pairs : q[2] = h[1] /\ <<q[1], h[2]>> \in linked}
      gone     == {h \in brought : h[1] \notin here}
      copies   == UNION {{<<h[1], h[2], o>> : o \in Origins(h[1], h[2], pairs, linked, recorded, here, unseen)} : h \in brought \ gone}
      passes   == {e \in taken \ waits : \E h \in gone : h[1] \in NewsOf({e})}
      \* One "whose new commit is gone" is "done at once when the old commit has nothing to pass on or when the queue holds the rewrite
      \* that replaced the new commit, and otherwise it stays for 60 seconds after its time", and it stays also "while that commit has a
      \* note whose minute is not over". What leads to one that stays, stays. Each round asks this that leaves nothing for another one.
      passed   == me.passed \cup gone
      passing  == me.passing \cup passes
      own      == notes \cup IF "own-event" \in Rules THEN noRoom \cup slow \cup Commits(left) ELSE {}
      isMissed(e) == \E c \in {h[1] : h \in passed} \cap NewsOf({e}) :
                       c \in {Of(n) : n \in own} \/ (e \notin d[p].old /\ c \notin OldsOf(had))
      stays    == {e \in passing : isMissed(e)} \cup waits \cup stuck \cup later \cup Rewrites(left)
      kept     == IF more THEN passing ELSE WithEarlier(stays, passing \cup stays) \cap passing
      \* What the commits that are there would have after this round if none were temporary: all that is known by then, along all pairs.
      isKnown  == Linked \cup sessions(judged \ (left \cup noRoom \cup slow))
      brings   == {h \in Spread(me.passed \cup isKnown, PairsOf(rewrites)) : h[1] \in here}
      \* "tried again by the next two drains ..., then moved to `events/failed/`".
      aside    == IF bad.tries = 2 THEN fails ELSE {}
      goes     == InOrder(drops \cup decided \cup aside \cup (taken \ (passes \cup waits))) \o InOrder(passing \ kept)
  IN [ plan |-> [ links |-> {<<h[1], h[2], Own>> : h \in recorded} \cup copies, goes |-> goes, more |-> more, brings |-> brings,
                  noted |-> {e \in (noted \cap queue) \cup notes : Of(e) \notin OldsOf(known)} \ (judged \cup drops) ],
       memory |-> [ me EXCEPT !.given = @ \cup MineNow(p), !.failed = @ \cup fails, !.waits = waits,
                              !.held = (@ \cap list) \cup stuck \cup held \cup paused, !.slow = @ \cup slow \cup paused,
                              !.known = known, !.had = had, !.passed = passed, !.passing = kept ] ]

\* When the worktree counts as busy in a round. The rules are the header's.
CountsAsBusy(p, batch) ==
  LET rewrites == Rewrites(batch) \cup d[p].memory.passing
      \* What came later and belongs to the pairs of the round: a rewrite, or the own event of a commit that one of them names.
      isPart(e) == ~IsCommit(e) \/ Of(e) \in OldsOf(rewrites) \cup NewsOf(rewrites)
  IN
  \/ ~d[p].isFree
  \* `list-again`. This step comes after both questions, and what it sees of the queue is the second listing. A rewrite that an earlier
  \* round handled, and that can go in this one, counts like those of the round.
  \/ "list-again" \in Rules /\ rewrites # {} /\ \E e \in queue \ d[p].list : isPart(e)
  \* `unsure-stays`.
  \/ "unsure-stays" \in Rules /\ d[p].memory.unsure
  \* `later-counts`.
  \/ "later-counts" \in Rules /\ \E e \in d[p].list \ Mine(p, d[p].list) : isPart(e)

\* The limit of 5.1 that the header tells of: "a pair that is handled for the first time more than 60 seconds after it was made, whose new
\* commit has no event of its own any more and was just amended, is dropped before the next pair comes". No round has such a plan here: Git
\* has run `post-commit` for the amend and not yet `post-rewrite`, and the round waits for that.
IsKnownLimit(p, goes) ==
  NextOfGit \in Amends(Names) /\
  \E c \in OldsOf({NextOfGit}) \ (d[p].here \cup {Of(e) : e \in Commits(Mine(p, queue))}) :
    \E i \in 1..Len(goes) : goes[i] \in d[p].old /\ c \in NewsOf({goes[i]})

\* "Turn them into one plan". The names of the queue are listed once more, and nothing is asked after that.
Plans(p) ==
  /\ d[p].pc = "plans"
  /\ LET me == d[p].memory
     IN \E batch \in Batches(MineNow(p), me.waits \cup me.slow \cup me.placed \cup noted) :
        \E delay \in IF CountsAsBusy(p, batch) THEN {Nothing} ELSE Delays(p, batch) :
          LET round == IF CountsAsBusy(p, batch) THEN Leaves(p, batch) ELSE Handles(p, batch, delay)
          IN /\ ~IsKnownLimit(p, round.plan.goes)
             /\ faults' = IF delay = Nothing \/ bad.event # None THEN faults ELSE faults - 1
             /\ bad' = IF delay.kind \in {"waits", "fails"}
                       THEN [event |-> delay.event, kind |-> delay.kind, tries |-> IF delay.kind = "fails" THEN (bad.tries % 3) + 1 ELSE 0]
                       ELSE IF bad.kind = "waits" /\ ~CountsAsBusy(p, batch) /\ WaitsWith(bad.event) \cap Judged(p, batch) # {}
                            THEN [bad EXCEPT !.kind = "over"]
                       ELSE IF delay # Nothing \/ (bad.kind = "fails" /\ ~CountsAsBusy(p, batch) /\ bad.event \in Judged(p, batch))
                            THEN Past
                       ELSE bad
             /\ d' = [d EXCEPT ![p] = [@ EXCEPT !.pc = "links", !.plan = round.plan, !.memory = round.memory, !.rounds = @ + 1,
                                                !.list = {}, !.old = {}, !.over = {}, !.here = {}, !.isFree = FALSE, !.hasFailed = FALSE]]
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, lock, calm>>

(***************************************************************************)
(* What a round writes, and the look after it                              *)
(***************************************************************************)
\* The ledger is one ref. "adds what is missing": a link of the commit's own event is written once, whatever origins are there.
WritesLinks(p) ==
  /\ d[p].pc = "links"
  /\ links' = links \cup {l \in d[p].plan.links : l[3] # Own \/ \A k \in links : <<k[1], k[2]>> # <<l[1], l[2]>>}
  /\ d' = [d EXCEPT ![p].pc = "tried", ![p].plan.links = {}, ![p].plan.brings = {}]
  /\ UNCHANGED <<shape, step, queue, aged, noted, stale, lost, bad, lock, faults, calm>>
WritesTried(p) ==
  /\ d[p].pc = "tried"
  /\ noted' = d[p].plan.noted /\ stale' = stale \cap noted'
  /\ d' = [d EXCEPT ![p].pc = "deletes", ![p].plan.noted = {}]
  /\ UNCHANGED <<shape, step, queue, aged, links, lost, bad, lock, faults, calm>>
\* "and the events last", one after the other.
Deletes(p) ==
  /\ d[p].pc = "deletes"
  /\ LET goes == d[p].plan.goes
     IN IF goes = <<>>
        THEN d' = [d EXCEPT ![p].pc = "looks", ![p].base = queue] /\ UNCHANGED <<queue, aged, lost, bad>>
        ELSE /\ queue' = queue \ {Head(goes)} /\ aged' = aged \ {Head(goes)} /\ d' = [d EXCEPT ![p].plan.goes = Tail(goes)]
             /\ lost' = IF Head(goes) = bad.event /\ bad.tries = 3 THEN lost \cup {bad.event} ELSE lost
             /\ bad' = IF Head(goes) = bad.event THEN Past ELSE bad
  /\ UNCHANGED <<shape, step, links, noted, stale, lock, faults, calm>>

\* It lists the queue again. "a drain that a hook started then takes what came meanwhile"; a command that reads goes on only for what had no
\* room. The drain does it in the same turn, or it gives way: "after a round it gives `lock` back ... and begins again". `turn-ends`: after
\* a round that left something alone it gives way. After any other round it can be either, because a command can wait for the lock.
\* "What waited in a full batch is carried to the next turn like everything else that waited": here all that the turn left keeps its place,
\* and nothing else outlasts it.
Looks(p) ==
  /\ d[p].pc = "looks"
  /\ \E list \in Listings(d[p].base) :
     LET me     == d[p].memory
         goesOn == d[p].plan.more \/ (~IsReader(p) /\ list \ me.given # {})
         isOver == "turn-ends" \in Rules /\ ~IsReader(p) /\ (me.held \cup me.failed) \cap list # {}
     IN \/ /\ goesOn /\ ~isOver
           /\ d' = [d EXCEPT ![p] = WithList(@, list)]
           /\ UNCHANGED <<lock, calm>>
        \/ /\ goesOn /\ ~IsReader(p)
           /\ d' = [d EXCEPT ![p] =
                [NoDrain EXCEPT !.pc = "wait", !.isAfter = d[p].isAfter, !.rounds = d[p].rounds, !.memory.given = me.given,
                                !.memory.unsure = me.unsure, !.memory.failed = me.failed,
                                !.memory.slow = me.slow, !.memory.placed = me.held \cup me.waits \cup me.placed \cup me.passing]]
           /\ lock' = "free" /\ UNCHANGED calm
        \/ /\ ~goesOn
           /\ d' = [d EXCEPT ![p] = NoDrain]
           /\ lock' = "free" /\ calm' = (calm \/ (d[p].isAfter /\ me.failed \cup (me.slow \cap queue) = {}))
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, faults>>

\* "the operating system releases `lock` when its holder ends".
IsKilled(p) ==
  /\ faults > 0 /\ lock = p
  /\ faults' = faults - 1 /\ d' = [d EXCEPT ![p] = NoDrain] /\ lock' = "free"
  /\ UNCHANGED <<shape, step, queue, aged, links, noted, stale, lost, bad, calm>>

DrainGoes(p) ==
  \/ LooksFirst(p) \/ TakesLock(p) \/ Lists(p) \/ AsksWhetherBusy(p) \/ AsksWhatIsReached(p) \/ Plans(p)
  \/ WritesLinks(p) \/ WritesTried(p) \/ Deletes(p) \/ Looks(p)

\* The model ends here. Any other state without a next step is a deadlock.
Finished == IsDone /\ queue = {} /\ (\A p \in Who : d[p].pc = "none") /\ UNCHANGED vars

Next == GitGoes \/ MinutePasses \/ DayEnds \/ Finished \/ \E p \in Who : Begins(p) \/ DrainGoes(p) \/ IsKilled(p)
Spec == Init /\ [][Next]_vars
\* Git goes on, minutes and days pass, a drain that runs goes on, and while events wait somebody drains (a later hook, or a command that
\* reads). A minute can only pass now and then, so for it this is strong fairness. The last line is WF_vars(Begins(p) \/ DrainGoes(p)) in
\* words that TLC is quick with: it would work out `Plans` anew for every definition in it.
CanGo(p) == IF d[p].pc = "none" THEN queue # {} ELSE d[p].pc = "wait" => lock = "free"
FairSpec ==
  /\ Spec /\ WF_vars(GitGoes) /\ SF_vars(MinutePasses) /\ WF_vars(DayEnds)
  /\ \A p \in Who : []<>~CanGo(p) \/ []<><<d'[p] # d[p]>>_vars

(***************************************************************************)
(* The promises                                                            *)
(***************************************************************************)
\* What is true by all that Git tells and by what every commit has of its own, from its event or in the ledger. Of what a killed hook would
\* have told nobody knows, and nothing is promised for it, nor for an event that was set aside before it was done.
Told == Names \ lost
AllPairs == PairsOf(Rewrites(Told))
OwnOf(E) == {h \in It.own : \E e \in Commits(E) : Of(e) = h[1]}
Has == OwnOf(Told) \cup {<<l[1], l[2]>> : l \in {l \in links : l[3] = Own}}
Should == Spread(Has, AllPairs)
\* The commits that are there when Git is done.
Last == It.git[Len(It.git)].here
\* The commits that are temporary. When a hook was killed: those of which the other events still say so. `Real` is what is true without the
\* sessions that only these have of their own.
Temps == IF lost = {} THEN It.temps ELSE OnTheWay({}, Rewrites(Told), Last, It.temps)
Real == Spread({h \in Has : h[1] \notin Temps}, AllPairs)
\* The real commits from which session `s` comes to `c`, directly or through temporary ones.
RECURSIVE RealBefore(_, _)
RealBefore(c, s) ==
  LET before == {p[1] : p \in {p \in AllPairs : p[2] = c /\ p[1] # c /\ <<p[1], s>> \in Should}}
  IN UNION {IF o \in Temps THEN RealBefore(o, s) ELSE {o} : o \in before}

TypeOK ==
  /\ shape \in Shapes /\ step \in 0..Len(It.git) /\ queue \subseteq Names /\ aged \subseteq queue
  \* A link names a session that the pairs can bring there, and as its origin one of the commits that they lead from.
  /\ Linked \subseteq Should /\ \A l \in links : l[3] \in {Own} \cup It.temps \cup RealBefore(l[1], l[2])
  /\ noted \subseteq Commits(Names) /\ stale \subseteq noted
  /\ lost \subseteq Names \ queue
  /\ bad.event \in queue \cup {None} /\ bad.kind \in {None, "waits", "over", "fails", "past"} /\ bad.tries \in 0..3
  /\ lock \in Who \cup {"free"} /\ faults \in 0..Faults /\ calm \in BOOLEAN
  /\ \A p \in Who : /\ d[p].pc \in {"none", "first", "wait", "lists", "asks", "stands", "plans", "links", "tried", "deletes", "looks"}
                    /\ DOMAIN d[p] = DOMAIN NoDrain /\ DOMAIN d[p].memory = DOMAIN NoMemory /\ DOMAIN d[p].plan = DOMAIN NoPlan
                    /\ d[p].list \cup d[p].first \cup d[p].base \cup d[p].memory.held \cup d[p].memory.given \subseteq Names
                    /\ d[p].memory.failed \subseteq d[p].memory.given

\* What is known when a drain writes: what the ledger has, and what its plan has of the own events of commits. `IsUnknown`: neither `c` has
\* session `s` by then, nor a real commit from which it comes to `c`.
Known(p) == Linked \cup {<<l[1], l[2]>> : l \in {l \in d[p].plan.links : l[3] = Own}}
IsUnknown(p, c, s) == \A o \in {c} \cup RealBefore(c, s) : <<o, s>> \notin Known(p)

\* A TEMPORARY COMMIT IS NO ORIGIN WHEN A REAL ONE IS KNOWN. "a commit that nobody ever saw is no origin when a real one is known" (5.4),
\* also when the pairs of one rebase come to a drain in more than one round, or to two drains. No drain writes such a link when a real one
\* is known by then. And in the end there is none, unless a commit could not be decided at once (the third limit of the header).
NoTemporaryOrigin ==
  /\ \A p \in Who : \A l \in d[p].plan.links \ links : l[3] \in Temps => IsUnknown(p, l[1], l[2])
  /\ bad.kind = None => \A l \in links : l[3] \in Temps => <<l[1], l[2]>> \notin Real

\* "NOR IS A TEMPORARY COMMIT DECIDED FOR ITSELF", but for a session that by then nothing else brings to a commit that is none. And in the
\* end: that nothing else brings there at all.
NoTemporaryIsLinked ==
  /\ \A p \in Who : \A l \in d[p].plan.links \ links : l[1] \in Temps =>
       \E h \in Spread({<<l[1], l[2]>>}, AllPairs) : h[1] \notin Temps /\ IsUnknown(p, h[1], h[2])
  /\ bad.kind = None => \A l \in links : l[1] \in Temps =>
       \E h \in Spread({<<l[1], l[2]>>}, AllPairs) : h[1] \in Last /\ h \notin Real

\* THE SESSIONS COME AT ONCE. "calling a commit temporary changes which commits are named as origins and never which sessions the new commit
\* gets" (5.4), and "what the ledger has is copied at once" (5.1): each commit that is there has after a round what is known by then.
SessionsComeAtOnce == \A p \in Who : d[p].plan.brings \subseteq Linked \cup {<<l[1], l[2]>> : l \in d[p].plan.links}

\* NO SESSION IS LOST. "The new commit gets the links of all of them": the ledger has them, or what is still in the queue leads there.
NoSessionIsLost ==
  IsDone => \A h \in Should : h[1] \in Last =>
              h \in Spread(Linked \cup OwnOf(queue), PairsOf(Rewrites(queue)))

\* EACH OLD COMMIT IS AN ORIGIN. "each with its old commit as origin", also where the way goes through a temporary one.
EachIsAnOrigin ==
  IsDone /\ queue = {} /\ lock = "free" => \A h \in Real : h[1] \in Last => \A o \in RealBefore(h[1], h[2]) : <<h[1], h[2], o>> \in links

\* EVERY EVENT IS DECIDED. Once Git is done and every minute is over, one drain is enough that comes to its end and gets its answers.
QuietQueueIsDecided == calm /\ queue \subseteq aged /\ noted \subseteq stale => queue = {}
\* EVERY WAIT ENDS, also when what it waits for never comes: a hook was killed, or a transcript can never be read or never grows on.
\* Nothing stays in the queue for good. (With `FairSpec`.)
EveryWaitEnds == <>(IsDone /\ queue = {})
\* A DRAIN ENDS. Every round has an event that none before it had, or comes after one without room for a transcript, which is a fault here.
ADrainIsBounded == \A p \in Who : d[p].rounds <= Cardinality(Names) + Faults
\* ONE DRAIN AT A TIME.
OneWriter == \A p \in Who : lock = p <=> d[p].pc \notin {"none", "first", "wait"}
=============================================================================
