PACKET: M3-10-tool-commit-output
STATUS: done
REQS: REQ-LINK-006, REQ-LINK-007, REQ-LINK-008 (also touched by the new tests: REQ-NFR-004, REQ-NFR-008)

A person who commits in the second in which an agent's `git commit` runs no longer gets an `agent` link to that session. Two changes were needed: the output of the call now decides, and the drain waits for that output before it records the words of the command. One case that the packet took for safe is not: a continued rebase (see "Needs a decision").

## What changed

- `crates/core/src/link/words.rs`: the reader of the line that Git prints for a new commit (`new_commit`, private), and one bit in `HexWords`: `names_commits` (the output has such a line, and the ID of every such line is among the words). `naming_commits` sets it when words are read back. The packet names `tool_commit.rs` for the reader. It is here because this is the only place that sees the output's text; the decision gets words only.
- `crates/core/src/link/tool_commit.rs`: a call whose output names commits, and not this one, does not count by its words. The ID anywhere in the output still counts.
- `crates/core/src/link/why.rs`: the reason `OtherCommit`.
- `crates/core/src/drain/facts.rs` (allowed by the architect): carries the bit, as the key `made` in `state/facts`.
- `crates/core/src/drain/commits.rs` (allowed by the architect): in `decide`, the words of a command are held back while any open session is behind, the call's own included. Before, only another session counted. `is_behind`, `without_maker` and the last decision are unchanged.
- Tests: `crates/core/tests/link/{words,tool_commit,properties}.rs`, `crates/core/tests/drain/{facts,commits,scenarios}.rs`, `tests/e2e/tests/attribution.rs` (one test added, none changed).

### Expectations of existing tests that changed

| Test | Before | Now | Why |
|---|---|---|---|
| `drain/commits.rs`, `the_words_of_a_command_wait_for_the_transcripts_that_are_behind`, last assertion (one session, call open, transcript ends in the commit's second) | `agent files:1 tool-commit`, early | `assisted files:1`, early | the new sentence of 5.2, "Decided again" |
| `drain/facts.rs`, `the_facts_are_those_that_the_link_decision_takes` | words equal to those of `3f78685 abcdef0` | equal to those of `[main 3f78685] abcdef0` | the transcript of the test has the line, and the facts now say so |

No other expectation changed. Three inputs did: `a_file_that_breaks_a_rule_is_refused` has `[main abcdef0] x` as output, so that its file has `made`; the generator of `every_facts_value_reads_back` also makes outputs with the line; `OUTPUTS` in `link/properties.rs` has one more output.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, final code)
- e2e: `cargo test -p e2e --no-fail-fast` after `cargo build --workspace`, final code: 292 passed, 0 failed.
- An earlier full run, before the change in `commits.rs`, had two failures: my new test (a product fault, below) and `a_commit_during_uninstall_does_not_fail` ("another gitregister command is running; try again", at a load of about 30 to 40). The second passed on its one repeat alone and in the final run.
- **Red before the change:**

| Stage | Red |
|---|---|
| `link/` and `facts.rs`, against stubs that say nothing | 7 tests in `link`, 3 in `drain`, the end-to-end test |
| `commits.rs`, with everything else done | `the_words_of_a_call_wait_for_the_rest_of_its_own_transcript`, `the_words_of_an_open_call_wait_for_its_output`, `after_a_day_the_words_of_an_open_call_count`, and the changed assertion above |

