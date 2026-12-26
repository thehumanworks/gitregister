PACKET: M3-9-parent-shown
STATUS: done
REQS: REQ-CAPTURE-010, REQ-QUERY-001, REQ-QUERY-005, REQ-QUERY-006, REQ-NFR-005, REQ-NFR-007

Final state after round 3. `sessions`, `show`, `transcript`, `log --json` and `blame --json` name the session that started a session: the text, Markdown and HTML forms by its key, the JSON documents of FORMATS 8 as `{key, id}`. How many it started stands only in `sessions` without a range and in the head of `transcript` (text, Markdown, HTML), as the changed FORMATS 8 says. No Git process was added.

## What changed in round 3 (the audit)

| Finding | Done |
|---|---|
| 1. Entries that disagree | A session has one parent: `SessionState::parent` (`crates/core/src/ledger/session.rs`). It gives the entries of the shown snapshot, or all of them when none is shown, to `stated` of `ledger/family.rs`, the function that settles the family. The facts and the count both use it, so a session is counted once, for the parent that its entries give. `stated` is now visible in `ledger` and its comment says which order it needs; its code and the family walk did not change |
| 2. A count that can be too low | When the head of `transcript` has the count (text, Markdown, HTML), any record of a newer format in the ledger brings the "may be incomplete" note on standard error, also when no `Sub-sessions` line stands there. Over the whole ledger that is the condition of `sessions`. The JSON form has no count, and its notes did not change |
| 3. A counter that could not fail | Taken out. The comment says that the time guards the cost; a list that counts again for each row fails the test (mutant below) |
| The comment in `attribution.rs` | The number was right: the test is of scenario 11 (sub-agents) of M3-8a, and "scenario 12" is what packet M3-9 says. I only broke its long line |

When the manifest is here and an entry of the same snapshot is false, `parent` is the manifest's, and `started` counts by the entries, as FORMATS 8 says. So the two can differ in that case.

Changed expectations in round 3. All three tests are of this packet:

| Test | Before | After | Why |
|---|---|---|---|
| core `entries_that_disagree_about_the_parent` | Two entries of the shown snapshot: no parent, and each session that is named counts it | The one with the smaller record ID gives the parent and the count, in both orders, also when it names nobody | FORMATS 8 of today |
| core `a_session_without_a_snapshot_still_has_a_parent` | The one session that any entry names; none when they name two | The smallest snapshot ID, then the smallest record ID. All 27 ways to fill three entries, purged and scrubbed, held against `Ledger::ancestors` | FORMATS 8 and 3.3 |
| cli `the_parent_is_that_of_the_current_snapshot`, its last step (no manifest) | no parent | what the smaller record ID says, and the count agrees | FORMATS 8 |

## What changed in round 2

| Point | Done |
|---|---|
| 1. `started` only where every session was read | Gone from `show`, `log`, `blame` and `sessions <range>`, JSON and text; `parent` stays. `crates/cli/src/show.rs`, `tests/e2e/tests/blame.rs`, `tests/e2e/tests/log.rs` and `sessions-range.json` are again as in `7543675`. `show.json`, `log.json` and `blame.json` keep `parent` only |
| 2. The parent by its key | `started by my-agent:run_1` in `sessions`, `sessions <range>` and `show`; `Started by      my-agent:run_1` in `transcript`, without the digits |
| 3. Markdown and HTML | Two more facts at the end of the head. The text form takes them from the same function, `Session::family` in `crates/render/src/session.rs` |
| 4. The sentence over the limits | Stays: it is printed for `sessions` without a range only. The head of `transcript` says `not counted, because the register is too large` in its three forms |
| 5. Your two choices | A purged session still shows `started by`. That sessions which a message only names are not counted has no place any more, since `show` does not count |

**`sessions <range>` does not read every session.** It reads the links of the commits asked for, and then the entries of the sessions that those links name. So `started` would have been too low there.

## The whole change, against `7543675`

