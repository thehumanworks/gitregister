PACKET: M3-7b-scan
STATUS: done
REQS: REQ-CAPTURE-005, REQ-CAPTURE-006, REQ-CAPTURE-007, REQ-CAPTURE-008, REQ-CAPTURE-010, REQ-LINK-005, REQ-LINK-007, REQ-LINK-008, REQ-LINK-009, REQ-LINEAGE-001, REQ-PRIV-001, REQ-PRIV-004, REQ-STORE-005, REQ-STORE-007

This is part 2, the command `git register scan [--since <v>] [--dry-run] [--json]`. With part 1 the packet is complete. The fix of `import` that the architect added is in it. Paths are below `/home/user/gitregister/`.

## What changed

**The command**
- `crates/cli/src/scan.rs`: the order of a scan, as MODEL-scan.md and decision 11 have it. `scan/look.rs`: which files are sessions of this repository, without the lock. `scan/show.rs`: text and JSON.
- `crates/cli/src/drain/scan_captures.rs`: the captures, in rounds of one hold each, with the drain's own `Looker`.
- `crates/cli/src/drain/scan_asked.rs`, `drain/scan_commits.rs`: which commits and amends count, and their links.
- `crates/core/src/scan/links.rs`, `scan/captures.rs`: the pure decisions (the sessions of a commit, what is not written again, what a capture notes).
- `crates/cli/src/table.rs`, `lib.rs`: help, options, wiring. `sessions.rs`: its rows can be printed for a chosen set of sessions, also for those of a dry run.

**Shared with the drain, with no change of its behaviour**
- `drain.rs`: `tell_commits` (empties `decided`; `import` calls it too), `is_paused`, `around`.
- `core/src/drain/commits.rs`: `decide` takes the observer. `tried.rs`: `with_news`. `facts.rs`: `first`. `marker.rs`: `Default` for `Markers`.
- One to a few lines each in `drain/look.rs`, `drain/round.rs` and core's `drain/round/decision.rs`. Of the files of piece C I changed only `look.rs`, `round.rs`, `facts.rs` and that one.

**`archived_sessions/` of Codex** (decision 15): `crates/adapters/src/places.rs`. My tests showed that the shell never listed this directory and counted it as "could not be read": the check for "leads out of the folder" accepted only what lies below a folder, not the folder itself. Fixed in `drain/folders.rs` (`have_directory`).

**Product fault in `import`, fixed.** An import that captured news wrote `captured/<id>` and told nobody. A commit that waited for that session then stayed unlinked, because the next drain found "nothing new". The test came first (`drain::imported::what_an_import_captures_is_told_to_the_commits_that_wait`). Its output before the fix:

```
assertion `left == right` failed
  left: (["00000000000000000002-0000000001-000000"], "")
 right: ([], "")
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1055 filtered out
```