- **The end-to-end test found the second half.** With `made` in place it still failed, 6 of 6 alone: the person's `post-commit` starts a drain while the agent's call is open, and that drain recorded the words. With the register's lock held until the call ended it passed 4 of 4 (an experiment, not in the test). With the change in `commits.rs`, and no lock, it passes 6 of 6 alone and in the full run.
- tests added:
  - `link/words.rs`: `a_line_that_git_prints_for_a_new_commit_is_known`, `an_id_that_was_left_out_leaves_the_commits_open`, `words_that_name_commits_are_read_back`, `the_lines_of_mebibytes_are_read_in_one_pass`
  - `link/tool_commit.rs`: `a_call_that_names_its_commits_is_no_evidence_for_another`, `a_call_that_names_another_commit_leaves_the_evidence_to_others`
  - `link/properties.rs`: `a_line_for_another_commit_adds_no_evidence`
  - `drain/facts.rs`: `a_call_whose_words_were_cut_names_no_commits`, `a_file_without_the_key_counts_as_before`
  - `drain/commits.rs`: `the_words_of_a_call_wait_for_the_rest_of_its_own_transcript`
  - `drain/scenarios.rs`: `the_words_of_an_open_call_wait_for_its_output` (your b, c, d, e), `after_a_day_the_words_of_an_open_call_count` (f)
  - `attribution.rs`: `a_persons_commit_in_the_second_of_an_agents_commit_has_no_link` (a)
- mutation check: `cargo mutants --in-diff`, in two runs that together cover every changed line of `crates/core/src`. `link/` and `facts.rs`: 30 mutants, 25 caught, 5 do not compile. `commits.rs`: 4 mutants, 2 caught, 2 do not compile. None missed, none timed out. By hand: the old condition in `decide` (`**session != maker`) fails the four tests of the second row above.

### Your questions

**Is "behind" before, or at or before?** At or before: `last <= time`. The new sentence of 5.2 says "stops before the commit", which is narrower than the code.

- A call whose end entry has the commit's own second still leaves the transcript behind. If the output has the commit's ID, it counts at once. If not (`git commit -q`), the commit waits for an entry of a later second.
- The next decision comes with the next capture that makes a new snapshot, which is the `Stop` of the turn.
- If the whole turn ends in the commit's second, a commit without its ID in the output waits longer: for the next `Stop`, the session's end or the day's end. With a named marker it is `agent` all the same.

**When does the second decision come?** Seen with the built binary and simulated sessions in a turn that ends with `Stop` and no session end, with and without `-q`:

| | Call open | After `Stop` |
|---|---|---|
| Claude Code and Codex, marker with the session's name (what both send) | `agent env files:1` | `agent env files:1 tool-commit` |
| Claude Code, marker without a name | `assisted files:1` | `agent env files:1 tool-commit` |
| Codex, no marker | `assisted files:1` | `agent files:1 tool-commit` |

- `Stop` starts the drain that decides again. In the first turn of a session with a named marker, a query such as `show` was enough once the transcript had grown (5.2 has this exception for a session that has told only that it began).
- Between the two, `show` has the first link, and `status` says "1 event" and "1 commit waiting for a transcript". The commit waited in this case before the packet too; only the recorded evidence differs.
- No normal turn that I ran leaves a commit without its `agent` link until the day's end.
- An agent that sets no marker (the marker table has only Claude Code and Codex) depends on the `Stop` for its `agent` link. I did not run such an agent.

**What does the reader do with a bad `made`?** `false`, `1` and `"true"`, and `true` beside an empty `words`, are refused like any other bad value (`BadField("made")`), and tested. That a refused facts file is made again from the stored transcript is the behaviour that was there; I added no test for it with this key.

**A vector with `made`:** the first accepted `facts` vector with the key in its first call. I made the bytes outside the product, with a script that reproduces the existing vector's `hex` exactly.

