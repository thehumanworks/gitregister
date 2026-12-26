# M3-19: a command that a person runs gets its turn at the lock
Milestone: M3    Agent: implementer    Depends on: M3-14, M3-17

## Goal
Under a loop of commits and a busy machine, `uninstall` ended with status 2 and "another gitregister command is running; try again." in 2 of 9 rounds (the accepted test `a_commit_during_uninstall_does_not_fail`, unchanged dev `f6586db`, load 23 to 53; seen by the implementer of M3-17, whose `init --hooks config` test met the same). Nothing held the lock for long in the runs that were looked at. After this packet the cause is known, and a command that a person runs is not refused while the only other users of the lock are the drains that hooks start.

## Requirements
- REQ-CAPTURE-008: capture never blocks or fails a commit. Whatever changes here, a hook's drain still never waits in a way that holds up Git.
- REQ-NFR-004: the hooks stay fast; a drain start with nothing new still costs nothing.
- ARCHITECTURE 5.1: "A command that a person runs waits up to 10 seconds for `lock` and then ends with status 2": the sentence stays true; it is meant for a lock that somebody holds, not for losing every turn to short holders.

## Design
First find the cause; the reading above (the waiting command asks every 50 ms and the drains of looping commits take turns in between) is an inference, nobody saw a full ten-second wait in the act. Make it happen without load: commits or drains started in a loop by the test while one command waits, with the times of each try and each holder noted (a trial build may print them; the product's log may not gain words).

Then the cure, the implementer's choice within these limits:
- Fixed: no new file format in the register and no key in the configuration; if a marker of "somebody waits" is needed it is a file beside `lock` that carries no content, is taken away by its owner, and whose leftover after a kill holds nobody up for longer than the ten seconds (say how).
- Fixed: a drain that a hook started gives way to a waiting command; it never waits longer than it does today, and what it leaves is done by the next drain as today (§5.1).
- Fixed: two commands of a person that wait at once both end within their ten seconds, one of them served first; no deadlock, no order that starves one for ever.
- Not wanted: a longer wait as the whole cure; a retry inside the command that hides the refusal while the lock is really held by a long writer.
If the cause is another one (the lock file's own handling, the host's `flock` on this system, the old Git), stop and report it before building.

Where: `crates/cli/src/place.rs` (`take_lock`, `wait_for_lock`, `wait_while`), `crates/cli/src/drain/**` (where a hook's drain takes the lock), `crates/host/src/**` only if the lock call itself needs it (say why first).

## Files
May create or change: `crates/cli/src/place.rs`, `crates/cli/src/drain/**`, tests of `crates/cli` and `crates/host`, `tests/e2e/tests/commit_during_uninstall.rs` and the end-to-end test of M3-17 (to take out the repeat, see acceptance 3), `docs/plan/reports/M3-19-lock-turn.md`
Must not change: `docs/**` other than the report, the formats, the hooks' text, what `drain` writes.

## Acceptance
1. The report names the order of events with the trial's times, for both Gits.
2. A test that fails before the cure and does not depend on load: a command waits while short holders take turns; it gets the lock within a bound that the test states.
3. The two end-to-end tests are strict again: the repeat of a refused `uninstall` or `init` that M3-17 added (with its printed count) is taken out, and 60 rounds of each under a loop of commits have no refusal, both Gits, the counts in the report.
4. A drain start with nothing new: 0 Git processes, 0 locks, 0 reads, as before (a test or a count).
5. `scripts/gate fast`, the end-to-end package, the mutation check of the changed lines.

## Out of scope
The length of the ten seconds; the lock of the hooks files (`hooks.lock`), unless the cause is there.

Added on 2026-12-26 (report of M3-17): with commits in a loop and Git 2.34.8, `uninstall` and `init --hooks config` were refused twice in a row (two waits of 10 s) in three of four cases of one full end-to-end run on the loaded Mac; in slow runs of 3 to 5 s nothing held the lock for long. So this is a fault a person meets, not only a test's. The work is done on top of M3-17 in the same copy (`.work/m317`, over the scratch commit `1a58786`), and the two packets land together, so that dev never has the test with the repeat.