`import` now empties `decided` before it stores, with the function that `scan` uses. It also reads `captured/` again once it has the lock, because a drain can have captured the session since the first look.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast` on the final tree, first run)
- e2e: 480 passed, 0 failed (`cargo build --workspace`, `cargo test -p e2e --no-fail-fast`, final tree)
- tests added, below `crates/cli/tests/cli/`: `scan/{captured,decided,refused,output,rebased,traces,steps,measure}.rs`, with `scan/world.rs` as the generator, and `drain/imported.rs`; in core `tests/drain/scans.rs`. Changed: `table.rs`, `scan/files.rs`, `adapters/tests/places.rs`, `tests/e2e/tests/commands.rs` (`scan` is in its list).
- The property tests of the model are in `scan/steps.rs` under the names of `verification/models/README.md`. The traces `waits`, `family` and `beside` are in `scan/traces.rs`.

### Acceptance point 3: 300 transcripts

Three runs each gave the same numbers of Git processes. Test profile (`opt-level = 1`), quiet machine with 4 cores, times of the last two:

| Of this repository | Scan | Time | Git processes | Time in Git |
|---|---|---|---|---|
| 3 | first | 277 and 287 ms | 45 | 77 and 85 ms |
| 3 | second | 227 and 229 ms | 42 | 37 ms |
| 30 | first | 718 and 745 ms | 45 | 131 and 161 ms |
| 30 | second | 582 and 573 ms | 42 | 64 and 59 ms |

`scan::measure` asserts that the number does not grow with the sessions. It does not assert a time.

### Mutation check

Each line was broken alone, in a copy of the tree under `.work/`, never in the real one. The unbroken copy passed first each time. The tests that ran are `scan::` and `drain::imported` of the cli, and `scans` of core where core was broken. The six rules that the task names are marked.

| Broken | Result |
|---|---|
| **`tells`**: no commit is told | caught by 6, among them `steps::a_scan_that_ends_anywhere_hides_no_news` and the traces `waits` and `family` |
| **`tells-first`**: told after the store and `captured/` | caught by 4, among them `refused::a_scan_that_cannot_tell_the_commits_stores_nothing` |
| **`drains-again`**: no drain before the commits | caught by 5, among them `steps::a_second_scan_writes_nothing` |
| **`looked-too`**: a queued commit always stays the drain's | caught by 2, `traces::a_commit_that_waits_for_another_session_is_found_by_the_first_scan` and `traces::a_scan_that_ends_leaves_a_session_to_the_next_hook_or_scan` |
| **`asks-in-hold`**: the pause is not asked while reading | caught by 2, `refused::while_paused_only_commits_are_done`, `steps::a_pause_that_comes_during_a_scan_holds` |
| **`adds-only`**: nothing is compared | caught by core `scans::a_scan_adds_only_what_the_ledger_does_not_say` and 5 of the cli |
| **`adds-only`**: the tag `scan` counts as news | the same |
| **`adds-only`**: `assisted` beside `agent` | caught by the same of core and `decided::what_the_hooks_recorded_is_not_written_again` |
| `captured/` before the store | survived at first; caught by the new `traces::a_scan_that_ends_leaves_a_session_to_the_next_hook_or_scan` |
| a queued commit is taken before a drain looked | survived at first; caught by the new `traces::a_commit_whose_event_is_new_is_left_to_the_drain` |
| `leaves-lock`, between captures, and before the commits | each caught by `steps::a_drain_gets_its_turn_between_two_rounds_of_a_scan` and one more |
| `commits-always`: only after a capture | caught by 8 |
| `heeds-voids`: the ledger takes a link beside a void | caught by core `scans::a_scan_adds_only_what_the_ledger_does_not_say` |
| `old-too`: a replaced commit is not decided | caught by 2 |
| an amend with other parents counts | survived at first; caught by the new `decided::an_amend_after_a_lost_entry_is_not_followed` |
| a commit that nothing reaches is decided | caught by 1 |
| `open-counts`: no session is open | caught by 2 |
| `marks`: the markers of the event do not count; no 30 days; a session that began later counts | each caught in core |
| excluded sessions are linked | survived at first; caught by the new `decided::a_session_that_is_excluded_now_gets_no_link` |
| `captured/` and `facts/` written without locks | caught by 1 |
| a dry run forgets what it planned | caught by 1 |
| archived threads count as outside | caught by 8 |
| `import` tells no commit | caught by 1 |
| `import` tells after the store | not caught at first; caught by the new `drain::imported::an_import_that_ends_anywhere_hides_no_news` |
| sessions before the bound are taken; files before it are opened | each caught by 1 |
| sessions of elsewhere are taken; packed parts are not unpacked; pairs are not copied | caught by 2, 3 and 3 |
| the ledger is read before the hold (a purge in between) | **survives**. The ledger moves only from the head that was read, so the round begins again |
| `by-the-store`: a session without a ref counts | **survives**. Nothing is stored of it, so there are no facts to link by |
| `by-the-store`: a purged session counts | **survives**. The ledger names no current snapshot of it, so there are no facts either. The new `decided::a_purged_session_whose_ref_is_left_gets_no_link` states the promise |

- The last three are filters that save questions to Git, or are held by a second guard. I know of no input for which they change the result.
- A run in the middle had to be thrown away: a stopped run had left a mutant compiled in the copy, so everything failed. None of its results are in the table.
- The table is put together from three valid runs. `old-too`, `open-counts`, `marks`, "nothing reaches", the two bounds of time in core, the dry run, "without locks", archived threads, "`import` tells no commit", the bound, elsewhere, packed parts, the copied pairs and "read before the hold" ran before one last change of the product, which took a doubled check for voids out of `core/src/scan/links.rs`. All others ran on the final product code.

### Output

Fixture transcripts, scratch `HOME`, the built binary. Right after `init`:

```
$ git register scan
Read 2 transcripts from 2026-12-28 11:06 UTC on.
Sessions: 0 captured, 0 grown, 0 unchanged, 1 of elsewhere.
1 session of this repository began before that and was not taken. To take them too, say from when on: --since 2026-12-01, or --since all.
Commits: 0 looked at, 0 links added.
```

A dry run:

```
$ git register scan --dry-run --since 2026-11-01
claude-code:5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b  claude-code claude-opus-5-6-1m-  2026-11-03 08:01 UTC  11 steps  2 commits  here  Watering plan for the garden
codex:01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e        codex gpt-6.3-astra-fast-        2026-11-03 08:01 UTC  11 steps  1 commit   here  Write a watering plan for the garden.
Nothing was changed: these are the numbers of a dry run.
Read 3 transcripts from 2026-11-01 00:00 UTC on.
Sessions: 2 captured, 0 grown, 0 unchanged, 1 of elsewhere.
Commits: 2 looked at, 3 links would be added.
```

The run itself prints the same two rows, no "Nothing was changed", and `Commits: 2 looked at, 3 links added.` The one after it, as text and with `--json`:

```
Read 3 transcripts from 2026-11-01 00:00 UTC on.
Sessions: 0 captured, 0 grown, 2 unchanged, 1 of elsewhere.
Commits: 2 looked at, 0 links added.

