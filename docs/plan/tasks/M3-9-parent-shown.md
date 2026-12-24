# M3-9-parent-shown: a sub-agent's session and the one that started it are shown together

Milestone: M3    Agent: implementer    Depends on: M2-5e, M3-0

## Goal

The ledger knows which session started which (FORMATS 3.3, `parent`), and no output says it (finding 3 of `docs/plan/reports/M3-8a-e2e-attribution.md`). After this packet `show`, `sessions` and the text of `transcript` say for a sub-session who started it, and for a session how many it started.

## Requirements

- REQ-CAPTURE-010: every output that shows one of the two shows that they belong together.
- REQ-QUERY-006: the JSON documents are those of FORMATS 8 (keys `parent?` and `started?` of a Session, added 2026-12-24).

## Design

Fixed: FORMATS 8, the two rows of Session. The values come from the entries that the query already reads (no second read of the ledger, no new Git process; `started` is a count over them in one pass). Where entries of a session disagree about the parent, the one of the current snapshot's entry is shown, and sharing keeps its own, stricter rule (ARCHITECTURE 5.5). The AgentSession view (`transcript --json`, FORMATS 5.2) does not change: it is GitLab's shape.

Yours to choose: where the words stand on a line, within the widths the text forms already keep.

## Files

May create or change: `crates/core/src/query/**`, `crates/render/src/**` for the text and JSON of `show` and `sessions` and the head of `transcript`, `crates/cli/src/show/**`, `sessions.rs`, `transcript/**`, `crates/cli/tests/json/**` (examples gain the keys), tests of these crates, `tests/e2e/tests/attribution.rs` (one test for scenario 12's output, added to the tester's file without changing a test that is there).
Must not change: `docs/**`, formats of records, the drain.

## Acceptance

1. A session with two sub-sessions, one of which started a third: `sessions` and `show <commit>` in text and JSON show `parent` and `started` as FORMATS 8 says; a session without a parent has no `parent` key; `started` is absent exactly when `linksNotRead` is true.
2. The count costs one pass (a test with a counter, as the query tests have for withdrawals).
3. Entries that disagree about the parent: the current snapshot's is shown.
4. `scripts/gate fast` passes; the e2e suite passes; mutation check on the changed lines.

## Out of scope

A tree view of sessions; the HTML page (M5).