```
7b2263616c6c73223a5b7b22636f6d6d697473223a747275652c22637764223a222f686f6d652f752f77222c22656e64223a313736363433303032312c226d616465223a747275652c227374617274223a313736363433303032302c22776f726473223a5b2231663166316631222c2261626364656630313233225d7d2c7b22636f6d6d697473223a66616c73652c22776f726473223a5b5d7d5d2c226564697473223a5b7b226174223a313736363433303031302c2270617468223a222f686f6d652f752f772f7372632f612e7273227d2c7b2270617468223a222f686f6d652f752f772f7372632f622e7273227d5d2c226669727374223a313736363433303030302c226c617374223a313736363433303330302c22706172656e74223a22636c617564652d636f64653a30613162326333642d303030302d343030302d383030302d303030303030303030303061222c227061727469616c223a66616c73652c22736e617073686f74223a2239613961396139613961396139613961396139613961396139613961396139613961396139613961396139613961396139613961396139613961396139613961222c2274223a226661637473222c2276223a317d
```

## Round 2 (after the audit)

Tests only; no product code changed.

- **The 7 to 64 digits of `new_commit` had no test that could fail.** The first round had lines with 6 and 65 digits, but only alone. Such an ID is never among the words, so the answer was "names no commits" with or without the rule. It shows only beside Git's own line, where a wrongly accepted line clears the bit.
- `link/words.rs`, `a_line_with_too_few_or_too_many_digits_is_not_one_of_git`: 1, 6 and 65 digits are no line, 7 and 64 are; each alone, and before and after Git's own line.
- `link/words.rs`, `a_numbered_step_of_a_hook_is_no_commit`: `[step 3] building` beside Git's line. The output names its commits, with exactly that one ID.
- `link/tool_commit.rs`, three rows in `a_call_that_names_its_commits_is_no_evidence_for_another`, with a comment that names 5.2 and says that it is intended: `[worker 1234567] started` and the commit line of another repository make the call count as one that names its commits; Git's own line beside the first still counts.

The range in `new_commit`, broken on purpose and restored each time:

| In place of 7 to 64 | Tests of `link` that fail |
|---|---|
| `digits > 0` | the two new tests in `words.rs`, and no other |
| 1 to 64 | the test of the limits |
| 7 or more | the test of the limits |
| 8 to 64 | 8 tests, the test of the limits among them |
| 7 to 63 | the test of the limits and `a_line_that_git_prints_for_a_new_commit_is_known` |

The second to the fifth break ran before `[step 3] building` became a test of its own; it was then the end of the test of the limits. The three rows in `tool_commit.rs` do not depend on this rule and pass under `digits > 0`: they record what is intended.

- `cargo test -p register-core`: 924 passed, 0 failed.
- gate: `RESULT: PASS` (`scripts/gate fast`, final state). No end-to-end run in this round, as asked.
- "Needs a decision" below was decided as recommended: the limit stands in 5.2.

## Not done / known gaps

- A facts file from before this packet has no `made`, so its calls count by their words until the next snapshot.
- The property of acceptance 3 holds while no word of the output is left out. Past 4,096 words in a call, or 65,536 in a file, a lost ID clears the bit and the call counts by its words, as you fixed it.
- Only the English `detached HEAD` is known, as 5.2 says. Git translates it; such a line counts as none, so the call counts by its words.
- Run on macOS only.

## Needs a decision

**A continued rebase does print the line, for one of its commits.** The packet takes a rebase as an output without it. I ran `git rebase --continue` after a conflict in a temporary repository (three commits, conflict in the first): Git printed `[detached HEAD f66cd08] one` for that commit and nothing with an ID for the two that it picked after it. By the rule those two get no `tool-commit` from the call; before this packet they did. The same holds for `git commit -q -m a && git commit -m b`: the first commit is not named.

- What is left for them: the marker when the process has one, and for a rebase the links that are copied from the replaced commits.
- I recommend to keep the rule and name this limit in 5.2. The alternative is that a call whose command has `rebase` always counts by its words, which brings the packet's fault back for those calls.

## Out-of-scope observations

- 5.2 says "stops before the commit", `is_behind` says at or before. The code is the safer one; the sentence could say it.
- The experiment with the rebase left its temporary repository (`/tmp/nix-shell.YZDRra/tmp.V7xSo5HVCg`): the removal in the same command was refused, so I left it.
