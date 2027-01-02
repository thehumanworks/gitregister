MODEL: drain
STATUS: done, round 7. **One of the rules did not meet your condition as the program is: a worktree that counts as busy "for the turn" can stay so for good.** It meets it with two changes in the program (`turn-ends`, steps 7.11 and 7.12). My first way out, in the message of 16:21, was too weak. All other rules meet the condition as they are. No rule needs a change of a format, a new state file or a new event, and none can lose a session. Order 10 is cheap in your sense and is closed (step 7.10). Three more that I found while I checked it are closed as well: a round without room for one transcript (order 11, my message of 17:33), the same with a squash that one session begins and a person ends (order 13, 18:28), and a listing that misses the event of an old commit, which loses a session (order 14, the same message). Order 12 (18:06) stays as a known limit of §5.4, an origin too many in a rare case. **The text of step 7.10 below takes the place of both that I sent at 18:06 and 18:28. Those would have broken a sentence of 5.4 and the test `a_temporary_commit_changes_no_session`.** All sixteen configurations pass.
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-LINEAGE-001

Everything down to "Out-of-scope observations" is of round 7. After that comes the report of rounds 6 and 6b as it was, with three changes: step 10 of its table has a point (e), the block for packet M3-24 fits the `Drain.tla` of this round, and the headings of its last sections say of which round they are. The steps of round 7 are numbered 7.1 to 7.12, so that nobody takes them for the fourteen of round 6b.

## Round 7, first: everything that waits has an end

**1. What did not meet it.** The rule was "a worktree that was busy in one round is busy for the rest of the turn", and the program does the same today: `Fate::Kept` puts an event aside until the next turn. But a turn goes on for as long as something new comes or has no room. While commits keep coming in another worktree it never ends. The rebase is over, nobody looks at its worktree again, and its events stay (`RebaseOver`, `NoEventIsHeldUp`, 117 steps). An event that failed waits in the same way. The drain has put it aside, it keeps `lock`, and the drain of every other hook gives up after its 10 seconds (`BrokenOver`, 119). Neither is new. The program works so since M3-20, and no scenario had asked.

**2. The way out** (`turn-ends`). After a round that left something alone, the drain of a hook gives `lock` back when there is more to do, and begins again. It does today the same thing when a command waits.
- "Left alone" means that `Carried::done` is not empty: an event failed, or its worktree is busy, or the pause or an unwritten state file keeps it. My first form had the condition "when the round left nothing without room". The model refutes that. Two agents write on and their turns keep ending, so every round leaves one of them without room, the turn never ends, and the finished rebase waits on (`RoomOver`, 169 steps).
- With it, no promise needs the half of the rule that is about the turn, neither for a hook's drain nor for a command that reads. What stays is the other half (`unsure-stays`): a worktree of which nobody could say whether it is busy counts as busy for the rest of the drain.
- What was left has to keep its place over the turns, sessions included (step 7.12). Without that, a batch full of such events comes again in the next turn. That round settles nothing, so the drain stalls and ends, every later drain does the same, and nobody behind those events is ever read (a busy worktree: `RebaseFull`, `QuietQueueIsDecided`, 56 steps, `NoEventIsHeldUp`, 73; sessions whose state file cannot be written: `UnwrittenFull`, `NoEventIsHeldUp`, 39). (In my message of 17:33 I said that the drain would begin again without an end. That was wrong: the rule for a stall ends it.)
- A turn that leaves nothing alone can still go on for as long as commits keep coming, as today. Nothing waits for the end of such a turn: every round looks again at all that waits, a command that reads makes the drain give way, and the drain of another hook would find nothing to do that this one does not do.
- It costs a `git config`, a `git worktree list`, the lock and one listing for each round after the first, only in drains that left something alone and have more to do.

**3. Every wait, how long it lasts in the program, and what ends it.**

| What waits | When the awaited event never comes | How long at most | What ends it |
|---|---|---|---|
| A pair whose new commit is gone, for the decision of that commit's own event (`own-event`) | `post-commit` was killed, so there is no such event, and nobody waits for one. The pair waits only for an event that is in the queue | 60 seconds after the pair's time, as today. Longer only while that event is there: until its minute (a note), its third drain (it fails) or its day (a transcript) is over | `Chains::left` asks in every round. `REPLACED_WITHIN`, `Tried::after`, `WAITS_FOR` |
| The other pairs of a squash, with one that is held (`squash-stays`) | The commit of the held pair can never be decided | This drain and the next two. The third failure sets the commit aside, and the drain after that takes the rest | `Tried::after` (three tries) |
| A pair, for the decision of its old commit. This is as before round 7. What the ledger has is copied at once now (`copied-at-once`) | `post-commit` was killed, so there is no such event, and the pair is copied and goes | As long as that event is in the queue: until its third drain (it fails), its day (a transcript), the rounds until it has room (at most as many as there are commits before it that no round has judged, 5.1, rule 3), or the end of the rebase in its own worktree | `Tried::after`, `WAITS_FOR`, rule 3, `is_busy` |
| A worktree that counts as busy in a round, because a rewrite came after the listing (`list-again`) | It waits for nothing: that event is there | One round, then up to 10 seconds for `lock`. A command that reads leaves the events to the next drain | `turn-ends` |
| The same, because a rebase was under way | `post-rewrite` was killed: nobody waits for its event. The amends are then all that Git said | One round after the directory of the rebase is gone | `turn-ends`, `is_busy` |
| A worktree of which nobody could say whether it is busy (`unsure-stays`) | It waits for nothing: what failed is not tried again in the same drain | This drain. Between its rounds other drains get `lock` | the end of the drain, `turn-ends` |
| For a command that reads, a worktree with a rewrite that came later (`later-counts`) | It waits for nothing | The rounds of this command, which end whatever comes | the end of the command |

All times count from the next drain. There is no timer in the product (5.1), so somebody has to drain: a later hook, or a command that reads. Three waits have no bound, as before round 7, and all three are for a person to end. While `git register pause` holds, a commit waits that needs a capture (§5.9), and what is held with it. The events of a rebase that somebody leaves in the middle wait until its directory is gone. And in a partial clone with a Git that is too old for it (§7.3) all events wait until Git is newer. `status` counts them all.

**4. The property.** `EveryWaitEnds` in `Rewrites.tla` says that the queue is empty in the end, whatever does not come: a hook that is killed before it writes its event, a commit that can never be decided, a question that gets no answer, a drain that is killed. Its configuration has a shape for each of your three waits: `Quit` and `Abort` for the pair that waits for the own event of its new commit, `Squash` for the pairs that are held together, and all three for the worktree that counts as busy. In that model Git comes to an end, and so does every drain. What happens while commits keep coming for ever is in `Drain.tla`: `NoEventIsHeldUp`, and the new `WhatIsLeftEndsTheTurn`. Each way out bites when it is taken away:

| Change | Fails | Trace |
|---|---|---|
| A pair whose new commit is gone waits until that commit's own event has come, and not only while it is there | `EveryWaitEnds` | `Quit`, 60 |
| An event that fails is never set aside | `EveryWaitEnds` | `Squash`, 39 |
| A commit waits for its transcript without an end | `EveryWaitEnds` | `Squash`, 33 |
| The pairs of a squash stay while there is another one of them, and not only while one is held | `EveryWaitEnds` | `Squash`, 31 |
| A commit that a step of a rebase made stays until the pair of its amend has come | `EveryWaitEnds` | `Squash`, 41 |
| The amend of such a step waits for the event of the whole rebase | `EveryWaitEnds` | `Squash`, 31 |
| A worktree of which nobody could say whether it is busy counts as busy in the next drains, too | `EveryWaitEnds` | `Squash`, 38 |
| The drain keeps `lock` although it left something alone | `NoEventIsHeldUp`, `WhatIsLeftEndsTheTurn` (`Drain.tla`) | `RebaseOver`, 117 and 11; `BrokenOver`, 119 |
| It keeps `lock` when something had no room | the same | `RoomOver`, 169; `UnwrittenFull`, 11 |

**5. What an end can cost.** Two waits end without what they waited for. A commit whose day is over is decided by the last capture (5.2). A commit that failed in three drains is set aside, and its pairs go without its sessions. That is so today, and none of the seven rules makes it more frequent. See the first of the out-of-scope observations.

## Round 7: your decisions, and what the model has

| Your decision | In the model | |
|---|---|---|
| The packet's rule: a second listing | `list-again` | as decided |
| A worktree that was busy stays so | `turn-ends` and `unsure-stays` | changed, see above |
| A later rewrite counts for a command that reads | `later-counts` | as decided |
| A pair stays with the own event of its new commit | `own-event` | as decided |
| The cure for orders 8 and 9 | `squash-stays` | as decided |
| Order 10, only when cheap | `copied-at-once` | cheap: three places in `round/rewrites.rs`, no new state file, no new event, no new wait, and the model holds with it. It closes orders 11 and 13, too |

## Round 7, part 1: the first commit waits for a session that the search found (step 10)

**1. The fault is there.** `NoEventIsHeldUp` fails in two new scenarios, `NamedBusy` (34 steps) and `NamedTwice` (34). In words, by `NamedBusy`:
- The turn of a busy agent Z ends and it writes on. Commits A and B lie in one worktree. The marker of A names nobody, that of B names the session S. No event told of S, and its state file can never be written.
- Round 1 takes Z's event, so Z has the room. It searches for S because of B, and finds it. By `found-for-all` S counts for A as well. S has no room, so A and B go to the next round.
- The drain gives way. The next turn knows nothing of S, and Z has written more and has the room again. It searches for S once more. The search is required only for B, and the first commit that no round has judged is A. So S has no room again, and so on in every turn and every drain.

It needs all four: a session that only a marker names, an agent that has the room in every round, a state file that cannot be written, and rounds that all give way. Without the last one the drain goes on in the same turn, where S is known and is read first (`fresh-first`).

**2. A simpler rule does it** (`found-for-first`). The transcripts that a round has to read are those of the first commit that no round has judged. A session that the search finds belongs to them when **any** commit that names it was made in the worktree of that first commit. No memory over turns is needed. In the program it is one line in `Matched::searches` (`crates/core/src/drain/round/candidates.rs`): `is_first` asks whether one of the cases with the worktree of `first()` has the session in its `search`, and not whether `first()` itself has it.

Why that is enough: a session that is found gets the worktree of the commit that names it (`add_found`). So it can only be a candidate of the first commit when a commit that names it has the same worktree.

**3. The implementer's rule holds too, with one more word.** Theirs keeps the found sessions without room over the turns (`Carried.no_room`) and requires a search "when its commit is in the worktree of the first commit".
- Read as "one of the commits that name it", it passes everything that the simpler rule passes.
- Read as the one commit for which the round searches, `NamedTwice` fails (34 steps). There a commit in a third worktree names S first, and `searches` keeps only the first case that names a session. So S is not required for the first commit, which lies in another worktree.
- The memory does no harm. With a whole purge between two turns every promise holds, because the search simply finds nothing then. But it is one field more, and it needs a rule for when an entry goes.

| Checked with all seventeen promises of that time | `found-for-first` | the implementer's rule |
|---|---|---|
| `NamedBusy`, and the same beside an agent and its sub-agent that both write on | 7,868 states, depth 71 | 12,376, depth 81 |
| `NamedTwice` | 530, depth 27 | 922, depth 37 |
| The eight older scenarios in which only a marker names a session | 35,572, depth 55 | 35,752, depth 55 |
| The store loses the snapshot of the found session (in a copy) | 319,986, depth 66 | 504,320, depth 67 |
| A whole purge of that session at any moment, killed after any of its writes (in a copy) | 85,976, depth 54 | 194,862, depth 73 |

**4. For ARCHITECTURE 5.1**, in rule 3, after "a commit of that very family included (scenario `HeldBehind` ...)":

> "Its transcripts include that of a session which the search of the same round finds, when any commit that names it was made in the worktree of that first commit, because such a file counts for every commit of the round (§5.3). Otherwise the first commit is not judged and stays the first. While another agent has the room in every round, every round gives way and the state file of that session cannot be written, each turn searches for it anew and nobody behind that commit is ever read (model `drain`, `NoEventIsHeldUp`, scenarios `NamedBusy` and `NamedTwice`)."

**5. For the implementer.** Step 10 gets a point (e): `Matched::searches` as in point 2. `Carried`, `for_next_turn` and the shell stay as they are. In `crates/core/tests/drain/round.rs` one expectation changes, the second half of `what_the_first_commit_needs_is_required`: both commits lie in the same worktree, so both searches are required there. Tests:
- `named.rs`, new: `the_first_commit_has_a_found_transcript_read_too`. Four rows: the first commit names the session itself; a later commit of the same worktree does; a commit of a third worktree names it first and one of this worktree after it; only a commit of another worktree does (then it is not required).
- `held_up.rs`, `no_event_is_held_up`: the marker of one commit names a session of which no event tells and whose state file cannot be written, beside a busy agent, and the drain has turns. Seeds 384 (size 5) and 666 (size 27) of the implementer have to be green with it. I could not run them: no cargo run was allowed to me.

## Round 7, part 2: a rebase that ends while a round works

**1. What Git does.** `post-rewrite rebase` always runs while `rebase-merge` (`rebase-apply`) is there, and Git waits for it. I tried it in repositories under `mktemp -d` with 2.56.1 and 2.34.8. The hook looked for the directories when it began and once more 0.15 seconds later, before it ended. Tried: `fixup` and `squash` in place and onto another base, `--merge`, `--apply`, `--autostash`, a `break` with `--continue`, a conflict with `--skip` for both backends, an `exec` line, `--exec` with an amend after each pick, a linked worktree. `--quit` and `--abort` remove the directory and run no hook. So the rule can rest on this: **when a worktree is free again, the event of the whole rebase is in the queue.** A new listing shows it, and an older one may not.

**2. The model.** `Drain.tla` lists the queue and looks at the worktrees in one step, so it could not show this. The new model `verification/models/drain/Rewrites.tla` has the steps in between: Git goes on between any two steps of a round. It has seventeen shapes of what Git does (squash in place and onto another base, a stop, an `exec`, `--quit`, `--abort`, an amend before or after the rebase, a plain amend without one, by a person, by the agent that made the commits, by another one or by both in turn, commits that no drain has decided yet, two temporary commits in a row), and an eighteenth with a second rebase. Its first promise is yours: `NoTemporaryOrigin`.

**3. The orders that break a promise.** T is the temporary commit of a squash of A, B and C, and S what the rebase leaves. The events are, in this order: commit T, amend A to T, commit S, amend T to S, and at the end the rebase, which names A, B and C as what became S.

*Order 1, as the architect read it* (`Squash`, `NoTemporaryOrigin`, 15 steps).
1. The rebase has made S. A drain lists the queue: two commits, two amends.
2. Git moves the branch, runs `post-rewrite rebase`, and removes `rebase-merge`.
3. The drain asks whether the worktree is busy. It is not.
4. The round has only the two amends. So S gets the session of A with T as its origin, although A is the origin.

**It is worse than an origin too many.** When the rebase stopped once after `fixup B`, Git names T as what A and B became. The round of step 4 handles the amend T to S and deletes it. The event of the rebase comes to the next round, says that B became T, and nothing leads on from T any more. **The session of B never comes to S, in no later drain either** (`Stop`, `NoSessionIsLost`, 20 steps). The same happens with an `exec` line (`Exec`, 19), with an amend before the rebase (`Before`, 18), and with an amend right after it (`Again`, 28).

*Order 2, with the packet's rule alone* (`Onto`, `NoTemporaryOrigin`, 32 steps).
1. As in order 1, and the second listing shows the rebase. The worktree counts as busy, and the round leaves the four events alone. In the program that means `Fate::Kept`: no other round of this turn takes them.
2. The next round lists all five. The worktree is free. It takes the event of the rebase, alone, copies A, B and C to S, and deletes it.
3. The next drain finds the four that are left, and no rebase that says what T is. S gets A's session once more, with T as its origin.

*Order 3, the same through a question without an answer* (`Onto`, `NoTemporaryOrigin`, 33 steps). Git fails when the round asks how the commits stand, or the directory cannot be looked at. The events of the round fail, and what failed is not tried again in this drain, over its turns too. A later round gets an answer and takes the event of the rebase alone.

*Order 4, a command that reads* (`Exec`, `NoSessionIsLost`, 20 steps, without `later-counts`). `git register show` takes its first look while the rebase runs. When it has the lock, the rebase has ended. It leaves alone what came after its first look, and so it leaves the event of the rebase and handles the amends. The second listing does not help: its own listing has that event, and the command must not take it.

*Order 5, a handled rewrite goes by its age* (`Quit`, `NoSessionIsLost`, 33 steps). An earlier round of the turn handled the pair A to T, and it stays because T is gone. Then more than a minute passes. A later round has only commits, and in the moment between its listing and its end the next amend, T to Z, comes. The round lets the old pair go because it is older than 60 seconds. So the second listing is needed also when the round itself has no rewrite, but one that an earlier round handled can go.

*Order 6, a queue that is longer than a batch* (accepted). When a full batch ends between the commits of a rebase and its rewrites, a temporary commit is decided for itself and can become an origin (`Onto`, 22 steps). That is what D56, point 6, says. When it ends **between the rewrites of one rebase**, a session is lost for good as in order 1 (`Exec`, 19). It needs a rebase whose events lie some 10,000 events or pairs into the queue, or one of that size. The words of (d) below say so.

*Order 7, not of the race* (`Quit`, `NoSessionIsLost`, 26 steps). A drain cannot decide T, because its transcript cannot be read, and so the event of T fails and stays. A later round of that drain comes to the pair A to T more than a minute after it was made, at the moment when a person amends T: `post-commit` has run and `post-rewrite` has not. T is gone. It has no note, because the round does not look at an event that failed. So the pair goes by its age, and the session of A is lost. 5.1 says that a pair stays "while its new commit is itself kept" and then names only two cases of that.

*Order 8, a command that reads in more than one round* (`Fresh`, `NoTemporaryOrigin`, 50 steps). The first round of `git register show` finds the worktree busy and leaves the event of B alone, for all its rounds. The rebase ends. The next round holds the event of the rebase because of B, so that one comes back in no round of this command either. The amend T to S leads to the same commit and only waits (`Fate::Waiting`). T has no room in that round, so there is a third one. It takes the amend without the event of the rebase, and S gets the session of A once more, now with T as its origin.

*Order 9, the other way round* (`Again`, `NoTemporaryOrigin`, 43 steps). The first round leaves the event of T alone. The next one holds the amend T to S because of it, and the event of the rebase only waits. The third one takes that event alone and deletes it. The next drain finds T to S, and nothing says any more that T is temporary.

I found both in the drain of a hook, when B or T could not be decided (24 and 39 steps, with the first version of the rules). With `turn-ends` and `copied-at-once` such a drain does not meet them any more: a round that holds something is the last one of its turn, and the next turn has all the pairs again. A command that reads has no turns, so step 7.9 is still needed. It meets these orders when its answer takes more than one round: when the queue is longer than a batch, as in these traces, or, by reading, when B or T fails in the round in which another commit has no room.

*Order 10* (`FreshByAgent`, `NoTemporaryIsLinked`, 15 steps). A cannot be decided, so all pairs that lead on from it are held and not copied, T to S among them. T itself is decided in the same round. Because a rewrite leads on from it that is not handled now, it gets a link of its own (`needed`), although S has that session by its own event.

*Order 11, a round without room* (`FreshByOther`, `NoTemporaryIsLinked`, 15 steps, and then `NoTemporaryOrigin`, 25). Nothing fails and nothing races here. Agent 1 made A, agent 2 made B, and no drain has decided them. Agent 2 runs the rebase, and then one round has all the events.
1. The round has no room for the transcript of agent 1. So A goes to the next round (`Fate::Postponed`), and with it the pair A to T, the pair T to S that leads on from it, and the event of the rebase.
2. B, S and T are decided. As in order 10, T gets a link of its own, because T to S is not handled in this round.
3. In the next round A has room, and all pairs are copied. T has a link of its own now, and by 5.4 a commit that has one is no temporary one. So S gets the session of agent 2 with T as an origin, beside B.

Order 10 can end like that too, in the drain that copies the held pairs. What order 11 says of room is just as true of a pause: A waits for `resume`, and T is decided. Order 11 takes that agent 1 had room in an earlier round of the drain and wrote on, or that only the search finds its session. Otherwise a round without room for one transcript leaves all its commits to the next one (`has_no_room` in `Captured::answer`).

*Order 13, a round without room for another one of the squash* (`HandedOver`, `NoTemporaryIsLinked`, 15 steps, and `NoTemporaryOrigin`, 15). A and B have their sessions. C is a moment old, and no drain has decided it. The agent that made B squashes the three and gets a conflict in `fixup C`, and a person finishes the rebase. The round has no room for the transcript of C's session. So C goes to the next round, and with it the event of the rebase, which names C. B to S is in that event, so S seems to lack the session of B. T has it by its marker. So T gets a link of its own, and S gets that session with T as its origin. One round later it gets it from B as well.

**These three have one cause.** 5.1 says of a pair whose old commit failed, had no room or belongs to a busy worktree that it "is not copied yet". For the round it is as if the pair were not there, and what it brings seems to be missing. When the old commit only waits for a transcript, 5.1 copies "at once" what the ledger has, and the event stays. There the fault does not come up. So the cure is to do that always.

*Order 12, an agent squashes commits that others made* (`ByAnother`, 16 steps). **This one stays, as a known limit of 5.4.** A, B and C have their sessions, and session x runs the rebase, so T and S are of x and of nobody else. A round decides T and not S. S lacks x for the time being, so T gets a link of its own, and S gets x with T as its origin. When the event of S is decided later, it adds nothing, because the link is there. T and S have the same candidates, so most things that stop one of them stop the other. These do not:
- **The transcript of x reaches past T and not past S.** The marker has no name, the rebase stopped between T and S (a conflict, a `break`), and the agent went on with `git rebase --continue`. The drain that this rebase starts finds that call still open. So `tool-commit` holds for T and not yet for S, and only a file that x edited for S can tie the two already. This is no race: for such an agent the drain always comes at that moment. (An agent whose marker names its session, as Claude Code and Codex do, is safe here. S has that link at once.) This case is by reading; in the model S just waits and T does not.
- Git has no answer for S alone. Or it has none for B alone, when only B brings a session to S that T has as well.
- The listing ran while Git went on, and missed the event of S but not the later ones. That one is closed (rule 1 below; 16 steps without it, no fault). By POSIX a listing can do that. It takes one that lasts longer than two hook calls.

When T is decided nobody knows yet that a real commit has the session, so the words of 5.4 hold ("no origin when a real one is known"). To close it as well, T has to wait for the own event of S. That was my rule of 18:06 and 18:28, and it is worse: when S waits for a transcript, S lacks the session of T meanwhile, up to a day, and today it has it at once. 5.4 says that calling a commit temporary "changes which commits are named as origins and never which sessions the new commit gets", and `a_temporary_commit_changes_no_session` compares after every drain. My model had no promise for that sentence. It has one now (`SessionsComeAtOnce`), and that rule fails it (`ByAnother`, 15 steps).

*Order 14, a listing that misses the event of an old commit* (`Amended`, `NoSessionIsLost`, 15 steps, no fault). No rebase is needed. An agent commits A, a person amends it to Z, and the listing of a drain lasts for so long that it misses the event of A and has the amend. The round finds nothing to copy, and deletes the amend. Later A is decided, and Z never gets its session. By POSIX this can happen like the third case of order 12, and it is as rare. The same second listing helps, when it counts the own event of every commit that a rewrite of the round names, and not only of the new ones.

**4. The rules.** With all seven every promise holds, in every configuration below.

