PACKET: M3-7a-rewrites
STATUS: done
REQS: REQ-LINEAGE-001, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-NFR-007

After an amend or a rebase the new commits show the sessions of the old ones, with no command in between. Three points need your decision, and I found one older defect in the drain that I did not touch.

## What changed

- `crates/core/src/drain/rewrites.rs` (new): the decision. **For M3-7b (`scan`): `register_core::drain::copy_links(replaced, ledger, passed, here) -> Result<Copied, RecordError>`**, public and pure, with `Replaced { old, new, how, at }`. `scan` passes an empty `Sessions` as `passed` and the new commits that a ref reaches as `here`, then gives `Copied::links` to `register_core::drain::to_add`, which leaves out what the ledger has.
- `crates/core/src/drain/round/rewrites.rs` (new): the part of the round. It copies after the commits are decided, holds back a rewrite whose old commit is still open, and carries chains from one round to the next.
- `crates/core/src/drain/{mod,queue}.rs`, `round/{mod,commits,decision,finish}.rs`: the steps name the pairs, and a round has a bound on them.
- `crates/cli/src/drain/{queue,round,standing}.rs`, `drain.rs`: rewrites are listed, asked about and are work. The drain that a hook starts waits for the end of its rebase.
- `status` and the words of `show` were right and did not change.
- No file of the other two agents changed (`crates/host/**`, `place.rs`, `install/**` of the product). Tests changed in `crates/cli/tests/cli/install/{mod,drained}.rs` (a module line; two helpers are public) and in `disturbed.rs` (a hook for what happens during a pause).

New files that Git does not track yet: `crates/core/src/drain/rewrites.rs`, `crates/core/src/drain/round/rewrites.rs`, `crates/core/tests/drain/rewrites.rs`, `crates/cli/tests/cli/drain/rewrites.rs`, `crates/cli/tests/cli/install/rewritten.rs`, and this report.

What was mine to choose:

- **Reads.** The ledger is read once for all commits and pairs of a round, and Git is asked twice about all new commits. A drain with one pair and one with 1,000 pairs start Git 16 times each (a test compares them). No read was missing in the host.
- **Bound.** A round takes rewrites until it has 10,000 pairs (`MAX_PAIRS`), and only when no session or commit is left for a later round. The rest waits for the next round of the same drain; nothing is dropped.
- **Waiting.** A rewrite whose old commit has an event that failed, had no room or is in a busy worktree waits with it. If the old commit only waits for a transcript, what is known is copied at once and the event stays for the rest.

## Evidence

- `scripts/gate fast`: `RESULT: PASS`, on the final tree, at a load of 28 to 60.
- `cargo test -p e2e`: 220 passed, 0 failed. It ran before the last addition, which was one cli test and no product code.
- Core tests: 18 table cases (each row of ARCHITECTURE 5.4 with `post-rewrite`), 1,000 pairs as a chain and as a rebase, whole drains (split, busy, failing, two quick amends, two rounds), and a property test that the order of the pairs does not matter. The existing property test of the whole queue now has rewrites in it.
- Cli tests with real Git and the hooks of `init`: amend in both object formats, two amends in a row, `rebase --force-rebase` of three with both backends, a squash of three, and an aborted rebase.
- **Time.** A drain after a rebase of 100 commits in a repository of 10,000 took 533 ms and 27 commands of Git (one commit: 429 ms, 25 commands). The machine had a load of 37 to 60 from other work. At a higher load, in a run that also printed each command, it once took 2.6 s. `measure_commits` of M3-5c gave 407 ms for one commit and 468 ms for 100.
- **Mutation check.** Core, `cargo mutants` on the changed lines: 63 mutants, 43 caught, 18 unviable, 2 missed; both are caught by tests added since (run again for these functions). Cli, 23 breaks by hand: 21 caught, one of them by a test added since; one did not compile, and break 1 covers the same line; one survived and changes nothing (`all` or `any` in `standings`: core treats `Here` and `Gone` alike for a rewrite).
- **Not tests first.** I wrote the product code before the tests this time. The tests then led to one change of the design, the rule for squashes below.
- Tests changed because the behaviour did: `a_rewrite_stays_in_the_queue` is gone; `events_of_rewrites_are_left_alone` now tests `pushed` events; the reader test puts its rewrite in a busy worktree. In the property test, a session that a commit has only by a copy need not be captured by that drain.

## Not done / known gaps

