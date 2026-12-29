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
