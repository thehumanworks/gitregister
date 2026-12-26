# Audit of M3-20-drain-ends, round 1 (001318f on 4beebb7), 2026-12-26

Read-only audit by a spec-auditor agent. Verdict: **PASS with notes**. Both shapes of `M3-20-drain-does-not-end.md` are closed, no endless queue was found, an ordinary queue behaves as before. Two MINOR findings; the first is a regression and is fixed in round 2 before the packet lands.

| Rule | Met | Tested | Evidence |
|---|---|---|---|
| 1. News from the disk counts once | yes | yes | break caught |
| 2. A drain ends after a round that settled nothing | yes | yes | both shapes end; breaks caught |
| 3. Every event is decided by some drain | yes, except finding 2 | yes, not for finding 2 | 40,000 generated queues |
| 4. Log line, `status`, `queueNotRead` | yes | yes | seen with the built binary |

## Findings

**1. MINOR (regression): a drain that gave way can link a commit to a session that the store does not have.**
- Cause: `Around::go_on_from` (`crates/cli/src/drain/round.rs:45`) keeps "this transcript is stored" for the next turn. It compares rules, limit, excludes and worktrees, but not the store. `try_look` (`look.rs:215`) then answers `AsCaptured` without asking whether the store still has the snapshot.
- Reproduction (a probe in the CLI tests, built on `interrupted` in `turns.rs`): turn 1 stores session S, and the drain gives way; the register is deleted and `init` runs; S gets a `Stop` event, and a commit of S is queued.
- Result: the queue is empty and the log is empty. The commit is linked `assisted files:1`. `sessions` shows S as "never captured", also after one more drain. Without `go_on_from` S is captured; at 4beebb7 nothing was kept between turns.
- Reach: only when the register is replaced while a drain has given way, a window of up to 10 s. By reading, anything else that takes a stored snapshot away in that window would do the same. Purge is safe, because its tombstone is checked first.
- Fix as the auditor sees it: use a remembered `AsCaptured` from an earlier turn only when the store still has that snapshot as a current one; otherwise read the file again.

**2. MINOR: with configured secrets, a drain that gives way after every round may never finish a family.**
- Nothing is kept between turns then, but `Settled` is. So turn 2 reads the main transcript again, has no room for the sub-session, settles nothing and stalls. The next drain does the same.
- Shown in generated worlds only: 656 of 40,000 queues never became quiet when every round gave way and secrets were set. With whole drains, or in turns without secrets, 0 of 40,000.
- In practice it needs a waiting command at the end of every round. One undisturbed drain or one reader does all the work.
- ARCHITECTURE 5.1 says "after a number of drains that depends on the queue alone". That needs this exception, or a change in the code.

## The seven questions

1. **Both shapes closed?** Yes, with the auditor's own scripts, the release binary, real Git 2.56.1 and a load of about 22: a person's commit first with a transcript of 34 MiB, quiet after 7.3 s, no log line; the same with 20 + 14 MiB, 5.9 s; a reader alone answers in 6.8 s; a growing transcript with two commits, quiet after 15.5 s with one `stalled` line; growing with one `Stop` and one sub-agent, quiet after 9.1 s, three more `Stop` events 8.7 to 9.4 s each. A reader during the writing answered in 14.9 s with the "events that wait" line.
2. **Termination.** No queue found where `has_settled` stays true. `judged`, `gone` and `damaged` hold names of files, `looked` and `stored` hold session keys; a file that cannot be deleted or moved keeps its name, so it counts once. New names come only from outside. With transcripts that grow in every read, 20,000 queues took 8 rounds at most (110 stopped on an assertion of the test world, not looked into).
3. **Liveness.** Yes, apart from finding 2: 40,000 queues with extra faults all became quiet after at most 7 drains, whole or in turns, with only events kept on purpose.
4. **Did anything ordinary change?** No. With unlimited room, 20,000 queues, old against new: no difference in rounds, links, captures, queue or tries. With room for one transcript 81 differ, 16 because the old code does not end, the rest in the number of rounds or in what was tried when; no kind of link was missing after two drains. Cost: such a queue can take one round more. While an agent writes, each stalled drain adds one log line.
5. **Stale facts between turns.** Finding 1. Changes to the size limit, the excludes and the secrets are handled and tested; the worktree comparison is right by reading and has no test.
6. **Tests.** Eight breaks, each caught. No existing expectation changed. The generator is not weaker (a second worktree, room 1 in half of the worlds, a sub-session). `cargo test --test cli drain::` passes (171 tests).
7. **Privacy.** The line is `drain-queue stalled events=<n>`; `status` prints `drain-queue: stalled`. No content, path or key.

## Not checked
`scripts/gate`, the end-to-end tests, Git 2.34.8, Linux, a file system without locks; finding 2 with the built binary, finding 1 with real processes; the seeds 4948 and 45264 of `a_drain_in_turns_…`; memory; real queues of more than 10,000 events.
