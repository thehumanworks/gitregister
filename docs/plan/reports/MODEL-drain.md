MODEL: drain
STATUS: done. The model says what ARCHITECTURE 5.1 says after D72 and D73, and no promise fails. It can land. One sentence of 5.1 (the power cut) says a little too much, and I propose one optional rule.
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004

## The answer

**Every promise holds with the decided rules**: the eleven invariants in all 26 scenarios, both temporal properties in 24 of them. The 27th scenario is the power cut, which 5.1 accepts.

1. **The decided set** is in every configuration. What failed before and passes now is in the gate: `Late`, `LateStarts`, `Silent`, `Recreated`, `Secrets`, `SecretsBusy`, `SecretsLong` and `FullBatch` in the fast one, `BetweenSecrets`, `Between` and `AnyInTurns` in the full one. `Cut` is in none, and the header says why. The switches for rules that you did not take are gone from the model.
2. **Where D73 follows the program, nothing breaks.** The model now has both: a drain stalls only when work had no room, and the due commits wait with a family that has no room. The second even closes half of fault 1. Commits that keep coming no longer keep a reader going, with or without `only-first`; sessions that keep beginning still do. It also has a price, which no promise covers: "Needs a decision", 2.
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

**How far a drain goes.** The most rounds that any drain reaches in the fast scenarios and `Stopped` is 4, where the bound of 5.1 (1, 3 for each event, 2 for each session) allows 6 to 16. A quiet queue needs one drain; two after a kill or a failed write, and in `Rebase`; three in `Broken`, where a transcript cannot be read and has three tries.

## What changed

All in `/Users/tomas/experiments/gitregister/.work/model-drain`, nothing else touched:
- `verification/models/drain/Drain.tla`: the steps as above, the header rewritten.
- `verification/models/drain/Drain.cfg` (fast), `Drain.full.cfg` (full), and new `Drain.ends.cfg` (full: the temporal properties in two larger scenarios).
- `verification/models/README.md`: ten rows in place of my nine. On `dev` they go under the rows that are there. All tests they name exist in M3-20's tree (round 3, not finished), but for the one of M2-10.
- `docs/plan/reports/MODEL-drain.md`: this report.

`Drain.ends.cfg` is untracked, so Nix does not see it until you stage it. The other files were staged by somebody else after round 1, in their old state; I did not touch the index.

Lines for `verification/models.txt`:

```
fast verification/models/drain/Drain.tla Drain.cfg 62000 TypeOK OneWriter NoEventIsLost NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided
full verification/models/drain/Drain.tla Drain.full.cfg 4950000 TypeOK OneWriter NoEventIsLost NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded
full verification/models/drain/Drain.tla Drain.ends.cfg 101000 TypeOK ADrainEnds EveryEventIsDecided
```

## Evidence

TLC 2.19 through `scripts/qa/tla.sh one`, two workers, one run at a time, on the final files under their real names. The machine had a load of 60 to 150. At a load of up to 295 the fast one took 36 s and the full one 8 min 34 s.

| Configuration | Distinct states | Depth | Time | Result |
|---|---|---|---|---|
| `Drain.cfg`: 19 scenarios, eleven invariants, both temporal properties | 62,412 | 63 | 30s | no error |
| `Drain.full.cfg`: 26 scenarios, eleven invariants | 4,950,166 | 89 | 07min 34s | no error |
| `Drain.ends.cfg`: 2 scenarios, both temporal properties | 101,767 | 50 | 01min 33s | no error |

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
| `Between` | **NoLinkWithoutItsSession, 20** | 182,558 | 182,572 | 204,208 |
| `BetweenSecrets` | **QuietQueueIsDecided, 63** | **NoEventIsLost, 31** | **NoEventIsLost, 31** | 312,913 |
| `Any` | 1,120,409 | 1,120,409 | 889,049 | 971,703 |
| `AnyInTurns` | **QuietQueueIsDecided, 62** | 176,774 | 181,526 | 192,299 |
| `Cut` | **QuietQueueIsDecided, 14** | **QuietQueueIsDecided, 14** | **QuietQueueIsDecided, 14** | QuietQueueIsDecided, 15: accepted |

These numbers are of the file before one invariant got its new name; no step changed after them, and the three runs above are of the last one. Four more scenarios, in a copy, hold too (4,400 to 60,335 states): both transcripts of a family grow, the same with two kills, a kill in the audit's first shape, and a kill in an amend.

**That it bites.** Each change was made in a copy; the model in the repository was never changed for it.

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

**What nothing needs**, over the fast scenarios and all 125 queues of three events. Rule 1 alone, or "the first that no round has judged" alone, can go: each covers for the other. The facts of an earlier round only save work. That the due commits wait with a family is not needed either.

**Fairness, and what gives it in the product.** I took each part away by itself. `ADrainEnds` needs only the first. `EveryEventIsDecided` needs all four (without one it fails after 3 to 18 steps). The promises on hooks, on losing and doubling and on tries need none.

