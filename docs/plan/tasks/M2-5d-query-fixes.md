# M2-5d-query-fixes: what the review of the query commands found

Milestone: M2    Agent: implementer    Depends on: M2-5b-queries (accepted, `97cbe0d`)

## Goal

The second-model review of M2-5b (`docs/plan/reviews/M2-5b-queries.md`, verdict BLOCK) found that a query can name the wrong session, leave out what the ledger holds, and answer a different question than the one asked. I reproduced findings 1 and 6 with the packaged binary. After this packet each finding below has a test that failed before and the behaviour that ARCHITECTURE 7.5 (three new paragraphs before "A closed pipe") and FORMATS 8 (changed today) now state. Read both first; they are the specification of this packet.

## Requirements

REQ-QUERY-001, REQ-QUERY-005, REQ-QUERY-006, REQ-LINK-003, REQ-LINK-007, REQ-LINK-009, REQ-NFR-007.

## Work (the numbers are the review's)

1. **Naming a session by digits** (`named.rs`, `link.rs`). Every session that the ledger knows can be named by its ID, also one known only from a link or a withdrawal. `link HEAD codex:x`, then `unlink HEAD <the id that sessions --json gave>` and `transcript <8 digits>` must find it (today: "no session is recorded"). Digits that fit a captured session and a link-only session are ambiguous. A key never costs a read of the links. Over the ledger's limits: refuse digits that fit nothing captured, with the advice to use the key. A writing command resolves in the ledger of each attempt.
2. **Records of a newer format** (`content.rs`, `sessions.rs`, `transcript.rs`). A Link or Void of a newer version has a known place in the tree and escapes `has_unknown_classes`. It must set `mayBeIncomplete` where it touches the answer: a session's commit count, a range that holds only such a link (today an empty list with `mayBeIncomplete: false`), the links of `transcript`. Test newer Links and newer Voids apart from unknown classes.
3. **A ledger over its limits** (`sessions.rs`, `transcript.rs`). The fallback stays, and says what it is: `linksNotRead` in the `sessions` document and its last text line (also that sessions known only from links are missing); in `transcript` the view has `access.redacted` with `"links"` and the text form says that the links were not read. The test `crates/cli/tests/cli/sessions.rs` that requires an empty standard error and accepts the missing session changes with the specification; say so in the report.
6. **A range whose end is no commit** (`code.rs`). Check both ends always, not only when the list is empty. `show HEAD:a..HEAD` and `sessions HEAD:a..HEAD` are refused with status 2 (today they answer for the whole history). Also a tree on the left, `A...B`, `^A B` forms if the code accepts them: say which forms a range may have.
7. **The words for `tool-commit`** (`view.rs`): what was observed, as ARCHITECTURE 7.5 now says.
8. **Git calls that fail** (`code.rs`): the exit status of the endpoint check and of the shallow check decides. Tests with a fake Git answer of a failing status and empty output, and of a success with output of the wrong shape.
9. **A session tree over its limits** (`transcript.rs`): the `damaged` answer, in text and JSON. Tests at the limit and one over.
10. **`show --all` shows answered withdrawals** (DECISIONS D28, FORMATS 8 `withdrawals`). After `link`, `unlink`, `link`: `show --all` has one line for the withdrawal with its time and that it was answered; `show` without `--all` is as today. If `core::query` does not carry the answered Voids of a pair, add that there with its tests, and say so.
11. Two small things from my hand trial: `show` of a commit whose only pairs are withdrawn says how many there are and names `--all`; "is damaged" is not said twice in one message.

Findings 4 and 5 of the review (`show` trusts a session tree that `transcript` refuses; `show` loads link blobs before the limits are applied) are not for this packet: they are packet M2-5c, where these reads move into `host`. Do not start on them.

## Files

May change: `crates/cli/src/` (the query modules: `named`, `link`, `content`, `sessions`, `transcript`, `show`, `code`, `view` and what they need), `crates/cli/tests/cli/`, `crates/cli/tests/json/` (the examples are compared whole; they change with FORMATS 8), `crates/core/src/query*` with its tests for point 10 only, `tests/e2e/tests/queries.rs` (add cases; change an existing expectation only where FORMATS 8 changed, and list each one).

Must not change: `crates/host`, `crates/kernel`, `crates/adapters`, `crates/render` beyond what a point above names (say so first if one seems needed), the command table, `machine.rs`, `main.rs`, `lib.rs` (two other packets are editing them).

## Acceptance

- For each point: the test, and that it failed before the change (the report has the table).
- By hand with the built binary in a `mktemp -d` repository, with the output in the report: the two sequences of point 1, `show HEAD:a..HEAD`, `link`/`unlink`/`link` then `show --all` in text and JSON.
- `scripts/gate fast` green, the end-to-end tests green, the mutation check on the changed functions with every survivor killed or explained.

## Out of scope

Findings 4 and 5 (M2-5c). The first prompt in the manifest (M2-8). Reading links in batches so that no ledger is too large (M2-5c decides).
