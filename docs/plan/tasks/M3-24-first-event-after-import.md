# M3-24: the first event of a session that was captured without one is news
Milestone: M3    Agent: implementer    Depends on: M3-21

## Goal
After an `import` or a `scan`, the first event of a captured session, or the marker that finds it, is news once in a drain. A commit that the session made and that waits for another session gets its link with the next drain, not with that session's next news or a day later.

## Requirements
- REQ-CAPTURE-009: what the hooks queue is decided, also after a failure.
- REQ-NFR-004: the hooks stay fast.

## Design
Fixed: the report `docs/plan/reports/MODEL-drain.md`, "For packet M3-24", with its table "Where in the program" and the cheaper form of the rule (a first event counts only when this clone had captured that session). The sentence for ARCHITECTURE 5.2 is there too and counts as fixed, although `docs/spec` does not have it yet.

## Model
`Drain.tla` does not show the fault, because the link is late and not lost. This packet adds rule `first-is-news` and promise `NoLinkIsLate` with the report's patch and scenarios, through the `modeler`, before the code.

## Files
May create or change: `crates/cli/src/drain/news.rs`, `crates/core/src/drain/round/{news,mod}.rs`, `crates/core/tests/drain/{news,world}.rs`, `crates/cli/tests/cli/drain/scenarios.rs`.
Must not change: what a commit that waits costs between two decisions.

## Acceptance
1. `the_first_event_of_an_imported_session_is_news_once` with its four rows is red before and green after.
2. `first_event_after_an_import` in the CLI scenarios, by hand with real Git.
3. Counted tests keep their numbers; `scripts/gate fast` passes.

## Out of scope
What a purge leaves in `state/tried` (piece E).