{"since":"2026-11-01T00:00:00Z","isDryRun":false,"files":{"opened":3,"notOpened":0,"refused":{"tooLarge":0,"excluded":0,"compressed":0,"unreadable":0,"newer":0}},"sessions":{"captured":0,"grown":0,"unchanged":2,"elsewhere":1,"before":0,"purged":0,"isPaused":false},"commits":{"looked":2,"unreachable":0,"rewritten":0},"links":0,"captured":[]}
```

## Not done / known gaps

- **The commit from inside a rebase is not linked** (the acceptance point added on 2026-12-25), with neither Git. Going back with `git reset --hard HEAD@{2}` gives a commit whose entries in the reflog are `reset` and `rebase (fixup)`. Neither counts as "made here" by the rules, so `scan` does not decide it, also with `--since all`. `scan::rebased` states this. What would solve it: read the pairs of a rebase out of the reflog, or let a `rebase (fixup)` entry count as an origin. The first is out of scope by the packet; the second needs a decision, because a rebase also rewrites commits of other people.
- **Not promised by the model, and so not by the code** (`unheard` in the header of `Scan.tla`): a scan is killed after it captured a session of which no hook had told, and a hook tells of the session later. That is no news, so a commit that waits for another session is not linked by that drain. The next whole scan links it. My new trace test shows both halves.
- Not verified:
  - a partial clone (the line "No commit was looked at") has no test;
  - more than 10,000 queued events, where commits without a known event are left to the drain, has no test;
  - `scripts/gate full`, Kani and `nix build` were not run, and the new files are not tracked yet, so `nix build` does not see them;
  - nothing ran on macOS, or on real transcripts;
  - no time was measured with the release profile: its link of the test program did not end within 9 minutes.

## Needs a decision

None that blocks. One to confirm: FORMATS 3.1 forbids `scan` and `env:` in one record, while the model writes both. I followed FORMATS: a link by the marker of an event that waited carries `env:<provider>` and no `scan`.

## For the architect

Text for the specification:
- ARCHITECTURE 5.10 and FORMATS 8: `sessions.before`; `archived_sessions/` as a place; a name that leads out of the folders counts as `unreadable`.
- ARCHITECTURE on `import`: it empties `decided` first when it captures news, as `scan` does.
- "Without locks import keeps writing none of these files (D89)" was not true of the code: it wrote `captured/` also then. I made it true, with a test.

Behaviour worth knowing:
- Open sessions are found by their state files, also those that are not in the store. A state file of a newer version counts as none, as in the drain.
- "Excluded" is known only of sessions whose transcript this run looked at. When `register.exclude` changes, a transcript is read again, and the session gets no new link (tried with the binary). By the code, a stored session whose transcript is gone, or was last changed before the bound, can still be linked. I did not test that case.
- A plain file and its `.zst` twin are one session, and the twin is counted nowhere.
- A packed transcript can take a round over 64 MiB, because its size is known only after unpacking.
- When the outputs of two sessions both show the ID of a commit, neither is its maker (an existing rule).

Costs that grow:
- Amended commits that nothing reaches cost Git processes for each commit, not for each session.
- `stored_facts` costs one Git process for each session whose file in `facts/` is missing.

Code: about ten lines that keep what was read (`Remembered`) stand in `drain/round.rs` and in `drain/scan_captures.rs`. I left that until piece C has landed in `round.rs`. `drain/scan_commits.rs` has 404 lines.

## Out-of-scope observations

- For whoever writes tests with locks: the host gives a lock back by closing the file, and a program that a parallel test is starting has it open a moment longer. My test of the 100 ms failed once for that reason. It now waits with `wait_for_lock`.
- Worth remembering (from my own runs): a mutation copy needs newer file times after a restore, or cargo keeps the mutant.
