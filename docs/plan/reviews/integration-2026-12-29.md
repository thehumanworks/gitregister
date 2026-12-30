# Review of the integration branch

## First pass

An independent GPT-6.3 Astra reviewer at high reasoning effort read
`c90b674..f1f6db9` and the [completion checklist](../COMPLETION.md).
The reviewer had no implementation role. The pass sampled capture,
scan, D108 observations, D109 rewrite retirement, sync, scrub, the CI
templates, packaging and the two-clone demonstration. The reviewer
inspected the test evidence without running a gate or a live trial.

### 1. Incomplete workspace evidence could create a link (high)

A scan can use earlier facts even when it cannot find a source file.
Antigravity can report enough directories over multiple calls to exceed
the 64 saved in a session. In that case an omitted directory could have
made a relative edit match `register.exclude`. A link from the surviving
facts could itself be shared.

`3c6abcc` checks for missing workspaces during the scan's existing read
of session state, including closed sessions. The exclusion applies to
stored and planned evidence, dry runs and markers. The marker still
occupies its place in the decision so another session cannot inherit it.
The [regression cases](../../../crates/cli/tests/cli/scan/excluded.rs)
cover 65 directories, a deleted source and an earlier link that must stay.

### 2. A paused drain could read transcript headers (medium)

The guard on a valid watch did not cover every path to discovery. A
silent marker with no valid watch, a first event after import, an
ancestry lookup or a search for a related session could open the file.
The review found no evidence of writing or transmitting these bytes.

`d060bfb` defers those reads and keeps dependent work for resume. A
locked round preserves existing watches for idle decisions. The
[waiting tests](../../../crates/cli/tests/cli/drain/waiting.rs) and
[scenarios](../../../crates/cli/tests/cli/drain/scenarios.rs) count
opened files, including reads of just the header, and check attribution
after resume. A decision that needs fresh evidence now waits even if
the file later proves unchanged.

### 3. The capture text described separate directory events (low)

`d664fd3` corrected [Architecture §5.3](../../spec/ARCHITECTURE.md).
It now describes D107's grouped event, eight-entry lookup budget,
64-directory state limit and the rule for incomplete evidence.

### Reproducing the first two findings

The eight focused tests in `cli` match `workspace_overflow`,
`a_paused_` and `a_watch_cannot_open_a_session_or_override_a_pause`.
The unchanged bodies were also called individually against the
pre-fix libraries from `3089180`, with Rust's abort-on-panic dev
profile. Both overflow cases and five paused cases failed. The older
control with a valid watch passed. Running those same bodies against the
libraries built at `216aeef` gave eight passes and no failures. The
subsequent reader cleanup did not change the scan, drain or those tests.
To run the same cases in the ordinary Cargo test harness, use

```sh
cargo test --offline --locked -p gitregister --test cli -- \
  workspace_overflow a_paused_ a_watch_cannot_open_a_session_or_override_a_pause
```

## Other issues found in integration tests

An older deletion packet assumed that a standalone successful deletion
clears a push failure. [D103's model report](../reports/MODEL-auto-sync.md),
“A purge that signs”, rules 4 and 5, explains why that can lose a push.
The existing [CLI test](../../../crates/cli/tests/cli/purge/remotes.rs)
requires the opposite outcome. The original two-clone assertions failed
at `deletion.rs` lines 242 and 394 on Git 2.56.1. `d96f505` keeps the
success checks and requires the exact refusal to survive until an
explicit sync. A completed deletion must have no pending work of its
own. Where another push intervenes it must still be visible.

The original deletion dry run failed earlier during setup. The fixture
could not reach its own SSH stand-in because the test environment
permitted only file transport. `216aeef` allows each fixture to use
its explicitly installed local helper while keeping the ordinary
file-only rule. The [harness tests](../../../tests/e2e/tests/harness.rs)
check separate environments, missing and non-executable helpers, and
the refusal of ordinary network transports.

After the fixture reached its local remote, the test compared the
entire `here` object between a preview and an actual purge. The
[JSON contract](../../spec/FORMATS.md) reserves `here.isRemoved`
for the real operation. `abde0fa` checks its absence from the preview,
its true value after removal and equality of all remaining fields.

### Reader cleanup after a scrub

The two-clone scenario `a_value_that_was_found_later_is_removed_everywhere`
failed repeatedly after a scrub. The reader had only an on-demand copy.
Its next sync removed that old copy, counted zero removals and could no
longer confirm that the remote replacement was clean. The reader was
asked to finish a scrub even though it had never shared with that remote.

`f7673f2` counts the distinct snapshots removed across local and kept
remote refs. For a scrub, REQ-SYNC-007 allows a sync to look at the
replacement under the existing lock and purge guard. It keeps no new
ref. The [reader test](../../../crates/cli/tests/cli/scrub/remotes.rs)
distinguishes a completed cleanup from a stale remote and checks the
later retry. Ordinary ledger fetch still requests no transcript.

At `6c7da97` the unchanged two-clone test passed with Git 2.56.1 and
2.34.8. The focused CLI run used the dev libraries as in the first
two findings. All seven `scrub::remotes` tests passed, including the
reader case, along with the three `sync::ledger` tests and two
`drain::unlocked` cases. Run those cases with Cargo using

```sh
cargo build --workspace --locked --offline
cargo test --locked --offline -p e2e --test deletion -- \
  --exact a_value_that_was_found_later_is_removed_everywhere
cargo test --locked --offline -p gitregister --test cli -- \
  scrub::remotes sync::ledger a_drain_that_was_taken_over_replaces_nothing \
  drains_without_locks_in_any_order_lose_no_event
```

### Combined Cargo run

At `6c7da97` Cargo built the full CLI test executable. The eight cases
for the first two findings and all twelve cases for cleanup, sync and
unlocked drains passed together in 1,513.85 s. The selection left
1,728 other tests out. To repeat it in the pinned shell, run

```sh
CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_DEV_OPT_LEVEL=0 \
  CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=1 \
  RUST_TEST_THREADS=1 GITREGISTER_TESTS=whole \
  cargo test --locked --offline --no-fail-fast -p gitregister --test cli -- \
    workspace_overflow a_paused_ a_watch_cannot_open_a_session_or_override_a_pause \
    scrub::remotes sync::ledger a_drain_that_was_taken_over_replaces_nothing \
    drains_without_locks_in_any_order_lose_no_event
```