- After `git rebase --abort` Git calls no hook, so the events of the picked commits stay until the next command or hook that drains. The test runs `show` and then finds the queue empty and the ledger unchanged.
- "0 events after a rebase" holds when no session is open there. While one is, the `commit` events of the new commits can wait for its transcript as every commit does.
- A commit that is amended before its own event was decided is dropped, as 5.1 says. The new commit then has only what its own event gives.
- Links that are added to an old commit after its rewrite was handled are not copied.

## Needs a decision

1. **A new commit that is gone.** The packet says such a pair adds nothing and its event is done. With two quick amends (A to B to C) the first drain can find B gone before Git has told of B to C, and the session would be lost for good. So the event stays for up to 60 seconds after its time if it had links to pass on and no rewrite of B is in the queue; it goes with the first drain after that. In one batch the links of A reach C with origin B, although B is gone. I followed REQ-LINEAGE-001 and 5.1 here. Recommended: keep it, and say it in ARCHITECTURE 5.1.
2. **A squash.** Git makes a squash by amending temporary commits, and reports those amends too. By rule 1 the result had a fourth link, from a commit that nobody ever saw. A link through a commit that is gone and has no link of its own is therefore only made when nothing else in the batch links the session. Recommended: keep it, and add a sentence to 5.4.
3. **The wait of the background drain.** Git calls `post-rewrite` while the directory of the rebase is still there, and calls nothing afterwards. So the drain that a hook starts looks every 50 ms, for 10 seconds at most and without the lock, until the rebase has ended. Only a `rebase` event of the last 10 seconds makes it wait; commands of a person never do. 5.1 does not mention this.

## Out-of-scope observations

- **A commit can wait a day for a session that has stopped** (on dev since M3-5d, my packet). Commits whose markers name a session that the register does not know yet wait for its transcript. If the drain of a later commit finds and captures that transcript before the `stop` event is there, the earlier commits hear nothing of it, and the `stop` then brings no news. They keep waiting, without a link, until the transcript changes or their day is over. With three quick commits and a `stop` right after them it happened in 4 of 4 runs of the dev build, and an in-memory test of dev shows it too. A known session (its start hook ran) should not be affected; I read that in the code and did not test it. It needs a small packet: a session that a search finds has to count as news for all waiting commits that name it. My tests hold the queue until the session has ended, to stay clear of it.
- Two tests that take locks failed once in a full run at a load of about 30 and passed in the gate runs after it: `import::several_first_imports_make_one_store` and `pause::a_pause_waits_for_the_drain_that_runs`.

## Round 2 (DECISIONS D56)

STATUS: done. The diff against `57b9463` is round 2 alone. M3-12 has not begun in this copy: its first tests and their failing output lie in `.work/m35c-mut/m312-tests/`.

An agent's commit that waits for its transcript and is then amended or rebased by a person now passes the session on once the transcript has grown. A rewrite that waits starts no Git command and takes no lock.

### The points

| Point | What changed | Test |
|---|---|---|
| M3 | `Standing::Unreached` (Git has the commit, nothing reaches it) beside `Gone` (Git does not have it). An unreached commit that a queued rewrite names as old is decided; otherwise it is dropped as before. This also holds when the rewrite has no place in the round yet | `install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on` (amend, and a rebase of two); core `a_commit_is_decided_after_it_was_replaced`, `a_commit_is_decided_before_its_rewrite_has_a_place`, `a_commit_that_nothing_replaced_is_dropped` |
| M1 | `decided` in `state/tried` names the handled rewrites that stay on purpose. `core::drain::resting` says which of them have no news; the round and `Queue::has_work` both ask it | `drain::rewrites::a_rewrite_that_waits_for_its_commit_costs_nothing`, `..._for_its_minute_costs_nothing`; the free-worktree twin in `readers.rs`; a table of 23 cases and a property test in core |
| M2 | One case for each state | `rewrites::a_rewrite_waits_while_its_old_commit_cannot_be_decided` (failed, postponed, busy), and `a_rewrite_that_comes_later_waits_for_what_an_earlier_round_left` |
| M2 | The test shows a link that arrives later | `the_links_of_a_commit_that_is_decided_later_follow` |
| m1 | A rewrite that is set aside takes its whole chain with it, in both directions, and their counts go from `tried` | core `a_chain_is_set_aside_together`; through `repair`, in both orders: `drain::rewrites::a_chain_that_failed_is_put_back_whole` |
| m2 | The help of `drain` says that it waits after a rebase, for 10 seconds at most | none beyond those that read all help texts |
| m3 | The comment of `copy_links` says "no other pair of the batch" | `a_link_of_its_own_stands_beside_the_copied_one` |
| m5 | The agent whose session is known runs the rebase, so its picked commit would have a link | `an_aborted_rebase_leaves_nothing` |

