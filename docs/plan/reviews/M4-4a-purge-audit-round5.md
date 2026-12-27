# Audit: M4-4a (`purge`), round 5

2026-12-27, the `spec-auditor` agent (read-only; saved by the architect as received). Copy: `.work/accept-m44a`.

VERDICT: **FIX**

One serious finding: `repair --nothing-running` still removes a good pack that the refs need, with a single fault and no shortage of memory or disk. The other findings are small. The seven breaks of round 4 are all caught now, and `sync --json` and the gc-file rules are right.

| Requirement / decision | Met | Tested | Evidence |
|---|---|---|---|
| REQ-PRIV-002, D89 points 1 and 7 (without locks) | yes, as the packet has it | yes | breaks `n-lockless-gc`, `n-events-order`, `n-arrive-note` caught |
| REQ-STORE-007, D80, gc files | yes | yes | breaks `n-second-look`, `n-respected-1h`, `n-gc-order`, `n-gclock-removed`, `n-gcpid-removed` caught; by hand with Git 2.34.8 |
| REQ-INST-006, D90 | **no** (finding 1) | in part (findings 1, 2) | by hand, both Gits |
| REQ-SYNC-004, JSON of a waiting deletion | yes | yes | by hand, both Gits, levels `all` and `none`; two breaks caught |
| D87 point 1 | yes | yes | `purge::state::a_later_event_brings_back_the_state_of_the_session_alone` passes; I did not break it |

## Findings (most severe first)

**1. MAJOR. A damaged loose copy makes Git refuse the good pack, and `repair --nothing-running` then deletes that pack.**
- **Place:** `crates/host/src/store_io/index.rs:127-145` (`is_whole`) and `:112` (the removal).
- **Cause, two halves:**
  - `index-pack` compares each object with a loose copy that is already there. When that copy is damaged it stops: "cannot read existing object info". So a good pack is `WhyNot::Refused`.
  - `rev-list --objects` only asks whether a blob exists. An empty or garbage loose file counts as there, so the walk succeeds and the pack goes.
- **Reproduction:** `.work/_scratch/audit-m44a-r5/d90e.sh <git> <binary>`. All objects are loose and in one good pack without its index; one loose blob is empty (or has garbage).
- **Result, Git 2.34.8 and 2.56.1:**
  - Plain `repair`: status 2, "nobody can read it; … run 'gitregister repair --nothing-running'".
  - That command: "removed 1 unindexed pack". `verify` then fails: the session's transcript is "missing in the store, or damaged there".
- **Control:** I removed the empty loose file first. Then plain `repair` makes the index and `verify` passes, so the pack was good.
- **Why it matters:** a `git gc` killed between its two renames leaves this pack with the loose copies still there. A power cut in that moment can cause both faults (my reasoning, not tried).
- **The report understates it:** it lists "does not read the content of loose ones" as a gap, but not that the damaged object is itself why the index fails.
- The code follows the letter of D90 (`rev-list --objects` succeeds) and misses its intent, so **D90 needs a sentence too**.
- **Possible fixes, not tried:** read the content of the blobs in the walk, or make the index where Git does not compare with the store. The second would also save the good pack.
- A damaged loose *tree* is safe: the walk fails and the pack stays.

**2. MINOR. "Every ref of gitregister" has no test for the copies of a remote.**
- I left out `refs/register/remotes/` in `own_commits` (`refs.rs`). All 179 host tests and 61 tests of the CLI (`gc`, `left`, `lockless`, `repair`) passed.
- The product is right today (trial C below).
- Dropping `--objects`, or using the graph of commits, is caught only by the closed list in `commands`, not by a test of behaviour. A test for finding 1 would close the first of these.

**3. MINOR. The sampled lock requests visit one place per sweep.** See question 4.
- **Place:** `tests/cli/purge/steps.rs:227`, `(6, 12)`.
- The comment "every twelfth request" hides it, because no command has 18 requests.
- Starting at 1 with a step of 5 would try 1, 6 and 11 of a `sync`.

**4. MINOR. `repair` gives harmful advice beside a pack that only waits for its index** (the implementer lists it as a gap).
- With a young `gc.pid`, plain `repair` says that the ledger is "missing … get it back from a copy". It also names `update-ref --no-deref -d <session ref>`.
- Nothing is lost at that moment. D80 makes this state last up to 12 hours, so the advice should give way while a pack waits.

**5. MINOR. `doctor` does not name the pack or the gc file.**
- D80 says that `repair` and `doctor` name it. `doctor` says "1 locks … 1 unfinished files" and advises `repair` (`doctor/checks.rs:293-330`).
- If this belongs to M2-9, say so in that packet.

**6. MINOR. Two more breaks that no test catches.**
- Removing packs with `WhyNot::Failed` as well as `Refused`: no test holds that such a pack stays.
- Removing the first look for a gc: the second look keeps it safe, so this costs only time and a less exact reason.

## The questions

**1. Round 4 closed?**

| Finding of round 4 | State |
|---|---|
| 1, table of commands | closed; `table::` passes |
| 2, good pack deleted | closed for a shortage; **open** for finding 1 |
| 3, D80 and gc files | closed |
| 4, JSON of `sync` | closed |
| 5, seven uncaught breaks | all seven caught, each by the test that the report names |

**2. D90, by hand with both Gits.** A stand-in makes `index-pack` fail with "Out of memory".

