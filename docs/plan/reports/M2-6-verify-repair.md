PACKET: M2-6-verify-repair (rounds 1 to 3)
STATUS: done, but for the 1 s target, which the architect measures on a quiet machine
REQS: REQ-LEDGER-003, REQ-INST-006, REQ-NFR-005, REQ-NFR-007, REQ-NFR-008, REQ-PRIV-004 (a pause is no failure)

## What changed

**Round 1.** The commands `verify [--full] [--json]` and `repair [--nothing-running] [--json]`: the rules in
`crates/core/src/verify/`, the reading in `crates/host/src/store_io/{check,walk,sessions,pack}.rs`, the commands in
`crates/cli/src/{verify,repair}.rs` and their directories. `import` reads one transcript to compare with, not the whole session.

**Round 2.**
- `verify` without `--full` looks at what is new since the last good check, and each line says what it covered and why.
- `repair` clears what a killed gc left, and tries failed events again.
- `doctor` and `repair` name a ref in the way that holds no object ID.

**Round 3.**
- `repair/events.rs`: words for a ledger of a newer format. The copy of the reader of `state/tried` is gone; `drain::tried` is
  used.
- `repair/drains.rs`, new: the files in `state/drains` (D41). `--nothing-running` removes them. Without it they are counted,
  with the age of the oldest, and the status is 2. Only the name of the directory is relied on.
- `verify.rs`: a full check that fails removes `verified` also when the ledger cannot be opened or the note is damaged. One of a
  newer version stays.
- The line about a ref file without an object ID says that nothing is lost when it is removed.
- `verify` and `repair` stand after `doctor` in `Action`, in the arms of `run` and in the table's test.

## Evidence

- gate: `RESULT: PASS`.
- End to end with the release build, no failures: capture 25, commands 26, concurrency 13, footprint 9, harness 10, queries 32,
  repositories 13, verify_repair 16, version 1.
- Tests added in round 3: `a_ledger_of_a_newer_format_lets_the_events_wait`, `a_commit_that_waits_did_not_fail`,
  `the_notes_of_drains_go_when_nothing_is_running`, `a_pause_is_no_failure`, `a_full_check_that_fails_removes_the_note`.
- Mutants, round 3: `repair/drains.rs` and `repair/events.rs`, 62: 53 caught, 7 unviable, 2 missed. Both are `<` against `<=` at
  100,000 files in a directory. By hand, seven on the changed lines of `verify.rs`, `leftovers.rs` and `events.rs`: all caught.
- Mutants, round 2: core 189, none missed; host, two missed at first and caught after new tests; cli 146, three missed, of which
  two are caught by new tests and the third is the bound above.
- Timings, round 2 (102,000 records, 1,224 commits, load 11 to 36): `--full` 5.9 to 15.5 s; 100 new records in 120 commits 0.86
  to 2.03 s; nothing new 0.22 to 0.37 s; `repair` with 9,920 loose objects 8.6 to 23.3 s, again 0.40 to 0.54 s. Not measured
  again in round 3.

**Which of the 20 Git commands of a plain `verify` could be joined**

| Commands | What they are | Could become |
|---|---|---|
| 1, 2, 3 | `for-each-ref` for the ledger, the sessions, the ledger again | 1 or 2. The third read shows that the ledger did not move in between, so one call needs another proof of that |
| 5, 19 | `rev-list --max-count=1 new..old` (is it an ancestor) and `rev-list --parents old..new` | 1, if the second is also made to show that the old commit was reached |
| 4, 6, 8, 9, 11, 13, 15, 17 | `cat-file --batch-check`: the commits, then the size of what each level of the tree has | 4 and 6 into one |
| 7, 10, 12, 14, 16, 18 | `cat-file --batch`: the content of that level | Together with the sizes, one process of `cat-file --batch-command`. `Host::git` gives all input at once, so this needs a new kind of call in `Host` |
| 20 | `diff-tree` over the new commits | Stays. It is the largest, about 0.28 of 1.25 s |

