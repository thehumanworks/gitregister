# M7-5g-doctor-repair: what waited for `purge`
Milestone: M7    Agent: implementer    Depends on: M4-4a (on main), M7-5

## Goal
Items 5, 6, 8, 52, 54, 81, 118 and 135 of `docs/plan/tasks/M7-5-hardening.md` are closed. The text of each is there.

## Requirements
REQ-INST-005 (`doctor` and `repair` say what is wrong and what to do), REQ-NFR-006, REQ-PRIV-003.

## Design
Each item stands for itself; work them in this order and commit nothing. 8 first (one function for shell quoting of `doctor/checks.rs` and `repair.rs`), because 6 and 135 use the advice. 135: `doctor` over the pieces of a deleted register gives the same advice as `init` and `share` (`crates/cli/src/place.rs` has the words). 118: `repair` must not say "sessions all valid" beside refs that cannot be read. 54: try first what the fix that `doctor` names does for an installation with `--no-agents`; change it only if it is so. 81 is a test only. If an item turns out to be done already, or to need a change of a format, of a model or of the specification, say so in the report and leave it.

## Model
none for the sentences; 81 carries `// model: Purge.KnownThereIsSaid`. A change to the protocol of `purge` or `repair` is out of scope.

## Files
May change: `crates/cli/src/{doctor,repair}{.rs,/**}`, `crates/cli/src/shell.rs`, `crates/cli/src/purge/**` only for 81's test seam, `crates/cli/tests/cli/**` of doctor, repair and purge, `tests/e2e/tests/**` of the same.
Must not change: `crates/cli/src/{drain,sync,scan,import,init,pause,fetch,status,sessions,content,transcript}*`, `crates/host/**`, `crates/core/**` unless an item cannot be done otherwise (say why first).

## Acceptance
Every item has a test that fails first (81: a test that a broken rule turns red); `scripts/gate fast`; the end-to-end targets of `doctor`, `repair` and `purge`; the sentences for the specification in the report `docs/plan/reports/M7-5g-doctor-repair.md`.