| File | Change |
|---|---|
| `crates/core/src/ledger/session.rs`, `family.rs` | `SessionState::parent`, by the rule of the family |
| `crates/core/src/query.rs` | `SessionFacts.parent`, `SessionRow.started`, and `started_sessions`, which counts in one pass |
| `crates/cli/src/view.rs` | The two JSON keys, and the words of a session's own line |
| `crates/cli/src/sessions.rs` | A column before the title, absent when no row needs it; the sentence over the limits |
| `crates/cli/src/show/page.rs` | The words at the end of the session's line |
| `crates/cli/src/transcript.rs`, `output.rs` | The count, passed to the three forms, and the note when a newer record could change it. `transcript --json` is the AgentSession view and did not change |
| `crates/render/src/session.rs`, `words.rs`, `terminal/session.rs`, `markdown.rs`, `html.rs` | The two lines of the head |
| Tests | New `crates/cli/tests/cli/family.rs`; additions in the tests of `core`, `render`, `cli` and in `tests/e2e/tests/attribution.rs` |

For M6-2: `html::write_session` and `markdown::write_session` have a new second argument, `started: Option<u64>`, so a new caller does not build until it passes it. In `view.rs` I changed one field, one import, two functions and two JSON members; nothing was moved.

Choices that stay from round 1: the parent comes from the manifest when that is here, else from the entry of the snapshot shown. How entries that disagree are settled changed in round 3.

## What a person sees

The built binary in a scratch repository, with four sessions brought in by `import` and `link`: `run_1` started `.parser` and `.tests`, and `.parser` started `.lookup`.

```
$ gitregister sessions
my-agent:run_1         My-Agent m-1  2026-09-28 13:08 UTC  2 steps  1 commit   here  started 2 sessions                            Add the parser and its tests
my-agent:run_1.tests   My-Agent m-1  2026-09-28 13:05 UTC  2 steps  1 commit   here  started by my-agent:run_1                     Write the tests
my-agent:run_1.parser  My-Agent m-1  2026-09-28 13:01 UTC  2 steps  2 commits  here  started by my-agent:run_1, started 1 session  Write the parser
my-agent:run_1.lookup  My-Agent m-1  2026-09-28 12:56 UTC  2 steps  1 commit   here  started by my-agent:run_1.parser              Find how lines end

$ gitregister sessions HEAD
my-agent:run_1         My-Agent m-1  2026-09-28 13:08 UTC  2 steps  1 commit in range   here                                    Add the parser and its tests
my-agent:run_1.tests   My-Agent m-1  2026-09-28 13:05 UTC  2 steps  1 commit in range   here  started by my-agent:run_1         Write the tests
my-agent:run_1.parser  My-Agent m-1  2026-09-28 13:01 UTC  2 steps  2 commits in range  here  started by my-agent:run_1         Write the parser
my-agent:run_1.lookup  My-Agent m-1  2026-09-28 12:56 UTC  2 steps  1 commit in range   here  started by my-agent:run_1.parser  Find how lines end

$ gitregister show c364b85
c364b8544495  Add the parser
  my-agent:run_1  My-Agent m-1  2026-09-28 13:08 UTC  2 steps in 15 min
    link        manual     linked by hand
    transcript  here
    prompt      Add the parser and its tests
  my-agent:run_1.lookup  My-Agent m-1  2026-09-28 12:56 UTC  2 steps in 1 min 40 s  started by my-agent:run_1.parser
    link        manual     linked by hand
    transcript  here
    prompt      Find how lines end
  my-agent:run_1.parser  My-Agent m-1  2026-09-28 13:01 UTC  2 steps in 7 min 20 s  started by my-agent:run_1
    link        manual     linked by hand
    transcript  here
    prompt      Write the parser
  my-agent:run_1.tests  My-Agent m-1  2026-09-28 13:05 UTC  2 steps in 10 min 30 s  started by my-agent:run_1
    link        manual     linked by hand
    transcript  here
    prompt      Write the tests

$ gitregister transcript my-agent:run_1.parser
Write the parser

  Agent           My-Agent
  Model           m-1
  Status          Finished
  Started         2026-09-28 12:54:20 UTC
  Ended           2026-09-28 13:01:40 UTC
  Active time     0 s
  Steps           2 (1 prompt, 0 tool calls, 1 response)
  Linked commits  c364b8544495, c7ee6b51981b
  Transcript      included
  Session         my-agent:run_1.parser
  Session ID      cf70225f0104dcf5b3a12531caa097321f71a9d8aa7d296131f0e83ba2d9a4d5
  Started by      my-agent:run_1
  Sub-sessions    started 1 session

1. Prompt, 2026-09-28 12:54:20 UTC, line 2
    Write the parser

2. Response, 2026-09-28 13:01:40 UTC, line 3
    Done.

$ gitregister transcript my-agent:run_1.parser --format markdown
# `Write the parser`

- Agent: `My-Agent`
- Model: `m-1`
- Status: Finished
- Started: 2026-09-28 12:54:20 UTC
- Ended: 2026-09-28 13:01:40 UTC
- Active time: 0 s
- Steps: 2 (1 prompt, 0 tool calls, 1 response)
- Linked commits: `c364b8544495`, `c7ee6b51981b`
- Transcript: included
- Session: `my-agent:run_1.parser`
- Session ID: `cf70225f0104dcf5b3a12531caa097321f71a9d8aa7d296131f0e83ba2d9a4d5`
- Started by: `my-agent:run_1`
- Sub-sessions: started 1 session

## 1. Prompt, 2026-09-28 12:54:20 UTC, line 2
```