| Needed | For | What gives it |
|---|---|---|
| A drain that runs goes on | both | The operating system, and a Git that ends. Nothing limits Git's time (M7-5, item 16) |
| A drain that asks again and again gets a lock that is free again and again, also after it gave way | `EveryEventIsDecided`, while commands keep coming | Some 200 requests in 10 seconds against commands that hold the lock for a moment. Very likely, not certain |
| A command that has the lock gives it back | `EveryEventIsDecided` | It ends, or the system takes the lock from a dead one. Not so for one that is stopped with Ctrl-Z while it has the lock |
| While events wait, somebody drains | `EveryEventIsDecided` | A later hook, or a command that reads. **No timer.** Where nobody works any more the queue stays, and `status` shows it |

## What round 1 found (for D73)

Under the old text five faults, each with its scenario in the table above:
- **A reader that does not end** (`LateStarts`, `Late`). S has a sub-agent, ends a turn and writes on. The reader's round has room for S alone and stores it, and S grows. Another session begins. The next round reads S again, which settles nothing, and takes the new `Start`, which settles something, so it goes on for as long as sessions begin.
- **With secrets, a family that is never done** (`Secrets`, `SecretsBusy`, `SecretsLong`, `AnyInTurns`). Every round gives way and nothing learned was kept, so each turn reads the same session again. One waiting command that is stopped with Ctrl-Z was enough.
- **A link to a session that the store lost** while the drain gave way (`Recreated`, `Between`).
- **A session without hooks, after a kill** between `tried` and `captured/` (`Silent`): nothing said what its file had been, so nobody looked at it until its commit's day was over.
- **A power cut** (`Cut`): the state files have no order on the disk.

The rule of round 2 of M3-20 (with secrets, what was learned outlasts the turn when the queue has no new event) closed the second with two gaps: a queue longer than a drain remembers never becomes quiet (`SecretsLong`), and an event can be taken as done by a capture that is older than a secret named between two turns (`BetweenSecrets`). The program also dropped what waited in a full batch (`FullBatch`).

## Not done / known gaps

- Bounded: three events (four in `Amend`), three sessions, two drains, one kill or failed write, one pause, one change of settings. It checks the design, not the code.
- A round that settled nothing is followed by one more when an event came meanwhile. Strictly the bound is therefore one round more for each event that comes while a drain of a hook works. No scenario comes near the bound.
- Left out, each with its reason in the header: file systems without locks and leftovers (model `store`), purge and scrub (model `purge`), chains of rewrites and the known limits of the 60 seconds, damaged and newer files, settings that change during a turn, all waiting times.
- 5.1 does not say whether the facts of an earlier round count when the file has changed since. The model has the program's answer (no). With the other one nothing fails either.
- `scripts/gate` and cargo were not run, as the task asked. Until `models.txt` has the three lines, `tla.sh fast` refuses the configurations.
- Of M3-20's round 3 I read the tests and what this report names, not the whole of the code. `AnEntryHasItsSnapshot` has no test before M2-10.

## Needs a decision

**1. The sentence on the power cut** (5.1, step 3 of the writes). "Nothing is lost by it: the store has the session and the link." The link can be missing until the day is over.
S worked in two worktrees and its `Stop` comes. That is news for a commit of S that waits in the second one. The commit also needs the transcript of another session, for which the round has no room, so the round stores S and leaves the commit to the next. The power goes. The disk has the deletion of the `Stop` and the old `tried`, which calls the commit decided, and no later drain finds news (15 steps, checked in a copy). When the commit's day is over its link is written (checked).
Change: "**Nothing is lost by it: the store has the session, and the link is there or is written when that day is over.**" I recommend it.

**2. Optional: which transcripts a round reads first.** 5.1 does not say. An agent whose transcript fills a round and who writes on between every two rounds then holds up what does not concern it: its sub-agent never has room, every drain stalls, and with that family waits every due commit of the repository and a session that ended in another worktree (`NoEventIsHeldUp` in `HeldUp`, 52 steps). Before the commits waited with the family, only the ended session was held up. In the program it takes two transcripts of one family with more than 32 MiB together (the room is 64 MiB, and each counts twice), because a round looks at sessions in a fixed order (read in M3-20's tree, not run). It ends when the agent writes nothing between two rounds, and until then a reader says that events wait.
Change: "**A round reads first the transcripts for which no round of this drain had room.**" With it nothing is held up in any fast scenario, and all eleven invariants hold there and in all 125 queues (57,586 and 674,890 states). The drain has the set already (`Settled::looked`). I recommend it as a small packet after M3-20, not as a condition for it; then `NoEventIsHeldUp` goes into the fast gate.

## Out-of-scope observations

- Nothing counts a crash. A drain that dies at the same transcript every time never comes to the events behind it.
- A command that is stopped with Ctrl-Z while it has `lock` stops every drain and every command.
