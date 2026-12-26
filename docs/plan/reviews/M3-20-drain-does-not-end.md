# Audit: a drain that never ends while it holds `lock`

2026-12-26, read-only, by the auditor of M3-19, state `4beebb7` (M3-19 and M3-17 round 3 on dev with M3-9) compared with `30e9d13`; own clone `.work/audit-drain-end`, scratch in `.work/_scratch/audit-drain-end/` (scripts `t.py`, `one.py` to `eight.py`, logs, `probe-and-rule.diff`). macOS, Git 2.56.1, release build, repositories under `mktemp -d`, real hooks, nothing made to fail. Found first by the implementer of M3-19 round 3 (`every_event_is_accounted_for` at 20,000 cases, seed 16919).

**VERDICT: FIX. The real program reaches it with no fault of any kind and with the real room size. The code before round 3 does the same.**

## Findings

1. **BLOCKER: the built binary goes round without end on an ordinary queue, and a reading command then hangs.** The hook's drain was watched for 182 s with no end and 152 s of processor time, resident memory between 0.35 and 1.49 GB. `sessions` gave no output for 120 s until it was ended; `show HEAD` for 30 s. Such a reader does not give way, so it keeps `lock`; another reader waited 10.96 s and answered with the line that events wait. About 29 rounds in 40 s.
2. **MAJOR: a second shape lasts as long as an agent keeps writing.** A transcript of 34 MiB that gets a line every 0.3 s: two commits by the session in two worktrees did not end in 20 to 25 s and ended 1.4 to 2.2 s after the writing stopped, with 17 ledger commits in 20 s; one `Stop` event of such a session with one sub-agent did the same with no commit at all. With a line every 5 s, or 1 MiB and a line every 0.05 s, it ended by itself.

## The shape without a fault

- **A**: a large session whose last event is `SessionStart`, captured once and grown since.
- **D**: an idle open session whose transcript stops before C1.
- **C1**: a person's commit in worktree 1; it waits because of D.
- **C2**: A's commit in worktree 2, where a session B is open.

Each round reads A for C1, does not store it (C1 is not linked to A), and has no room for B; C2 is the only commit that would store A, and it is postponed every time. Controls: without D it ended in 2.95 s, without C1 in 1.59 s, with A not grown in 0.25 s.

The room is `MAX_HELD`, 64 MiB (`crates/cli/src/drain/look.rs:38`); the bytes read and the redacted bytes to write both count and the next transcript counts as twice its size, so A and B over about 32 MiB together are enough (34 MiB and tiny: no end; 20 and 14: no end; 20 and 10: 2.1 s).

## Why nothing ends it

- `told` covers only snapshots that were stored or found unchanged; `Opening::news` is asked from the disk in each round and passes it by (`crates/core/src/drain/round/commits.rs:64`).
- `around.known` exists for this, but `to_know` drops a transcript that was read and not written (`crates/cli/src/drain/round.rs:221-226`).
- No bound on rounds or time (`crates/cli/src/drain.rs`, `rounds`). ARCHITECTURE 5.1 promised of a reader's drain that "it ends"; nothing was said of the hook's.

## What the user sees meanwhile

`status`: "2 events, 0 failed", "1 commit waiting for a transcript", "last failure none". `doctor`: "lock: held right now by another gitregister". No log line. Commits took 0.08 to 0.53 s during the loop (0.05 to 0.4 s otherwise, load 13 to 34): no clear slowdown, not a measurement.

It lasts until A's next `Stop` or `End` event (it ended 4.5 s after one), or presumably until C1's day is over (from the code).

## Why the suite did not find it

The property runs 1,500 cases and the rate is about 1 in 60,000; its generator has one worktree; room 1 and failing states come from the same rare choice; the model has no counterpart to `around.known`.

## Tried by the auditor

Rule "news from the disk counts once per drain" in its clone: all core drain tests pass, seeds 0 to 59,999 pass, the two-worktree case ends, the real shape ends in 2.24 s and 1.73 s; it does not end finding 2. A bound on progress was proposed and not tried.

## Decided

ARCHITECTURE 5.1 "A drain ends": the three rules. Packet `M3-20-drain-ends`.

## Not verified

Why finding 2 goes on under the first rule; memory over hours; a full disk, a damaged state file, many sessions, Git 2.34.8, Linux; no real agent was run (the hook calls were made by hand).
