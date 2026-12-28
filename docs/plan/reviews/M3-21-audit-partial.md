# M3-21 (drain order and news): audit, stopped at the pause

Date: 2026-12-28. Auditor: a `spec-auditor` in its own clean clone (`.work/_scratch/audit-m321/repo`, `dev` at `9ce9049` plus `.work/_architect/m321-r1.patch`). The owner paused the project while it worked; this is its answer as far as it came. The auditor writes no files; the architect saved the answer here and added the last section.

VERDICT: **no verdict, stopped at the pause.** No blocker so far. Finding 1 makes the implementer's open case 1 wider than reported.

"Seen" means the auditor ran it. "By reading" means it only read the code. Paths without a root are below `.work/_scratch/audit-m321/repo/`.

## Findings so far

**1. Major, on `dev` too, not caused by the patch: a link is lost when only the state file cannot be written. The capture need not fail.**
- The report and M7-5 item 128 say "a state cannot be written *and* its capture fails".
- The probes in the `core` test world (`crates/core/tests/drain/probe.rs`: `p1b_…`, and `p1d_…` with `reads=true`) have a readable transcript and a state write that fails in round 1.
- A commit without a marker is then decided in a later round of the same drain. Printed: `P1b ([], false, false)` and `P1d reads=true more=true commit left after first=true links=[] ev5=false ev1=false`. Both events are gone and there is no link. The variant where the capture fails too gives the same.
- When the next drain does it instead (`P1c`), the link is there. The unchanged `dev` sources gave the same lines.
- Place: `crates/core/src/drain/round/finish.rs:283-288`. `fail_session` notes the session as failed, but later rounds do not know where it works.
- To settle: widen item 128 and the model step to "a state cannot be written", whatever the capture does.

**2. Minor, on `dev` too: a commit is decided without a sub-session whose own event is being tried again.**
- Case: the sub-session's event is from another worktree, its file is gone, and the last capture stops before the commit.
- Printed: `P2 gone: after first drain commit waits=false session waits=true; at the end links=[] queue=0`, although the file came back.
- With the file unreadable instead of gone, the patch keeps the link. `dev` loses it there too, so the patch improves that half.
- ARCHITECTURE 5.2, "Not without its session", names a missing file as well. `Round::missing` (`round/candidates.rs:291`) goes over `family.members` only and not over `Family::gone`.
- `no_link_is_overlooked` excuses the case (`overlooked.rs:94`: "nobody can tell that it was there"), but the ledger's `parent` does tell.
- To settle: ask `gone` in `missing` too, or write it down as accepted.

**3. Minor, by reading: the extra drain in `no_event_is_held_up` is weaker than the promise.**
- `held_up.rs:158` calls `world.drain()`, in which the busy transcripts no longer grow. The model's `NoEventIsHeldUp` (`Drain.tla:1343`) has no number of drains, so one more drain is allowed, but it holds while others write on.
- A commit that is freed only because the agent went quiet would pass. No such case was seen.
- To settle: let the transcripts grow in that drain too. The trial `extra_grows` is prepared and did not run.

**4. Minor, by reading: above 10,000 sessions the rule for a sub-session whose file is gone stops without a word.**
- `crates/cli/src/drain/view.rs:76` falls back to the named sessions. `below` then cannot find the sub-session, nothing counts as missing, and the commit is decided and its event deleted. So it is a lost link and not a wait, as on `dev` for every size.
- One damaged entry of any other session has the same effect.
- `learn_ids` already asks in pieces of 10,000, so the limit is a choice.

**5. Minor, by reading: the whole-store question is also asked for commits that only wait.**
- `has_commits` (`round/sessions.rs`) is true while any commit is in the batch. While one waits, every agent turn's drain asks about all sessions.
- 5.2 says a waiting commit costs nothing between two decisions.

**6. Note: excuses the report does not name.**
- `is_kept` in `properties.rs` has a new one: a rewrite may stay when a newer version wrote `tried` (closure `waits`). It looks like D88 point 2, but it is not in the table of changed expectations.
- `Looked::had_room` (`look.rs:147`) now leaves out `Failed`, which touches what counts as "settled". The report does not name it. With that change taken back, all 253 tests passed, so nothing holds it.

## The eight questions

**1. The five rules: half.** Rules were taken back in `core` and the whole `drain` target was run each time.

| Rule taken back | Property that failed | Other tests that failed |
|---|---|---|
| `fresh-first` | `no_event_is_held_up`, seed 2 | 1 in `ends` |
| `until-read` | the same, seed 2 | 1 in `ends` |
| First commit asks again | the same, seed 15 | 1 in `ends` |
| `family-news` | `two_drains_that_take_turns…`, seed 131 | 2 in `failures` |
| Last capture (facts and `missing` together) | seeds 35 and 942 | 3 in `failures` |
| Sub-session gone | `no_link_is_overlooked`, seed 2147 | 1 in `failures` |
| Capture reaches past the commit | the same, seed 20 | 1 in `failures` |
| `carried.failed` for the whole drain | `two_drains…`, seed 1622, and seed 35 | none |
| `carried.failed` dropped | `no_link_is_overlooked`, seed 13 | 2 |
| Third place | the same, seed 143 | 1 in `failures` |

