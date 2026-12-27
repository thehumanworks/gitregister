MODEL: drain
STATUS: done, round 4. The model now has D82 point 2: transcripts that cannot be read for a while or for good, the rule, and the promise `NoLinkIsOverlooked`. Every promise holds in all six configurations. Two of them are new, one for the fast gate. I have to correct two things that I wrote in round 3: the program already has half of the rule, and `state/facts/`, which I named in the sentence for 5.2, is not enough. Four decisions are open: two sentences, one limit, and what else goes into M3-21.
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004

## Round 4: transcripts that cannot be read (D82, for packet M3-21)

**1. The sentences of D82.** 5.1 (only the place is carried) and FORMATS §6 on `tried` say what I meant. In 5.2, "Not without its session", three things differ. "Needs a decision", 1, has the text.
- *"(`state/facts/`)"* were my own words, and they are too narrow. A file of `facts/` that could not be written does not stop a drain, and is then older than the store. Read by the file alone, the rule still loses the link (15 steps) or brings it late (30). The program reads the stored transcript when the file does not help, and so does the model.
- *Which sessions.* The sentence follows the one on sessions without an event of their own, so it can be read as being about those only. It is meant for every session that can have made the commit: open or ended, a sub-session, and also one whose own event is still tried again. So it is an exception to the first sentence of that point.
- *"when the file is gone at the end of the day"* is too narrow. No commit waits for a sub-session or for a session that ended, so there the link is lost at once (`SubVanishes`, 22 steps).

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

**I had to add a second exception to `NoEventIsLost`**, for a case that no scenario had reached before. In `SubVanishes` a sub-session cannot be read in three drains. The session's event has three failures and is set aside. The commit has only two, because a drain was killed in between, and it is then decided without the sub-session (41 steps). 5.2 allows it: "A session without an event of its own holds no commit up". Such a commit now leaves the queue as "alone", and nothing else is excepted. This is "Needs a decision", 3.

**5. Item 86** is the scenario `Appears`. With a failure that lasts for the drain, the commit stays in the queue although its link is there (`QuietQueueIsDecided` 37 steps, `EveryEventIsDecided` 38). The second place in the code (`missing` in `candidates.rs`) breaks no promise in any small scenario (1,225,504 states). It only counts a try for nothing, and should follow 5.2 as well.

**6. The two things to put right.** Both were faults of the model and not of the design.
- A drain that only looks now counts for `QuietQueueIsDecided` only when no other one is at work. Counted as before, `Paused` fails with a failing file (30 steps).
- An event that was set aside is now gone when the register is made anew. Before, `Recreated` broke `OnlyFailuresCount` with a failing file (35 steps).

**7. Item 90.**
- *(a) When `tried` cannot be read, what was carried counts.* **The model should have the code's rule, and has it now** (`Newer`). If each turn judges every commit anew, a full batch of commits that wait keeps the one behind it out of every round (`QuietQueueIsDecided` 57 steps, `EveryEventIsDecided` 74). One hole is left with either rule, when `tried` can be read again: "Needs a decision", 2.
- *(b) A placed commit that `tried` still names counts as awaited when its session is no longer open.* **Leave both as they are.** With the program's condition built in, every promise holds: 130,364 states with two drains in turns and a session that ends between them, 1,227,705 over the small scenarios with a failing file. Within a round the two conditions never gave a different answer. They differ only at the look before the lock, while the event that ended the session is still in the queue, and that event is work anyway. The one other case is after a power cut, which 5.1 accepts.

**8. A drain that dies at the same transcript every time.** The model cannot show it as it is, because a kill there is one of a small number that may come at any point, so sooner or later a drain gets through; with a kill that comes whenever that transcript is read, `EveryEventIsDecided` would fail. What would close it: the drain writes the try into `state/tried` before it reads the transcript and takes it back when the round ends, so that after three deaths the next drain finds three tries and sets the event aside unread. (Not run and not built. It has to be squared with "a stalled drain counts no try".)

## For packet M3-21