- The head for `run_1` has only `Sub-sessions    started 2 sessions`, and that for `.lookup` only `Started by      my-agent:run_1.parser`.
- **Widths:** the names in the head keep their 14 columns. The rows of `sessions` and the lines of `show` have no fixed width in the code. A key is up to 161 bytes, and the column of `sessions` is as wide as its longest cell, so long keys make every row longer than the digits did.

## `log`, `blame`, `resolve`

- `log --json` and `blame --json` hold commits in the shape of `show`, through the same function. They gained `parent` and nothing else. Their text prints numbers and kinds, not sessions, and did not change.
- `resolve --json` shows no Session: `named`, `candidates` and `from` hold `{key, id}`. It gained nothing.

## Changed expectations of existing tests, final state

| Test | Before | After | Why |
|---|---|---|---|
| cli `the_documents_are_those_of_the_examples`: `show`, `log`, `blame` | no `parent` | `parent` in `codex:gone` | FORMATS 8 |
| the same: `sessions` | neither key | `started` in all three sessions, `parent` in `codex:gone` | FORMATS 8 |
| these four examples, `codex:gone` | snapshot `6d3bb168…`, 188 bytes | snapshot `7affc293…`, 206 bytes | Its test transcript now names `codex:purged` as its parent, so that the examples show the key |
| cli `a_register_over_the_limits_says_that_its_links_are_not_read` | "… are not listed. 'gitregister sessions …" | "… are not listed. How many sessions one started is not counted either. 'gitregister sessions …" | An absent count would read as none |
| core `one_link_without_an_entry` | `SessionFacts` without `parent` | `parent: None` | New field |
| render: the callers of the three `write_session` functions in `terminal_session.rs`, `markdown.rs`, `html.rs`, `support/mod.rs`; cli `transcript.rs` | `write_session(session, entries, …)` | `write_session(session, Some(0), entries, …)` | New argument; the expected pages are the same |

Changed in round 1 and back to the original: the example `sessions-range.json`, and the templates of e2e `blame.rs` (four tests) and `log.rs` (`the_log_of_a_history`).

Of my own tests of round 1, `a_session_that_is_only_named_is_not_counted` is gone, and so are the assertions about counting among some of the sessions and about the digits: the behaviour that they tested is gone.

## Evidence

