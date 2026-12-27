# M3-20: a drain ends
Milestone: M3    Agent: implementer    Depends on: M3-19 (round 3)

## Goal
The built program can go round in a drain without end, with nothing failing: a hook's drain that uses a processor until an agent's next event, and a reading command that holds `lock` and never answers. After this packet every drain ends after a bounded number of rounds, what it could not settle stays queued and is visible, and every event is decided by some later drain.

Read first: `docs/plan/reviews/M3-20-drain-does-not-end.md` (the audit: the smallest cases, the exact condition, what was tried), and ARCHITECTURE 5.1, the paragraph "A drain ends" (the authority for the three rules).

## Requirements
- REQ-CAPTURE-008: capture never blocks or fails a commit; a drain in the background of a commit ends.
- REQ-NFR-004: the hooks stay fast; an idle start still costs nothing, and a round is not made slower.

## Design
Fixed (ARCHITECTURE 5.1 "A drain ends"):
1. News from the disk counts once in a drain: a commit that has already waited in this drain is not due again because the files of a session that its marker names changed. The auditor's probe (`.work/_scratch/audit-drain-end/probe-and-rule.diff`, in `crates/core/src/drain/round/commits.rs` near line 64: `!is_waiting && round.news.contains(session)`) is a starting point, not a decision of the code. `waiting` is cleared when a drain gives way: the rule holds over the turns of one drain (`Carried::for_next_turn`).
2. A drain ends after a round that settled nothing, for both purposes (`Queue` and `Answer`) and over turns. "Settled" is defined in 5.1. The decision is pure and lives in core, so that the model of the tests has it too; the shell only obeys it. What is left stays queued with no count in `state/tried`.
3. Every event is decided by some drain: a commit whose transcripts do not fit into one round together is judged over several rounds. Today `around.known` exists for this and `to_know` (`crates/cli/src/drain/round.rs` about lines 221 to 226) drops a transcript that was read and not written; the model in the core tests has no counterpart to `around.known`. Bring the two together: what a round learned of a transcript for a commit is carried in the drain, in a form that the model has too.
4. A drain that ends by rule 2 writes one line to the register's log: the operation of the drain, a new kind `stalled`, `events=<number left>`. `status` shows it as the last failure like any other line. A reader that ends so sets `queueNotRead` and prints the line that events wait.

Your choice: the names, where the count of what a round settled is kept, how the model learns `known`.

Not wanted: a limit on the time of a drain, a limit on the number of rounds as a plain number, a change to the room (`MAX_HELD`), a change to what is linked.