| Promise | Scenarios | What the property test carries |
|---|---|---|
| `NoLinkIsOverlooked` | `Vanishes`, `SubVanishes` | A commit that leaves the queue and is not set aside has every link that `link::decide` finds in what the store has, whatever became of the files, also in its last decision. Proposed name: `no_link_is_overlooked` |
| `QuietQueueIsDecided`, `EveryEventIsDecided` | `Vanishes`, `Appears`, `Newer` | `two_drains_that_take_turns_decide_every_event` without its limit: files fail, are gone and come back between any two rounds, and `tried` cannot be read |
| `NoEventIsLost` | `Broken`, `SubVanishes` | A capture that stops before the commit does not count, and the commit is tried again with its session's event, also in a later round of the same drain |
| `NoLinkWithoutItsSession` | `Taken` | When the store has no current snapshot of the session, the last capture does not count, whatever `facts/` says |
| `OnlyFailuresCount` | `Broken` | As today. A commit that the last capture decides counts no try |

The tests are marked as the others are, for example `// model: Drain.NoLinkIsOverlooked (SubVanishes)`.

What the packet should say beside the promises:
- **Do not simply drop `carried.failed`.** In a later round of a drain it is all that says that the session has an event of its own that is tried again (`to_store` has only the events of that round). Without it a commit is decided without its session (`SubVanishes`, 19 steps). It should count only while the session cannot be read in this round, in both places (`is_unread` in `decision.rs`, `missing` in `candidates.rs`).
- **`core` has to hear of the failure.** Today the shell answers "as captured", and `core` cannot tell that the file could not be read. If `core` gets both, the failure and what the store has, the rule is one function there and the property test sees it. The test world of `core` then has to answer as the shell does.
- **A sub-session whose file is gone** has to be found by the `parent` in the ledger's entries. The model takes the family as known.
- **Seed 12066 of item 90** has no scenario of its own, because a round of the model looks at every rewrite again. Its promise is `QuietQueueIsDecided (Amend)`.

The README has a new row for `NoLinkIsOverlooked`, and three other rows name tests to write: `vanishes`, `sub_vanishes`, `taken`, `appears` and `newer` in `crates/cli/tests/cli/drain/scenarios.rs`, beside the tests there that are named after their scenarios. The names are proposals.

## Lines for `verification/models.txt`

They replace the four lines of `Drain.tla`. Two are new: `Drain.files.cfg` in the fast gate and `Drain.files.full.cfg` in the full one. The two lines of `Announce.tla` stay as they are.

```
fast verification/models/drain/Drain.tla Drain.cfg 62000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided
fast verification/models/drain/Drain.tla Drain.news.cfg 12000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided
fast verification/models/drain/Drain.tla Drain.files.cfg 104000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits QuietQueueIsDecided ADrainIsBounded ADrainEnds EveryEventIsDecided
full verification/models/drain/Drain.tla Drain.files.full.cfg 1964000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded
full verification/models/drain/Drain.tla Drain.ends.cfg 101000 TypeOK ADrainEnds EveryEventIsDecided
full verification/models/drain/Drain.tla Drain.full.cfg 4955000 TypeOK OneWriter NoEventIsLost NoLinkIsOverlooked NothingIsWrittenTwice AnEntryHasItsSnapshot NoLinkWithoutItsSession OnlyFailuresCount AHookNeverWaits AnAnswerSaysWhatItLacks QuietQueueIsDecided ADrainIsBounded
```

## What changed

All in `/Users/tomas/experiments/gitregister/.work/model-drain`. **Please copy these files one by one and not the folder**: my copy has no `Announce.*`, and its `sharing` and `store` are older than yours.
- `verification/models/drain/Drain.tla`: the steps, the rule, the promise, the five scenarios and the two corrections. The header says what is modelled of files that fail, has nine new rows in the table of changes that bite, and has your two lines on file systems without locks, word for word.
- `verification/models/drain/Drain.files.cfg`, `Drain.files.full.cfg`: new and untracked, so Nix does not see them until you stage them.
- `verification/models/drain/Drain.cfg`, `Drain.news.cfg`, `Drain.ends.cfg`, `Drain.full.cfg`: the rule `last-capture`, `FilesFail`, the new promise, new numbers.
- `verification/models/README.md`: made from the file in your main tree (d4dd621, unchanged at 4875c55), with your eight rows for `Announce.tla`. Four rows of `Drain.tla` differ and one is new. Every other row is as you have it.
- `docs/plan/reports/MODEL-drain.md`: this report.