- Five of the six named seeds came out (2, 15, 131, 2147, 1622). 1432 was not reproduced: the auditor's change was a stronger one.
- *Item 90 is open.* The first change was not the old condition (two older tests caught it). The right one, `is_waiting(event) || tried.is_decided(event)`, was cut off by the pause.
- No rule was taken back in the shell (`crates/cli`).

**2. Changed expectations: answered by reading.**
- The new values are what the specification says: `late_starts` and the two growing-transcript tests (D92 point 1), `what_was_read_before…` (D92 point 4), `an_old_session…` (5.2, D82).
- The report's table has seven rows, not five. No other changed assertion was found in the diffs of the two test directories except finding 6.

**3. The excuses: half.**
- The two older ones are gone from the code.
- `no_event_is_held_up`: finding 3.
- `no_link_is_overlooked` skips the whole round for every commit. `NoLinkIsOverlooked` in the model has no such exception and no step for an unwritten state. The skip does hide a real loss (finding 1). The 13 % was not checked.

**4. The three faults: half.**
- *Pause:* the rule is held. Taken back, `a_commit_waits_for_a_paused_session_that_cannot_be_read` and `no_link_is_overlooked` (seed 21) fail. With a try counted, the first fails. By reading it fits 5.1 and 5.2. That `dev` has the fault was not run.
- *News of a sub-session:* its test fails with `family-news` taken back.
- *Store against file:* its test passes; the correction was not taken back.

**5. Cost: half, nothing measured.**
- By reading, no Git hook waits for it. Commands that read (`show`, `sessions`, `transcript`) do, because they drain first through the same rounds.
- At the implementer's rate, 10,000 sessions cost about 0.7 s, close to the 1 s of REQ-NFR-004 for a commit.
- Cheaper ways inside today's formats, both untried: ask only once a commit is really to be decided, or one `git grep` for the parent's key over the ledger's `sessions/`. The session ID is a hash, so a prefix does not help.

**6. Open case 1: half.**
- Reproduced, and wider (finding 1).
- The cure is a step the model does not have: none was found in `Drain.tla` for a session state that cannot be written.
- By reading, the cure makes commits of other sessions fail with a counted try, not just wait. The trials `cure` and `cure_no_exclusion` did not run.

**7. Scope: answered.**
- No new flag, format, file under `state/` or dependency. All 31 files are the drain's code and tests and the report.
- A search of the patch's added lines found no `allow`, `ignore`, `unsafe` or `todo!`.
- `queue.rs` has 1,034 lines (1,031 on `dev`). No line limit was found in `scripts/qa`.

**8. Checks: half.**
- Passed on the unchanged patch: `core --test drain` 248, `gitregister --test cli drain::` 193.
- Not begun: `cargo fmt --check`, clippy, `forbidden.sh`, `req-trace.sh --required`.

## Not verified
The 200,000 cases, anything on Linux, the end-to-end package, the mutation numbers, the hook times, a store of any size.

## State of the clone
- All the auditor's processes are stopped; it deleted nothing and wrote nothing in the main repository.
- `.work/_scratch/audit-m321/` takes 4.5 GB, nearly all of it `repo/target`, which may be removed.
- `repo/` is `9ce9049` plus the patch, plus the auditor's `probe.rs` and its `mod probe;` line in `crates/core/tests/drain/main.rs`. The interrupted change was put back.
- `dev/` has the same probes on the sources of `9ce9049`. `out/` has the logs. `tools/mut.py` takes rules back and restores the files.

## What a fresh auditor does first
1. In `repo/`: `python3 ../tools/mut.py "test -p register-core --test drain" item90_old no_exclusion cure cure_no_exclusion no_extra extra_grows`. This settles item 90, question 3 and the cure. About 30 s each.
2. The shell's rules, with `"test -p gitregister --test cli drain::scenarios::"`: `cli_fresh cli_early cli_news cli_learn cli_haswork cli_over`. None of these six has been tried yet; `cli_over` sets the 10,000 limit to 1, for finding 4.
3. The four cheap checks of question 8, after taking out `probe.rs` and its line.
4. The cost with 100, 1,500 and 5,000 sessions: release builds of `repo/` and `dev/`, event files written straight into a `mktemp -d` repository.

## The architect's answers (2026-12-28, at the pause)

The architect ran none of the above. Nothing here is decided for building; these are the positions a fresh session starts from.

1. **Finding 1: taken.** M7-5 item 128 is widened to "a session's state cannot be written", whatever the capture does. It is a lost link on `dev` today. The model `drain` gets the step first (D66); `no_link_is_overlooked` loses its skipped rounds with it.
2. **Finding 2: to be decided after the audit is finished.** The architect's leaning: ask `gone` in `missing` too, as a fix inside M3-21, because 5.2 names a missing file; the model's table says whether it has the scenario.
3. **Finding 3: taken** as a fix of the test in M3-21 (the transcripts grow in the extra drain), once `extra_grows` has run.
4. **Findings 4 and 5: to M3-21 as fixes**, not to M7-1: the question is asked only when a commit is really to be decided, and above the limit it is asked in pieces as `learn_ids` already does, or the commit waits and says so. Which of the two, after the cost is measured (question 5). M7-5 item 129 points here.
5. **Finding 6: the implementer names both in its report** or takes them back; `Looked::had_room` without `Failed` needs a test or goes.
6. The audit is to be finished by a fresh `spec-auditor` from "What a fresh auditor does first", in the same clone, before M3-21 goes back to an implementer.
