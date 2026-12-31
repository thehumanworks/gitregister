PACKET: M3-25-real-source
STATUS: partial
REQS: REQ-LINEAGE-001, REQ-CAPTURE-008, REQ-CAPTURE-009

## What changed

M7-5 item 59 exposed a loss of evidence in §5.4. A rebase can name a
commit as its own replacement. No link has to be copied for this pair.
The pair still says that the commit existed before the rebase. A later
amend can need that fact when the object and reflog are both gone.

On seed 45264, size 25, the first round settled file 1 while file 15 was
still pending. File 1 said Git left B1 unchanged. File 15 amended B1 to
A0. Other pairs led from A2 to B1 and back from A0 to A2. With one lock
the drain retained B1 in memory. With a fresh look it gave A0 three
rebase records from A2 in place of the amend record from B1. The same
sessions were linked either way. Checking only those links missed the
permanent difference in origins.

The round now checks which amends still need their inputs after the store
write and late holds. The original file keeps the evidence through death
of the drain and a change of lock owner. Evidence can wait with the
amend, or leave with it when the last round decides what has been passed
along a chain. A held file leaves room for new pairs. The extra edges in
the queue are used for keeping, waking and setting aside work. Copying
links still ignores identity pairs. No on-disk format changes.

The third failure can put the chain in `events/failed/`. D105 now orders
moves and deletions together. A failed amend move leaves its worktree's
rebases in place. If a known prerequisite fails and its worktree is
unavailable then every rebase in that retirement waits. An unrelated
damaged file cannot cause that hold. A complete return of the chain
restores the evidence. The live-queue model makes no atomicity claim
for a chain split between directories, an interrupted repair that
restores only some files, concurrent new arrivals, corruption or power
loss.

## Evidence

- gate: integrated checks pending.
- tests added: see the named tests below. The original 3,000-case
  scheduling property and all its assertions remain unchanged.
- mutation check: on the code at `968ac68`, the new origin comparison,
  cycle restart, busy-worktree and third-failure tests all failed. The
  independent check of actual write charges passed.
- verification (V packets): the companion `RealSource` model was checked
  before implementation. TLC generated 631 states, 378 distinct, depth
  33. TypeOK, AmendHasWitness, OnlyAmendOrigin and EveryAmendDecided
  held. See the model header for six failing controls and its boundary.

### Five extended schedules

The tests replay the generator's seed indirection with one place per
round. They compare exact direct records, all origins and evidence,
commit/session pairs, snapshots, files set aside and live queue contents
both before and after the store and state writes recover.
`a_rewrite_pays_for_its_own_failed_write_once` observes each failed plan
and checks the retry count of every rewrite against its actual attempted
pairs. The following are the baseline observations with D105.

| Seed | Size | Observation |
| --- | ---: | --- |
| 4948 | 29 | Both schedules agreed. No failed rewrite write. |
| 45264 | 25 | No failed rewrite write. The origin differed as described above. |
| 62185 | 26 | One lock attempted event 24 in round four. Turns did not. Counts were 1 and 0. |
| 109063 | 24 | One lock attempted event 21 in round three. Turns did not. Counts were 1 and 0. |
| 177033 | 34 | Only the seventh turn attempted events 16 and 31. Their prior counts were 1 and 0. Only that schedule incremented them to 2 and 1. |

In the last three cases a concurrent failure to save session state
changes which links reach a failed store write. Charging an unattempted
write or ignoring an attempted failure would violate §5.1. Those extended
schedules are checked individually. Running the old schedule-equality
assertion over those additional cases still encounters unequal counts.
No change was made to how a failure is counted.

### Focused checks

Under the pinned shell the failing controls used the core library of
`968ac68`. The focused rerun used `rustc --edition 2024 -C panic=abort
-C codegen-units=1` to rebuild the actual drain, link and event modules
against the same other modules. A scratch entry point invoked each named
test separately. It qualified the captured-state enum at the five matches
that still use the original capture module. The queue check used the same
CLI source with the real News type and the existing FakeHost. These checks
do not replace the workspace gate.

- `a_failed_amend_move_keeps_its_rebase_in_the_queue` and
  `a_lost_worktree_protects_both_rebases_only_for_a_known_amend` both
  passed. The first blocked the destination with a directory and verified
  both source files, progress in a separate worktree, and both moved
  files after the obstruction was removed.
- The first fix passed the five initial regressions. The added
  `a_full_batch_of_rebase_inputs_leaves_room_for_the_amend` then showed
  the shell's retained summary of earlier overflow could keep evidence
  one round longer than necessary. The final round uses the actual files
  and earlier held events for that decision.
- After correcting that hold, all twelve focused core checks passed.
  They included the six regressions above, both waits for a temporary
  commit, `a_chain_is_set_aside_together`,
  `a_failure_in_a_later_round_keeps_what_led_to_it`,
  `the_rest_of_many_pairs_goes_to_the_next_round` and
  `a_rewrite_that_is_done_is_not_set_aside`.