## Files
May create or change: `crates/core/src/capture/rules.rs` and `crates/core/src/detect/custom.rs` (a derived equality only, accepted on 2026-12-27: the secrets cannot be compared without it), `crates/core/src/drain/**`, `crates/core/tests/drain/**`, `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, `crates/cli/tests/cli/drain/**`, `crates/cli/tests/cli/drain.rs`, the file that names the log's kinds and the one that gives `status` its words for them (name both in the report), one new file under `tests/e2e/tests/`, `docs/plan/reports/M3-20-drain-ends.md`.
Must not change: the specification, `crates/cli/src/place.rs`, the hooks' installation, any existing test's expectation without naming it and its reason in the report.

## Acceptance
1. Fixed core tests for the auditor's two cases (the smallest one with `states_fail` and room 1; the one without any fault, two worktrees and room 1): endless before, ending now, and the postponed commit is decided by this drain or the next.
2. The generator of `every_event_is_accounted_for` gets a second worktree and room 1 in about half of the cases; the property "the drain ends" holds for 200,000 cases run once by hand (say the seeds), and the suite keeps a number that runs in the usual time.
3. A new property: for a queue whose files no longer change, repeated drains reach a queue that is empty or holds only events kept on purpose, within a bound that the test computes from the queue.
4. A model case and a CLI test for a transcript that grows in every round (`after_read`): the drain ends after the round that stored the session a second time, the log has the `stalled` line, `status` shows it.
5. CLI tests with real sizes, each with its own time limit so that a break fails and does not hang: (a) the auditor's shape with a 34 MiB transcript, both purposes: the hook's drain ends, a reader answers; (b) one commit with two candidate transcripts of 40 MiB each: decided within one drain.
6. One end-to-end test with real Git and the built binary: the auditor's fault-free shape; `sessions` answers within a limit that is generous for a loaded machine and the commit is linked after at most two more drains.
7. An idle start still asks nothing (the existing tests) and the number of rounds of an ordinary queue is unchanged (name the test that shows it).
8. `scripts/gate fast` passes; the whole e2e passes; hand mutations of each rule (remove rule 1, remove rule 2, drop `known`, count a second store as settled) are each caught, and a hand trial with the built binary of the two shapes of the audit, with times.

## Model
`verification/models/drain/Drain.tla` (report `docs/plan/reports/MODEL-drain.md`, DECISIONS D73). The property tests carry its invariants, each with `// model: Drain.<name>`: `NoEventIsLost`, `NothingIsWrittenTwice`, `NoLinkWithoutItsSession`, `OnlyFailuresCount`, `AHookNeverWaits`, `AnAnswerSaysWhatItLacks`, `QuietQueueIsDecided`, `ADrainIsBounded`; the rows of `verification/models/README.md` for `drain` name the tests. Scenarios as tests by name: `BetweenSecrets`, `LateStarts`, `Silent`, `FullBatch`, `Recreated`. If the code needs a step the model does not have, stop and report.

## Round 3 (2026-12-26, after the model)
On top of round 2 (`.work/m320`), ARCHITECTURE §5.1 as it is now:
1. Secrets are compared in memory between two turns (`outlasts` becomes an equality over rules, secrets, limits, excludes and worktrees); the question for new events (`has_new`) and its list of names go.
2. A reader's rounds take only the events of its first look (the set is there: `First`), and the command says that the others wait.
3. A session without a `captured/` file counts as changed, also when the write of `captured/` or `facts/` failed.
4. `for_next_turn` carries what waited in a full batch.
5. `every_event_is_decided_by_some_drain` asks whether an event has told of a transcript that reaches past the commit; a commit in `tried.decided` is not by that alone kept on purpose.
6. Two tests to write: generated queues with the bound on rounds as the assertion while transcripts grow between the rounds; a hook that returns in time while the test holds `lock`.
"What it learned of the store" and "the register made anew" stay as round 2 has them.

## Round 4 (2026-12-27, after the audit of rounds 1 to 3)
The audit (`a770960126b4dccea`, 2026-12-27) found one fault, new with round 3, and reproduced it in core and with the real shell. What waited is carried to the next turn as a judgement, not only as a place: `crates/core/src/drain/queue.rs` carries `waiting`, `round/commits.rs` then takes the commit as decided and awaited whatever `state/tried` says by now, and `finish.rs` writes its name back into `tried.decided`. When another drain works between two turns of this one (it stores the session that the commit waited for, has no room for a second family, postpones the commit and takes its name out of `tried.decided`, and is killed or gives way), the missing name is the only trace of the news, and the next turn of the first drain writes the name back. The commit then waits for the session's next event or the end of its day: the link is late, not lost. The model does not have this step: `IsDue` in `Drain.tla` asks the `decided` on the disk, and only the place in the batch is carried.

1. The code does what the model has: a commit that was carried counts as waiting only while `state/tried` still names it as decided, or cannot be read. The auditor's two-line remedy is in `.work/_scratch/audit-m320c/remedy.diff` (all 232 core drain tests pass with it by its report); take it or do better.
2. The same test for rewrites (`rewrites.rs`, "carried or in tried"): say whether the case exists there, with a test either way.
3. The auditor's three probes become tests (`.work/_scratch/audit-m320c/probes.diff`: the other drain killed with a marker, killed without one, giving way with nobody killed), and one test with the real shell and Git for the first.
4. The property `a_drain_in_turns_leaves_what_one_drain_leaves` runs one drain at a time and cannot see this. A second property has two drains that take turns over one queue, with a kill of either at any write: `// model: Drain.QuietQueueIsDecided`.
5. Nothing else changes. The report says what the gate and the end-to-end tests gave, and the cost of point 3 of round 3 with a large transcript if it can be measured in a minute (the audit counted, for a `captured/` that was never written: one lock, 23 Git commands and one full read of the transcript at each start of a drain, until the commit's day is over).

## Out of scope
Memory of a round (0.35 to 1.5 GB resident was seen: a note for M7-1). `scan`. The room of a round. Linux.