| Rule | In the model | Without it |
|---|---|---|
| A round lists the queue once more, after Git has answered. When a rewrite of a free worktree is there that its own listing did not have, or the own event of a commit that one of its rewrites names, that worktree counts as busy in this round | `list-again` | orders 1, 5 and 14, and the third case of order 12 |
| After a round that left something alone, the drain of a hook gives `lock` back when there is more to do, and begins again | `turn-ends` | order 2, and the turn that never ends |
| A worktree of which nobody could say whether it is busy, or how its commits stand, counts as busy for the rest of the drain | `unsure-stays` | order 3 |
| For a command that reads, a worktree is busy while the queue has a rewrite of it, or such an own event, that came after the command's first look | `later-counts` | order 4 |
| A pair whose new commit is gone stays also as long as that commit's own event stays in the queue | `own-event` | order 7 |
| What leads to the same commit as a held pair is held with it, for the drain | `squash-stays` | orders 8 and 9, for a command that reads |
| What the ledger has is copied at once, whatever keeps the old commit of a pair from being decided. The pair stays as long as that commit's own event does | `copied-at-once` | orders 10, 11 and 13 |

What is important in the first rule, each shown by a change that breaks a promise:
- The second listing comes **after both questions**, whether the worktree is busy and what is reached. Between the two is too early (`Before`, 19 steps), and before both of course too (`Onto`, 15).
- **Any** rewrite counts, an amend as well as a rebase (`Before`, 18).
- It is compared with what the round's **listing** had, and not with what the round takes. Otherwise a command that reads never handles a worktree whose events do not fit into one round (`Quit`, `QuietQueueIsDecided`, 26).
- In a round in which the worktree counts as busy, the rewrites that an earlier round handled stay as well, whatever their age (`Quit`, 32).

**5. What it costs.** One listing of a directory, in rounds that have a rewrite of a free worktree. In the race, one turn more: the drain that finds the new rewrite gives `lock` back and begins again. The queue has a `rebase` event of the last 10 seconds by then, so that turn first waits for the end of the rebase (`wait_for_ends`, 10 seconds at most) and takes all of its events together. A command that reads leaves them to the next drain and says that events wait. Where somebody amends again and again, faster than a round reads and asks, the events of that worktree wait until this ends.

### Text for ARCHITECTURE

(a) 5.1, after "Events of a worktree that is in the middle of a rebase, cherry-pick sequence or `git am` wait until it ends.":

> "Git can end the rebase while a round is at work. It runs `post-rewrite` before it removes the directory of the rebase. So the event of the whole rebase is in the queue when the worktree is free again, but the listing that the round made before may lack it. The amends that the rebase made on its way would then be handled alone: the new commit gets a temporary commit as an origin (§5.4), and after a stop, an `exec` line or an amend before the rebase it loses sessions for good. Four rules keep the pairs of one rebase together (model `drain/Rewrites.tla`; packet M3-21, round 3):
> 1. When Git has said how the commits stand, a round that has a `rewrite` event of a worktree that is not busy lists the queue once more. A rewrite that an earlier round of the turn handled, and that stays because its new commit is gone, counts for this too. When a `rewrite` event of that worktree is there that the round's own listing did not have, an amend as well as a rebase, or the `commit` event of a commit that one of the round's rewrites names (a listing that ran while Git went on can miss that one alone), or when the queue cannot be listed, the worktree counts as busy in this round: none of its events is handled, and none of those that an earlier round handled goes.
> 2. What a round left alone because the worktree was busy, the next round takes together with what came since: a drain that a hook started gives `lock` back after such a round and begins again (above).
> 3. For a command that reads, a worktree counts as busy in every round while the queue has such an event of it that came after the command's first look. The command says that events wait, because that one is unread (below).
> 4. A worktree of which nobody could say whether it is busy, or how its commits stand, counts as busy for the rest of the drain, over its turns too and also for events that come later, because what failed is not tried again in the same drain.
>
> None of the four waits for an event that may never come. A killed `post-rewrite` tells of nothing, and then the amends are all that Git said. It costs one listing of a directory, and only in rounds with a rewrite of a worktree that is free. While somebody amends in that worktree faster than a round works, its events wait until this ends. Nothing is lost by that."

(b) 5.1. The sentence "Such a pair is not done with while its new commit is itself kept: while that commit has a note whose minute is not over, or a rewrite in the queue names it as its old commit." becomes:

> "Such a pair is not done with while its new commit is itself kept: while that commit's own event stays in the queue, because it has a note whose minute is not over, failed, or waits for a transcript, or while a rewrite in the queue names it as its old commit. It waits only for an event that is there: when `post-commit` was killed, the pair goes after its 60 seconds."

(c) 5.1. In "Known limits of the 60 seconds", the end of the second one, "it needs a `post-rewrite` drain that did not run or was killed", becomes:

> "it needs a `post-rewrite` drain that did not run, was killed or came to the pair more than a minute late"

(d) D56, point 6, second half:

> "*Accepted as it is:* a rebase whose events do not fit into one round (10,000 events, 10,000 pairs). When the bound falls between its commits and its rewrites, the new commit can get one link with a temporary origin (m4). When it falls between its rewrites, a session that Git's pairs bring to it only through a temporary commit can be lost (model `drain/Rewrites.tla`, `Cuts` = "anywhere"). It needs a rebase of ten thousand commits, or one behind some ten thousand other events, with a squash at that place."

(e) 5.1, in the paragraph on `lock.wait`, after "and begins again with its own bounded wait, so that what it left does not depend on another commit.":

> "It does the same, without a waiting command, after a round that left an event alone which no later round of the turn would take, when there is more to do: the event failed, its worktree was busy, its state file could not be written, or the pause keeps it. So such an event waits for one round and not for the end of a turn, which does not come while others keep making events. And when it failed, the drain of another hook can have `lock` in between (model `drain`, `WhatIsLeftEndsTheTurn` and `NoEventIsHeldUp`, scenarios `RebaseOver`, `RoomOver` and `BrokenOver`)."

(f) 5.1, in the paragraph on `rewrite` events. "and waits with its old commit: while that commit's own event failed, had no room in the round or belongs to a busy worktree, the pair is not copied yet. When the old commit only waits for a transcript, what the ledger has is copied at once and the rewrite stays until that commit is decided, then copies the rest." becomes:

> "What the ledger has is copied at once, and the event stays as long as that of its old commit does, whatever keeps that one: it failed, had no room in the round, needs a capture that the pause holds back, belongs to a busy worktree or waits for a transcript. When that commit is decided, the rewrite copies the rest. What leads to the same commit as a pair that stays, stays with it and as long, because only together they say which commits are temporary (§5.4): when that pair is not tried again in this drain, neither is it."

(g) 5.1, rule 3 of "A drain ends", after "What waited in a full batch is carried to the next turn like everything else that waited.":

> "So is the place of what a round left alone: the events of a busy worktree, of a session that the pause or its unwritten state file keeps, of a commit that nothing reaches yet, and the rewrites that were handled and whose new commit is gone. None of them is counted in the next batch. Otherwise 10,000 of them fill the batch of every turn, the drain stalls, and nobody behind them is ever read (scenarios `RebaseFull` and `UnwrittenFull`)."

(h) 5.4, squash row, one more of the "Known limits, each an origin too many":

> "a temporary commit that is decided while nobody can say yet that the new commit has the session itself, or that the only real commit does that brings it: it is linked then, and is named as an origin. It takes an agent whose marker has no name, which squashes commits that others made and whose transcript reaches past the temporary commit and not yet past the new one, or a Git that has no answer for one commit alone. If its event waited for that of the new commit, the new commit would lack the session for up to a day (model `drain/Rewrites.tla`, `SessionsComeAtOnce`)."

(i) 5.1, the three steps: "and the events last" becomes "and the events last, in name order". The order is part of the protocol: when the event of a rebase went before its amends and the drain were killed there, the amends would be left alone (`Onto`, 24 steps). The program does it by name today.

### Text for DECISIONS