Without a new `Host` call that saves three or four commands, by my estimate 0.1 to 0.2 s.

## Not done / known gaps

- `--require-signed` waits for M4-3, which gets this test back into `tests/e2e/tests/verify_repair.rs`, and `"--require-signed", `
  into `verify_and_repair_have_help`:

```rust
// REQ-LEDGER-003, REQ-LEDGER-004: a policy that asks for signatures would pass without any.
#[test]
fn verify_can_require_signatures() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let run = repo.register_watched(&["verify", "--require-signed"]);
    // Nothing was published yet, so there is no commit to look at; what must not happen is a silent pass.
    assert_ne!(result(&run, "signatures"), "pass", "{}", run.describe());
}
```

- The files of D41 were tested with files that the test made, not with those of the drain (M3-5d).
- Not tried on Linux or on a real file system without locks.
- A transcript over 256 MiB cannot be read. Git before 2.37 repacks unreachable loose objects. `repair` checks the hash of a
  transcript only when it completes a capture.

## Needs a decision

None.

## Out-of-scope observations

- `install::asked::a_wrong_choice_stops_everything` failed once under load, in the first gate run of round 3: Git's background
  maintenance of the test's own repository made `.git/objects/maintenance.lock` between two listings. Alone it passed three
  times, and the next gate passed. `maintenance.auto=false` in that fixture would end it.
- The quoting for a shell stands twice: `fn quoted` in `doctor/checks.rs` and `Place::git` in `repair.rs`.
- `doctor` says of a file system without locks that two commands at once "do some work twice". With D41 a second drain gives way.

## Round 4: `a_gc_that_was_killed_is_made_good` failed once under load

**It was the test.** Only `crates/cli/tests/cli/repair.rs` changed.

What the output says: no removal had failed, or `repair` would also have said "not all of the store could be tidied"; and a file
that is gone when its turn comes counts as removed (`files::remove`). The 4 files were found only by the second look, the one
after the removal. So somebody made them while `repair` ran.

What was found:

1. On macOS one `kill -9` of a process group misses a child that is just being started, and that child lives on. In 300 rounds of
   a shell that starts children, 107 left one that was still running a second later. When the signal is repeated until the group
   is empty: none in 300.
2. The test starts `git gc` itself, so this Git has no lock of the store (DECISIONS D31), and `repair` cannot know of a program of
   it that lives on.
3. With such a Git the failure is there: a `git gc` of which only the first process is killed, then `repair`. 7 of 60 rounds gave
   status 2 and "N unfinished files could not be removed", and packed all the same.
4. The product holds: the same with a `repair` that is killed while its own `git gc` works. The programs of that `gc` have the
   lock, and the next `repair` waited for them. In 60 rounds it never took a file from them; in one they needed more than the 10
   seconds, and it said "another gitregister command is running; try again", as ARCHITECTURE section 5.1 has it.

The test itself did not fail in 78 runs, six at once at a load of 20 to 38. That a child escaped in the run that failed is
therefore concluded from 1 and 3 and was not seen in that run.

The fix: the test repeats the signal until nobody of the group is left. What it expects of `repair` is the same as before.

Evidence: `scripts/gate fast` ends in `RESULT: PASS`; end to end `verify_repair` 16 passed with the release build; the changed
test 72 times, six at once, at a load of 24 to 45, without a failure. As the old one did not fail in 78 runs either, the proof
of the fix is point 1 and not these runs. `nix flake check` was not run.

`after_a_killed_gc_the_store_is_packed_again` needs no `hostname` any more. The product never reads the name of the machine. Git
does, for `gc.pid`, and it refuses as well when the file names another machine, so the test writes such a name.

Out of scope: when a Git that is not gitregister's works in the store during a `repair`, the line says "could not be removed; check
the permissions of the store and the disk". "Or another Git is at work in the store" would be nearer to the truth.
