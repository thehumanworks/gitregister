MODEL: drain
STATUS: done, round 3. No configuration had the audit's case. `Drain.news.cfg` is new and has it: about ten seconds, for the fast gate, and it fails with the fault of M3-20's round 3. No step of the model changed, and every promise holds in the four configurations. Two decisions are open: a sentence for 5.1, and a rule for item 87 of M7-5, where a link comes late or is lost. You noted "the model first" there, so I tried it in copies.
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004

## Round 3: a commit that waits, between two turns of a drain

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

## Line for `verification/models.txt`

The three lines that are there stay as they are. New:

```
fast verification/models/drain/Drain.tla Drain.news.cfg 12000 TypeOK OneWriter NoEventIsLost NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided
```

`AHookNeverWaits` and `AnAnswerSaysWhatItLacks` are not named, because in this scenario no hook fires and nobody reads.

## What changed

All in `/Users/tomas/experiments/gitregister/.work/model-drain`, on top of dev's state:
- `verification/models/drain/Drain.news.cfg`: new and untracked, so Nix does not see it until you stage it.
- `verification/models/drain/Drain.tla`: the scenario `NewsBetween`, its line in the table of changes that bite, and three comments (one said that the lengths of traces vary by one between runs; it is up to two). No step, rule or promise changed.
- `verification/models/drain/Drain.full.cfg`: its comment said "every scenario but the power cut", which is no longer true. Only the comment changed.
- `verification/models/README.md`: the row of `EveryEventIsDecided` and `QuietQueueIsDecided` names the scenario and round 4's tests. All of them exist in `.work/m320` and `.work/accept-m320d`. If a name changes before the packet lands, the row has to follow.
- `docs/plan/reports/MODEL-drain.md`: this report.

My copy has `verification/models`, `docs/plan/reports` and `docs/plan/reviews` of dev at 33f08d9, with the model `store`, and my changes on top. In the README only the one row differs. What changed in 5.1 with D80 is about packs, which this model leaves out, and its quotations still match. The hook refuses writes to `docs/spec`, `docs/plan/tasks` and `STATUS.md`, also in a copy, so those are old there. I read them in the main tree.

## Evidence

TLC 2.19 through `scripts/qa/tla.sh one`, two workers, one run at a time, on the final files under their real names, at a load of 120 to 140.

| Configuration | Distinct states | Depth | Time | Result |
|---|---|---|---|---|
| `Drain.news.cfg`: 1 scenario, nine invariants, both temporal properties | 12,398 | 43 | 7s | no error |
| `Drain.cfg`: 19 scenarios, eleven invariants, both temporal properties | 62,412 | 63 | 28s | no error |
| `Drain.ends.cfg`: 2 scenarios, both temporal properties | 101,767 | 50 | 1min 19s | no error |
| `Drain.full.cfg`: 26 scenarios, eleven invariants | 4,950,166 | 89 | 4min 24s | no error |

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

**Items 86 and 87 of M7-5**, in copies ("Needs a decision", 2). "Late": a commit stays although nothing is to be waited for (`EveryEventIsDecided`). "Lost": a round is done with a commit without the link that the last capture shows (`NoLinkIsOverlooked`, which only the copies have). The number is the length of the trace.

| Rules | `Moment` | `Later` | `Gone` | `Appears` | The 20 small scenarios |
|---|---|---|---|---|---|
| As the model has them | late, 31 | late, 33; lost, 15 | lost, 15 | holds | late in 6: `TwoCommits`, `Rebase`, `Kill`, `KillTwo`, `Silent`, `NewsBetween` |
| With what the program does in item 86 | late, 31 | late, 33; lost, 15 | lost, 15 | late, 38 | not run |
| Such a commit is not named in `decided` | holds | lost, 15 | lost, 15 | holds | not late; "lost" not run |
| The last capture counts (recommended) | holds | holds | holds | holds | all hold |

In `Moment` the file cannot be read in just the round that decides the commit. In `Later` it can be read after that, and is gone before the day ends. In `Gone` it can never be read again. `Appears` is item 86. In the 20 small scenarios any transcript can be unreadable for a while, once. The last row was run with ten of the eleven invariants (all but the form with a number, see the gaps) and both temporal properties, 585 to 118,719 states a scenario. `Amend` holds with all eleven, without the temporal properties (396,902).

In `Appears` the model writes the link at once, and only the event stays. That item 86 can lose a link too the audit found in the code, not the model.

Where no file fails for a moment, the model as it is keeps the new promise: the 20 small scenarios, `Amend` and `Ordinary`, 3,253,703 states.

**Two drains of hooks in turns**, in copies, eleven invariants, no error: 1,435 to 8,990,327 states for each of the 19 scenarios, 205,050 for the 15 queues of four different events. With the fault of round 3 `QuietQueueIsDecided` fails in those queues too, after 38 steps.

## Not done / known gaps