> **D1nn. The pairs of one rebase stay together, and nothing waits for good** (2026-12-28; packet M3-21, round 3; REQ-CAPTURE-008, REQ-LINEAGE-001, REQ-NFR-004)
>
> `a_squash_has_the_links_of_all` was red in 12 of 80 runs. A round lists the queue, reads transcripts, and then asks whether the worktree is busy. When the rebase ended in between, the round had its amends and not its own event.
>
> **Decision.** The four rules of §5.1 ("Git can end the rebase while a round is at work"). The second listing alone is not enough: the round leaves the amends, and the next round of the same turn takes the event of the rebase without them. A command that reads meets the same thing without any race inside a round. Beside them: a pair whose new commit is gone stays as long as that commit's own event does, what leads to the same commit as a held pair is held with it, and what the ledger has is copied at once, whatever keeps the old commit of a pair (D56 let the pair wait uncopied when that commit had failed, had no room or belonged to a busy worktree). And a hook's drain that left something alone gives `lock` back before its next round. Without that, a finished rebase waits for as long as commits keep coming elsewhere, and so does an event that failed.
>
> Every one of these waits ends by itself when what it waits for never comes (the owner's architect made that the condition): after a round, a minute, three drains or a day. The property is `EveryWaitEnds`.
>
> **Alternatives.** *Ask before the listing whether a worktree is busy, and once more after it:* a whole rebase fits between the two questions, because a round reads transcripts there. *A worktree that was busy counts as busy for the rest of the turn:* it keeps the promises, but the turn may never end. *Give `lock` back only when a round left nothing without room:* two agents that write on keep the turn open. *Each later round takes again what an earlier one left:* every promise holds, but what the drain had put aside has to come back, and an event that failed still waits for the end of the turn. *Decide the own event of a temporary commit last, after all that says what the new commit will have:* no temporary origin is left in the end, but the new commit lacks a session for up to a day, against the bound of §5.4. *Leave it:* a squash can say that it comes from a commit that nobody ever saw, and after a stop or an `exec` line a session is lost for good.

### The steps for the implementer

| # | Where | What |
|---|---|---|
| 7.1 | `crates/cli/src/drain/queue.rs`, `Queue::list` | Each listing remembers the names that it saw, as `First` does it for the first look (`see`, `has`, its bound included). `First` can be used for both |
| 7.2 | the same, new function | Lists the names once more, opens those files that the last listing did not see, and returns the worktrees of the `rewrite` events among them, and of those `commit` events whose commit one of the round's rewrites names, as old or as new (or one that an earlier round of the turn handled and that can go now). When the directory cannot be listed, or one of these files cannot be read, every worktree counts. It changes nothing else in `Queue`: the next `list` finds these files as new ones |
| 7.3 | `crates/cli/src/drain/round.rs`, after `standings` and before `sorted.worktrees` | Calls it when the round has a rewrite whose standing is neither `Busy` nor `Failed`, or when a rewrite that an earlier round handled can go now (`Chains::passing` is not empty). Gives the core the worktrees (`late`) |
| 7.4 | `queue.rs`, `keep` | For a reader: a later rewrite is opened there already, for its pairs. Its worktree is remembered as well and goes into `late` of every round. (The command has `lock` by then, so nobody deletes that rewrite meanwhile.) The same for a later `commit` event whose commit a rewrite names that the command does take |
| 7.5 | `crates/core/src/drain/queue.rs`, `Carried` | One new field: the worktrees of which nobody could say how they stand. `for_next_turn` keeps it. (The set for the turn, if it is built already, can go. It does no harm) |
| 7.6 | `round/commits.rs` (`Sorted::answer`) and `round/rewrites.rs` (`sort_rewrites`) | One function for both says how an event stands: `Busy` when its worktree is in `late` or in that field, whatever the shell says, and otherwise what the shell says. The worktree of a `Failed` event goes into the field |
| 7.7 | `round/rewrites.rs`, `Chains::left` | A handled rewrite of a worktree that counts as busy in this round stays, whatever its age |
| 7.8 | `round/rewrites.rs`, `left_rewrites`; `chains.rs`, `resting` | `own-event`: beside the commits with a note, `left_rewrites` passes on those whose own event stays: `chains.open`, and the commits of the round whose fate is `Waiting`, `Postponed` or `Kept`. `resting` counts the rewrites that lead to one of `around.kept` among those that wait, or a queue with only such events is never quiet |
| 7.9 | `round/rewrites.rs`, `hold_rewrites` | `squash-stays`: the rewrites that are held for the drain (`failed`) are taken with their squashes: `with_squashes` in the place of `with_later`. All of them are `Fate::Kept`, and `note_chains` holds them, as it does with every rewrite that is kept |
| 7.10 | the same, and `needed`, `copy`; `round/decision.rs`, `Weighed::answer` | `copied-at-once`: before `hold_rewrites` sets fates, remember which rewrites have none. These are what the round copies. One that has a fate of its own by then (`Busy`, `Failed`) is not copied, as today. `needed` splits the batch by that set, and no longer by "has a fate", so a held rewrite counts as handled now. `copy` takes that set. A held rewrite keeps the fate that `hold_rewrites` gave it (`Kept`, `Postponed`, `Waiting`), the others get theirs as today: `fates.entry(..).or_insert(fate)`, and no held one goes into `chains.passing`. `finish.rs` and `Settled::judge` stay as they are |
| 7.11 | `crates/cli/src/drain.rs`, `rounds` | `turn-ends`: when `goes_on` and `carried` has left something alone (`Carried::done` is not empty, a small method), do what is done for a waiting command: `gave_way`, `for_next_turn`, return. The same at the `continue` after `pack`. A reader (`Purpose::Answer`) goes on as today |
| 7.12 | `crates/core/src/drain/queue.rs`, `for_next_turn`, `is_waiting`, `has_waited` and `batch` | These keep their place over the turns as well: what is in `done` and is no failure, the commits in `unreached`, and `chains.passing`. They go into a set of their own beside `placed`, because `is_handled` takes what is in `placed` for decided when `tried` cannot be read. `is_waiting` and `has_waited` ask both sets. `batch` does not count a session's event that has a place, as it does not count such a commit |

Easy to miss:
- **Step 7.11 leaves some steps of round 6b to a command that reads.** From then on the drain of a hook never has another round in the same turn after something stayed. A command that reads has, because it does not give way. So steps 1 to 3 and 5 of round 6b (what a later round of the turn knows of an event that stays) and step 7.9 matter for that command only. They have to stay, because without them its answer costs a link (`Unwritten`, 14 steps without `fold-again`, `PausedFull`, 17, `NamedFull`, 17). A test of theirs through the program needs a command that reads, or it can no longer fail. In the core two rounds with the same `Carried` do it, as the table of round 6b has them.
- Step 7.3, the second condition. The round of order 5 has no rewrite of its own.
- Step 7.6, `Failed`. Some events of a worktree are out of the drain then, and new ones are not.
- Step 7.5, the drain and not only the turn. What failed is not tried again after the drain gave way (33 steps, `Onto`).
- Steps 7.11 and 7.12 belong together. Today the next round of a turn does not count what the round before it left. With 7.11 alone a new turn counts all of it again: 10,000 such events fill it, the drain stalls, and nobody behind them is read for as long as they stay.
- Step 7.10: when the ledger cannot be written, a held rewrite that needs records fails like any other. One that waits for a transcript does so today.
- By reading, steps 7.9 and 7.10 change no test. The three rows of `a_rewrite_waits_while_its_old_commit_cannot_be_decided` start with an empty ledger, so there is nothing to copy, and in the row "failed" of `a_temporary_commit_is_recorded_for_a_pair_that_is_not_at_hand` the rewrite has failed itself.

### Property tests

| Promise | Test | What it does |
|---|---|---|
| `NoTemporaryOrigin`, `NoSessionIsLost`, `EachIsAnOrigin`, `NoTemporaryIsLinked` | `crates/core/tests/drain/rewrites.rs`, new: `the_pairs_of_a_rebase_give_the_same_links_in_any_rounds` | Draws a shape of `Table` and lets Git go on between any two of these: the listing, the two questions, the end of the round. Drains and readers begin at any moment, give way, are killed, get no answer, and one commit fails, waits or has no room. At the end one more drain. The links of the commits that are there are those which a single drain makes after the rebase. One difference is allowed: a commit's own link is not added when a copied one of the same session is there already |
| the same, with real Git's order and no timing | `crates/cli/tests/cli/drain/rewrites.rs`, new: `a_rebase_that_ends_at_any_call_of_a_drain_gives_the_same_links` | The fake machine: `Disturbed::before_call` does the rest of Git's steps (move the branch, write the event, remove the directory) just before call n of the drain, for every n. This is the test that is red on today's code without timing. A drain follows, and the links are compared as above |
| `EveryWaitEnds` | `crates/core/tests/drain/rewrites.rs`, new: `every_wait_ends_when_a_hook_never_tells` | The first test of this table with one event that is never written, or one commit that can never be decided. A minute, then a day pass between drains. After four drains the queue is empty, but for what is set aside. By hand, one row for each wait: the own event of the new commit is not there; it is there and waits, and its day ends; one pair of a squash is held until its commit is set aside; a worktree that nobody could ask about; two temporary commits whose pairs lead to each other |
| `NoEventIsHeldUp` (`RebaseOver`, `RoomOver`, `BrokenOver`) | `crates/core/tests/drain/held_up.rs`: `no_event_is_held_up` | More to draw: commits that come before every look, a rebase that ends at some round, a transcript that nobody can read, with a second drain. The events of that worktree are decided, and the one that failed is set aside, within a number of turns that depends on the queue at that moment |
| `WhatIsLeftEndsTheTurn` | `crates/cli/tests/cli/drain/turns.rs`, new: `what_a_round_leaves_alone_ends_the_turn` | One row for each reason: a busy worktree, a transcript that cannot be read, the pause, a state file that cannot be written. A commit comes before the look of every round. `lock` is free before the next round, and a second drain gets it there. A row for a reader: it goes on |
| `list-again` | `crates/core/tests/drain/rewrites.rs`, by hand: `a_rewrite_that_came_after_the_listing_makes_its_worktree_busy`, `a_rewrite_that_was_handled_stays_while_its_worktree_is_busy` | Two worktrees: only the events of the one with the new rewrite are kept. An amend as well as a rebase, and the own event of a new or an old commit, which came to the queue before the rewrite but not to the listing |
| `unsure-stays` | the same: `a_worktree_that_nobody_could_ask_about_is_left_alone_for_the_drain` | Two rows: `Failed`, and `Failed` and then a turn |
| `later-counts` | `crates/cli/tests/cli/drain/readers.rs`, new: `a_reader_leaves_a_worktree_alone_whose_rewrite_came_later` | Order 4 |
| `own-event` | `crates/core/tests/drain/chains.rs`, new: `a_pair_stays_with_the_event_of_its_new_commit` | Order 7, with rows for a commit that failed, that waits and that has a note |
| `squash-stays` | `crates/core/tests/drain/rewrites.rs`, new: `a_squash_is_held_together` | Orders 8 and 9: B or T is left alone, because its worktree was busy in the round before or because it cannot be decided, and a second round comes in the same turn. Then the reason goes, and one more drain gives the links of a drain that met no failure |
| `copied-at-once` | the same, new: `the_pairs_of_a_commit_that_waits_are_copied_at_once` | Orders 10, 11 and 13. Rows: Git has no answer for A, no room, pause, busy worktree. B is linked to agent 1, T has the marker of agent 1, S has none, and the pairs are A to T, T to S and at the end A and B to S. After the first round S has the session from B alone, T has no link, and all three rewrites are still there. When A can be decided, S gets A's session from A, and the queue is empty. With a second link of A in the ledger from the start, S has that one after the first round, too |
| `SessionsComeAtOnce` | `crates/core/tests/drain/bound.rs`: `a_temporary_commit_changes_no_session` | It is there and stays as it is |
| `QuietQueueIsDecided` (`RebaseFull`, `UnwrittenFull`) | `crates/core/tests/drain/turns.rs`, new: `what_waits_in_a_full_batch_keeps_its_place_over_turns` | A full batch of events of a busy worktree, of sessions that the pause keeps, of commits with a note, or of handled rewrites whose new commit is gone, and every round gives way |
| The test that found it | `install::rewritten::a_squash_has_the_links_of_all`, 200 times | As in the packet |

### Lines for `verification/models.txt`

```
fast verification/models/drain/Drain.tla Drain.cfg 80000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded WhatIsLeftEndsTheTurn NoCommitFailsForAnother ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Drain.tla Drain.news.cfg 68000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits QuietQueueIsDecided ADrainIsBounded WhatIsLeftEndsTheTurn NoCommitFailsForAnother ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Drain.tla Drain.files.cfg 143000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded WhatIsLeftEndsTheTurn NoCommitFailsForAnother ADrainEnds EveryEventIsDecided NoEventIsHeldUp
full verification/models/drain/Drain.tla Drain.ends.cfg 409000 TypeOK WhatIsLeftEndsTheTurn ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Rewrites.tla Rewrites.cfg 293000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
fast verification/models/drain/Rewrites.tla Rewrites.ends.cfg 77000 TypeOK EveryWaitEnds
fast verification/models/drain/Rewrites.tla Rewrites.reads.cfg 174000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
full verification/models/drain/Rewrites.tla Rewrites.batches.cfg 852000 TypeOK SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
full verification/models/drain/Rewrites.tla Rewrites.full.cfg 3617000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
full verification/models/drain/Rewrites.tla Rewrites.reads.batches.cfg 3834000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
full verification/models/drain/Rewrites.tla Rewrites.reads.full.cfg 1888000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
full verification/models/drain/Rewrites.tla Rewrites.twice.cfg 146000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
full verification/models/drain/Rewrites.tla Rewrites.two.cfg 4677000 TypeOK NoTemporaryOrigin NoTemporaryIsLinked SessionsComeAtOnce NoSessionIsLost EachIsAnOrigin QuietQueueIsDecided ADrainIsBounded OneWriter
```

## What changed

- `verification/models/drain/Rewrites.tla`: new, with its configurations.
- `verification/models/drain/Drain.tla`: the rules `found-for-first` and `turn-ends`, and the promise `WhatIsLeftEndsTheTurn`. The scenarios `NamedBusy`, `NamedTwice`, `NamedFull`, `RebaseFull`, `RebaseOver`, `RoomOver`, `BrokenOver` and `AmendTwice`, and a command that reads in `PausedFull`, `Unwritten`, `UnwrittenEver` and `UnwrittenFull`. A round can miss a rewrite that comes after its listing, a worktree counts as busy by the rules of part 2, and all that waits keeps its place over turns. The header says all of this, with new rows of changes that bite.
- `verification/models/drain/Drain*.cfg`: all six name the fourteen rules and ask the new promise, and all have new scenarios or a command that reads in older ones. `Drain.broken.cfg` is new, for `BrokenOver` alone, because `Drain.ends.cfg` took three times as long with it.
- `verification/models/README.md`: the rows of `Rewrites.tla`, and new promises, scenarios and test names in those of `Drain.tla`.
- This report.

## Evidence

TLC 2.19 from the dev shell, two workers, other builds on the machine.

| Configuration | Gate | Distinct states | Depth | Time | Result | States in round 6b |
|---|---|---|---|---|---|---|
| `Drain.cfg` | fast | 80,205 | 66 | 68 s | no error | 78,630 |
| `Drain.news.cfg` | fast | 68,290 | 146 | 63 s | no error | 43,564 |
| `Drain.files.cfg` | fast | 143,780 | 112 | 89 s | no error | 121,387 |
| `Drain.ends.cfg` | full | 409,652 | 253 | 21 min 57 s | no error | 236,888 |
| `Rewrites.cfg` | fast | 293,132 | 82 | 37 s | no error | new |
| `Rewrites.ends.cfg` | fast | 77,314 | 69 | 12 s | no error | new |
| `Rewrites.reads.cfg` | fast | 174,726 | 51 | 17 s | no error | new |
| `Rewrites.batches.cfg` | full | 852,809 | 98 | 2 min 17 s | no error | new |
| `Rewrites.full.cfg` | full | 3,617,055 | 102 | 12 min 27 s | no error | new |
| `Rewrites.reads.batches.cfg` | full | 3,834,042 | 104 | 10 min 45 s | no error (as rb.reader: the same constants and promises) | new |
| `Rewrites.reads.full.cfg` | full | 1,888,130 | 84 | 4 min 9 s | no error | new |
| `Rewrites.twice.cfg` | full | 146,270 | 117 | 34 s | no error | new |
| `Rewrites.two.cfg` | full | 4,677,534 | 115 | 12 min 1 s | no error | new |

The three new ones of the fast gate take 66 seconds together, and the six new ones of the full gate 42 minutes. The seven of `Drain.tla` take 4 minutes in the fast gate and 22 minutes in the full one. If the full gate has to be shorter, take shapes out of `Rewrites.two.cfg` first. Only `OneWriter` needs two drains at once, and any one shape shows it.

**One by one, outside the configurations.** 

| What | Distinct states | Result |
|---|---|---|
| Who made which commit: every answer for the temporary commits, the squash and the old ones that no drain has decided yet. No fault | squash in place: ?; onto another base: ?; two temporary commits: ? | every promise holds |
| The same with one fault, and fewer answers: a temporary commit always has a session. (With the rules of 18:06 the second of these found order 13) | squash in place: 5,482,393, depth 90; onto another base: 2,123,570, depth 79; two temporary commits: ?; with a stop: ?; with an `exec` line: ?; amended afterwards: ? | every promise holds |
| Two faults, in `ByAnother`, `StopByAgent`, `Onto`, `HandedOver`, `Quit` and `Abort` | 1,687,126, depth 100 | every promise holds |
| Two drains that hooks started, all seventeen shapes | ? | every promise holds |
| Full batches and one fault. In the shapes whose temporary commit has a session of its own the two promises about such commits are left out (D56, point 6) | a hook's drain, `Squash`, `Stop`, `Again`, `Before` and `Fresh`: ?; ten more: ?; a command that reads, these ten: 955,411, depth 91 | every promise holds |
| Rounds that have no room for all, with a second rebase (`Twice`), the promises of `Rewrites.batches.cfg` | ? | every promise holds |
| One fault, and listings that miss what came while they ran, all seventeen shapes | ? | every promise holds |
| A commit that comes twice, so that pairs lead in a circle (as Git makes it, and with two temporary commits that lead to each other), with one fault | ? | every promise holds |
| The same with `EveryWaitEnds` | ? | holds |
| `EveryWaitEnds` for a command that reads | ? | holds |
| `EveryWaitEnds` in eight more shapes | ? | holds |

The alternatives in the text for DECISIONS were tried in the first version of the model, with eleven shapes and three rules: every promise holds when a worktree that was busy stays so for the turn (485,224 states, and 620,048 with one fault), and when each later round takes again what an earlier one left (551,889, and 646,019 with one fault).

**Without one of the rules** (one shape after the other; the number is the length of the trace, a dash means that the promise holds there).

| | promise | `Squash` | `ByAgent` | `ByAnother` | `Chain` | `Stop` | `StopByAgent` | `Onto` | `Exec` | `Again` | `Before` | `Fresh` | `FreshByAgent` | `FreshByOther` | `HandedOver` | `Amended` | `Quit` | `Abort` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| without any of the seven | `NoTemporaryOrigin` | 15 | 15 | 15 | 16 | 15 | 15 | 14 | – | 15 | 16 | 15 | 15 | 15 | 15 | – | – | – |
| without any of the seven | `NoTemporaryIsLinked` | – | 15 | 15 | 16 | – | – | 14 | – | – | – | – | 15 | 15 | 15 | – | – | – |
| without any of the seven | `NoSessionIsLost` | – | – | – | – | 20 | 20 | – | 19 | 28 | 18 | – | – | – | – | – | 24 | – |
| without `list-again` | `NoTemporaryOrigin` | 15 | 15 | 15 | 16 | 15 | 15 | 14 | – | 15 | 16 | 15 | 15 | 15 | 15 | – | – | – |
| without `list-again` | `NoTemporaryIsLinked` | – | 15 | 15 | 16 | – | – | 14 | – | – | – | – | 15 | 15 | 15 | – | – | – |
| without `list-again` | `NoSessionIsLost` | – | – | – | – | 20 | 20 | – | 19 | 32 | 18 | – | – | – | – | – | 25 | – |
| without `turn-ends` | `NoTemporaryOrigin` | 33 | 33 | 33 | 34 | – | – | 32 | – | 33 | 41 | 42 | 42 | 42 | 41 | – | – | – |
| without `turn-ends` | `NoTemporaryIsLinked` | – | 33 | 33 | 34 | – | – | 32 | – | – | – | – | 42 | 42 | 41 | – | – | – |
| without `later-counts` (a reader) | `NoTemporaryOrigin` | – | 28 | 29 | 29 | – | – | 28 | – | – | – | – | 29 | 29 | 16 | – | – | – |
| without `later-counts` (a reader) | `NoTemporaryIsLinked` | – | 16 | 16 | 17 | – | – | 15 | – | – | – | – | 16 | 16 | 16 | – | – | – |
| without `later-counts` (a reader) | `NoSessionIsLost` | – | – | – | – | 21 | 21 | – | 20 | 26 | 19 | – | – | – | – | – | 19 | – |
| without `unsure-stays` (one fault) | `NoTemporaryOrigin` | 34 | 34 | 34 | 35 | – | – | 33 | – |  |  |  |  |  |  |  | – | – |
| without `unsure-stays` (one fault) | `NoTemporaryIsLinked` | – | 34 | 34 | 35 | – | – | 33 | – |  |  |  |  |  |  |  | – | – |
| without `own-event` (one fault) | `NoSessionIsLost` | – |  |  |  | – |  | – |  |  |  |  |  |  |  |  | 26 | – |
| without `own-event` (one fault) | `EachIsAnOrigin` | – |  |  |  | – |  | – |  |  |  |  |  |  |  |  | 41 | – |
| without `squash-stays` (a reader, full batches, one fault) | `NoTemporaryOrigin` | 43 |  |  |  | – |  |  |  | 43 | 43 | 50 |  |  |  |  |  |  |
| without `copied-at-once` (one fault) | `NoTemporaryOrigin` |  | – | – | 28 |  | – | – |  |  |  |  | 28 | 25 | 15 |  |  |  |
| without `copied-at-once` (one fault) | `NoTemporaryIsLinked` |  | – | – | 16 |  | – | – |  |  |  |  | 15 | 15 | 15 |  |  |  |
| without `copied-at-once` (one fault) | `SessionsComeAtOnce` |  | – | – | – |  | 15 | – |  |  |  |  | 15 | 15 | – |  |  |  |

**Changes that bite in `Rewrites.tla`** (each in a copy, never in the clone; those that take a way out away are in the first section).

| Change | Fails | Trace |
|---|---|---|
| The second listing comes before the question whether the worktree is busy | `NoTemporaryOrigin` | `Onto`, 15 |
| The second listing comes before the question whether the worktree is busy | `NoSessionIsLost` | `Before`, 19 |
| It comes after that question and before the one what is reached | `NoSessionIsLost` | `Before`, 19 |
| Only the event of a rebase counts in it, and no amend (the second with `Torn`) | `NoSessionIsLost` | `Before`, 18 |
| Only the event of a rebase counts in it, and no amend (the second with `Torn`) | `NoTemporaryOrigin` | `ByAnother`, 16 |
| Only rewrites count in it, and not the own event of a commit that one of the round names (`Torn`) | `NoTemporaryIsLinked` | `ByAnother`, 16 |
| Only rewrites count in it, and not the own event of a commit that one of the round names (`Torn`) | `NoTemporaryOrigin` | `ByAnother`, 16 |
| Of these only the event of a new commit counts, and not that of an old one (`Torn`) | `NoSessionIsLost` | `Amended`, 15 |
| For a reader only later rewrites count, and no such event (`Torn`) | `NoTemporaryIsLinked` | `ByAnother`, 17 |
| It is compared with what the round takes, and not with its first listing (a reader, `Cuts`) | `QuietQueueIsDecided` | `Quit`, 26 |
| It is made only for a rewrite that the round takes itself | `NoSessionIsLost` | `Quit`, 33 |
| A round that leaves the worktree alone lets go, by age, of what was handled before | `NoSessionIsLost` | `Quit`, 32 |
| A question without an answer makes the worktree busy for the turn, and not for the drain (`unsure-stays`) | `NoTemporaryOrigin` | `Onto`, 33 |
| For a reader a later rewrite counts only in a round that has rewrites | `NoTemporaryIsLinked` | `Onto`, 15 |
| For a reader only the later event of a rebase counts | `NoSessionIsLost` | `Quit`, 19 |
| For a reader only the later event of a rebase counts | `NoTemporaryOrigin` | `Onto`, 27 |
| Git removes the directory before it runs `post-rewrite rebase` | `NoTemporaryOrigin` | `Onto`, 13 |
| Git removes the directory before it runs `post-rewrite rebase` | `NoSessionIsLost` | `Exec`, 19 |
| What a turn left has no place beside the next batch (`Cuts`) | `ADrainIsBounded` | `Abort`, 27 |
| Events are deleted before the ledger is written | `NoSessionIsLost` | `Amended`, 11 |
| The events of a round are deleted in the other order | `NoTemporaryOrigin` | `Onto`, 24 |
| A round goes on as if the ledger had been written | `NoSessionIsLost` | `Amended`, 13 |
| A commit that nothing reaches is dropped at once | `NoSessionIsLost` | `Amended`, 14 |
| It is never dropped | `QuietQueueIsDecided` | `Abort`, 26 |
| A pair whose new commit is gone is done at once | `NoSessionIsLost` | `Quit`, 16 |
| It does not stay for a note of that commit | `NoSessionIsLost` | `Quit`, 17 |
| It stays whatever its age | `QuietQueueIsDecided` | `Abort`, 27 |
| What leads to a pair that stays does not stay with it | `NoSessionIsLost` | `Again`, 21 |
| What leads to a pair that stays does not stay with it | `EachIsAnOrigin` | `Again`, 36 |
| A pair is copied, and goes, although the event of its old commit failed | `NoSessionIsLost` | `Amended`, 15 |
| It goes although its old commit waits for a transcript | `NoSessionIsLost` | `Amended`, 15 |
| It goes although its old commit had no room in the round | `NoSessionIsLost` | `Amended`, 15 |
| It stays, and the others that lead to the same commit go | `NoTemporaryIsLinked` | `Onto`, 24 |
| It stays, and the others that lead to the same commit go | `NoTemporaryOrigin` | `Exec`, 22 |
| A pair is copied at once when its old commit failed, and not when it had no room | `NoTemporaryIsLinked` | `FreshByOther`, 15 |
| A pair is copied at once when its old commit failed, and not when it had no room | `NoTemporaryOrigin` | `HandedOver`, 15 |
| The other way round | `NoTemporaryIsLinked` | `FreshByAgent`, 15 |
| The other way round | `NoTemporaryOrigin` | `HandedOver`, 15 |
| The own event of a temporary commit waits for that of the commit that it leads to (a step is decided last) | `SessionsComeAtOnce` | `ByAnother`, 15 |
| What only a temporary commit has of its own is not recorded | `SessionsComeAtOnce` | `StopByAgent`, 15 |
| What only a temporary commit has of its own is not recorded | `NoSessionIsLost` | `StopByAgent`, 18 |
| No commit counts as temporary | `NoTemporaryIsLinked` | `Onto`, 14 |
| No commit counts as temporary | `NoTemporaryOrigin` | `Onto`, 14 |
| A temporary commit is an origin also when a real one is known | `NoTemporaryOrigin` | `Exec`, 14 |
| Only a commit that a pair names directly is an origin | `EachIsAnOrigin` | `Exec`, 22 |
| A chain is not followed inside a batch | `NoSessionIsLost` | `Quit`, 18 |
| A drain goes on while it has left something of a busy worktree | `ADrainIsBounded` | `Abort`, 27 |
| A drain works without the lock | `OneWriter` | `Before`, 6 |
| An event that is gone is still known to be old | `TypeOK` | `Before`, 10 |

**Changes that bite in `Drain.tla`.** The 123 runs of rounds 5 to 6b were made once more on the model with its fourteen rules. **Twelve did not break their promise any more at first.** They change what a later round of the same turn knows of an event that stays, and with `turn-ends` the drain of a hook has no such round. A command that reads still has. So in `Unwritten`, `UnwrittenEver`, `UnwrittenFull` and `PausedFull` it can be the one that drains now, and in the new scenario `NamedFull` it always is. There they break it again. (For one of them `NamedFull` takes the place of `UnwrittenPaused`.) See the first point under "Easy to miss" for what that means for the program. The others break what they broke, with the same length or a step or two of difference (`FullBatch`: 66, before 59). Four were never to break a promise, and do not. New are these:

| Change | Scenario | Promise that breaks, steps |
|---|---|---|
| Without `turn-ends` | `RebaseOver` | `NoEventIsHeldUp` 117, `WhatIsLeftEndsTheTurn` 11 |
| Without `turn-ends` | `BrokenOver` | `NoEventIsHeldUp` 119 |
| After a round that left something without room the turn goes on (`turn-ends` for the others only) | `RoomOver` | `NoEventIsHeldUp` 169 |
| The same | `UnwrittenFull` | `WhatIsLeftEndsTheTurn` 11 |
| What a busy worktree keeps has no place in the next turn | `RebaseFull` | `QuietQueueIsDecided` 56, `NoEventIsHeldUp` 73 |
| A commit that nothing reaches yet has none | `RebaseFull` | `QuietQueueIsDecided` 57 |
| The event of a session whose state file cannot be written has none | `UnwrittenFull` | `NoEventIsHeldUp` 39 |
| Without `found-for-first` | `NamedBusy` | `NoEventIsHeldUp` 34 |
| The same | `NamedTwice` | `NoEventIsHeldUp` 34 |

The program does one thing in another way than the model: no round folds an event again, and the drain carries the folded state to the later rounds of its turn (steps 1 to 3 of round 6b). In a copy that does the same every promise holds in the scenarios of `Drain.files.cfg` (144,962 states) and of `Drain.news.cfg` (68,290).

## Not done / known gaps

- No test was run and no code was changed. That the program does what the traces say is by reading: `drain.rs`, `round.rs`, `standing.rs`, `queue.rs`, `chains.rs`, `round/rewrites.rs`, `round/decision.rs`, `round/finish.rs`. The red test of the packet, first point of its order of work, is the implementer's.
- `Rewrites.tla` has one worktree, one rebase (two in `Twice`) and at most two temporary commits. It takes it as given which commits are temporary, so the limits of 5.4 about the reflog are not in it.
- Two faults were looked at in six shapes only (in the table above). They showed no new order. Twice the bookkeeping of the promises was wrong with two faults, and once the bound for the rounds of a drain. That one is now the number of events, and one more for each round without room for a transcript. With no fault it is stricter than before.
- **A pair whose old commit belongs to another worktree that is busy** (one of the reasons in step 7.10) is by reading. `Rewrites.tla` has one worktree. The program treats the reasons alike (`held_by`).
- **The place of what a pause keeps** (step 7.12) no scenario shows. In `PausedFull` the pause ends, and every promise holds without it. The argument and the code are those of an unwritten state file, for which `UnwrittenFull` shows it.
- **Two worktrees with one chain** I only thought through: an amend in one worktree, then a rebase of the same branch in another. What leads to a pair that stays, stays in any worktree, so the chain holds together. What is left is a case of the known limit "An old pair without a note": the amend is older than a minute, its new commit has no event any more, and the whole rebase comes to the queue between the listing and the end of the round. The second listing counts for the worktree of the rebase and not for that of the amend.
- `git am` and cherry-pick sequences have no amends of their own on the way, and their end has no event of pairs that says more. They are left out, and the header says so.
- `BrokenOver` begins with an event for which one drain has failed already, and has two drains. A third one gives up at once in the model. In the program it waits up to 10 seconds for a `lock` that is free after every round now.
- The model says nothing of how often the race comes. In your runs it was 12 of 80 and 6 of 12.

## Needs a decision

1. **`turn-ends` with steps 7.11 and 7.12**, in place of "busy for the rest of the turn". It is what makes your condition true, and it is a change of the drain's loop beyond the rebase. I recommend it. Without it, rule 2 of (a) has to say "until the turn ends", and a finished rebase and a failed event can wait for as long as commits keep coming elsewhere.
2. **(i), "in name order"**: a word in 5.1 for what the program does.

3. **A listing that misses an event.** The words "or the `commit` event of a commit that one of the round's rewrites names" in (a), 7.2 and 7.4 are only for a listing that ran while Git went on and missed that one event (the third case of order 12, and order 14). I recommend to take them: the second listing opens those files anyway, and order 14 loses a session for good. If you leave them out, both belong to the known limits of 5.1 and 5.4, and the model has to say so.
4. **Order 12 as a known limit**, with the words of (h).

Taken as decided: order 6 stays a limit with the words of (d), and orders 10, 11 and 13 are closed by step 7.10, because it is cheap in your sense.

## Out-of-scope observations

- **A commit that is set aside does not take its pairs along.** `set_chains_aside` follows only rewrites. When a commit fails for the third time, its event goes to `events/failed/`, and the next drain copies its pairs without its sessions and deletes them. When `repair` puts the commit back later, its links are recorded for the old commit, and the new one never gets them. 5.1 says of rewrites that a chain is set aside together "so that `repair` puts back a chain that can still pass its links on". The same reason holds here. It needs a commit that fails in three drains and was amended or rebased meanwhile. The program does so today.
- 5.1 says that a pair whose new commit is gone is "done at once ... when the queue holds the rewrite that replaced the new commit". That is right only as long as this rewrite is handled in the same round or later. In order 1 it had been handled before. The rules see to that, so the sentence can stay.
- The known limit "An old pair without a note" needs no kill. A round that lasts longer than a minute does it too (`Quit`, 25 steps), and so (c).
- `Drain.tla` and the program differed in one point that no promise showed: in the model a later round of the turn looked again at the events of a busy worktree, and the program puts them aside for the turn. The model follows the program now.

## Round 6: the state file of a session cannot be written (M7-5, item 128)

**1. The fault, in words** (`Unwritten`, 13 steps, with the rules as they stand today; nothing is killed and every transcript can be read).
- The turns of two sessions S and Z ended, and each made a commit whose marker names nobody. The register knows of S only by its event. A round has room for one transcript.
- Round 1 reads and stores S. Z has no room, so the commits wait. Then the state file of S cannot be written: its event fails, and a try is counted.
- Round 2 does not take S's event again, and no file says where S works. It reads Z and decides both commits. For S's commit it knows nobody, so that event goes, although the store has the transcript with the call.

No capture has to fail for this. `NoLinkIsOverlooked` and `NoEventIsLost` fail. The same happens after a pause (`UnwrittenPaused`, 18 steps). A paused drain keeps the event of a session, and its state file cannot be written. Then somebody resumes, the agent commits, and the next round of the same drain decides that commit without the session. No event failed there, so a cure that hangs on a failure does not reach it.

**2. The rule.** Two sentences for §5.1, at the end of "What the drain does with what it cannot handle":

> "Besides the `session` events that it takes, every round folds those that an earlier round of the drain took and that are still in the queue [...] When the state file of a session cannot be written, the events of that session stay in the queue and no try is counted, also when its capture failed in the same round, because nothing is wrong with them [...]"

The whole text, with what stands between them, is below under "Text for the specification". In the model they are `fold-again` and `unwritten-stays`.

**3. The cures compared.** Each was checked with all seventeen promises in the seven scenarios in which the state file of a session with an event cannot be written, once or never again. The number after a scenario is the length of the trace, and in the last column the number of states.

| Cure | What fails | Where all seventeen hold |
|---|---|---|
| None (today) | `NoLinkIsOverlooked`: `Unwritten` 14, `UnwrittenEver` 14, `UnwrittenTurns` 15, `UnwrittenFull` 21. `NoEventIsLost`: the same four, and `UnwrittenPaused` 18. `NoEventLeavesUnfolded`: `UnwrittenEver` 38, `UnwrittenFull` 41, `UnwrittenBusy` 33 | `UnwrittenTold` 138 |
| A, "unread" | `NoCommitFailsForAnother`: `Unwritten` 13, `UnwrittenEver` 13, `UnwrittenTurns` 15, `UnwrittenPaused` 14, `UnwrittenFull` 12, `UnwrittenTold` 14. `NoEventIsLost`: `UnwrittenPaused` 18, `UnwrittenEver` 49. `QuietQueueIsDecided`: `UnwrittenEver` 42. `NoEventLeavesUnfolded`: `UnwrittenEver` 38, `UnwrittenFull` 53, `UnwrittenBusy` 33 | nowhere |
| A without a counted try | `EveryEventIsDecided` and `NoEventIsHeldUp`: `UnwrittenFull` 47 | `Unwritten` 4,928, `UnwrittenEver` 3,951, `UnwrittenTurns` 59,956, `UnwrittenPaused` 4,437, `UnwrittenBusy` 4,908, `UnwrittenTold` 116 |
| B with a counted try | `NoEventLeavesUnfolded`: `UnwrittenEver` 38, `UnwrittenFull` 44, `UnwrittenBusy` 33. `NoLinkIsOverlooked` and `NoEventIsLost`: `UnwrittenEver` 51 and 49, `UnwrittenFull` 53 and 54. `QuietQueueIsDecided`: `UnwrittenEver` 42 | `Unwritten` 6,481, `UnwrittenTurns` 72,514, `UnwrittenPaused` 4,736, `UnwrittenTold` 138 |
| The event stays, and nothing is folded again | `NoLinkIsOverlooked`: `Unwritten` 14, `UnwrittenEver` 14, `UnwrittenFull` 19. `NoEventIsLost`: the same three, and `UnwrittenPaused` 18 | `UnwrittenTurns` 59,956, `UnwrittenBusy` 4,908, `UnwrittenTold` 115 |
| C, the drain ends there | `EveryEventIsDecided` and `NoEventIsHeldUp`: `UnwrittenEver` 20, `UnwrittenBusy` 20, `UnwrittenFull` 21 | `Unwritten` 4,450, `UnwrittenTurns` 59,680, `UnwrittenPaused` 3,647, `UnwrittenTold` 112 |
| **B with both rules (chosen)** | nothing | `Unwritten` 4,705, `UnwrittenEver` 3,361, `UnwrittenTurns` 59,956, `UnwrittenPaused` 4,502, `UnwrittenFull` 3,058, `UnwrittenBusy` 4,908, `UnwrittenTold` 115 |

`OnlyFailuresCount` and `ADrainEnds` hold with every cure.

- **A hurts commits that have nothing to do with the session.** That is the counterexample of your message (seed 916), and the new promise `NoCommitFailsForAnother` names it. When a family writes on and its state can never be written, the commit of an idle session is set aside after three drains, although it could be decided (55 steps, in an older copy). A also leaves the case of the pause open.
- **A without a counted try** keeps every commit for the rest of the turn, as when the state files cannot be listed. That loses no link and sets nothing aside. But commits are then decided only in the round that takes the event itself. Where that round never has a place for them, because events of such sessions fill the batch, they wait for as long as the file cannot be written.
- **B as you worded it needs no memory over turns.** The event is in the queue for as long as it matters, so folding what is in the queue says the same. What a drain remembers of a state must not outlast the turn. A `purge` between two turns takes the events and the state file of a session away, and the memory brings the file back (21 steps, in a copy with a purge). A folded state that takes the place of the file also undoes what another drain wrote between the two turns (27 steps).
- **B with a counted try fails when the file can never be written.** Three drains count a try each, the event is set aside, and then nobody knows the session. Its waiting commit is decided without it. So the event has to stay. The program has the same rule (it stays, and no try is counted) in three places already: for the commits while the state files cannot be listed, for the event of a session whose state file is of a newer version, and for the pause.
- **C, which I tried beside them**: the drain ends when it cannot write a state file, as it ends when it cannot write `tried`. It is the simplest and loses nothing. But a file that can never be written then stops every drain at that place, so the events of others wait for ever.

**4. Your questions about B.**
- *Between two turns*: nothing has to be remembered. Each round goes by the queue and the files as they are then. If the event has gone, another drain has written the state file before it deleted the event (`NoEventLeavesUnfolded`). Or a purge took both away, and then the session has to stay away.
- *The later round tries the write again*: it may. It need not: a copy without it holds every promise in all twelve new scenarios (96,294 states). (That is so where each round folds the events again, as here. In the way of the table of steps it has to: see step 3, which round 6 had wrong.) The event stays in any case until the next turn or drain takes it. It must not go because of that write: Git can have refused the capture in the round in which the write failed, and then the event would go although the store lacks what it asked for (`Unwritten`, 19 steps).
- *No commit of another session waits or fails.* A commit of that session is decided when its transcript can be read or its last capture reaches past the commit. Otherwise it fails by the rule that exists for a session that cannot be read.
- *An event whose transcripts had no room* must not stay. It goes to the next round as today. If it stayed, it would never have room beside an agent that writes on (`UnwrittenEver`, `NoEventIsHeldUp`, 34 steps).
- *Kills between the writes* are in `Unwritten`, `UnwrittenFound` and `UnwrittenFoundEver`, at every point. *A file that can never be written* is in `UnwrittenEver`, `UnwrittenFull`, `UnwrittenBusy` and `UnwrittenFoundEver`.

**5. A sub-session that is gone (audit, finding 2).** There was no scenario. It is `SubGone` now. **Yes, `missing` has to count a sub-session that is gone and that has an event of its own that is tried again.** Without that the link is lost after 10 steps. With it every promise holds, `NoEventIsHeldUp` and `EveryEventIsDecided` among them (548 states). §5.2 says so already ("its file was unreadable or is missing ... and is tried again for an event of its own"), so the program is wrong here and not the text.
- It must *not* count when only the session that started it has an event. In the program the event of that session does not fail for a sub-session that is gone, so nothing is tried again. If the commit failed all the same, it would fail in every drain that sees a turn of that session end, and after three it would be set aside without need (31 steps, in a copy). With the right rule that never happens (296 states).
- When the file never comes back, the commit is set aside in the third drain, together with the sub-session's event (30 steps). That is as for a main session today, and `repair` brings both back.

**6. The extra drain (audit, finding 3).** The scenario is `Resumed`: `HeldBoth` with a commit that waits for a session Z. Z went on after its last stop, and its transcript has reached past the commit. Its `start` event is in the queue. **Yes, by the model the commit must be decided in a drain in which the busy transcripts grow.** Round 2 of M3-21 has the test so by now (your main tree, `1771889`), and that is right.
- The extra drain itself is needed. When the first round begins, the state file still says that Z stopped, so nobody looks at Z's file, and the commit waits. From round 2 on the file says that Z began. But news from the disk counts once in a drain (rule 1), and the commit has waited in this one already. So this drain can leave with the commit in the queue (21 steps). That fits the seed 3562 in the report of M3-21.
- One is enough. Each drain that did not itself take that `start` event decides the commit, although S and its sub-session write on between any two rounds. I checked that with an invariant of its own in a copy, also when the turns of S keep ending, when the `start` comes late, and when each round gives way (1,907 to 6,804 states).
- None of the suite's 3,000 cases needs that drain, as the report of M3-21 counted. So the case should be there by hand: `resumed`.

**7. What the model showed beside your questions.** The first two are taken by now and are round 6b, below. The other two are part of the steps.
- *A session that the marker of another commit names* loses a link, and no file has to fail for it (decision 2). Nobody has told of S. The marker of its first commit names S, that of its second one names nobody, and one round takes both. The round matches its commits with the sessions before it looks for S's file. So it decides the second commit without S, and the link is lost for good. The implementer of M3-21 saw the behaviour, and `can_have_made` in `overlooked.rs` excuses it.
- *A session that only a marker names, and neither of its files could be written* (decision 3). §5.1 says that a session without a file in `captured/` counts as changed. In the program one counts only when `captured/` has it and `state/sessions/` does not (`crates/cli/src/drain/news.rs`, `news`). With neither file nobody looks at it again, and a commit without a marker that waited for it is decided without it (`UnwrittenFound`, 18 steps). It takes two failures in one round: both files, or the state file and a kill before `captured/`.
- *An event that the pause kept is tried again too, and the program forgets that.* By §5.2 a commit fails when a session that can have made it cannot be read "and is tried again for an event of its own". `Round::asked` counts the events of this round and what failed in an earlier one. An event that an earlier round of the same turn kept for the pause is neither. So when capture goes on while the drain runs, a later round can decide a commit without that session (`PausedFull`, 17 steps; in the program by reading). It takes a pause that ends during a drain, a commit that the first rounds did not take, and a transcript that cannot be read just then. The model had the rule right, and now it has the scenario. It is step 5 of the table.
- *A commit that waits has to hear of a new snapshot also when the state of that session cannot be written.* The program keeps it from the commit today (`tell_commits` in `round/news.rs`), and with today's rules that is right, because the next round does not know the session. With `fold-again` it does. When those lines stay, the commit waits until its day is over although the store has all it needs (`UnwrittenTold`, 28 steps). This is step 7 of the table.

## Round 6b: what the search of a round finds

**1. The rule is in the model** (`found-for-all`; the text for §5.3 is below). A round first writes down every session that its search found, and then it matches each of its commits with the sessions once more. Without it `NamedAtOnce` and `NamedPaused` break `NoLinkIsOverlooked` (8 and 7 steps), and `NamedByAnother`, `NamedFamily` and `NamedNoRoom` break `NoEventIsLost` (11, 11 and 12).
- The fast gate has six new scenarios, all in `Drain.news.cfg`: `NamedByAnother`, `NamedAtOnce`, `NamedPaused`, `NamedNoRoom`, `NamedAmend` and `Imported`. The promises over time for `NamedFamily`, `NamedEver` and `NamedTurns` are in `Drain.ends.cfg`. `Drain.files.full.cfg` has all nine with both faults.
- The exception for this case is gone from the header. The index had none; its rows name the new scenarios and tests now.

**2. Three things had to come with it.** The model breaks a promise without any of them.
- *A found file that cannot be read counts too.* Today that is a failure of the one commit that names the session, and the others are decided without it (`NamedByAnother`, 11 steps).
- *A commit stays while the session that its marker names has no state file, because that could not be written.* Otherwise it goes with its link, and nobody finds the session again for the next commit (17 steps). It must not be counted as a try (17), and `tried` must not name it among the decided (20). My first form of this rule was too narrow. It kept only the commit whose search had found the session in this very round. `Drain.files.full.cfg` found the gap in `Recreated` (15 steps): there an event tells of the session as well. In the way of the table the narrow form loses a link (30 steps, in a copy): the commit had no room in the round that found the session, the next round knows the session from memory and searches no more, and the commit goes although the file could not be written again. So the rule asks for the file and not for the search.
- *Its `rewrite` event waits with it.* Somebody amends the commit while it stays. If the `rewrite` event goes, nothing reaches the old commit any more, so it is dropped after its minute, and with it the only one that knows the session (`NamedAmend`, 34 steps). In a copy the next commit of that session then loses its link (41).

**3. Your question about step 10: a candidate that this round has not looked at cannot come up.** After the first matching, what a round knows of the sessions (`round.states`) changes only by `add_found`. So the second matching can add only sessions that the search of this round found, and `Looker::candidates` (`crates/cli/src/drain/family.rs`) has looked at each of these with its whole family. So no second look in the same round is needed. `decision.rs` passes over a candidate without a family in silence, so step 10 has a net for it: such a commit is `Postponed`, goes to the next round, and no try is counted.

What becomes of the commits, by what the search gave:

| The search gave | The commit whose marker names the session | Another commit of the round that this session can have made |
|---|---|---|
| A file, and it was read | Decided. It waits when the transcript stops before it | The same |
| A file, but no room for it | `Postponed`, no try | The same. The next round knows the session, and reads the file for the first commit that no round has judged, whatever its size |
| A file, while capture is paused | `Kept`, no try | The same |
| A file that cannot be read, and the store has a capture | Goes by that capture when it reaches past the commit. Otherwise it waits | The same |
| A file that cannot be read, and the store has nothing | Waits as for any open session, for a day at most, no try. Today it fails and is counted | The same. Today it is decided without the session |
| Nothing; or a file that is only begun, of another session, or outside the folders | Waits (D42), as today | Decided without the session, as today (see "Not closed" in D102) |
| Nothing, because the places could not be looked at | Fails and is counted, as today | Fails with it, when it is of the same worktree and its marker names nobody (step 13). Today it is decided without the session |

Whatever the search gave: when the session has no state file and it cannot be written, the first one stays, no try is counted, and `tried` does not name it. The others go by the table, and the later rounds of the turn know the session.

**4. Decision 3 needs no step of its own.** What step 9 was for comes with point 2. The commit whose marker names the session stays undecided, so the next drain looks for the file again without any news. `news` in the shell stays as it is. Step 9 would break no promise (checked in copies), but it costs a search in every drain for each commit that waits for a session that is nowhere. D42 is against that, and `a_commit_waits_for_a_named_session_that_is_nowhere` checks it ("It is not looked for again and again", `crates/cli/tests/cli/drain/named.rs`).

**5. What stays open** is in D102 below under "Not closed", each with its steps.

### Text for the specification (rounds 6 and 6b)

The model quotes the sentences marked (q). They have to stay word for word.

**§5.1, at the end of the paragraph "What the drain does with what it cannot handle":**

> (q) "Besides the `session` events that it takes, every round folds those that an earlier round of the drain took and that are still in the queue": one that failed, one that waits for the end of a pause, one whose state file could not be written. Folding an event twice changes nothing (FORMATS §6), so every round knows where each session works that these events name, whatever became of the files. (A drain may as well carry what it folded from round to round until it gives `lock` back, because nobody else writes these files meanwhile. Then each round has to try the write again.) (q) "When the state file of a session cannot be written, the events of that session stay in the queue and no try is counted, also when its capture failed in the same round, because nothing is wrong with them"; the log gets one line, and a reader says that events wait. (q) "When the session had no state file before, a commit whose marker names it stays in the same way, and `tried` does not name that commit among the decided": perhaps nothing else tells of the session, and then the next turn or drain finds it again only through this commit (§5.3). An event whose transcripts had no room goes to the next round like any other. The next turn or drain takes what stayed again, also when a later round has written the file meanwhile (model `drain`, `NoEventLeavesUnfolded` and `NoLinkIsOverlooked`, scenarios `Unwritten`, `UnwrittenEver` and `NamedByAnother`; DECISIONS D102).

**§5.1, the paragraph on `rewrite` events**, after "... and the rewrite stays until that commit is decided, then copies the rest.":

> "It is the same with an old commit that stays because the state file of its session could not be written (model `drain`, scenario `NamedAmend`)."

**§5.1, "A drain ends"**, in the second rule, the sentence that begins "In the same way, once each":

> (q) "In the same way, once each: a session's event that is kept for the first time while capture is paused or because its state file could not be written, and a waiting commit that gives up its place in a full batch."

At the end of the third rule, after "... after a number of drains that depends on the queue alone.":

> "An event whose session's state file still cannot be written stays as well, for as long as that is so."

**§5.1, the paragraph on the commands that answer from the store:**

> "... or ends with an event whose handling failed, or whose session's state file could not be written, and that will be tried again, ..."

**§5.2, "Not without its session"**, after the first sentence. It says nothing new, but the program has both wrong:

> "An event is tried again for as long as it is in the queue, whatever keeps it there: a failure, the pause, a state file that could not be written. A sub-session whose file is gone is such a session when an event of its own is tried again, and not when only the session that started it has one, because the event of that one does not fail for it."

**§5.3, "A session that only a marker names"**, in place of "A file that is found is treated as if a `session` event had named it; the adapter still decides from the file's content whether it is that session.":

> (q) "A file that is found is treated as if a `session` event had named it, for every commit of the round and not only for the one whose marker names it, and also when it cannot be read"; when it can, the adapter still decides from its content whether it is that session. The round first writes down every session that its search found, and then it matches each of its commits with the sessions once more. That needs no second look at the files, because the search has looked at the whole family. While such a file cannot be read, the commits wait for the session as for any open one, and no try is counted. When the places could not be looked at, the commit whose marker names the session fails and is tried again. So does every other commit of that worktree in the round whose marker names nobody, because that session can have made it (§5.2, "Not without its session") (model `drain`, scenarios `NamedByAnother` and `NamedAtOnce`; DECISIONS D102).

The rest of that paragraph stays as it is ("So a commit that an agent made is captured where ..."). The sentence on the places that could not be looked at goes with the second decision below.

**FORMATS §6, `session-state`**: "folded so that the order in which they are read does not matter" gets "and neither does a repeat". The code has it, and a property test checks it (`neither_the_order_nor_a_repeat_matters`, `crates/core/tests/drain/sessions.rs`). No text says it yet, and the new rule rests on it.

**Two sentences that say what the program does already**, if you want them. The model has both.
- §5.2, "Decided again", after the sentence on a session whose agent has told nothing: "One that was captured and has no state file counts as changed too: only the marker can find it again." (Not with the text for packet M3-24, which says it as well.)
- §5.9, after "waits with it": "So does a commit whose session cannot be read and is not tried again before the pause is over, with no try counted."

### Text for DECISIONS: D102

D99 to D101 are taken or kept on `main`, so this one is D102.

> **## D102. The drain, after the model's round 6: a session's state file that cannot be written, a session that only a marker names, and a sub-session that is gone and has an event of its own (2026-12-28) — refines D33, D42, D73, D82, D88**
>
> **Found by** the implementer and the auditor of M3-21 (M7-5 item 128; `docs/plan/reviews/M3-21-audit-partial.md`, findings 1 to 3), and by the model `drain`, rounds 6 and 6b (`docs/plan/reports/MODEL-drain.md`).
>
> 1. *`fold-again`.* Besides the `session` events that it takes, every round folds those that an earlier round of the drain took and that are still in the queue. Before, a round folded only what it took. When the state file of a session could not be written, its event failed and no later round of the drain knew where the session works, so a commit without a marker was decided without it, its event went, and the link was lost for good, although the store had the transcript that shows it (`Unwritten`, 13 steps; on the released code as well). No capture has to fail for that. After a pause that ends while a drain runs it was the same (`UnwrittenPaused`, 18).
> 2. *`unwritten-stays`.* When the state file of a session cannot be written, its events stay and no try is counted, also when the capture failed in the same round. So an event of a session leaves the queue, done or set aside, only when the state file says what it said (`NoEventLeavesUnfolded`). With a counted try the event is set aside after three drains when the file can never be written, and then nobody knows the session (`UnwrittenEver`, 49). An event whose transcripts had no room goes to the next round as before.
> 3. Such an event settles something once in a drain (rule 2 of "A drain ends"), and a reader says that events wait.
> 4. A sub-session whose file is gone is one that cannot be read (§5.2) when an event of its own is tried again: without that `SubGone` loses the link (10). It is none when only the session that started it has an event, because that event does not fail for it. The commit would fail in drain after drain and be set aside without need (31).
> 5. An event is tried again for as long as it is in the queue, whatever keeps it there. The program forgot one that the pause had kept in an earlier round of the same turn, when capture went on before the next round (`PausedFull`, 17).
> 6. *`found-for-all`.* What the search of a round finds counts for every commit of the round, also when the file cannot be read. Before, a round matched its commits with the sessions and then searched, so what it found counted only for the commit whose marker names the session. Another commit of that session, whose marker names nobody, was decided without it, its event went, and the link was lost for good. No file has to fail for that (`NamedAtOnce`, 8). A found file that could not be read was a failure of the one commit, and the others were decided without the session (`NamedByAnother`, 11). Now they all wait for it as for any open session, for a day at most, and no try is counted.
> 7. When the state file of a session cannot be written and there was none before, a commit whose marker names the session stays like the events of point 2, and `tried` does not name it among the decided. Perhaps nothing else tells of the session, and then only this commit finds it again. Without that the next commit of the session loses its link (17), and when `tried` names the commit nobody looks for the session until its day is over (20). So a session with neither a state file nor one in `captured/` is looked at again, as §5.1 asks, and the news from the disk needs no rule for it.
> 8. The `rewrite` event of such a commit waits with it, as with every commit that waits. Otherwise nothing reaches the old commit any more, and it is dropped after its minute, and with it the only one that knows the session (`NamedAmend`, 34).
> 9. When the places of the search could not be looked at, the commit whose marker names the session fails, as before, and with it every other commit of that worktree in the round whose marker names nobody.
>
> **What it costs.** For as long as a state file cannot be written the events stay. Each drain then takes the lock, looks at the session's files, tries the write and puts a line into the log, and each reader says that events wait. All other events go on as always. A commit can wait for a session that it did not wait for before: one that only the marker of another commit names. It waits until that transcript reaches past it, or until its day is over.
>
> **Not closed.**
> - A state file that is there and cannot be *read* makes every due commit fail with a counted try (§5.2), whoever made it: the same harm as alternative A.
> - A session that nobody has found when another commit of it, whose marker names nobody, is decided. Its transcript is not there yet (11 steps). Or the round does not decide the commit with the name, and so nobody searches: that one lies in a worktree that is in the middle of a rebase (9), or was amended a moment ago and Git has not told of the pair yet (11). To close this, every commit without a name would have to wait in that worktree for a session that perhaps does not exist.
> - With point 9: when the commit with the name has failed, a commit that comes later in the same drain is decided without the session (17).
> - After an `import`, a kill between the state file and `tried`: a commit that waited hears nothing of the session until its day is over (`Imported` with a kill, 14). Late, not lost: the link is there by then.
>
> **Alternatives.** A, the event joins `carried.unread_states`, and in the rest of the drain no commit is decided: commits that have nothing to do with the session fail with a counted try and are set aside after three drains, and the case of the pause stays open. A without a counted try: commits that have no place in the round that takes the event wait for as long as the file cannot be written (`UnwrittenFull`, 47). A memory of the state that outlasts a turn: it brings back the state file of a session that was purged between two turns (21), and undoes what another drain wrote there (27). A counted try: point 2. C, the drain ends when it cannot write a state file, as it does for `tried`: nothing is lost, but one file then stops every event behind it, in every drain (`UnwrittenEver`, 20). For point 7: only a commit whose own search found the session in that round stays. That is too little (`Recreated`, 15): when the commit had no room in the round that found the session, it goes in the next one (30, in a copy of the way that the program takes). Or a named session with neither file counts as news in every drain: that is one search in each drain for every commit that waits for a session that is nowhere, against D42, and not needed.

(Point 9 and the third line under "Not closed" hang on the second decision below. Without it that line becomes: "A search whose places could not be looked at fails only the commit whose marker names the session. The others are decided without it (10 to 11 steps).")

### The steps for the implementer (packet M3-21, round 2, part 2)

The names are those of the clone at `c0d2f38`, which has round 2, part 1 of M3-21.

The program need not fold events again. While a drain has the lock nobody else writes `state/sessions/`. So it can carry the folded state of such a session to the later rounds of the same turn, in the place of what the file says. That says the same, and less has to change: a file that is done keeps having no place in `Queue::keep` and `batch`. I checked it in a copy in which no round folds an event again (see the evidence). The other way gives `Body::Session` events that are done back to each round only to be folded, and each round then has to read their state files too.

| # | Where (`crates/core/src/drain/`) | What |
|---|---|---|
| 1 | `queue.rs`, `Carried` | One new field: for each session whose file this turn could not write, its folded `SessionState`. **`for_next_turn` leaves it out**: the events are still in the queue, and the next turn takes them again. If it stayed, the next turn would undo what another drain wrote meanwhile (27 steps), or bring back the state file of a session that was purged (21) |
| 2 | `round/finish.rs`, `Applied::answer` | Fills it: each session in `round.changed` whose file is in `unwritten`, whatever became of its event, also while capture is paused, and also when only a marker found it. One whose file the round did write leaves it |
| 3 | `round/sessions.rs`, `Begun::answer` | Uses it: what is carried takes the place of what the file says, before the events of the round are folded. **Each session that is carried goes into `round.changed`, so every later round of the turn tries the write again.** `Round::fold` alone does not put it there: the state that it folds is the carried one already. A file that is `barred` in this round is not written over, as today. **It also notes which sessions have a state file that can be used**, before anything carried or folded is put in; step 11 asks for that |
| 4 | `round/finish.rs`, `Applied::answer` | The event of such a session, when capture is not paused: its outcome is worked out as for any other. `Postponed` stays `Postponed`. Everything else (`Settled`, `SetAside`, a failure) becomes `Fate::Kept` with one log line (`Operation::Write`, `Kind::State`, the session). It does not go into `failures`, so no try is counted |
| 5 | the same | **`carried.failed` gets the session of every event that stays and asks for a capture**: of one that step 4 keeps, when `to_store` has the session (`fail_session` does it today), and of one that the pause keeps, when it is no start (new). It stays there for the turn, also when a later round has written the file |
| 6 | `round/finish.rs`, `Round::end` | `is_unread` is true when step 4 or step 11 kept an event. One that the pause keeps still says nothing |
| 7 | `round/news.rs`, `tell_commits` | The lines go that take the unwritten sessions out of `round.states`: the next round knows them now. `a_drain_whose_states_cannot_be_written_ends` has to stay green without them |
| 8 | `round/candidates.rs`, `missing` | Goes over `family.gone(main)` too. A gone sub-session counts (`Kind::Missing`) when `asked` has that session itself, it is not open and waited for, and its last capture does not reach past the commit. That `asked` has the main session is not enough |
| 9 | | **Not needed any more.** `news` in the shell stays as it is (round 6b, point 4) |
| 10 | `round/candidates.rs`, `Matched::weigh` | **What the search found counts for every commit.** (a) The arm `Looked::Failed(fault) if !family.stored.contains_key(&session)` goes. Such a file falls into the last arm: `admit`, and it is found as a start, with its path. A file that is gone, of another session, only begun or outside the folders stays `absent`. (b) The pass over the cases is split. The first one only folds: `add_found` for each case, for each session of its `search` that was found with a path. (c) The second one matches each case again, `round.candidates(&case.event)` in the place of the old lists, and goes on as today, without `add_found`: failed, absent, `known`, `missing`, `Waiting`, `Kept`, `Postponed`. A session that was found without a path (`Stored`) has no state. It is still in the new `search` and counts for the commits that name it, as today. When the search found nothing the lists stay as they are, and the second matching can be left out. (d) A net: a case with a session that `round.families` does not have is `Postponed`. By (b) that cannot happen, but `decision.rs` passes over such a session in silence. **(e) (round 7, part 1)** `Matched::searches`: `is_first` is true for a session when one of the cases with the worktree of `first()` has it in its `search`, and not only when `first()` itself has it. Its transcript then counts to those that this round has to read |
| 11 | `round/finish.rs`, `Applied::answer` | **A commit stays while its session has no state file.** After the loop over `self.asked` and before `note_settled`. Of the commits that the round had to decide (`round.known` has them; one that is only dropped is not among them), each that is not `Postponed` stays when a session that one of its markers names is in `unwritten` and had no state file that could be used when the round began (step 3). Staying means `Fate::Kept`, its failure goes from `failures`, one log line as in step 4. `Fate::Kept` already does the rest: `carried.done` keeps the commit out of this turn, and `tried` does not name it among the decided |
| 12 | the same place | **Its `rewrite` events wait with it.** The rewrites of the round that lead on from such a commit (`Ways::with_later` of `Ways::from`, as `hold_rewrites` does it) get `Fate::Kept` too, unless they failed. `note_chains` does the rest |
| 13 | `round/candidates.rs`, `Matched::weigh`. Only with the second point under "Needs a decision" | `Searched::Failed`, or no answer, fails the commit whose marker names the session, as today. It also fails each other case with the same worktree whose markers name nobody (`commit.markers.sessions()` is empty) |
| 14 | `crates/cli/src/drain/search.rs`, `Search::at` | A file with the right name that cannot be read is remembered, as `outside` is, and the search goes on. When no other file is found it is the answer, before one that lies outside the folders. Today it ends the search with an error, and then the commit fails (step 10 a) |

Four of them are easy to miss:
- **Step 3, the second write.** Steps 4 and 11 go by what *this* round could not write. An event whose transcripts had no room is taken again by the next round. When that round finds the carried state, sees no change and writes nothing, the event is done and goes, although no file has what it said (`NoEventLeavesUnfolded`: `Unwritten` 18 steps). It is the same with a commit that had no room. In round 6 this table said that the second write is allowed and not needed. That was wrong: it is so only when each round folds the events again.
- **Step 5.** Without it a later round decides a commit without a session that cannot be read and is tried again, and the link is lost (`NoEventIsLost`: `UnwrittenFull` 23 steps, `PausedFull` 17). It is the same when the session leaves `carried.failed` as soon as a later round has written the file (23).
- **Step 7.** Without it a commit waits until its day is over although the store has all it needs (`UnwrittenTold`, 28).
- **Step 11 asks for the file, not for the search.** In the way of this table a session that an earlier round found is known to the next round from step 1, and nobody searches for it again. A commit that had no room in the first round then goes in the second one, although the file still could not be written, and the link of the next commit is lost (30 steps).

`note_settled` and `batch` need no change: a `Kept` event is judged once in a drain, and one that is done has no place in a batch. The shell needs none but step 14: `crates/cli/src/drain/round.rs` gives `answer` the sessions whose file in `state/sessions/` could not be written, and only those.

### Property tests (rounds 6 and 6b)

**The generator cannot see `fold-again` as it is.** `no_link_is_overlooked` runs one round in each turn (`turn(.., 1, ..)`), and a new turn takes every event again that stays. So it passes when steps 1 to 3 are missing, and it never comes to the case of the pause. No other property lets a fault come or go between two rounds of one turn either. (By reading; I ran no test.) So in `no_link_is_overlooked` a drain has to go on in the same turn half of the time: the `Carried` of the round before goes into `World::round` as it is, without `for_next_turn`, and what `step` and `trouble` do comes in between.

| Promise or scenario | Test | What it does, and what it must stop excusing |
|---|---|---|
| `NoLinkIsOverlooked`, `NoEventIsLost` (`Unwritten`, `UnwrittenFull`, `SubGone`, `NamedAtOnce`, `NamedByAnother`) | `crates/core/tests/drain/overlooked.rs`: `no_link_is_overlooked` | More than one round in a turn, as above. `has_unwritten_state` goes: no round is skipped. What a round knows of the sessions is the state files with the queue's `session` events and what its search found folded in (`can_have_made`, `makers`). So `can_have_made` loses its `states.retain(..)`, which excuses a session that the marker of another commit named, and `is_missing` loses its first part (`is_found`). `is_missing` counts a sub-session that is not listed any more when `asks(&session)` holds for itself |
| `NoCommitFailsForAnother` (new) | the same, its assertion "failed" | `is_well` loses `!before.states_fail`. Two exceptions are left: a state file that cannot be read, and with step 13 a search whose places cannot be looked at. This is what fails with cure A (your seed 916) |
| `NoEventLeavesUnfolded` (new) | new there: `no_event_leaves_unfolded` | `has_unwritten_state` turned round: for each `session` event that left the queue in a round, done or set aside, the state file has what it said. And for each commit that left it: the sessions that its markers name have a state file, when the round knew where they work. In the same run as `no_link_is_overlooked`, after every round and every kill |
| The same, for step 1 of the table | `turns.rs`: new `a_state_that_another_drain_wrote_between_two_turns_stays` | One round cannot write the state of a session, and the drain gives way. Another drain takes the `end` of that session. The next turn of the first one, with `for_next_turn`, leaves the state file as it is |
| `NoLinkIsOverlooked` (`NamedAtOnce`, `NamedNoRoom`, `NamedPaused`, `NamedFamily`), step 10 | `named.rs`: new `what_a_marker_finds_counts_for_every_commit_of_the_round` | Two commits of one session in one round, and only the marker of the second one names it. Both have its link. A table over what the search gives, with the rows of the table in round 6b, point 3 |
| `NoEventLeavesUnfolded`, `QuietQueueIsDecided` (`NamedByAnother`, `Recreated`), step 11 | `named.rs`: new `a_commit_stays_while_its_session_has_no_state_file` | The state file of the found session cannot be written, for one round and for ever. The commit is `kept`, `tried` does not name it, no try is counted, `is_unread` is true, and the next turn looks for the file again. Three rows: this round found the session; an earlier round of the turn found it and had no room for its transcript; an event of the same round tells of it as well |
| `NoEventIsLost` (`NamedAmend`), step 12 | `named.rs`: new `a_rewrite_waits_with_a_commit_that_stays` | The same, and somebody amends the commit. The `rewrite` event stays, and the old commit is not dropped after its minute |
| A found file that cannot be read, steps 10 (a) and 14 | `failures.rs`: `a_found_file_that_cannot_be_read_is_a_failure` becomes `a_found_file_that_cannot_be_read_is_waited_for`; `crates/cli/src/drain/search.rs`: new `a_file_that_cannot_be_read_is_found_last` | The commit waits, and so does another commit of that worktree. No try is counted. When the commit's day is over it is decided |
| `NoEventIsLost` with step 13 | `failures.rs`: `a_search_that_fails_is_a_failure` | It gets two commits more whose markers name nobody: one of the same worktree, which fails too, and one of another worktree, which is decided |
| `EveryEventIsDecided`, `QuietQueueIsDecided` (`UnwrittenEver`, `UnwrittenFull`, `UnwrittenTold`, `UnwrittenFoundEver`, `NamedEver`) | `properties.rs`: `every_event_is_decided_by_some_drain` | In `is_kept` a session's event stays also when its own state cannot be written and the file lacks what it says, and a commit when its marker names a session that has no state file and whose state cannot be written. `is_held` and `is_decided` lose `world.states_fail`: a commit stays for no other session's state |
| `NoEventIsHeldUp` (`Resumed`, `UnwrittenEver`) | `held_up.rs`: `no_event_is_held_up` | The state of one session cannot be written. The busy transcripts grow in the extra drain already |
| `ADrainIsBounded`, `ADrainEnds` (`UnwrittenBusy`) | `properties.rs`: `a_drain_is_bounded_however_the_transcripts_grow` | The state of some sessions cannot be written, and of others it can |
| `OnlyFailuresCount` (`UnwrittenEver`, `NamedEver`) | `failures.rs`: new `a_state_that_cannot_be_written_counts_no_try` | The row with `states_fail` leaves the table of `a_failed_capture_is_tried_three_times`, where it expects three tries today. `what_failed_is_done_by_the_next_drain` stays as it is |
| `NoEventLeavesUnfolded` (`Unwritten`), step 3 | `failures.rs`: new `a_later_round_writes_the_state_that_it_could_not_write` | The transcript of a session has no room in the first round, and its state cannot be written there. The next round of the same turn has room. When it can write the file, the event goes and the file says what it said. When it cannot, the event stays |
| `NoEventIsLost` (`PausedFull`) | `failures.rs`: new `an_event_that_the_pause_kept_is_tried_again` | One round while capture is paused takes the end of a session. Then capture goes on, a commit comes, and the transcript cannot be read. The next round of the same turn fails the commit and does not decide it |
| By hand, with real Git | `crates/cli/tests/cli/drain/scenarios.rs`: new `unwritten`, `unwritten_ever`, `unwritten_paused`, `unwritten_full`, `unwritten_told`, `sub_gone`, `resumed`, `named_by_another`, `named_at_once`, `named_family`, `imported`; `readers.rs`: new `a_reader_says_when_a_state_could_not_be_written` | The test machine can do it already: `Disturbed::unwritten = Some("/state/sessions/")`, as `ends.rs` does for `captured/`. The reader's test has two rows: an event of a session stays, and a commit stays |

**The world of these tests needs one change first** (`crates/core/tests/drain/world.rs`): `states_fail` is all or nothing, it also keeps the files of `captured/` and `facts/` from being written, and it puts the sessions of all files into `unwritten`. It has to be a set of sessions, only for `Directory::Sessions`, and independent of `cache_fails`.

### For packet M3-24: the first event after an `import`

**What happens.** An `import` or a `scan` has captured session S, and no event has told of it. So S has a file in `state/captured/` and none in `state/sessions/`. S made a commit whose marker names nobody. A drain cannot know that S worked there, and the commit waits for another session Z that is open in the worktree. Then the first event of S comes, or the marker of another commit finds S. The transcript is as it was when it was captured, so there is no new snapshot, and nobody tells the waiting commit. It is decided again when Z has news, or when its day is over. The link is late and not lost.

**`Drain.tla` does not show it.** No promise is broken, because the commit waits for Z on purpose. In a copy with a promise of its own, `NoLinkIsLate`, it fails after 17 to 19 steps in all twelve scenarios that I wrote for it. (`NoLinkIsLate`: when the files change no more and three drains have ended, what the store shows of the session that made a commit is in the ledger, also while the commit waits for others.)

**The cure holds, in the cheaper of two forms.** The first event of a session, or the marker that finds one, is news once in a drain when this clone has captured that session before. "Every first event is news", as the model of `scan` words it, keeps all promises too (the same twelve scenarios). But it also decides every waiting commit of the worktree once more for each session that begins there, although such a session can have made none of them: it was not known before, and it has no capture. The end of a session that nobody waits for has the same cost today, so this is no fault, only work for nothing.

**The rule, for §5.2, "Decided again"**, in the list of what is news, after "the end of such a session,":

> "the first event of a session that this clone captured before any event told of it (`import`, `scan`), or the marker that finds such a session, once,"

With it the first of the "two sentences that say what the program does already" above is not needed: it says the same for the marker alone.

**What bites** (all in copies of the final text; the property is `NoLinkIsLate`):

| Change | Scenario | Steps |
|---|---|---|
| Without the rule | The first event is a start; a stop; both, while the transcript breaks and heals; that of the session whose sub-session made the commit | 19; 18; 19; 18 |
| | With a reader; while somebody pauses; the state file cannot be written once; never | 18; 18; 18; 18 |
| | The marker of another commit finds the session; the same with a state file that cannot be written once; never; both commits there from the first | 19; 19; 19; 17 |
| Only an event is news, and not a marker that finds the session | The marker of another commit finds it; both commits there from the first | 20; 17 |
| Only the marker is, and not an event | A start; a stop | 18; 18 |

**What holds with the rule.** All seventeen promises, `NoLinkIsLate`, and "a commit that waits costs nothing" (`WaitingCostsNothing`: between two decisions the look at the queue finds no work) in all twelve scenarios (67 to 9,749 states). With one transcript more that cannot be read and one round more that writes no state file, the thirteen invariants and `NoCommitFailsForAnother` hold in the same twelve (516 to 68,900 states). In 32 scenarios of the gate all seventeen promises hold with it, and with two exceptions waiting costs nothing. The exceptions are not new and are there without the rule: `Newer` (`tried` cannot be read, D88 accepts that) and `NewsMeanwhile` (see the observations).
- *A drain ends*: a session counts once in a drain (rule 1), and as soon as its state file is written it is no first event any more.
- *What stays*: after a marker found the session, a kill between its state file and `tried` ends the news, and the commit waits as today (23 steps; late, not lost). It is the window of `Imported` in the header.

**Where in the program.**

| Where | What |
|---|---|
| `crates/cli/src/drain/news.rs`, `news` | It goes over the sessions of the `session` events in the queue too, when commits are in the queue. Of such a session only one case counts: no state file, and a file in `state/captured/` |
| `crates/core/src/drain/round/news.rs`, `tell_commits` | A session that the search of this round found counts as new also when its transcript is as it was captured (`Looked::AsCaptured`), with the snapshot of its facts. `told` keeps it to once in a drain, as for the others |
| `Opening::news` in `round/mod.rs` | Only the comment: "that markers of the queued commits name" becomes "that markers or events of the queue name" |

**Property test**: `the_first_event_of_an_imported_session_is_news_once` in `crates/core/tests/drain/news.rs`, for `NoLinkIsLate`, `QuietQueueIsDecided` and the cost. A commit waits for an open session, and another one that was captured without an event made it. Four rows: the first event is a start; a stop; the marker of another commit; the session never was captured. In the first three the next drain writes the link, and the one after it reads no transcript and asks Git nothing for the commit. In the fourth the commit is not decided again. The world of these tests works out `Opening::news` by itself (`World::round` and `has_news` in `world.rs`), so it needs the rule of the first row above too. By hand, with real Git: `first_event_after_an_import` in `crates/cli/tests/cli/drain/scenarios.rs`.

**For the model of that packet.** This is the change of the copy. It belongs into `Drain.tla` as a fifteenth rule when the text is in the specification, with `NoLinkIsLate` as a promise and these scenarios in `Drain.news.cfg` (they add 18,318 states). **Round 7 made the block anew for the file as it is now** (`patch -p1` applies it), and I checked it as it stands here: with the rule all eighteen promises and `NoLinkIsLate` hold in the thirteen scenarios, and without it `NoLinkIsLate` fails.

```diff
--- a/verification/models/drain/Drain.tla
+++ b/verification/models/drain/Drain.tla
@@ -71,4 +71,8 @@
 \*                       NoEventIsHeldUp          RebaseOver 117, BrokenOver 119
 \*                       WhatIsLeftEndsTheTurn    RebaseOver 11
+\*   first-is-news     The first event of a session that this clone has captured without one (`import`, `scan`), or the marker that finds
+\*                     such a session, is news once. Before, a commit that waited for another open session heard nothing of it until that
+\*                     one had news or the commit's day was over: late, not lost.
+\*                       NoLinkIsLate             FirstStart 18, FirstFamily 18, FirstNamed 19, FirstNamedOnly 17
 \* For `last-capture`, "the last capture is what the ledger and the store have; `state/facts/` only saves reading it" (5.2, D88). That
 \* file can be older: a drain goes on when it could not be written. By the file alone `Vanishes` fails as it does without the rule.
@@ -96,9 +100,4 @@
 \* first one, it holds for all that are in the queue together.
 \*
-\* THE FIRST EVENT AFTER AN IMPORT. An `import` or a `scan` has captured a session before any event told of it. Then its first event comes,
-\* or a marker finds it, and nothing new is captured. A commit that waits for another open session hears nothing of that. When the first
-\* session made it, the link comes with the next news or with the day's end: late, and not lost. No promise here says so, because the
-\* commit waits for the other session on purpose. The cure is work of its own (packet M3-24).
-\*
 \* LEFT OUT, AND WHY THAT IS SAFE.
 \*   - What transcripts say, hashes, redaction, the evidence of a link. A transcript is here "as it is now", "as it was" or not there,
@@ -359,4 +358,14 @@
     phase |-> [S |-> "no"], cap |-> [S |-> "no"], sto |-> [S |-> "no"] ] @@ One
 
+\* A commit waits for Z, which is open. An `import` captured S, which made it, and then the first event of S comes.
+FirstEvent ==
+  [ ses |-> {"S", "Z"}, main |-> [S |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, Z |-> {"w1"}],
+    ev |-> [s1 |-> Session("S", "start"), c1 |-> Commit("w1", None, "S")], order |-> <<"s1", "c1">>, queue |-> {"c1"},
+    decided |-> {"c1"}, comes |-> {"s1"}, times |-> 1, behind |-> {<<"Z", "c1">>},
+    phase |-> [S |-> "no", Z |-> "stop"], cap |-> [S |-> "same", Z |-> "same"], sto |-> [S |-> "same", Z |-> "same"] ] @@ Default
+\* The same, and the marker of another commit finds S.
+FirstMarked ==
+  [ ev |-> [c1 |-> Commit("w1", None, "S"), c2 |-> Commit("w1", "S", "S")], order |-> <<"c1", "c2">>, comes |-> {"c2"} ] @@ FirstEvent
+
 Table ==
   [ TwoWorktrees |->   \* the audit's first shape: a person's commit that waits for an idle session, before an agent's commit
@@ -546,4 +555,23 @@
       [ queue |-> {"c1"}, decided |-> {"c1"}, comes |-> {"c2"}, times |-> 1, maybe |-> {<<"S", "c1">>},
         cap |-> [S |-> "same"], sto |-> [S |-> "same"] ] @@ ByMarker,
+    FirstStart |-> FirstEvent,
+    FirstStop |-> [ ev |-> [s1 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S")] ] @@ FirstEvent,
+    FirstBoth |->      \* both come, the agent writes on, and its file cannot be read for a while
+      [ ev |-> [s1 |-> Session("S", "start"), s2 |-> Session("S", "stop"), c1 |-> Commit("w1", None, "S")],
+        order |-> <<"s1", "s2", "c1">>, comes |-> {"s1", "s2"}, times |-> 2, grows |-> {"S"}, breaks |-> 1, heals |-> TRUE ] @@ FirstEvent,
+    FirstFamily |->    \* a sub-session of S made the commit
+      [ ses |-> {"S", "T", "Z"}, main |-> [S |-> "S", T |-> "S", Z |-> "Z"], dirs |-> [S |-> {"w1"}, T |-> {"w1"}, Z |-> {"w1"}],
+        ev |-> [s1 |-> Session("S", "start"), c1 |-> Commit("w1", None, "T")], phase |-> [S |-> "no", T |-> "no", Z |-> "stop"],
+        cap |-> [S |-> "same", T |-> "same", Z |-> "same"], sto |-> [S |-> "same", T |-> "same", Z |-> "same"] ] @@ FirstEvent,
+    FirstReader |-> [ drains |-> {{"hook", "reader"}} ] @@ FirstEvent,
+    FirstPaused |-> [ pauses |-> 1 ] @@ FirstEvent,
+    FirstOnce |-> [ states |-> 1, cmd |-> "stopped", drains |-> {{"hook", "hook2"}} ] @@ FirstEvent,
+    FirstEver |-> [ states |-> Ever ] @@ FirstEvent,
+    FirstKill |-> [ kills |-> 1 ] @@ FirstEvent,
+    FirstNamed |-> FirstMarked,
+    FirstNamedOnce |-> [ states |-> 1, cmd |-> "stopped", drains |-> {{"hook", "hook2"}} ] @@ FirstMarked,
+    FirstNamedEver |-> [ states |-> Ever ] @@ FirstMarked,
+    FirstNamedOnly |-> \* the commit with the name is there from the first, and no event of S ever comes
+      [ queue |-> {"c1", "c2"}, comes |-> {}, times |-> 0, maybe |-> {<<"S", "c1">>, <<"S", "c2">>}, grows |-> {"S"} ] @@ FirstMarked,
     Ordinary |->       \* an agent commits, ends its turn and its session, beside a reader, and a drain is killed
       [ ev |-> [s1 |-> Session("S", "stop"), e1 |-> Session("S", "end"), c1 |-> Commit("w1", None, "S")],
@@ -610,5 +638,6 @@
 ASSUME Scenarios # {} /\ Scenarios \subseteq DOMAIN Table \cup Families
 ASSUME Changes \subseteq {"only-first", "missing-is-news", "compare-secrets", "ask-store", "begin-anew", "last-capture", "fresh-first",
-                          "until-read", "family-news", "fold-again", "unwritten-stays", "found-for-all", "found-for-first", "turn-ends"}
+                          "until-read", "family-news", "fold-again", "unwritten-stays", "found-for-all", "found-for-first", "turn-ends",
+                          "first-is-news"}
 
 (***************************************************************************)
@@ -946,5 +975,7 @@
 IsSilent(x) == Phases[x] \in {"no", "start"}
 SilentNews(x) ==
-  /\ x \in Named /\ IsSilent(x)
+  /\ \/ x \in Named
+     \/ "first-is-news" \in Changes /\ Phases[x] = "no" /\ \E e \in Queue : Kind(e) = "session" /\ X.ev[e].session = x
+  /\ IsSilent(x)
   /\ IF Phases[x] = "no" THEN cap[x].is # "no" ELSE cap[x].is = "old" \/ ("missing-is-news" \in Changes /\ cap[x].is = "no")
 
@@ -1248,5 +1279,8 @@
          \* "A name goes when news arrives that a round cannot use" (FORMATS 6): a commit that this round took for one that waits. So it is
          \* also when the state file of that session cannot be written, because the next round knows the session all the same.
-         missed  == {c \in t.idle : \E x \in Hears(c, ph, t.names) \cap caps : cap[x].is # "same"}
+         \* What the search found is news too when it was captured before (`first-is-news`).
+         missed  == {c \in t.idle : \E x \in Hears(c, ph, t.names) :
+                       \/ x \in caps /\ cap[x].is # "same"
+                       \/ "first-is-news" \in Changes /\ x \in t.begun /\ cap[x].is # "no"}
          waiting == ((t.idle \cap Handled(me)) \ missed) \cup waits \cup q.rests
          \* What keeps its place beside the others: a commit that waits, or that nothing reaches yet, a rewrite that waits, and the events
@@ -1689,4 +1723,12 @@
 NoEventIsHeldUp == \A e \in AllNames : []<>~IsHeldUp(e)
 
+\* NO LINK IS LATE. What the store shows of the session that made a commit is in the ledger, also while the commit waits for others.
+NoLinkIsLate ==
+  quiet /\ since >= Drains /\ ~paused =>
+    \A c \in Commits \cap Queue :
+      LET x == X.ev[c].by
+      IN x # None /\ X.ev[c].marker \in {None, x} /\ Free(c) /\ ~IsLeft(c) /\ x \in Candidates(c, Phases) /\ c \in sto[x].past
+         => <<c, x>> \in links
+
 \* About the model and not about the product: `Fairness` is written by hand, because TLC would try all of `Next` for each ENABLED, and
 \* this says that each of its conditions is the one under which the step can be taken. It is slow, so it is for a change of the steps
```

### For piece E: what a purge does with `state/tried`

**What the purge must do.** In one hold of `lock`, after the file `purging/<id>` and *before the tombstone*, it writes `state/tried` with no name left in `decided`; the counts and the notes in it stay. So every waiting commit is decided once more by the next drain, without the purged session. Then the tombstone, the refs, the state files and the events, as §5.6 has them. A purge that goes on after a kill does it again, and so does a clone that a tombstone reaches, before its merge. When `tried` cannot be written the purge goes on all the same: then a commit waits at most until its day is over.

**Why in this order.** Five scenarios, in which a purge can come between two drains or between two turns. In all but `PurgeTurns` it can be killed after each of its writes, and is then done again later. The promises are the seventeen and one more: a purged session has nothing in the store and no capture. Where they hold, the table has the number of states. Otherwise it has the length of the trace, and what fails is `QuietQueueIsDecided`:

| Order | `PurgeNamed` | `PurgeOpen` | `PurgeBeside` | `PurgeTurns` | `PurgeMeets` |
|---|---|---|---|---|---|
| `tried`, then the tombstone | holds, 2,267 | holds, 35,266 | holds, 116,125 | holds, 491 | holds, 35,592 |
| The tombstone, then `tried` | 12 steps | 11 | 25 | holds, nothing is killed | 23 |
| `tried` last, after the state files and the events | 11 | 11 | 26 | holds, nothing is killed | 23 |
| `tried` stays as it is, and nothing is killed anywhere | 11 | 21 | 23 | 31 | 23 |

After the tombstone nobody writes for the session any more, so nothing would tell the commit that waited for it. It would wait until its day is over: late, not lost. (`PurgeNamed`: the marker names the purged session. `PurgeOpen`: it names nobody, and the agent still works. `PurgeBeside`: the commit waits for another session as well. `PurgeTurns`: the purge comes between two turns of a drain. `PurgeMeets`: two drains.)

The first order also holds in the way of the table of steps (the same five, the same numbers of states), and both ways hold in three scenarios more in which a state file cannot be written before the purge (18,540 and 18,711 states). This is why step 1 drops what is carried at the end of a turn: when it stays, the state file of a purged session comes back (20 steps).

**Two things beside it**, which the text of piece E has to say:
- *Nobody waits for a purged session.* The model has it so. In the program, by reading: when the file of a purged session is gone, the search for it answers `NotFound`, and then the commit whose marker names it waits up to a day (D42). The search has to say "purged" instead. (When the file is still there nothing has to change: the search finds it, the round notes in `state/sessions/` where it works, as §5.6 has it, and nobody waits for it.)
- *A purged session is no news.* §5.6 lets the drain write a state file for one whose agent is still at work, and it never has a file in `captured/`. So `has_changed` counts it as changed in every drain, for as long as a commit whose marker names it waits for another session: one round more in each drain, for a day at most (`PurgeBeside`, 37 steps, with `WaitingCostsNothing`). When `news` passes over purged sessions that promise holds as well (98,511 states).

### The lines for `verification/models.txt` of round 6b (those of round 7 take their place)

They replace the six lines of `Drain.tla` that are there. The lines of `Announce.tla` stay.

```
fast verification/models/drain/Drain.tla Drain.cfg 78000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded NoCommitFailsForAnother ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Drain.tla Drain.news.cfg 43000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits QuietQueueIsDecided ADrainIsBounded NoCommitFailsForAnother ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Drain.tla Drain.files.cfg 121000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits QuietQueueIsDecided ADrainIsBounded NoCommitFailsForAnother ADrainEnds EveryEventIsDecided NoEventIsHeldUp
full verification/models/drain/Drain.tla Drain.files.full.cfg 8717000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded NoCommitFailsForAnother
full verification/models/drain/Drain.tla Drain.ends.cfg 236000 TypeOK ADrainEnds EveryEventIsDecided NoEventIsHeldUp
full verification/models/drain/Drain.tla Drain.full.cfg 4718000 TypeOK OneWriter NoEventIsLost NoEventLeavesUnfolded NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded NoCommitFailsForAnother
```

New against the lines of round 6: only the numbers of `Drain.news.cfg`, `Drain.files.full.cfg` and `Drain.ends.cfg`. No scenario and no promise left a configuration.

### What rounds 6 and 6b changed

All in the clone `.work/model-drain`, nine files. Round 6 is committed there (`c0d2f38`); this is what round 6b changed on top of it.
- `verification/models/drain/Drain.tla`:
  - the rule `found-for-all`. The commits of a round are matched with the sessions again after the search. A found file that cannot be read counts as well, and the commits wait for its session;
  - `unwritten-stays` also for a commit whose marker names a session that has no state file, and for the `rewrite` event of such a commit;
  - `NoEventLeavesUnfolded` promises more: such a commit leaves the queue only when there is a state file of that session;
  - nine scenarios: `NamedByAnother`, `NamedAtOnce`, `NamedPaused`, `NamedNoRoom`, `NamedFamily`, `NamedEver`, `NamedTurns`, `NamedAmend`, `Imported`; eight rows of changes that bite, and two rows of `UnwrittenFound` less, because that case cannot come up any more;
  - a session with neither file is no news between two decisions, as in the program (decision 3; its commit is not decided, and finds it again);
  - in the header the exception for decision 2 is gone. What stays open is there with its steps, the first event after an `import` among it. Three lengths of older rows were wrong and are right now (`Writer` 40 and 10, `NewsElsewhere` 16).
- The six configurations: the rule, and the scenarios where they fit. No scenario left one.
- `verification/models/README.md`: the rows of `drain`.
- `docs/plan/reports/MODEL-drain.md`: this report. Rounds 1 to 5b in it are as they were. In the table of steps, step 3 is corrected, step 9 is gone, step 10 is exact now, and steps 11 to 14 are new.

The model quotes five sentences that are not in `docs/spec` yet. They are marked (q) above. A script compared the other 114 quotations with `docs/spec`, word for word.

In round 6 (committed) the model got the step `CannotWriteStates` with the constant `StatesFail`, the rules `fold-again` and `unwritten-stays`, the promises `NoEventLeavesUnfolded` and `NoCommitFailsForAnother`, and twelve scenarios (`Resumed`, `SubGone`, `PausedFull`, and nine whose name begins with `Unwritten`).

### Evidence of rounds 6 and 6b

TLC 2.19 through `scripts/qa/tla.sh one`, two workers, one run at a time. The machine has four processors, and an implementer built beside me for most of the time.

| Configuration | Gate | Distinct states | Depth | Time | Result | States in round 6 |
|---|---|---|---|---|---|---|
| `Drain.cfg` | fast | 78,630 | 66 | 45 s | no error | 78,534 |
| `Drain.news.cfg` | fast | 43,564 | 94 | 36 s | no error | 26,632 |
| `Drain.files.cfg` | fast | 121,387 | 100 | 54 s | no error | 121,387 |
| `Drain.ends.cfg` | full | 236,888 | 65 | 7 min 0 s | no error | 205,678 |
| `Drain.files.full.cfg` | full | 8,717,038 | 166 | 12 min 54 s | no error | 8,275,529 |
| `Drain.full.cfg` | full | 4,718,899 | 86 | 9 min 47 s | no error | 4,718,803 |

The load was between four and seven during these runs, and higher for a while. On a quiet machine the three fast ones took 38, 28 and 46 seconds earlier in this round (`Drain.news.cfg` then without `NamedAmend`).

**That each new condition bites**, each switched off or changed in a copy of the final text. TLC finds a trace that is a step or two longer or shorter from run to run, and for a promise over time one that can be much longer. After the final text I ran every row of the header once more, 119 in all, the older ones too: each breaks the promise that it broke before, and the length is that of the header or differs from it by at most three steps.

Round 6b:

| Change | Scenario | What failed | Steps |
|---|---|---|---|
| Without `found-for-all` | `NamedAtOnce`; `NamedPaused` | `NoLinkIsOverlooked` | 8; 7 |
| The same | `NamedByAnother`; `NamedFamily`; `NamedNoRoom` | `NoEventIsLost` | 11; 11; 12 |
| What was found counts for the others only when it can be read | `NamedByAnother` | `NoEventIsLost` | 11 |
| A commit goes, although the session that its marker names has no state file, because that could not be written | `NamedByAnother` | `NoEventLeavesUnfolded`, `NoEventIsLost` | 11, 17 |
| It fails, and a try is counted | `NamedByAnother` | `NoEventIsLost` | 17 |
| It stays, and `tried` names it among the decided | `NamedByAnother` | `QuietQueueIsDecided` | 20 |
| It stays, and a later round of the drain forgets what it found | `NamedByAnother` | `NoEventIsLost` | 17 |
| It stays only when the search of this very round found the session | `Recreated` with `StatesFail` | `NoEventLeavesUnfolded` | 15 |
| It stays, and its `rewrite` event goes | `NamedAmend` | `NoEventIsLost` | 34 |
| A session that was captured and has no state file is no news | `Imported` | `QuietQueueIsDecided`, `EveryEventIsDecided` | 8, 10 |

Round 6 (two rows for `UnwrittenFound` are gone: the commit in it stays now, and does not depend on that news any more):

| Change | Scenario | What failed | Steps |
|---|---|---|---|
| Without `fold-again` | `Unwritten`; `UnwrittenEver`; `UnwrittenFull`; `UnwrittenPaused` | `NoLinkIsOverlooked` in the first three; `NoEventIsLost` | 13; 14; 20; 18 |
| Without `unwritten-stays` | `UnwrittenEver`; `UnwrittenFull`; `UnwrittenBusy` | `NoEventLeavesUnfolded` | 39; 44; 33 |
| The same | `UnwrittenEver` | `QuietQueueIsDecided`; `NoEventIsLost` | 42; 49 |
| Without both (the program today) | `Unwritten`; `UnwrittenTurns` | `NoLinkIsOverlooked` | 13; 15 |
| Cure A in their place | `Unwritten` | `NoCommitFailsForAnother` | 12 |
| Cure C in their place | `UnwrittenEver` | `EveryEventIsDecided`, `NoEventIsHeldUp` | 20 |
| The drain goes on as if the file had been written | `Unwritten` | `NoEventLeavesUnfolded`, `NoLinkIsOverlooked` | 11, 14 |
| The state files are written when the events have gone | `Kill` | `NoEventLeavesUnfolded` | 9 |
| Only what failed is folded again, and not what stays | `Unwritten` | `NoLinkIsOverlooked` | 14 |
| A paused drain folds nothing | `UnwrittenPaused` | `NoEventIsLost` | 11 |
| The event goes when a later round has written the file | `Unwritten` | `NoEventIsLost` | 19 |
| It stays only when its capture went well, and is counted otherwise | `UnwrittenEver` with `FilesFail` | `QuietQueueIsDecided`, `NoEventIsLost` | 36, 43 |
| An event whose transcripts had no room stays as well | `UnwrittenEver` | `NoEventIsHeldUp` | 34 |
| An event that stays settles nothing | `UnwrittenFull` | `EveryEventIsDecided` | 36 |
| It settles something in every turn | `UnwrittenBusy` | `ADrainIsBounded`, `ADrainEnds` | 147, 158 |
| It keeps its place in each batch of the turn | `UnwrittenFull` | `EveryEventIsDecided` | 35 |
| A later round forgets that it is tried again, at once or when the file was written | `UnwrittenFull` | `NoEventIsLost` | 23, 23 |
| The same for an event that the pause keeps (the program today) | `PausedFull` | `NoEventIsLost` | 17 |
| A commit that waits hears nothing of a snapshot whose session's state could not be written | `UnwrittenTold` | `QuietQueueIsDecided`, `EveryEventIsDecided` | 28, 29 |
| A reader does not say that it waits | `UnwrittenPaused` | `AnAnswerSaysWhatItLacks` | 12 |
| A gone sub-session does not count for its own event | `SubGone` | `NoEventIsLost` | 10 |

**What else I checked in copies, round 6b:**
- *The way of the table of steps*: no round folds an event again, and the drain carries the folded state to the later rounds of its turn. All seventeen promises hold in 28 scenarios (175,366 states). With one transcript more and one round more that fail, the thirteen invariants and `NoCommitFailsForAnother` hold in the scenarios with a named session, in `Recreated`, in eleven of round 6 and in nine older ones (244,164, 352,458, 1,318,832 and 2,170,325 states).
- *The same without the second write* (step 3): a later round writes nothing for a state that it carries. `NoEventLeavesUnfolded` fails in `Unwritten` after 18 steps, and in `NamedNoRoom` with two failed writes after 18. When each round folds the events again nothing fails without that write (22 scenarios, 97,157 states, all promises).
- *The program's rule for a gone sub-session* (round 6, point 5): the event of the session that started it does not fail for it. All seventeen hold in five scenarios with a gone sub-session (64 to 29,759 states) and in two in which only a marker names the main session (3,768 and 15,496; with both faults 64,928 and 121,048, without the promises over time). They hold in the way of the table as well (the seven together, 50,479). When the commit fails for an event of the main session too, it is set aside without need (34 steps).
- *The extra drain* (round 6, point 6): the drain that has the `start` event is not enough (20 to 23 steps), and the next one is, in four scenarios (1,907 to 6,804 states).
- *Scenarios that are not in the gate*: the session that a marker names also has an event of its own, stop or end, with a file that can never be written, with two drains in turns, and under a pause (21,137 states); a full round beside another session, with a file that cannot be written in two rounds or never (181,496); an amend when the file can never be written, and one more commit of that session after the amend (2,034 and 65,536); a reader alone and beside a drain (1,035, and 10,159 with both faults). All seventeen promises hold in each, and in the first two groups also in the way of the table (21,144 and 181,720).
- *The narrow rule in the way of the table* ("stays only when this round found the session"): `NoEventLeavesUnfolded` fails after 19 steps, and the link of the next commit is lost after 30.
- *When the `rewrite` event goes*, the link of the next commit of that session is lost after 41 steps, with an invariant that asks for nothing but the link.
- *A reader that says nothing of a commit that stays*: `AnAnswerSaysWhatItLacks` fails after 12 steps.
- *Step 9* (a session with neither file is news): all seventeen hold as well (140,422 states in 20 scenarios).
- *Really never a state file written*, so that each drain of a quiet queue counts: all seventeen hold (54,051 states in 18 scenarios).
- *Places that cannot be looked at*. The other commits are decided all the same, as today: `NoEventIsLost` fails after 10 (`NamedAtOnce`) and 11 (`NamedByAnother`) steps. Those of the same worktree fail with the first one: with one transcript more that fails, `NoLinkIsOverlooked`, `QuietQueueIsDecided`, `NoCommitFailsForAnother`, `OnlyFailuresCount` and `EveryEventIsDecided` hold in `NamedAtOnce` (38,531 states). `NoEventIsLost` holds with both faults in `NamedPaused`, `NamedNoRoom` and `NamedTurns` (54,461, 61,656 and 192,803 states). It fails in `NamedAtOnce` and `NamedFamily` only after 38 steps: all of them fail for the third time, and a kill comes between two moves to `events/failed/`. And it fails in `NamedByAnother` after 17, for a commit that comes after the first one failed. That is what D102 says under "Not closed".
- *What stays open* (D102, "Not closed"): the commit with the name in a worktree that is in the middle of a rebase, 9 steps; amended a moment ago, 11; its transcript not there yet, 11.
- *The three promises over time with both additional faults*, each scenario by itself: they hold in all nine new ones, and in the 34 older ones in which they held in round 6 (585 to 352,936 states).

**From round 6**, on its text and not run again:
- *Another drain that folds a later event of the session between two turns*: the state file goes on saying what an event said that left the queue, with the rule and in the way of the table (25,863 states each). When the carried state outlasts the turn, that fails after 27 steps.
- *Really never a state file written*, with one transcript more that fails, in the four scenarios in which none can be written: 3,488 to 18,393 states.
- *The comparison of the cures* (round 6, point 3). The header has cure A and cure C, and those rows were run again.

### Gaps, as in round 6b

- I ran none of the program's tests, and neither `scripts/gate` nor cargo, as you asked. What I say of the program is from reading the clone at `c0d2f38`.
- **The bounds**: three sessions, four events, two drains, one round in which states cannot be written or all of them, one kill or failed write beside it. What more of them do together the model does not say.
- **A marker names one session here.** In the program a commit can have several markers, one for each provider. The texts and the steps say "one of its markers"; that is by reading.
- **A state file that is there and cannot be read**, or one of a newer version, is not in the model. The header says so.
- **A `purge` between two turns or two drains** is only in copies (round 6, point 3, and "For piece E").
- **A sub-session that is gone and that was never captured.** Then neither its file nor the ledger says who started it, and no rule here helps its commit. The model always knows the families.
- **More than 10,000 events that stay**, which a directory `state/sessions/` without the permission to write can lead to. By the model they have no place in a batch (`UnwrittenFull`), so what is behind them is done. How long the program takes to look through them nobody has measured.
- **That the model lets a session's event fail for a gone sub-session too.** The program does not. In a copy with the program's rule every promise holds, as long as nobody asks for what was in a file that is gone (point 5). The header says so.
- **`UnwrittenTold` is not in `Drain.files.full.cfg`**, and its comment says why. When the file of a session cannot be read just while a drain handles its `start`, and can be read again afterwards, nobody says so. Its commits then wait for its next event or for the end of their day (20 steps, the same in the model of round 5b). That is late and not lost, and §5.2 has it so ("costs nothing ... until there is news").
- **The three promises over time in eight scenarios with both additional faults**: `Writer`, `Late`, `NewsBetween`, `Vanishes`, `SubVanishes`, `Stopped`, `Amend`, `UnwrittenTurns`. TLC had not finished there after two and a half minutes, and had found nothing (round 6; not run again). The gate has them without the two faults. With the faults it has two of the three as the promises with a number, but not `NoEventIsHeldUp`.
- **Three things of round 6 were not run again** on the text of round 6b; the evidence lists them at its end. Everything else that the report says of rounds 6 and 6b was checked on the final text.
- The guard hook refused no command. No fact in this report comes from a memory of earlier sessions.

### Decisions of round 6b (taken: step 9 goes, step 13 stays, the cheaper cure for M3-24)

The four of round 6 are taken. These are new:

1. **Step 9 goes** (decision 3 is met without it). I recommend that. With it nothing breaks, but each drain then searches for every commit that waits for a session that is nowhere, against D42.
2. **When the places of a search cannot be looked at, the other commits of that worktree whose markers name nobody fail too** (step 13, point 9 of D102). I recommend it. The other way is today's: they are decided without the session, and a link is lost for good (10 to 11 steps). What it costs: when a directory of an agent cannot be listed for three drains, these commits are set aside with the first one, and `repair` brings them back. `NoCommitFailsForAnother` holds with it, because that session can have made them. The model has this only in copies, because its search always finds the file.
3. **The cure for packet M3-24** has a cheaper and a more expensive form. I recommend the cheaper one; the text is above.

Two things to know, and not to decide unless you see them otherwise: after an `import` a kill at one point makes a commit wait for its day (late, not lost), and the three long configurations of the full gate now take about 30 minutes together, while an implementer builds beside them (about 21 in round 6).

### Out-of-scope observations of rounds 6 and 6b

- **A commit can be linked to a session that nobody could read.** The marker with a name is evidence without the transcript, so the program writes that link at once. In the model the link comes with the capture, and `NoLinkWithoutItsSession` is stronger than what the program does. The header says so now.
- **`decision.rs` passes over a candidate without a family in silence.** Today that cannot happen, and step 10 (d) keeps it so. A line in the log would say it if it ever did.
- **A commit can be decided again in every drain although nothing is new** (`NewsMeanwhile`, 35 steps, with a promise of its own in a copy). A sub-session that only the marker of one commit names has written more, and that commit lies in a worktree that is in the middle of a rebase. Another commit waits for the sub-session. Each drain finds the file changed, reads it, decides the other commit and stores nothing, because that commit has no link to the sub-session. That is a round with one transcript in each drain, until the rebase or the commit's day ends. It is not new, and no link is lost.
- **A state file that cannot be read hurts commits that have nothing to do with it.** §5.2 lets every due commit fail with a counted try while the state file of a session with an event cannot be read, so after three drains commits of other sessions are set aside. That is the harm of cure A. Two ways that fit D102: keep the commits without a counted try, as for state files that cannot be listed, or fold the event onto nothing and go on. The first is one line in `missing`, and neither was checked.
- **A state file of a newer version can cost a link** (by reading). Its session is barred and its events stay, but commits are decided without it: `candidates` leaves it out, and nothing holds the commits (`a_newer_state_bars_its_session` in `crates/core/tests/drain/failures.rs` even asserts it). So two versions of the program in one clone can lose the link of a commit without a marker.
- **`nix develop -c` leaves an empty directory `/tmp/nix-develop-*` behind for each call.** There are some hundreds of them on this machine by now, one for each TLC run.

## Round 5b: the commits wait with a family only until each of its transcripts had room

**1. The text for 5.1, rule 3.** It takes the place of the one long sentence that begins "In every round whose sessions all had room, one commit has its transcripts read" and ends "in round after round)." Everything around it stays.

> "The sessions come first (FORMATS §6): while a family of sessions waits for room, the commits that are due wait with it, until each transcript of that family had room in a round of this drain. After that they wait no longer, although the family may wait on for a round with room for all of it: otherwise an agent and its sub-agent that both write on between every two rounds would hold up every due commit (model `drain`, `NoEventIsHeldUp`, scenario `Late`). In every round in which the commits do not wait so, one of them has its transcripts read whatever the room is: the first that no round of this drain has judged, a commit of that very family included (scenario `HeldBehind`; before M3-20 it was the first of the batch, so a commit that waited took the room of those behind it in round after round)."

It is three sentences and not one. The old beginning says that a commit is read only in a round in which every session had room, and with decision 2 that is no longer so.

**The text for `fresh-first` needs no word changed.** It stands directly before this one, and what it says happens without that rule is still true: `HeldUp` fails without it, also with decision 2 (52 steps).

**2. A trap in the program, which decision 2 opens.** I found it when I looked for the place of the rule, so it is not in my round 5 report. Today, when a family has no room, every due commit is postponed (`has_no_room` in `Captured::answer`, `round/commits.rs`). With decision 2 commits are decided in such a round too, and one of them can belong to that same family. When only that flag changes, this happens:
- An agent S and its sub-agent T both write on. A commit of S is the first that is due. Behind it is a commit of another session, whose transcript has to be read and no longer changes.
- S has the room in the first round of a drain and T in the second. Then each had it once, so the commits wait no more, and the first of them has its transcripts read whatever the room is. But `Matched::to_look_at` (`round/candidates.rs`) leaves out a session whose family this round has looked at. So nothing is read for S's commit, and `Matched::answer` postpones it, because its family has no room.
- A postponed commit is not judged, so the round settles nothing, and the drain ends. The next drain does the same. Nothing is read for the commit behind it for as long as S and T write.

The new scenario `HeldBehind` has this. With the rule it holds. With the trap `NoEventIsHeldUp` fails after 50 steps. There are two ways out, and every promise holds with either:

| | A. That commit is read like any other | B. The commits of the family wait on with it, and the first of the *others* is read |
|---|---|---|
| In 5.1 | The text above | The commits of the family itself have to be an exception, in both sentences |
| In the program | `to_look_at` asks for the first commit's family again when that had no room. The shell then reads it, because the question is a required one (`Looker::member`) | `Captured::answer` postpones these commits before it collects the others |
| For the user | The commits of a busy agent get their links while it works | They get them when S or T is silent for a round |
| Checked | It is the model's text, in all six configurations | In a copy: 29 small scenarios (228,804 states), and over time the five of the promise |

I took A. It is decision 2 to the letter, 5.1 needs no exception, and links come sooner. With A the program may also call the event of S done in that same round, because its family was then read whole. The model does it a round later, and nothing fails either way (226,021 states, in a copy).

**3. Where `NoEventIsHeldUp` is now a promise of the gate**: in every configuration that has promises over time.

| Gate | Configuration | Scenarios |
|---|---|---|
| fast | `Drain.cfg` | all 18, `HeldUp` among them |
| fast | `Drain.news.cfg` | all 6, with `HeldMore`, `HeldBoth` and `HeldBehind` |
| fast | `Drain.files.cfg` | all 5 |
| full | `Drain.ends.cfg` | `Late`, `Stopped`, `Amend` |

So no small scenario is left out. Two things made room for it:
- The promise is written as `[]<>~IsHeldUp(e)` now. That says the same as `IsHeldUp(e) ~> ~IsHeldUp(e)`, and TLC then has 3 branches to check and not 11. I ran both forms, with the same verdicts.
- **`Late` moved from `Drain.cfg` to `Drain.ends.cfg`**, that is from the fast gate to the full one. With the promise, `Drain.cfg` took 61 seconds with `Late` and takes 37 to 45 without it. The fast gate still catches what `Late` is for: without `only-first` `LateStarts` fails there, and without `until-read` `HeldBoth` and `HeldBehind` do.

### For packet M3-21, as in round 5b

Two rows of the table change. The whole table stands below, under round 5, with these two in it.

| Promise | Scenarios | What the property test carries |
|---|---|---|
| `NoEventIsHeldUp` | `HeldUp`, `HeldMore`, `HeldBoth`, `HeldBehind`, `Late` | **Item 78, with decision 2.** Between any two rounds any transcripts of a family grow, all of them too, and the family does not fit into a round. In front there can be a commit of that family, and behind it one of another session, whose transcript has to be read. An event that was in the queue, and whose own files do not change, is decided or kept on purpose after one drain that nobody kills. In these five scenarios one is enough. With a busy worktree or a file that fails it can take more, and the promise itself has no number. No exception is left. New: `no_event_is_held_up` |
| `ADrainIsBounded`, `ADrainEnds` | `Writer`, `LateStarts`, `Late` | As today. The property lets every transcript grow, so it still shows rule 2 with the new order. `late_starts` does not (below). With decision 2 commits that keep coming can keep a reader going as well, if it does not leave them alone (`Late`, 120 steps). So in `late_starts` a commit should come in each round too |

What the packet should say beside it, for decision 2 (read in `dev`, where M3-20 is now, and nothing run):
- **Two places in `core` change, and not one.** In `Captured::answer` the flag counts only a transcript that has no room in this round and that no earlier round of the drain had room for. `carried.settled` has that note (`Settled::look`) and needs a question for it, like `has_judged`. In `Matched::to_look_at` it is A of point 2. `Matched::answer` can stay as it is.
- The flag needs the whole family. Today `Looker::family` returns without the sub-sessions when the main transcript has no room, so a sub-session that never had room would not count. That early return goes with item 78 anyway.
- A commit that waits for a session of such a family is decided once more when the family is stored. That is news like any other.
- One scenario test more beside `held_up`: `held_behind`, with a commit of the busy agent in front.

### The lines for `verification/models.txt` of round 5b (those of round 6 take their place)

They replace the six lines of `Drain.tla` that are there. The lines of `Announce.tla` stay as they are.

```
fast verification/models/drain/Drain.tla Drain.cfg 73000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Drain.tla Drain.news.cfg 24000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided NoEventIsHeldUp
fast verification/models/drain/Drain.tla Drain.files.cfg 104000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided NoEventIsHeldUp
full verification/models/drain/Drain.tla Drain.files.full.cfg 2462000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded
full verification/models/drain/Drain.tla Drain.ends.cfg 129000 TypeOK ADrainEnds EveryEventIsDecided NoEventIsHeldUp
full verification/models/drain/Drain.tla Drain.full.cfg 4671000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded
```

New against the lines that stand there now: `NoEventIsHeldUp` in four of them, and `AHookNeverWaits` in that of `Drain.news.cfg`. Two numbers go down, and no scenario was taken out of the gate:
- `Drain.full.cfg`, from the 4,955,000 that stand there now. With `fresh-first` a round has fewer ways to choose what it reads (as in round 5).
- `Drain.cfg`, from the 93,000 of my round 5 report, because `Late` moved. It is still more than the 62,000 that stand there now.

### What round 5b changed

All in `/Users/tomas/experiments/gitregister/.work/model-drain`. They are the same nine files as in round 5, so please copy these nine, one by one, and not the folder.
- `verification/models/drain/Drain.tla`: the rule `until-read`; the scenarios `HeldBoth` and `HeldBehind`; `NoEventIsHeldUp` in its new form, and the comment beside it without the exception; one new row of changes that bite. The quotations are the decided sentences now: point 1 above, the one for `fresh-first`, the addition to 5.1, step 3, and the two for 5.2 (one of them is decision 3).
- `verification/models/drain/Drain.cfg`, `Drain.news.cfg`, `Drain.files.cfg`, `Drain.files.full.cfg`, `Drain.ends.cfg`, `Drain.full.cfg`: the ninth rule in all six, and the changes of point 3. `Drain.files.full.cfg` has the two new scenarios too.
- `verification/models/README.md`: made from your main tree at 8cd96bc, so with the newer rows of `Announce.tla` and `Comment.tla` in it. Of my rows two differ from round 5: that of `NoEventIsHeldUp`, and the first one no longer says that its tests come with M3-20, because they are there.
- `docs/plan/reports/MODEL-drain.md`: this report.

**The model quotes sentences that are not in `docs/spec` yet**, because you write them when you apply the files. I put all of them into a copy of `ARCHITECTURE.md` (main tree, 8cd96bc): each place is there exactly once, the text reads on, and each quotation of the model is found word for word. That copy is `.work/_scratch/model-drain/r9/ARCHITECTURE.after.md`, and `sentences.py` beside it has the replacements. Nothing that changed in 5.1 with D89 and D90 touches this model.

### Evidence of round 5b

TLC 2.19 through `scripts/qa/tla.sh one`, two workers, one run at a time, on the final files under their real names, at a load of 16 to 35. It is the second run of each. The first was before I put the numbers into the comments, at a load of 30 to 140, with the same states and nearly the same times.

| Configuration | Gate | Distinct states | Depth | Time | Result |
|---|---|---|---|---|---|
| `Drain.cfg` | fast | 73,325 | 66 | 39 s | no error |
| `Drain.news.cfg` | fast | 24,725 | 72 | 14 s | no error |
| `Drain.files.cfg` | fast | 104,914 | 65 | 41 s | no error |
| `Drain.ends.cfg` | full | 129,345 | 65 | 3 min 54 s | no error |
| `Drain.files.full.cfg` | full | 2,462,697 | 135 | 1 min 37 s | no error |
| `Drain.full.cfg` | full | 4,671,875 | 89 | 5 min 20 s | no error |

**That each new condition bites**, each switched off or changed in a copy of the final text:

| Change | Scenario | What failed | Steps |
|---|---|---|---|
| Without `until-read` (5.1 as it stands today) | `Late`; `HeldBoth`; `HeldBehind` | `NoEventIsHeldUp` | 54; 70; 50 |
| Without `fresh-first` | `HeldUp` | `NoEventIsHeldUp` | 52 |
| Without `family-news` | `NewsElsewhere`; `NewsMeanwhile` | `QuietQueueIsDecided` | 28; 20 |
| The trap of point 2 | `HeldBehind` | `NoEventIsHeldUp` | 50 |
| Without `only-first`, which needs `Late` again since commits no longer wait for as long | `Late` | `ADrainIsBounded` | 120 |

**All the rest was run again on this text**, because a new rule can take the work away from an older scenario, as round 5 showed:
- The 40 older changes in the table of the header, and each older rule switched off. Each breaks the promise that it broke before, after as many steps, give or take two. What no promise needed before, none needs now.
- The 17 richer variants of item 79, and nine new ones of `HeldBehind`: a kill, a stopped command beside two drains, secrets while every round gives way, a reader beside the hook's drain, days that end, a third agent that writes on too, events and commands that keep coming, a commit that names T. Each with the twelve invariants, again with one transcript that fails, and over time: 78 runs, up to 2,006,005 states, no error.
- The three promises over time in each of the 31 scenarios of `Drain.files.full.cfg` by itself, so with one transcript more that fails: up to 396,902 states, no error.
- `NoEventIsHeldUp` needs all four parts of the fairness, as `EveryEventIsDecided` does: without one of them it fails after 3 to 23 steps.

### Gaps, as in round 5b

- I ran none of the program's tests, and neither `scripts/gate` nor cargo, as you asked. What I say of the program is from reading.
- The bounds are those of round 5: three events (four in `Amend` and `NewsBetween`), three sessions, two drains, one kill or failed write. The other gaps are those of round 5 too, below.
- The guard hook refused no command.

### Decisions of round 5b

**A or B in point 2.** I recommend A, and all files have it. With B, three lines of the model and the text of 5.1 change.

### Out-of-scope observations of round 5b

- **Java itself crashed once under TLC**, one second into a run of `Drain.cfg` (SIGBUS in `libjvm`, Zulu 8 on Apple silicon). That was once in more than 2,000 runs of mine, and the same files passed right after. It says nothing about the model. But `scripts/qa/tla.sh` counts it as a failure, so a gate can be red for it, and Java leaves a file `hs_err_pid<n>.log` beside the model (I took it away). Two things would help: a newer Java for TLC in `flake.nix`, and in `tla.sh` one more try when Java crashed, with `-XX:ErrorFile=` in its own temporary directory.

## Round 5: which transcripts come first, and news of a sub-session

**1. D88.** The model quotes the exception of 5.2 and the clause of 5.1 on `tried`. Both say what it does, and no step changed for them.

**2. Item 78: a round reads first the transcripts for which no round of this drain had room.** The rule is `fresh-first`. The promise is `NoEventIsHeldUp`: an event whose own files no longer change is decided, whatever another agent writes.
- Without the rule the promise fails in `HeldUp` (52 steps). With it, it holds there, in the new `HeldMore`, where that agent's turns keep ending as well, and in every other small scenario but `Late`, which round 5b closes. In `HeldUp` and `HeldMore` one drain is enough, if nobody kills it.
- The rule has two halves, and both are needed. *Between families*: without it `HeldMore` fails (186). *Inside a family*, where a sub-session can then come before the session that started it: without it `HeldUp` fails (52).
- **It does not close everything.** Item 78 says that with it nothing is held up. But when an agent and its sub-agent both write on between every two rounds, and their transcripts do not fit into a round together, the commits that are due still waited with that family (`Late`): late, not lost. You took the one more condition that closes it, and it is round 5b.

The sentence for 5.1, in rule 3 after "A round reads its first transcript whatever its size (a transcript can be larger than the room).":

> "When there is no room for all, a round reads first the transcripts for which no round of this drain had room, of whichever family they are. That holds inside a family too, so a sub-session can come before the session that started it. Otherwise an agent that writes on between two rounds has the room again and again, its sub-session never has any, and every due commit and every other session waits with that family (model `drain`, `NoEventIsHeldUp`)."

**The rule took the work away from three older scenarios.** With it, one transcript that grows no longer leaves a round with work that has no room. `Writer`, `Late` and `LateStarts` had only that. As they were, nothing fails in them any more without rule 2 (`Writer`), without `only-first` (`LateStarts`), or when a commit is decided whatever room the sessions left (`Late`). Rule 2 would still have been caught in `TwoCommits`, but a missing `only-first` by nothing in the fast gate. In all three the sub-session now writes on as well. That allows all that they allowed before and more, and each of these changes fails again (76, 142 and 120 steps). The scenario test `late_starts` will have the same trait (see the packet).

**3. Item 79: the fault.** It is as the item says, and there is a second way into it. A is the commit that waits for S's sub-session T. B is the commit in another worktree whose marker names T.
- *By a snapshot* (`NewsElsewhere`, 28 steps). A drain finds T by B's marker, stores it and links B. T's transcript stops before both commits, so both wait. T writes on, past both. The next drain looks at T because of B, stores it and decides B, and B's event goes. Nothing tells A, because A does not know T itself. The drains after that find nothing to do. A waits until its day is over, although the store has the transcript that shows its link. (In this trace the first drain is killed near its end. Without a kill it fails too, after 31 steps.)
- *By a changed file* (`NewsMeanwhile`, 20 steps). A rebase is under way where B was made, so no drain decides B. T's file has grown, and A does not hear of that either.

It makes the link late and loses none: `NoEventIsLost` holds with today's rule.

**4. The smallest rule that closes it** is `family-news`: *what is news of a sub-session is news for every commit that a session above it can have made, whatever event or commit a drain captured it for.* It has to hold for both kinds of news. With one kind alone `NewsMeanwhile` still fails (30 steps with changed files only, 20 with snapshots only). With the rule every promise holds in all six configurations.

What it costs:
- Each commit that waits because of a family is decided once more for each new snapshot of a sub-session of that family. That is two questions to Git, and no transcript is read. Captures of other sessions still do nothing to it, so it is **not** one decision of every waiting commit at every capture.
- A drain has to know which session started the one that it captured. The facts have that already (`parent`), and so does the ledger.
- In the scenarios the half for changed files matters only while the worktree of B is in the middle of a rebase.

The alternatives:

| Rule | Does it hold? | Why not |
|---|---|---|
| Every new snapshot is news for every commit that waits | Yes, in the 30 small scenarios (318,738 states) | It is the easiest to write. But each waiting commit is decided again at every capture of any session |
| A commit waits only for sessions that it knows itself, which is 5.2 to the letter | **No.** `NoEventIsLost`, 11 steps | One condition less in the program, and no commit would wait a day for a sub-agent that is done. But a commit that T made, and whose marker does not name T, loses its link |
| Leave it as it is | Late by up to a day | No work, and the test keeps its written exception |

I recommend the rule. The sentence for 5.2, "Decided again". It goes behind "... and `state/tried` says which waiting commits were decided (FORMATS §6)." and not directly behind the list of what is news, because the text there goes on with "The one exception is ...":

> "A commit also waits for a sub-session that is open because a marker named it (§5.3), when a session of the commit's worktree started it, wherever the sub-session itself works. What is news of a sub-session is therefore news for every commit that a session above it can have made, whatever event or commit a drain captured it for. Without that, such a commit waited until its day was over (model `drain`, `NewsElsewhere`, `NewsMeanwhile`)."

**5. Sentences that are not what the model has.** None in D88. Two in 5.1 and 5.2, and in both the program does what the model does:

| Sentence | What the model and the program do | What I recommend |
|---|---|---|
| 5.1, step 3: a `commit` event stays "while a session that is open in its worktree (a `session` event and no `end` after it) has a transcript that stops before the commit" | It also stays for a sub-session that a marker named, wherever that one works, when a session of the worktree started it | After "(a `session` event and no `end` after it)" add "**, or a sub-session that a marker named and that a session of that worktree started (§5.2),**". It counts also when that session has ended. For 5.2 the new sentence of point 4 says it |
| 5.2, "Decided again": "While a commit waits for such a session, each drain asks for the size and the modification time of its file" | A drain asks only while a commit **whose marker names the session** is in the queue. The others that wait for it hear of it then. Once no such commit is left, they wait for the next event of the family or for the end of their day (23 steps, in a copy) | Change the sentence and build nothing: "**While a commit whose marker names such a session is in the queue, each drain asks ...**". Taken |

### The whole table for packet M3-21

It is complete: the rows of round 4, those of items 78 and 79, and the two that round 5b changed.

| Promise | Scenarios | What the property test carries |
|---|---|---|
| `NoLinkIsOverlooked` | `Vanishes`, `SubVanishes` | A commit that leaves the queue and is not set aside has every link that `link::decide` finds in what the store has, whatever became of the files, also in its last decision. New: `no_link_is_overlooked` |
| `QuietQueueIsDecided`, `EveryEventIsDecided` | `Vanishes`, `Appears`, `Newer` | `two_drains_that_take_turns_decide_every_event` without its limit: files fail, are gone and come back between any two rounds, and `tried` cannot be read |
| The same two | `NewsElsewhere`, `NewsMeanwhile` | **Item 79.** `every_event_is_decided_by_some_drain` without its exception ("What a sub-session says under its own name ..."). It needs commits in two worktrees, a marker that names a sub-session, and a rebase in one of the two |
| `NoEventIsHeldUp` | `HeldUp`, `HeldMore`, `HeldBoth`, `HeldBehind`, `Late` | **Item 78, with decision 2.** Between any two rounds any transcripts of a family grow, all of them too, and the family does not fit into a round. In front there can be a commit of that family, and behind it one of another session, whose transcript has to be read. An event that was in the queue, and whose own files do not change, is decided or kept on purpose after one drain that nobody kills. In these five scenarios one is enough. With a busy worktree or a file that fails it can take more, and the promise itself has no number. No exception is left. New: `no_event_is_held_up` |
| `ADrainIsBounded`, `ADrainEnds` | `Writer`, `LateStarts`, `Late` | As today. The property lets every transcript grow, so it still shows rule 2 with the new order. `late_starts` does not (below). With decision 2 commits that keep coming can keep a reader going as well, if it does not leave them alone (`Late`, 120 steps). So in `late_starts` a commit should come in each round too |
| `NoEventIsLost` | `Broken`, `SubVanishes`, `NewsElsewhere` | A capture that stops before the commit does not count, and the commit is tried again with its session's event, also in a later round of the same drain. A commit does not go while it waits for a sub-session that a marker named, also when it is another commit's marker |
| `NoLinkWithoutItsSession` | `Taken` | When the store has no current snapshot of the session, the last capture does not count, whatever `facts/` says |
| `OnlyFailuresCount` | `Broken` | As today. A commit that the last capture decides counts no try |

The tests are marked as the others are, for example `// model: Drain.NoEventIsHeldUp (HeldMore)`.

What the packet should say beside the promises. I read all of it and ran nothing. (It was `.work/accept-m320d` then. M3-20 landed with the same files.)

*Item 78.*
- The order of the families comes from `Folded::sessions` (`crates/core/src/drain/round/sessions.rs`), by key. The order inside a family comes from `Looker::family` (`crates/cli/src/drain/family.rs`): the main transcript first, and when that one has no room the function returns without a look at the sub-sessions. That early return has to go.
- The drain notes already which sessions had room (`Settled::look`, `progress.rs`). The shell has to be told. It then goes over all families twice: first for the transcripts that are not in that note, then for the rest.
- For decision 2 see round 5b, above.
- **`late_starts`** (`crates/cli/tests/cli/drain/scenarios.rs`) says that the command ends after two rounds. With the new order the sub-agent has its room in the second round, so the numbers change. The test also stops showing the rule that it is for. The sub-agent has to write on there too, as it now does in the model.

*Item 79.* A commit waits for all members of a family (`members`, `round/decision.rs`) and is told only of those that it knows itself (`candidates`, `commits.rs`). Three places decide what is news:
- `tell_commits` (`round/news.rs`): a snapshot of a session also counts for the commits that have a session above it as a candidate.
- `has_news` and `is_awaited` in `Captured::answer` (`round/commits.rs`): the same. No promise needs `is_awaited`: without it the commit is decided again in each drain once the main session has ended.
- `crates/cli/src/drain/news.rs`, for changed files: with a session that changed, the sessions above it.
- "Above" is every level (5.3 allows 16, the model has two). `SessionFacts` and the ledger's entries have the `parent`. The state file of a session, which `news.rs` reads, does not.
- In `crates/core/tests/drain/properties.rs` three things follow the model. The exception in `is_awaited` goes. `is_looked_at` asks the markers of every commit in the queue and not only the commit's own. `note()` notes the whole family of an event and not only the main transcript.

*The last capture (round 4).*
- **Do not simply drop `carried.failed`.** In a later round of a drain it is all that says that the session has an event of its own that is tried again (`to_store` has only the events of that round). Without it a commit is decided without its session (`SubVanishes`, 19 steps). It should count only while the session cannot be read in this round.
- **There is a third place beside the two of round 4** (`is_unread` in `decision.rs`, `missing` in `candidates.rs`): a session without a state file that only a marker names, whose file is found and cannot be read. There the shell answers with a failure, and `core` fails the commit and counts it, also when the store has the session.
- **`core` has to hear of the failure.** Today the shell answers "as captured", and `core` cannot tell that the file could not be read. If `core` gets both, the failure and what the store has, the rule is one function there and the property test sees it. The test world of `core` then has to answer as the shell does.
- **A sub-session whose file is gone** has to be found by the `parent` in the ledger's entries. The model takes the family as known.
- **Seed 12066 of item 90** has no scenario of its own, because a round of the model looks at every rewrite again. Its promise is `QuietQueueIsDecided (Amend)`.

The README names the tests to write: `news_elsewhere`, `news_meanwhile`, `held_up`, `held_behind`, `vanishes`, `sub_vanishes`, `taken`, `appears` and `newer` in `crates/cli/tests/cli/drain/scenarios.rs`, beside the tests there that are named after their scenarios. The names are proposals.

### What round 5 changed in the model beside the two rules

- **A step that the model did not have**: a commit waits for a sub-session that a marker named, as in the program (`Open`), and such a sub-session has begun for every commit of the round that finds it. Before, no commit in the model waited for a sub-session, so item 79 could not show. A commit that waits for that reason counts as kept on purpose.
- **Two promises are stricter in one point**: an event of a session now also tells of its sub-sessions (`told`). So `QuietQueueIsDecided` and `EveryEventIsDecided` no longer excuse a commit that waits on after such an event.

### Evidence of round 5

The runs of the six configurations stand above, as the files are now.

**That each rule bites**, each change in a copy. Run again in round 5b, with these numbers:

| Change | Scenario | What failed | Steps |
|---|---|---|---|
| Without `fresh-first` (5.1 today) | `HeldUp` | `NoEventIsHeldUp` | 52 |
| It holds between families and not inside one | `HeldUp` | `NoEventIsHeldUp` | 52 |
| It holds inside a family and not between families | `HeldMore` | `NoEventIsHeldUp` | 186 |
| Without `family-news` (the program today) | `NewsElsewhere` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 28; 31 |
| | `NewsMeanwhile` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 20; 31 |
| It holds for changed files and not for snapshots | `NewsMeanwhile` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 30; 31 |
| It holds for snapshots and not for changed files | `NewsMeanwhile` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 20; 22 |
| A commit waits only for the sessions that it knows itself | `NewsElsewhere`; `NewsMeanwhile` | `NoEventIsLost` | 11; 9 |
| A sub-session that a marker finds has begun only for the commit that names it | `NewsElsewhere` | `NoEventIsLost` | 10 |

**All changes of rounds 1 to 4 were made again on this text**, and each older rule was switched off again. Each breaks the promise that it broke before. Three kinds of trace are longer now: without `compare-secrets` 84 or 85 steps (before 58 or 59), "what had no room counts as a try" 27 (18), "a reader that stalls does not say so" 30 (21). What no promise needed before, none needs now. With a power cut (`Cut`) only `QuietQueueIsDecided` fails, as before.

**Richer variants of the two scenarios of item 79**, in a copy: a command that reads beside the hook's drain, two drains in turns, secrets with a drain that gives way after every round, days that end, a kill, an event of S that stops or ends, another family that wants the room, both S and T writing. These are 17 variants, each with the twelve invariants, again with one transcript that fails, and over time: 51 runs, the largest with 1,002,856 states, no error.

**The two promises over time** held in each of the 27 small scenarios by itself as well, with one transcript more that fails (up to 357,669 states). Round 5b did it again with all three. And the conditions that I wrote by hand in `Fairness` are the ones under which each step can be taken (`CanMove`, over the 28 small scenarios).

### Gaps, as in round 5

- Bounded as before: three events (four in `Amend` and `NewsBetween`), three sessions, two drains, one kill or failed write, one transcript that fails (two with `FilesFail`), one time that `tried` cannot be read. It checks the design, not the code.
- **A sub-session that no marker has named yet.** Nobody says that it is at work, so no commit waits for it. When it made a commit whose marker does not name it either, and the commit is decided before the transcript shows the call, the link is lost with the event, and only `scan` finds it (9 steps, with any rule for news). That follows from 5.2 as it is written. The header says it, and no scenario has it.
- Not touched, as you asked: the drain that dies at the same transcript every time (M7-5 item 101 c), and the two double faults of round 4 (late, not lost).
- Left out, each with its reason in the header: leftovers in the store (model `store`), file systems without locks (`Announce.tla`), purge and scrub (model `purge`), chains of rewrites and the known limits of the 60 seconds, damaged and newer files but `tried`, settings that change during a turn, all waiting times.
- From the rounds before: strictly a drain can take one round more than 5.1's bound for each event that comes while a drain of a hook works (no scenario comes near it). And 5.1 does not say whether the facts of an earlier round count when the file has changed since. The model has the program's answer, no, and with the other one nothing fails either.
- `AnEntryHasItsSnapshot` has no test before M2-10.

### Decisions of round 5

All three are taken: the two rules and their sentences, the addition to 5.1, step 3, and the sentence of 5.2 ("While a commit whose marker names such a session is in the queue, each drain asks ..."), for which nothing is built; and decision 2, which is round 5b.

### Out-of-scope observations of round 5

- **A sub-agent that a marker named stays open for good.** The marker gives it the state "began" (`add_found`, `round/candidates.rs`), and no event ever says that it ended, not even the end of its main session. So each later commit that its main session can have made waits a day for it, and with it the evidence that rests on the words of a command alone. (A session counts for a commit up to 30 days after its last event.) `SubagentStop` does name the sub-agent (`agent_id`, `agent_transcript_path`; `docs/research/agent-hooks.md`), but the hook takes it as a `stop` of the main session and drops the name. A requirement that takes it as the end of the sub-session would end that wait.
- From round 4: `has_work` in `crates/cli/src/drain/queue.rs` always says that a commit is awaited, so the look before the lock never asks for open sessions. It breaks nothing (item 90, b).
- A command that is stopped with Ctrl-Z while it has `lock` stops every drain and every command.

## From rounds 1 to 4

All of this still holds. The decisions of these rounds are D73, D82 and D88. What round 3 said of transcripts that fail is replaced by round 4, and round 4's table for M3-21 by the one above.

### Round 4: transcripts that cannot be read

**2. The program already has half of the rule.** In round 3 I wrote that a round uses the facts only while the file is as it was captured, and D82 repeats it. That is wrong. When the file of a main session is gone or cannot be read, `Looker::candidates` (`crates/cli/src/drain/family.rs`) answers with what the store has, since M3-5c, and `a_commit_is_decided_from_what_is_stored` tests it. The audit showed its fault B in `core`, whose test world answers "failed" there, and it says that it did not try the real shell. From reading, not from a run, three cases are missing:
- A sub-session. One whose file cannot be read counts as nothing. One whose file is gone is not even found, because `relatives` finds a family by its files.
- A session whose own event failed in this drain.
- Item 86, a failure that is remembered for the whole drain.

**3. What the model has now.** The transcript of a session can stop being readable at any moment, and can come back as it was. Nobody tells of either. `tried` can stop being readable. The rule is `last-capture` in `Changes`. Five small scenarios are new:

| Scenario | What it has |
|---|---|
| `Vanishes` | A session is captured, and then its file cannot be read when its commit is decided. The file can come back, the commit's day can end, a drain can be killed |
| `SubVanishes` | The same for a sub-session |
| `Taken` | The file is gone, and another command takes the snapshot out of the store |
| `Appears` | Item 86: the file is not there at the session's first event, and is there at the second |
| `Newer` | `tried` cannot be read, a batch is full of commits that wait, and every round gives way |

With `FilesFail` in a configuration, one transcript more fails in every scenario. With it all twelve invariants hold in the 24 small scenarios (`Taken` is left out, see the gaps), in `Stopped` and in `Amend`: that is `Drain.files.full.cfg`. In each small one by itself the two promises over time hold too.

**4. `NoEventIsLost` still leaves out commits whose day is over.** The rule does not make the stronger form true, because that fails with no file failing at all: in `Ordinary` the day ends before the agent's transcript reaches past the commit, and the commit is then decided without it (10 steps). 5.2 wants that: "in that decision nobody is waited for". `NoLinkIsOverlooked` covers what was missing. It speaks of the moment of the decision: a commit that leaves the queue has the link that the last capture in the store shows, also when the file is gone and also when the day is over.

**I had to add a second exception to `NoEventIsLost`**, for a case that no scenario had reached before. In `SubVanishes` a sub-session cannot be read in three drains. The session's event has three failures and is set aside. The commit has only two, because a drain was killed in between, and it is then decided without the sub-session (41 steps). 5.2 allows it: "A session without an event of its own holds no commit up". Such a commit now leaves the queue as "alone", and nothing else is excepted. D88 accepts it.

**5. Item 86** is the scenario `Appears`. With a failure that lasts for the drain, the commit stays in the queue although its link is there (`QuietQueueIsDecided` 37 steps, `EveryEventIsDecided` 38). The second place in the code (`missing` in `candidates.rs`) breaks no promise in any small scenario (1,225,504 states). It only counts a try for nothing, and should follow 5.2 as well.

**6. The two things to put right.** Both were faults of the model and not of the design.
- A drain that only looks now counts for `QuietQueueIsDecided` only when no other one is at work. Counted as before, `Paused` fails with a failing file (30 steps).
- An event that was set aside is now gone when the register is made anew. Before, `Recreated` broke `OnlyFailuresCount` with a failing file (35 steps).

**7. Item 90.**
- *(a) When `tried` cannot be read, what was carried counts.* **The model should have the code's rule, and has it now** (`Newer`). If each turn judges every commit anew, a full batch of commits that wait keeps the one behind it out of every round (`QuietQueueIsDecided` 57 steps, `EveryEventIsDecided` 74). One hole is left with either rule, when `tried` can be read again; D88 has a sentence for it and no rule.
- *(b) A placed commit that `tried` still names counts as awaited when its session is no longer open.* **Leave both as they are.** With the program's condition built in, every promise holds: 130,364 states with two drains in turns and a session that ends between them, 1,227,705 over the small scenarios with a failing file. Within a round the two conditions never gave a different answer. They differ only at the look before the lock, while the event that ended the session is still in the queue, and that event is work anyway. The one other case is after a power cut, which 5.1 accepts.

**8. A drain that dies at the same transcript every time.** The model cannot show it as it is, because a kill there is one of a small number that may come at any point, so sooner or later a drain gets through; with a kill that comes whenever that transcript is read, `EveryEventIsDecided` would fail. What would close it: the drain writes the try into `state/tried` before it reads the transcript and takes it back when the round ends, so that after three deaths the next drain finds three tries and sets the event aside unread. (Not run and not built. It has to be squared with "a stalled drain counts no try".)

**The larger scenarios with one transcript more that fails**, each by itself, twelve invariants, in no gate: `Between` 4,249,881 states, `BetweenSecrets` 6,984,769, `AnyInTurns` 2,342,311 and `Any` 11,408,073, no error. `Ordinary` has no verdict: I stopped it after 17 minutes and 20 million states, with no error until then. It holds with one drain at a time in place of two (1,970,391 states), and without the kill (5,894,057).

**That each rule of round 4 bites**, each change in a copy:

| Change | Scenario | What failed | Steps |
|---|---|---|---|
| The last capture does not count (before D82) | `Vanishes`; `SubVanishes` | `NoLinkIsOverlooked` | 15; 22 |
| | `Vanishes` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 28; 31 |
| `state/facts/` alone says what the last capture reaches (5.2 to the letter) | `Vanishes`; `SubVanishes` | `NoLinkIsOverlooked` | 15; 22 |
| | `Vanishes` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 30; 31 |
| It counts when the store has the snapshot no more | `Taken` | `NoLinkWithoutItsSession` | 21 |
| It counts for a commit that it stops before | `Broken` | `NoEventIsLost` | 9 |
| It counts for main sessions only (the program) | `SubVanishes` | `NoLinkIsOverlooked` | 22 |
| It does not count while an event of its session waits (the program) | `Vanishes`; `SubVanishes` | `QuietQueueIsDecided` | 39; 35 |
| A failure lasts for the whole drain (the program, item 86) | `Appears` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 37; 38 |
| A commit is decided without a session that is tried again | `Broken`; `SubVanishes` | `NoEventIsLost` | 9; 11 |
| The same, only when the session failed earlier in this drain | `SubVanishes` | `NoEventIsLost` | 19 |
| Each turn judges every commit anew when `tried` cannot be read | `Newer` | `QuietQueueIsDecided`; `EveryEventIsDecided` | 57; 74 |

**Two faults at once can still make a commit late**, not lost:
- The store loses the snapshot while the file cannot be read, and then the file is back unchanged (35 steps, in a copy). Nobody says so, and the commit waits for its session's next event or its day's end. For this reason the file never comes back in `Taken`, and `Taken` is not in `Drain.files.full.cfg`.
- A drain is killed before it writes `captured/`, and from then on the file cannot be read. The link is there, and only the commit's event stays until its day is over (40 steps in `Kill`). The model counts that as kept on purpose, as after a power cut, and its comment says so.

### Round 3: a commit that waits, between two turns of a drain

**1. No configuration reached the case.** Four scenarios have two drains. `Stopped` has no commit, and `Writer` has none that waits. `Paused` and `Ordinary` have one session, so a round always has room for all.

I built the fault into a copy, as it was in `queue.rs`, `commits.rs` and `finish.rs`: what waited in a drain's last round counts as decided and awaited in its next turn, whatever `tried` says, and its name is written back. With it `Drain.cfg` stays green, with the same 62,412 states.

`Drain.full.cfg` would have been red, but by another way into the same fault. In `Ordinary` a reader decides the commit, writes its link, and is killed after it deleted the session's event and before it deleted the commit's. The first drain then writes the commit's name back (`QuietQueueIsDecided`, 35 steps). The link is there, and only the event stays for up to a day.

**2. The smallest scenario is `NewsBetween`, in a configuration of its own, `Drain.news.cfg`.** The queue is fixed. It has a commit that waits for the open session S, and the `Stop` events of three sessions in three worktrees, of which a round has room for one. Two drains of hooks take turns after every round, because a waiting command was stopped with Ctrl-Z. Nobody writes, no hook fires, and nobody is killed.

**3. It bites.** With the fault `QuietQueueIsDecided` fails after 38 steps and `EveryEventIsDecided` after 39. Nothing else fails, so no other promise would have shown it. The trace:
- Steps 3 to 14: the first drain stores session Z. `tried` says that the commit waits, and there is no news for it, because S had no room. The drain gives way.
- Steps 15 to 24: the second drain stores S, which is the news for the commit. Session Y still has no room, so the commit is postponed and its name leaves `tried.decided`. The second drain gives way too.
- Steps 25 to 35: the first drain goes on. It takes the commit as one that waits, stores Y, writes the name back and ends.
- Steps 36 to 38: two more drains look and find nothing to do. The commit waits for the next event of S or the end of its day.

In the model as it is, the first drain finds in its second turn that the name is gone. So the commit is due, and its link is written.

**4. The audit's own course of events holds too**, in a copy. There the first drain judges the commit itself, S writes on and stops meanwhile, and the reader that comes between is killed at any point: 3,576,628 states, and with the fault 36 steps. It shows the same as `NewsBetween` at almost 300 times the size, so it is not in the gate.

**5. Two drains that take turns break nothing else that I could find.** In copies I gave 19 other scenarios two drains of hooks, which take turns after every round or whenever a command waits, and I ran 15 fixed queues of four events that way. All eleven invariants hold. `BetweenSecrets` has no verdict with two drains: I stopped it after 13 minutes and 11 million states, with no error until then.

**The fault of M3-20's round 3**, each in a copy:

| Scenario | States without the fault | What fails with it | Steps |
|---|---|---|---|
| `NewsBetween` | 12,398 | `QuietQueueIsDecided`; `EveryEventIsDecided` | 38; 39 |
| Its queue, with a reader that is killed in place of the second hook's drain | 215,086 | `QuietQueueIsDecided` | 37 |
| The audit's course of events, the reader killed | 3,576,628 | `QuietQueueIsDecided` | 36 |
| The same with two drains of hooks, nobody killed | 271,485 | `QuietQueueIsDecided` | 41 |
| `Ordinary` | 3,104,864 | `QuietQueueIsDecided` | 35 |
| The 19 scenarios of `Drain.cfg` | 62,412 | nothing, also over time | |

`ADrainEnds` and the other invariants hold in `NewsBetween` with the fault (13,171 states).

**Two drains of hooks in turns**, in copies, eleven invariants, no error: 1,435 to 8,990,327 states for each of the 19 scenarios, 205,050 for the 15 queues of four different events. With the fault of round 3 `QuietQueueIsDecided` fails in those queues too, after 38 steps.

### What round 2 answered

1. **The decided set** is in every configuration. What failed before and passes now is in the gate: `Late`, `LateStarts`, `Silent`, `Recreated`, `Secrets`, `SecretsBusy`, `SecretsLong` and `FullBatch` in the fast one, `BetweenSecrets`, `Between` and `AnyInTurns` in the full one. `Cut` is in none, and the header says why. The switches for rules that you did not take are gone from the model.
2. **Where D73 follows the program, nothing breaks.** The model now has both: a drain stalls only when work had no room, and the due commits wait with a family that has no room. The second even closes half of fault 1. Commits that keep coming no longer keep a reader going, with or without `only-first`; sessions that keep beginning still do. It also has a price, which no promise covers: packet M3-21 is the answer to it.
3. **D72, the session refs first: all promises hold.** The model writes in two transactions. A drain can be killed before, between and after them, Git can be killed inside the first with any part of the session refs moved, and Git can refuse either one. `KillTwo` is new and moves two session refs in one round. The new invariant `AnEntryHasItsSnapshot` has the name that it has in the model `store`. With the ledger first, or with one transaction for all, it fails after 6 or 7 steps.
4. **A file of `captured/` that could not be written** is in the model too (the second way into fault 4). It holds.

**Which rule is needed for what.** Today's text with one rule taken away:

| Without | What fails | Steps |
|---|---|---|
| `only-first` | `ADrainIsBounded` in `LateStarts` | 142 |
| `missing-is-news` | `QuietQueueIsDecided` in `Silent` | 18 |
| `compare-secrets` | `QuietQueueIsDecided` in `Secrets`, `SecretsBusy`, `SecretsLong`, `BetweenSecrets`, `AnyInTurns` | 58, 59, 58, 59, 58 |
| `ask-store` | `NoLinkWithoutItsSession` in `Between`, `BetweenSecrets` | 21, 21 |
| `begin-anew` | nothing (`Recreated`, `Between`, `BetweenSecrets`) | |
| `ask-store` and `begin-anew` | `NoLinkWithoutItsSession` in `Recreated`, `Between`, `BetweenSecrets` | 23, 21, 21 |
| the commits wait with the family, and `only-first` | `ADrainIsBounded` in `Late` | 120 |

`begin-anew` is therefore a rule for clarity and not for a promise: `ask-store` covers it.

**How far a drain goes.** The most rounds that any drain reaches in the scenarios of `Drain.cfg` and in `Stopped` is 4, where the bound of 5.1 (1, 3 for each event, 2 for each session) allows 6 to 16. A quiet queue needs one drain; two after a kill or a failed write, and in `Rebase`; three in `Broken`, where a transcript cannot be read and has three tries.

### Evidence of round 2

`Between`, `BetweenSecrets` and `AnyInTurns` passed the temporal properties too, each by itself (1 to 3 minutes). They are not in the gate for that: with all five larger ones in one run TLC had not ended after 17 minutes and used 8 GB, and I stopped it. `Any` and `Ordinary` have the numbered forms only.

Each scenario alone with all invariants. The first three columns are round 1's, with the lengths of the traces under the old text; the model had the refs as one step then, so the numbers of states cannot be compared.

| Scenario | 5.1 before D73 | Rule of round 2 of M3-20 | Program of round 2, as I read it | 5.1 now |
|---|---|---|---|---|
| `TwoWorktrees` | 5,498 | 5,498 | 5,498 | 5,187 |
| `Writer` | 4,478 | 4,478 | 4,478 | 5,084 |
| `TwoCommits` | 7,008 | 7,008 | 7,008 | 7,489 |
| `HeldUp` | 1,441 | 1,441 | 1,085 | 1,246 |
| `Broken` | 5,382 | 5,382 | 5,382 | 5,079 |
| `Paused` | 4,451 | 4,451 | 4,451 | 4,267 |
| `Rebase` | 5,983 | 5,983 | 5,983 | 6,246 |
| `FullBatch` | 213 | 213 | **QuietQueueIsDecided, 63** | 195 |
| `Known` | 95 | 95 | 95 | 83 |
| `Kill` | 1,440 | 1,440 | 1,440 | 1,977 |
| `KillTwo` | | | | 2,963 |
| `Turns` | 2,263 | 2,263 | 1,865 | 1,981 |
| `Late` | **ADrainIsBounded, 89** | **ADrainIsBounded, 89** | 2,942 | 3,452 |
| `LateStarts` | **ADrainIsBounded, 109** | **ADrainIsBounded, 109** | **ADrainIsBounded, 109** | 2,877 |
| `Silent` | **QuietQueueIsDecided, 17** | **QuietQueueIsDecided, 17** | **QuietQueueIsDecided, 17** | 1,926 |
| `Recreated` | **NoLinkWithoutItsSession, 22** | 6,280 | 7,252 | 7,322 |
| `Secrets` | **QuietQueueIsDecided, 62** | 652 | 828 | 433 |
| `SecretsBusy` | **QuietQueueIsDecided, 63** | 34,473 | 5,886 | 4,486 |
| `SecretsLong` | **QuietQueueIsDecided, 62** | **QuietQueueIsDecided, 62** | **QuietQueueIsDecided, 62** | 119 |
| `Stopped` | 20,838 | 20,838 | 26,082 | 27,738 |
| `Amend` | 73,245 | 73,245 | 73,920 | 74,029 |
| `Ordinary` | 1,221,522 | 1,221,522 | 1,501,367 | 3,104,864 |
| `NewsBetween` | | | | 12,398 |
| `Between` | **NoLinkWithoutItsSession, 20** | 182,558 | 182,572 | 204,208 |
| `BetweenSecrets` | **QuietQueueIsDecided, 63** | **NoEventIsLost, 31** | **NoEventIsLost, 31** | 312,913 |
| `Any` | 1,120,409 | 1,120,409 | 889,049 | 971,703 |
| `AnyInTurns` | **QuietQueueIsDecided, 62** | 176,774 | 181,526 | 192,299 |
| `Cut` | **QuietQueueIsDecided, 14** | **QuietQueueIsDecided, 14** | **QuietQueueIsDecided, 14** | QuietQueueIsDecided, 15: accepted |

These numbers are from round 2, but for `NewsBetween`. The 19 scenarios of `Drain.cfg` had 62,412 states together in round 2 and 62,297 in round 4. In round 5, which made three of them wider, they had 93,582. `Late` is in `Drain.ends.cfg` since round 5b, and the other 18 have 73,325. Four more scenarios, in a copy, hold too (4,400 to 60,335 states): both transcripts of a family grow, the same with two kills, a kill in the audit's first shape, and a kill in an amend.

**That it bites.** Each change was made in a copy; the model in the repository was never changed for it. I ran all of them again in rounds 3, 4, 5 and 5b, and each breaks the same promise. The lengths are those of round 2; with two workers they vary by a step or two.

| Change | Scenario | What failed | Steps |
|---|---|---|---|
| None of the three rules, as before M3-20 | TwoWorktrees | `ADrainIsBounded`; `ADrainEnds` | 83; 89 |
| Rule 2 off: a drain goes on although it left work and settled nothing | Writer | `ADrainIsBounded`; `ADrainEnds` | 76; 90 |
| Rule 2: a session stored again is settled again | Writer | `ADrainIsBounded`; `ADrainEnds` | 76; 90 |
| Rule 2: room for a transcript that the store has settles nothing | Known | `QuietQueueIsDecided` | 32 |
| Rule 1 off, and the first commit of the batch has the room | TwoWorktrees | `QuietQueueIsDecided` | 50 |
| Rule 3: the room bounds the first commit too | TwoWorktrees | `QuietQueueIsDecided` | 50 |
| Rule 3: a first transcript that is larger than the room is not read | Writer | `QuietQueueIsDecided` | 32 |
| Rule 3: what waited in a full batch is not carried | FullBatch | `QuietQueueIsDecided` | 59 |
| What waited in one turn counts as decided in the next, whatever `tried` says (round 3) | NewsBetween | `QuietQueueIsDecided`; `EveryEventIsDecided` | 38; 39 |
| The ledger moves before the session refs | Kill | `AnEntryHasItsSnapshot` | 7 |
| One transaction moves all refs | Kill | `AnEntryHasItsSnapshot` | 6 |
| A round goes on as if Git had not refused | Kill | `NoEventIsLost` | 10 |
| `captured/` is written before `tried` | Kill | `QuietQueueIsDecided` | 24 |
| Events are deleted before the refs move | Kill | `NoEventIsLost` | 6 |
| A session's event is done although its family had no room | Writer | `NoEventIsLost` | 12 |
| A commit that nothing reaches is dropped at once | Amend | `NoEventIsLost` | 11 |
| A rewrite is done while its old commit waits | Amend | `NoEventIsLost` | 29 |
| Links are written without a look at the ledger | Kill | `NothingIsWrittenTwice` | 13 |
| A turn tries again what failed in an earlier one | Broken | `OnlyFailuresCount` | 17 |
| What had no room counts as a try | Writer | `OnlyFailuresCount` | 18 |
| An event that failed three times is not set aside | Broken | `TypeOK` | 27 |
| A drain works without the lock | Writer | `OneWriter` | 8 |
| A hook returns only when nobody has the lock | Stopped | `AHookNeverWaits` | 4 |
| A reader that stalls does not say so | Writer | `AnAnswerSaysWhatItLacks` | 21 |
| A drain never asks for the lock while a command waits | Stopped | `EveryEventIsDecided` | 12 |

**What nothing needs**, over all 125 queues of three events (round 2) and the scenarios of the fast gate, `NewsBetween` among them (run again in rounds 3, 4, 5 and 5b). Rule 1 alone, or "the first that no round has judged" alone, can go: each covers for the other. The facts of an earlier round only save work. That the due commits wait with a family is not needed either.

**Fairness, and what gives it in the product.** I took each part away by itself. `ADrainEnds` needs only the first. `EveryEventIsDecided` needs all four (without one it fails after 3 to 18 steps). The promises on hooks, on losing and doubling and on tries need none.

| Needed | For | What gives it |
|---|---|---|
| A drain that runs goes on | both | The operating system, and a Git that ends. Nothing limits Git's time (M7-5, item 16) |
| A drain that asks again and again gets a lock that is free again and again, also after it gave way | `EveryEventIsDecided`, while commands keep coming | Some 200 requests in 10 seconds against commands that hold the lock for a moment. Very likely, not certain |
| A command that has the lock gives it back | `EveryEventIsDecided` | It ends, or the system takes the lock from a dead one. Not so for one that is stopped with Ctrl-Z while it has the lock |
| While events wait, somebody drains | `EveryEventIsDecided` | A later hook, or a command that reads. **No timer.** Where nobody works any more the queue stays, and `status` shows it |

### What round 1 found (for D73)

Under the old text five faults, each with its scenario in the table above:
- **A reader that does not end** (`LateStarts`, `Late`). S has a sub-agent, ends a turn and writes on. The reader's round has room for S alone and stores it, and S grows. Another session begins. The next round reads S again, which settles nothing, and takes the new `Start`, which settles something, so it goes on for as long as sessions begin.
- **With secrets, a family that is never done** (`Secrets`, `SecretsBusy`, `SecretsLong`, `AnyInTurns`). Every round gives way and nothing learned was kept, so each turn reads the same session again. One waiting command that is stopped with Ctrl-Z was enough.
- **A link to a session that the store lost** while the drain gave way (`Recreated`, `Between`).
- **A session without hooks, after a kill** between `tried` and `captured/` (`Silent`): nothing said what its file had been, so nobody looked at it until its commit's day was over.
- **A power cut** (`Cut`): the state files have no order on the disk.

The rule of round 2 of M3-20 (with secrets, what was learned outlasts the turn when the queue has no new event) closed the second with two gaps: a queue longer than a drain remembers never becomes quiet (`SecretsLong`), and an event can be taken as done by a capture that is older than a secret named between two turns (`BetweenSecrets`). The program also dropped what waited in a full batch (`FullBatch`).
