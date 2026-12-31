# Integration review, 30 December 2026

**Decision at review time: blocked.** This was the second and final
independent pass. A fresh GPT-6.3 Astra reviewer with high reasoning
and no implementation role inspected `c90b674..5b75be1`. That tree
(`09975dac7f21bbbcf8589b89a6458edc91f36792`) was also the head of
[draft #1](https://github.com/thehumanworks/gitregister/pull/1)
at `7d957d7`. The reviewer read code, tests and results, ran no
checks and changed no files. The review sampled the 562-file diff.

GATE-BLOCKED: Four findings at this revision. The complete milestone
gates still lack a passing result. The two-pass limit is exhausted.
Any later corrections are the implementation team's responsibility.
They have no separate review verdict.

## Findings

| Priority | Contract | Failure the reviewer identified | Required check |
|---|---|---|---|
| High | REQ-SYNC-008, §5.5 | An already published commit can have records awaiting sync. A dry run or rejected push of another commit can publish them when the worker sees Git exit. | First push the linked commit with `--no-verify`. Refuse the next code update or dry-run it. No register ref may move. Then allow the push and verify publication. |
| High | REQ-PRIV-004, §5.3 | When the original and the stored transcript are unavailable, cached facts can omit an unfinished write to an excluded path. A marker can still give the session a new link. | Keep the ledger and facts. Lose or damage the local ref. Check the drain and the preview and execution of a scan, including a read error. |
| Major | REQ-LINK-008, REQ-PRIV-004, §5.2 | A pause can let a markerless commit retire before a queued stop in a different worktree reveals the edit. | Pause before the first round. Check that the round reads no transcript, then resume and recover the link. |
| Major | REQ-LINEAGE-001, D109 | A failed move of an amend can leave it live while the rebase proving its source moves to `failed/` in a different worktree. | Block the amend's move. Preserve the rebase with the same source and let a different source retire. |

## Earlier corrections and evidence

The reviewer found the specific [first-pass](integration-2026-12-29.md)
overflow and pause regressions addressed. The revised
[scrub test](../reports/verification-integration.md#the-last-reply-of-a-scrub)
distinguishes a completed scrub from a later clean fetch and retains
the loss and old-byte checks. The review identified no material weakening
in the sampled recovery, clock, stall, packing, hook or mutation tests.

The reviewer checked the two drain results (2 and 319 passes) and the
two demonstration logs for `949a734`. The demonstrations were earlier
runs. The 48 scrub interruptions had been checked in isolation. The
combined runs and scan results were still incomplete at review time.
[Verification](../reports/verification-integration.md) distinguishes
the command results from the missing release evidence.

## Pause and work in another worktree

In a reduced test of the reviewed code the paused round retained the
stop in one worktree and settled the markerless commit in the other.
The two new cases in [overlooked.rs](../../../crates/core/tests/drain/overlooked.rs)
also failed with the previous library. They cover a queued stop and a
marker search that has to wait for resume. A start without a capture
and a session beyond the 30-day window did not hold the commit.

The correction uses the existing kept-event outcome while the facts
are unavailable. A pause supplies no link evidence. A later round
in the same turn remembers the missing look. After resume, only
the direct evidence in the transcript can supply the link.

A related test for a repeated Antigravity start failed before the
change. It concerned a known session that had expanded outside the
repository, requiring a mixed snapshot. A pause between folding and
reading let the start retire with the old scope. The
[scope regression](../../../crates/core/tests/drain/round.rs) checks
that the start waits and the snapshot becomes mixed after resume.
A first start alone still requests no capture.

All four cases passed in isolation with the corrected core at
`170f466`. These tests used the earlier failing fixtures, including
the control for events that must not hold a commit.

The combined Cargo run at `d7aa756` passed the four cases and the
two drain properties below in 196.88 s. The turn property includes
the earlier seed 1114. The command used the normal optimised test
profile, with debug information off.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 CARGO_PROFILE_TEST_DEBUG=0 \
  CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 \
  cargo test --locked --offline -p register-core --test drain -- --exact \
  overlooked::a_commit_waits_for_work_in_another_worktree_while_paused \
  overlooked::a_pause_in_another_worktree_only_holds_possible_candidates \
  overlooked::a_paused_search_in_another_worktree_can_supply_direct_evidence \
  properties::a_drain_in_turns_leaves_what_one_drain_leaves \
  properties::a_kept_commit_sees_work_that_had_no_room_until_the_next_round \
  round::a_start_keeps_its_scope_change_through_a_pause
```

With the same build and environment, the remaining 319 cases passed
in 4,760.99 s. The two runs covered all 325 distinct tests in the
drain target, with no ignored cases. To repeat the entire set in one
invocation, omit `-- --exact` and all six names. That revision predates
the pushed-event extension in D110. Its test data have since gained
the optional list of proposed updates.

With D110 at `cfd2aaf`, Cargo passed another 12 tests in 4,904.74 s.
The selection covered the five queue tests, six cases in
`overlooked` including the two 3,000-input properties, and the
repeated-start case. This time the profile was unoptimised.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  cargo test --locked --offline -p register-core --test drain -- \
  queue:: overlooked:: round::a_start_keeps_its_scope_change_through_a_pause
```

### A paused drain with an unwritable state file

A wider CLI run at `bd99338` failed
[`unwritten_paused`](../../../crates/cli/tests/cli/drain/scenarios.rs).
It failed again alone under Cargo in 5.43 s. The drain kept the
Stop at second 95 and the other worktree's commit at second 60.
The test assumed that commit could retire. It was within the 30-day
window and only the unread transcript could rule out a direct edit.

At `85235f4` the independent trigger is one second outside the window.
A second markerless commit inside it touches a path in the transcript.
It must stay in the queue without a try or a link. Recovery must give
it exactly `assisted` with `files:1`. If capture stays paused, the drain
must neither read nor store the transcript. Both original paths still
check the failed state write and the arrival of the first worktree's
commit between rounds.

A focused Rust harness against the same `bd99338` libraries reproduced
the previous failure and passed the revised case in 3.62 s. Only the
test changed. At `85235f4` the unoptimised Cargo target passed all
13 drain tests with `paused` or `unwritten` in their names in 41.51 s.
The target still registered the same 1,758 CLI tests. Run as an
unprivileged user so that removing write access takes effect.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --locked --offline -p gitregister --test cli -- \
  drain::refused::while_capture_is_paused drain::scenarios::a_paused \
  drain::scenarios::unwritten drain::waiting::a_commit_waits_while_capture_is_paused \
  drain::waiting::a_paused
```

## Unavailable stored evidence

On the Linux binary at `949a734`, a synthetic Claude session attempted
a write to an excluded path. The cached edit list omitted that call.
After its source file disappeared, deleting its stored ref or pointing
that ref at a damaged tree let a later named marker create a link.
A separate Codex case kept the ledger and a queued marker, removed
the ref and changed the exclusion. Both `scan --dry-run --json` and
`scan --json` reported two commits examined and one new link.
The link appeared in `show --json`.

With an active exclusion rule and an inconclusive check, the drain
now withholds even a marker link. The error remains a failed read
for the retry counter and log. Treating it as a proven exclusion
would have retired a pending capture. The [drain cases](../../../crates/cli/tests/cli/drain/excluded_since.rs)
and [scan cases](../../../crates/cli/tests/cli/scan/excluded.rs)
cover the missing evidence and controls where a link remains valid.

The four command-line replays passed at `d7aa756` on Git 2.34.8
and 2.56.1. A missing ref and a damaged tree produced no link.
For the two excluded scan cases, both preview and scan still
examined two commits and added zero links. A pending stop and
its commit stayed queued. Restoring the source with a new line
allowed the next drain to capture it and link the commit. A marker
with no exclusion rule still worked even with a missing ref.
An unrelated exclusion also allowed the link when the stored
transcript was available to check.

```sh
cargo build --locked --offline -p gitregister --bin gitregister
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --locked --offline -p gitregister --test cli -- \
  scan::excluded:: drain::excluded_since::
```

The first command built the executable used for the synthetic
replays. The second selects the corresponding in-tree regressions.

At `bd99338` all seven scan and seven drain exclusion tests passed
together under Cargo. The same invocation included two push-hook
checks. The 16 cases took 721.14 s with one test thread and
optimisation off. These include the withheld marker, damaged
evidence, unresolved stop and first-pass workspace overflow cases.

## A push with an older record waiting

The two new real Git cases both failed on the dev binary from
`949a734` with Git 2.56.1. After the linked commit was pushed with
`--no-verify`, the remote contained only `refs/heads/main`. A dry run
then added a ledger ref and a session ref. Both an unchanged branch
and a different local tip reproduced the problem in 57.49 s together.

[D110](../reports/MODEL-push-witness.md) checks the proposed
destination against the later advertisement before any automatic
sync can send data. The [packet](../tasks/M4-5c-push-outcome.md)
includes a further round started by a previous sync.

A second pre-fix trial skipped the dry run and refused the next
branch update directly. On Git 2.56.1 and 2.34.8 the server received
one attempt and returned a rejection. The branch stayed where it
was, yet two register refs appeared, including the earlier session.
Allowing the next update succeeded. The [implementation record](../reports/M4-5c-push-outcome.md)
lists the changes through `cfd2aaf` and test additions at `8ae5e4f`.

## A rebase in another worktree

On the reviewed queue, an amend could fail to move to `events/failed/`
while its rebase evidence in a different worktree disappeared from
the live queue. The reduced regression failed on the previous code.
The [queue](../../../crates/cli/src/drain/queue.rs) at `3bcaf0a` now
retains both same-worktree evidence and any rebase naming the same
old object, even an unchanged pair. Unrelated work can finish.
Unknown dependencies, or more than one batch of distinct failed
sources, keep every remaining rebase for retry.

A focused Rust harness built the changed queue against existing
dependencies. Both targeted cases passed. All 17 queue tests then
passed in 556.12 s, including previous rounds, stale classifications,
overflow, a disjoint rebase and a successful retry. Skipping identity
pairs in a separate copy made the test fail at the assertion that
the evidence file must still exist.

The ordinary Cargo library target at `bd99338` passed all 17 queue
tests in 210.11 s. This included
`a_failed_amend_move_keeps_its_rebase_in_the_queue`. The same checkout
passed the 14 exclusion cases and all 25 automatic sync cases.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --locked --offline -p gitregister --lib -- drain::queue::
```