### A mixed file can fail on its own

The single-batch model does not cover a rebase file that also has a
different pair with two previous failures. A separate probe gave one
file the pairs T → T and x → X. After two failed stores for x's link,
other events filled 10,000 pairs ahead of the amend T → N and two
other rebase events. On the third failure the file went aside by itself.
When the next turn could write, it gave N the origin a in place of T.
With a successful third write the origin was T. This is the reason to
check overflow separately from the single-batch model.

The two stronger controls failed before a change to admission. The first
batch moved a file aside in both orders. The controls now check the
following cases.

- `the_last_try_waits_for_an_amend_beyond_the_pair_limit` also has an
  admitted X → Y. The later turn needs x's link to reach both X and Y.
  The held file retains two tries, the dependent file spends none and
  the unrelated pairs leave. After a lock release either all the needed
  files go aside together on a further failure, or N gets T and b as
  origins and Y gets X.
- `the_last_try_of_a_recent_amend_waits_for_the_rebase_too` puts the
  amend first with two prior failures and keeps the lock. The rebase
  arriving in the next batch wakes that amend even during its first
  minute. The test exercises both write outcomes.

Before asking Git, a round with known overflow rests the admitted part
of a connected chain if an amend and a rebase of its input straddle the
cut. Both orders use the same rule. A settled link cannot disappear
between attempts through the loss of a temporary commit, since the
round also records that the deferred pairs may need that commit. An old
overflow summary can defer work again while more pairs wait. The
summary cannot cause that deferral once all files fit.

Each event has at most 256 pairs. A batch admits files until it reaches
10,000 pairs. A waiter gives up its place. Both `Queue::keep` in the
shell and `batch` in core honor this exemption, including `placed`
after a turn gives up the lock. The cheap look takes the lock whenever
there is overflow. After a crash the exemption is lost and a hold can
repeat. As with the drain model, progress assumes a quiet queue, a
surviving attempt and eventual ordinary eligibility.

Before implementation, the expanded `SourceBatches` model checked both
orders, a connected neighbor, an unrelated file, stale knowledge, a
crash and two previous tries. TLC generated 6,680 states, 4,286 distinct,
depth 25. TypeOK, OnlyJointAttempts, KeepTheCount, OnlyRealOrigin and
EveryBatchDrains held. Its one- and two-slot cuts stand for groups of
events with padding to reach the ordinary limit.

The final pinned run passed both mixed regressions and all twelve
previously listed core checks. The two focused CLI checks passed on the
unchanged queue retirement code. Formatting and `git diff --check`
passed. To repeat in the integrated workspace, the affected suites are
`cargo test --locked --offline -p register-core --test drain` and
`cargo test --locked --offline -p gitregister --lib drain::queue`.

## D109 mutation replay

At `3089180`, 47 focused drain tests passed before mutation.
`cargo-mutants` selected 13 changes to `Replacements::across_cut`
and `Round::keep_sources`. The tests caught eight. One replacement
could not compile because `EventName` has no `Default`. Four survived.
No mutation timed out.

`a3f2700` added two [rewrite cases](../../../crates/core/tests/drain/rewrites.rs).
The code of the two methods was unchanged. At `6c7da97`, all 49 tests
passed before mutation. All four previous survivors were caught. The
filter also selected a control at 322:49 which was caught again. No
exception was added and no timeout occurred.

| Location in `round/rewrites.rs` | Change | New case that failed |
|---|---|---|
| 305:30 | Remove `!` | `a_late_rebase_waits_for_an_amend_that_already_failed` |
| 311:25 | Always take the guard | `a_late_rebase_waits_for_an_amend_that_already_failed` |
| 311:25 | Never take the guard | `the_rebase_leaves_with_an_amend_that_passed_its_links_on` |
| 322:17 | Require both conditions | `a_late_rebase_waits_for_an_amend_that_already_failed` |

Run the replay in a disposable checkout in the pinned shell.
`--in-place` edits one source at a time and restores it. The first
run used `--re 'across_cut|keep_sources'`. The narrower expression
below selects the five replay cases.

```sh
export CARGO_INCREMENTAL=1 CARGO_PROFILE_TEST_OPT_LEVEL=0
export CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1
scripts/qa/mutants.sh --in-place \
  --file crates/core/src/drain/round/rewrites.rs \
  --file crates/core/src/drain/chains.rs \
  --re 'rewrites.rs:(305|311|322):' --cargo-arg=--test=drain -- -- \
  rewrites:: properties::a_rebase_pair_that_names_itself \
  properties::recovery_preserves_the_decisions \
  properties::a_rewrite_pays_for_its_own_failed_write_once
```

GATE-BLOCKED: these trials cover two methods. The [full mutation
and protocol checks](verification-integration.md) remain open.