| The pack is needed by | Result |
|---|---|
| A. the register's own refs | stays; `repair` later makes the index |
| B. `refs/heads/mine`, or a HEAD that names a commit | **removed**, status 0, and nothing says that a person's ref now leads nowhere |
| C. a ref of a remote's copy | stays |
| D. a temporary ref of a killed writer | removed: the same command takes that ref first |
| D2, D3. a strange ref under `tmp/`, any other ref under `refs/register/` | stays |
| E. a ref, with a loose blob damaged | **removed** (finding 1) |
| F. a ref, with an index over all packs naming the blob | stays |

B is what D90 says, and a test holds it. D looks right to me, because a killed writer's leftovers go on that word anyway. You may want a sentence for B.

**3. Changed expectations.** I read each one. None is bent to the code.
- **The two `repair::` tests, `leave_everything`, the two tests in `leftovers`:** D89 point 3 and M2-9 (nobody removes `gc.pid`; the lock goes on a person's word).
- **`digits_name_a_session_once` and the five in `unreferenced`:** D89 point 1. The dropped first run in `a_young_crash_report_that_stays_is_told` had only packed the store, which no longer happens without locks.
- **`index`:** D90 (path and reason). **`commands`:** the walk of D90.
- **`a_gc_that_was_killed_is_made_good`:** wider than the packet's one moment. It also allows status 2 beside a `gc.pid.lock`, which follows from M2-9. It checks both directions.

**4. Sampling.** I counted every place in one whole run (4 sweeping tests passed, 509 s).
- **The nine seeded tests run whole:** `explore` does not read the variable.
- **Every push is still tried.**
- **Lock requests:** a `sync` has 12, 6 for each of two remotes; the crossed `purge` has 6. The fast gate tries only number 6. Round 4 tried 1, 5 and 9.
  - Now only in the whole run: the first request, those before the tree is made, the one after the ledger's push, and all of the second remote. The seeded tests hit some of 1 to 6 by chance.
- **Kills:** `purge` has 26 writes and the fast gate tries 9; `fetch` has 16 and it tries 6. Two kinds are never hit: a kill right after `fast-import`, and one right after `git fetch` into the store.

**5. The three hook tests.** The changed rule cannot leave events waiting.
- **By reading:** a drain reaches the changed code only through `Store::apply` (`apply.rs:46`). There the gc files are now ignored. So it removes less and can only stop less often with `LockedByGit`. It gives no index and does not look for a gc.
- **By hand:** beside a `gc.pid` and beside a `gc.pid.lock`, a person's commits were handled as without them.
- **A way that fits the failure:** a `drain` that does not get the lock gives up after its wait (12 s in my trial) with status 0, an empty log and the event still waiting. The three tests use one plain `drain` or `show` and then expect an empty queue. `install/squashed.rs:24` has a helper, `drains()`, that repeats for exactly this reason.
- So load is the likely cause. I did not see the failed run's output, so this is not proven. Using `drains()` in those tests would settle it.

**6. Files outside the list.** Each change is needed.
- `advice.rs`: two new errors in a complete match.
- `repair/leftovers.rs`: the reason for each pack (D80, D90).
- `doctor/checks.rs`: keeps `gc.pid` in the count, now that it is a kind of its own.
- `host/src/lib.rs`: exports the two new types.
- `disturbed.rs`: two hooks for the tests of points 1 and 6.

**7. Breaks.** 18 of my own: 15 caught, 3 not (findings 2 and 6). With the seven of round 4, 22 of 25 caught. All in a scratch tree, which is identical to the copy again.

## What M4-8 has to change
- `leaving::remove`: never take `here` out without locks. `without_locks_a_purge_of_what_is_not_here_is_finished` changes with it.
- `repair --nothing-running`: the six steps of D94. According to the report it does not finish a purge without locks today.
- D94 point 5: unfinished packs and crash reports keep a removal open, with locks too.
- I agree with the implementer that M4-8 should land together with this.

## Out of scope
- No new command, flag, configuration key or dependency; no new `allow` or `unsafe`.
- New public API of the host crate (`Unindexed`, `WhyNot`, two errors, `Leftover::GcPid`, `Leftovers::without`) follows from the points.

## Questions
1. Why Git made no index is lost with the real program ("what it said is not known"). D90 asks for the reason, so point 1 is only partly met. The change is in `real.rs`, outside the packet. Who does it?
2. `published: "done"` when only a deletion was sent: is that what FORMATS §8 should say?

## What I ran and did not
- **Ran:** base on the final sources: host `store` 179 passed; CLI `purge::` without `steps`, `repair::` and `table` 170 passed. Trials with the built binary, which is newer than all sources.
- **A mistake of mine:** two of my break runners overlapped for a moment. I stopped both by their IDs, restored the tree and ran the affected breaks again.
- **Refused:** the permission check blocked one command, a trial of `index-pack` outside the store (the second fix of finding 1). I did not try it another way.
- **Not run:** Linux, `scripts/gate`, end-to-end tests, mutation tests, the seeded tests, a real full disk, a real file system without locks, a real `git gc` crossing a removal.
- Nothing of mine runs any more. The copy still has its 39 staged files and no unstaged change.

## The architect's answers (2026-12-27)
Finding 1 and case B: DECISIONS D96. Findings 2 to 6, the reason of Git (question 1) and the three hook tests: round 6 of the packet. Question 2: yes, `done` (FORMATS §8 gets the words). The purge still lands before `M4-8` (with locks it is whole), and `M4-8` follows at once.