- Bounded: three events (four in `Amend` and `NewsBetween`), three sessions, two drains, one kill or failed write, one pause, one change of settings. It checks the design, not the code.
- A round that settled nothing is followed by one more when an event came meanwhile. Strictly the bound is therefore one round more for each event that comes while a drain of a hook works. No scenario comes near the bound.
- Left out, each with its reason in the header: leftovers in the store (model `store`), purge and scrub (model `purge`), chains of rewrites and the known limits of the 60 seconds, damaged and newer files, settings that change during a turn, all waiting times. For file systems without locks the header names the model `store`, which does not have them (M7-5, item 89).
- 5.1 does not say whether the facts of an earlier round count when the file has changed since. The model has the program's answer (no). With the other one nothing fails either.
- `scripts/gate` and cargo were not run, as the task asked. Until `models.txt` has the new line, `tla.sh fast` refuses `Drain.news.cfg`.
- Of round 4 I read the report and the audit, and of the code only what this is about (`queue.rs`, `commits.rs`, `decision.rs` and the new tests). I ran none of its tests.
- `AnEntryHasItsSnapshot` has no test before M2-10.
- The model leaves out transcripts that fail for a moment, and its header does not say so. Its promise `NoEventIsLost` leaves out commits whose day is over, so it cannot show a link that is lost at the last decision. Decision 2 closes both.
- The form with a number, `QuietQueueIsDecided`, is too strict once a file can fail for a moment and two drains work. In `Paused` three drains look and find nothing while another is still in its round. The number has to be counted otherwise when that step goes into the model.
- In the model an event that was set aside stays so when the register is made anew. No scenario has both, so no result depends on it. It has to be put right together with item 87. The two differences in item 90 I did not look at.

## Needs a decision

**1. What a later turn takes over of a commit that waited.** 5.1 does not say. Round 3 of the packet followed a reading that the text allows. 5.1, rule 3: "What waited in a full batch is carried to the next turn like everything else that waited". FORMATS §6: a waiting commit that `decided` does not name "is decided in the next drain". And a drain that gave way and began again "is one drain". So the drain that found the commit waiting need not decide it when its name is gone.

Change, in 5.1 after the sentence that is quoted: "**Only its place is carried. Whether a commit still waits `state/tried` says in every round, because another drain can have had news for it between two turns and no room to decide it.**" In FORMATS §6 "is decided in the next drain" becomes "is decided in the next round that has room for it". This is what the model and round 4 do, and it costs nothing. I recommend it.

**2. A transcript that cannot be read for a while** (M7-5, items 86 and 87, for `M3-21`). Both items need only one drain, and in both the link can come late or be lost, as the audit of round 4 found.
- **Item 86 is in the code alone.** 5.2 says "in a round in which a session ... could not be read", and the model does the same. The program asks `carried.failed`, which lasts for the whole drain. With that built in, the model fails on the course that the item describes. The implementer's fix is right, and no text has to change.
- **Item 87 is in the design.** The commit is judged while the file of an open session cannot be read, so it waits, and `tried` names it as decided. When the file can be read again, nobody says so: the link comes late. When the file is gone at the end of the day, the link is lost, although the store has the transcript that shows it.

The rule that closes item 87: **when a transcript cannot be read, the session's last capture counts for a commit that it reaches past, as long as the store has that snapshot.** Its facts are there already (`state/facts/`), but a round uses them only while the file is as it was captured.

| | This rule | Such a commit is not named in `decided` (the implementer's idea) | Leave it as a known limit |
|---|---|---|---|
| The link comes late | no | no | yes |
| The link is lost when the file is gone for good | no | yes | yes |
| Cost | None that I see. Without kept facts the commit waits as it does today | A round for that commit in every drain and every command that reads, while the file cannot be read | None |

**I recommend this rule.** With it every promise holds in all 25 scenarios that I ran, but for the form with a number in `Paused` (see the gaps). A commit that the last capture does not reach past still waits for the session's next event, as 5.2 has it. The text would be:
- 5.2, at "Not without its session": "**When its file cannot be read, a session counts by its last capture (`state/facts/`) for a commit that this capture reaches past, as long as the store has the snapshot.**"
- FORMATS §6, `facts`, after "and is itself current": "**, or when the transcript cannot be read, for a commit that they reach past**".

The model would get about ten changed lines, one step, the new promise and the four scenarios, each a few seconds. I did not put them in, because nothing else was to change.

Of round 2's two points the sentence on the power cut is in 5.1, and the order in which a round reads transcripts is packet M3-21 (M7-5, item 78).

## Out-of-scope observations

- The tests of the other scenarios name them, as in `// model: Drain.QuietQueueIsDecided (Silent)`. `what_a_drain_noted_that_gave_way_as_well_is_news` in `crates/core/tests/drain/turns.rs` is `NewsBetween` and could say so.
- Nothing counts a crash. A drain that dies at the same transcript every time never comes to the events behind it.
- A command that is stopped with Ctrl-Z while it has `lock` stops every drain and every command.

## From rounds 1 and 2

The model is ARCHITECTURE 5.1 after D72 and D73. All of this still holds. New in it are only the two lines of `NewsBetween`.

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

These numbers are from round 2, but for `NewsBetween`. No step has changed since. Four more scenarios, in a copy, hold too (4,400 to 60,335 states): both transcripts of a family grow, the same with two kills, a kill in the audit's first shape, and a kill in an amend.

**That it bites.** Each change was made in a copy; the model in the repository was never changed for it. I ran all of them again in round 3, and each breaks the same promise. The lengths are those of round 2; with two workers they vary by a step or two.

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

**What nothing needs**, over all 125 queues of three events (round 2) and the scenarios of the fast gate, `NewsBetween` among them (run again in round 3). Rule 1 alone, or "the first that no round has judged" alone, can go: each covers for the other. The facts of an earlier round only save work. That the due commits wait with a family is not needed either.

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