Your extra cases for M1:

- **Another event.** With another commit, or a session that works elsewhere, a drain runs the same Git commands with the waiting rewrite in the queue as without it.
- **A kill.** `drain::killed::a_drain_that_passes_links_on_and_ends_anywhere_is_completed_by_the_next_one` ends the drain at every write, also between `tried` and the deletion of the events. The next drain copies the link each time.
- **`status`.** `waitingForTranscript` counts only `commit` events (`a_rewrite_that_waits_is_no_commit_that_waits`). It is a lower bound when more events are there than `status` opens.
- **The bytes.** A `tried` file without rewrites is what it was: core `the_file_names_a_rewrite_like_a_commit` states the bytes, and the vectors in `local.json` pass unchanged.

New files that Git does not track yet: `crates/core/src/drain/chains.rs` and `crates/core/tests/drain/chains.rs`.

### Evidence

- `scripts/gate fast`: `RESULT: PASS` on the final code, at a load of 31 to 47 from other work. The run before it failed in two tests that this round does not touch, `import::several_first_imports_make_one_store` ("another gitregister command is running", the lock test noted before) and `hook::git::a_push_of_many_refs_succeeds` (its bound of 600 seconds passed; that run of the cli tests took 51 minutes). Both passed when run alone, and no bound was changed.
- `cargo test -p e2e`: 220 passed, 0 failed, on the final code.
- **The three states of M2, by hand.** I took the `commits` half out of the rule (now `held_by` in `core/round/rewrites.rs`) for one state at a time. For Failed, Postponed and Kept, `a_rewrite_waits_while_its_old_commit_cannot_be_decided` failed each time. The part that an earlier round leaves open had no test either; it has one now, and that fails without the rule.
- **The abort test, by hand.** When unreached commits are always decided, `an_aborted_rebase_leaves_nothing` fails, so its commit would have got a link.
- **Mutation check.** Core, `cargo mutants` on the changed lines: 82 mutants, 57 caught, 20 unviable, 5 missed. With the tests added for these, a second run over the same functions had 21 mutants, 18 caught, 3 unviable, none missed. Cli, 19 breaks by hand: 15 caught at once, 4 by tests added since.
- **A property test** (`what_rests_would_have_changed_nothing`, 1,500 queues): a drain that looks at every rewrite again finds the same links as one that lets them rest. It found one mistake of mine: a rewrite into the same new commit is news too, because of the rule for squashes.
- **Tests first** in core: five of the new tests failed before the code was there. The cli tests came after the code; that they fail without it is shown by the breaks.
- One helper of the cli tests was split in two (`install/drained.rs`: `write_transcript` and `tells`). M3-12 needs the same split.

### Known gaps

The third gap of round 1 (a commit that is amended before its event was decided is dropped) is closed by M3.

- m4: a squash whose amend events and rebase event fall on two sides of the bound of 10,000 pairs can get one link with a temporary origin (accepted, D56 point 6).
- `commit --amend` runs `post-commit` before `post-rewrite`. A drain that looks exactly between the two finds the old commit unreached and not named yet, and drops its event if nobody had decided it. A commit that already waits is not looked at then, so it is safe, and in a rebase the worktree is busy until the event is there. I read this in the code and did not provoke it.
- A new commit that was unreached when its rewrite was handled, and that somebody puts on a branch within the minute, gets its links when the minute is over and not at once.
- A queue with more than 10,000 pairs, or 10,000 commits, that all wait still counts as work, because something of another worktree can be behind them.

### Needs a decision

**A squash by an agent now gets an extra origin.** Point 1 also reaches the temporary commits of a squash. When the agent itself runs the rebase they carry its marker, are named as old by an `amend`, and so get a link of their own. The rule for squashes leaves out only commits without one. I ran the squash test once with the agent's environment. The new commit had its own `agent` link, the three expected `rewritten` links, and a fourth, "copied from e11d70bd4351, which was amended", from a commit that nobody ever saw. The same squash by a person is right.

I kept the words of the specification. Recommended: do not decide an unreached commit when the rewrite that names it is an `amend` into a commit that a `rebase` pair of the queue also leads to.