- gate: RESULT: PASS (`scripts/gate fast`, final state of round 3)
- round 4: the limit of `those_that_a_session_started_are_counted_in_one_pass` is `whole < scans` in place of `whole * 2 < scans`. Right code takes 0.22 to 0.26 of the scans here (0.27 to 0.33 in the audit), so it now has room for three to four times its time. `scripts/gate fast`: RESULT: PASS.
- round 4: a factor of 4 would have let cheaper broken code through. Three mutants, three runs each, all failed: a count for each row (over 220 times the scans), a scan for each row that compares the parents (2.5), a bare scan for each row (1.3). The test passed 8 of 8 times on right code.
- tests of core, render and cli in full: exit 0, 1,934 passed, none failed
- end-to-end: not run in round 3, as you said; in that file only a comment changed. In round 2 the whole package passed after `cargo build --workspace` (`cargo test -q -p e2e --no-fail-fast`, exit 0; no `uninstall` failure). Its first run in round 2 did not compile, because of a mistake in my new test.
- tests of this packet:
  - core: `a_session_and_those_that_it_started`, `entries_that_disagree_about_the_parent`, `a_session_without_a_snapshot_still_has_a_parent`, `those_that_a_session_started_are_counted_in_one_pass`
  - render: `a_session_shows_who_started_it_and_how_many_it_started`, once for each of the three forms
  - cli, `family.rs`: `the_list_shows_who_started_whom`, `a_commit_shows_who_started_whom`, `the_head_of_a_transcript_shows_both`, `a_register_over_the_limits_does_not_count_them`, `a_count_that_a_newer_record_could_change_says_so` (round 3), `the_parent_is_that_of_the_current_snapshot`, `a_purged_session_keeps_its_parent`
  - e2e: `sessions_that_belong_together_are_shown_together`
- tests first, round 3: the changed tests and the new one failed before the code did what they say, with the values that the audit found (`(None, 1, 1)`; nothing on standard error). My first version of the test without a snapshot also took the snapshot IDs of the test helper to be in the order of their numbers, which they are not (they are hashes); I corrected the test after the code was there, and it now covers both orders.
- tests first, round 2: the six tests of `family.rs` were changed first and all failed against the commands of round 1. The three of `render` first ran with their code in place; the mutants show that they can fail.
- mutation check, round 3: 13 hand-made mutants, all built, all caught; the diff was the same before and after. For example:

| Line broken | Caught by |
|---|---|
| `session.rs`: every entry counts, not only those of the shown snapshot | `entries_that_disagree_about_the_parent` |
| `session.rs`: the first entry that names somebody, in place of the rule | `a_session_without_a_snapshot_still_has_a_parent` |
| `query.rs`: the list counts again for each row | `those_that_a_session_started_are_counted_in_one_pass` |
| `view.rs`: the manifest's parent is not used | `the_parent_is_that_of_the_current_snapshot` |
| `transcript.rs`: the note only when the count is not 0, or also for the JSON form | `a_count_that_a_newer_record_could_change_says_so` |

- mutation check, round 2: 17 hand-made mutants of the lines of this round, all built, all caught. `cargo mutants` was not run. For example:

| Line broken | Caught by |
|---|---|
| `sessions.rs`: a range has `started` | `the_list_shows_who_started_whom` |
| `sessions.rs`: over the limits has `started` | `a_register_over_the_limits_does_not_count_them` |
| `show/page.rs`: `started` is written as 0 | `a_commit_shows_who_started_whom` |
| `view.rs`: the ID in place of the key | `the_list_shows_who_started_whom` |
| `output.rs`: the count does not reach Markdown, or HTML | `the_head_of_a_transcript_shows_both` |
| `transcript.rs`: counted although the links were not read | `a_register_over_the_limits_does_not_count_them` |

- A slip in round 1: I started a mutation run while the end-to-end run was still going, and stopped it. It left one mutated line in `query.rs`, which I put back and compared with the saved diff. In round 2 the mutants ran after the end-to-end run, and the diff was the same before and after them.

## Not done / known gaps

- Not run: Linux, `scripts/gate full`, the old Git by hand.
- The copy still has the older FORMATS 8; I worked from the one on `dev` (`b6b94ab`).
- The packet asks for the end-to-end test at "scenario 12's output". Sub-agents are scenario 11 of M3-8a, and the test stands there. It has one level of sub-agents, as Claude Code's files do; the third level is in `family.rs` and in the trial above.

## Needs a decision

None.

## Out-of-scope observations

- The HTML viewer (`crates/render/src/html/viewer`, M6-2) uses the same facts and does not say who started a session. I kept `family` apart from `facts` so that its pages do not change under M6-2. REQ-CAPTURE-010 says "every output", so it needs the two lines too: `Session::family` can be called there.