I read `docs/spec` in the main tree, last at 4875c55, and wrote nothing there. Nothing that D83 to D87 changed is quoted by this model.

## Evidence

TLC 2.19 through `scripts/qa/tla.sh one`, two workers, one run at a time, on the final files under their real names, at a load of 20 to 50. After the two long runs only comments changed.

| Configuration | Gate | Distinct states | Depth | Time | Result |
|---|---|---|---|---|---|
| `Drain.cfg`: 19 scenarios, twelve invariants, both promises over time | fast | 62,297 | 63 | 20 s | no error |
| `Drain.news.cfg`: `NewsBetween`, ten invariants, both over time | fast | 12,290 | 43 | 4 s | no error |
| `Drain.files.cfg`: **new**; the five new scenarios, eleven invariants, both over time | fast | 104,914 | 65 | 25 s | no error |
| `Drain.files.full.cfg`: **new**; 26 scenarios with one transcript more that fails, twelve invariants | full | 1,964,662 | 107 | 4 min 15 s | no error |
| `Drain.ends.cfg`: `Stopped` and `Amend`, both over time | full | 101,487 | 50 | 53 s | no error |
| `Drain.full.cfg`: 26 scenarios, twelve invariants | full | 4,955,138 | 89 | 6 min 48 s | no error |

`Drain.files.full.cfg` has no promises over time. With the 24 small scenarios at once TLC had not ended after 12 minutes, and I stopped it. Each by itself holds with them (24 runs, 10 minutes together).

**The larger scenarios with one transcript more that fails**, each by itself, twelve invariants, in no gate: `Between` 4,249,881 states, `BetweenSecrets` 6,984,769, `AnyInTurns` 2,342,311 and `Any` 11,408,073, no error. `Ordinary` has no verdict: I stopped it after 17 minutes and 20 million states, with no error until then. It holds with one drain at a time in place of two (1,970,391 states), and without the kill (5,894,057).

**That each new rule bites**, each change in a copy:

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

**All changes of rounds 1 to 3 were made again on this text**, and the rules of D73 switched off again one by one. Each breaks the promise that it broke before. The traces are as long as before, give or take two steps. Only for "a drain never asks for the lock while a command waits" the trace over time varies more, from 8 to 13 steps. What no promise needed before (the list is under round 2) none needs now. The model's own check of its fairness (`CanMove`) holds in the 25 small scenarios. With a power cut (`Cut`) only `QuietQueueIsDecided` fails, as before (15 steps).

## Not done / known gaps

- Bounded as before: three events (four in `Amend` and `NewsBetween`), three sessions, two drains, one kill or failed write, one transcript that fails (two with `FilesFail`), one time that `tried` cannot be read. It checks the design, not the code.
- **What I say of the program is from reading** (`.work/accept-m320d`). I ran none of its tests, and neither `scripts/gate` nor cargo, as the task asked. Until `models.txt` has the new lines, `tla.sh fast` refuses the two new configurations.
- **Two faults at once can still make a commit late**, not lost:
  - The store loses the snapshot while the file cannot be read, and then the file is back unchanged (35 steps, in a copy). Nobody says so, and the commit waits for its session's next event or its day's end. For this reason the file never comes back in `Taken`, and `Taken` is not in `Drain.files.full.cfg`.
  - A drain is killed before it writes `captured/`, and from then on the file cannot be read. The link is there, and only the commit's event stays until its day is over (40 steps in `Kill`). The model counts that as kept on purpose, as after a power cut, and its comment says so.
- How a drain finds a sub-session whose file is gone is not modelled.
- Left out, each with its reason in the header: leftovers in the store (model `store`), file systems without locks (`Announce.tla`), purge and scrub (model `purge`), chains of rewrites and the known limits of the 60 seconds, damaged and newer files but `tried`, settings that change during a turn, all waiting times.
- From the rounds before: strictly a drain can take one round more than 5.1's bound for each event that comes while a drain of a hook works (no scenario comes near it). And 5.1 does not say whether the facts of an earlier round count when the file has changed since; the model has the program's answer, no, and with the other one nothing fails either.
- `AnEntryHasItsSnapshot` has no test before M2-10.

## Needs a decision

**1. The sentences on the last capture.** I recommend three small changes, so that nobody builds less than the rule.
- 5.2: in place of the last sentence of "Not without its session" ("When its file cannot be read, a session counts by its last capture ...") this:

  "**All of this has one exception. When the file of a session that can have made the commit cannot be read or is gone, and the session's last capture reaches past the commit, the session counts by that capture, as long as the store has the snapshot. That holds for a main session and a sub-session, open or ended, and also while an event of the session is tried again. The last capture is what the ledger and the store have; `state/facts/` only saves reading it.** The commit is then decided from what the store has: it neither waits for a file that may be readable again without anybody saying so, nor loses its link (DECISIONS D82; to be built by packet `M3-21`)."
- FORMATS §6, `facts`: in place of "or when the transcript cannot be read, for a commit that they reach past" this: "**or, when the transcript cannot be read, while the ledger calls that snapshot current**".
- D82, point 2: that the facts "were used only while the file is as it was captured" is true of `core` alone, where a session that cannot be read has no facts. The shell has the rule for main sessions.

If you take the sentence for 5.2, the quotation of the old one above `Shows` in `Drain.tla` and two lines of its header have to follow. No step changes.

**2. When `tried` can be read again.** While it cannot be read, nothing is overwritten (5.1). If a commit's news came in that time and the round had no room for the commit, the old file hides it afterwards. The commit then waits for its session's next event or its day's end (`NewsBetween`, 41 steps): late, not lost. The likely way there is two versions of the program on one machine.

I recommend a sentence and no rule. 5.1, after "nothing is counted and nothing is overwritten": "**; what waited in the turn before counts as decided, because otherwise a full batch of commits that wait would keep those behind it out of every round. When the file can be read again, a commit whose news came meanwhile and found no room can wait until its session's next event or until its day is over.**" A rule would cost more than it gives: either a session's event stays until every commit has heard of it, or the drain ends as for a newer ledger, and then nothing is captured for as long as the file cannot be read.

**3. A commit whose session was set aside just before it** (point 4 above). The commit goes without its link, and only `scan` or `link` can bring that back. `status` shows the session's event, and nothing names the commit. I recommend to accept it, as 5.2 does. The other way is to set the commit aside with the event of its session. It is cheap, but it needs one more sentence in 5.1, and it does nothing for a commit that comes a minute later.

**4. What else goes into M3-21.** M7-5 items 78 and 79 name this packet too, "the model first", and your message did not. Neither is in the model's text.
- *Item 78* (a round reads first the transcripts for which no round of this drain had room) is ready. On this round's text, in a copy, `NoEventIsHeldUp` holds in `HeldUp`, and everything else holds in the 24 small scenarios, over time too (171,090 states; 1,191,813 with a failing file). 5.1 needs its sentence, and the model about six lines.
- *Item 79* (a commit does not hear of a sub-session that was captured under its own name) has no scenario yet, and I have not tried it.

I recommend to take both into the packet, after a short round 5 of the model. The other way is to write M3-21 now with what is above, and to leave the two for later: they make a link late and lose none.

## Out-of-scope observations

- `has_work` in `crates/cli/src/drain/queue.rs` always says that a commit is awaited (`is_awaited: true`), so the look before the lock never asks for open sessions. The audit of round 4 did not list it. It breaks nothing (item 90, b).
- A command that is stopped with Ctrl-Z while it has `lock` stops every drain and every command.

## From rounds 1 to 3

All of this still holds. What round 3 said of transcripts that fail (items 86 and 87) is replaced by the text above, and its two decisions are D82.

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

These numbers are from round 2, but for `NewsBetween`. Round 4 changes them a little: the 19 scenarios of `Drain.cfg` have 62,297 states together now, and had 62,412. Four more scenarios, in a copy, hold too (4,400 to 60,335 states): both transcripts of a family grow, the same with two kills, a kill in the audit's first shape, and a kill in an amend.

**That it bites.** Each change was made in a copy; the model in the repository was never changed for it. I ran all of them again in rounds 3 and 4, and each breaks the same promise. The lengths are those of round 2; with two workers they vary by a step or two.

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

**What nothing needs**, over all 125 queues of three events (round 2) and the scenarios of the fast gate, `NewsBetween` among them (run again in rounds 3 and 4). Rule 1 alone, or "the first that no round has judged" alone, can go: each covers for the other. The facts of an earlier round only save work. That the due commits wait with a family is not needed either.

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
