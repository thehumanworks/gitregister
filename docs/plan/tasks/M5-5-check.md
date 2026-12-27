# M5-5-check: `check` with three policies and three exit statuses
Milestone: M5    Agent: implementer    Depends on: M5-2-log-named, M4-3-signing (policy `signed`), M4-5a-on-demand (`--fetch`)

## Goal
`git register check --policy <name>… <range>` answers for a pipeline whether the policies hold: 0 yes, 1 no, 2 could not be checked.

## Requirements
- REQ-FORGE-003: the policies `linked`, `transcripts`, `signed`; the three statuses; the output says what each policy does not establish.
- REQ-QUERY-006. Principle 8 of ARCHITECTURE §1: fail closed in checks.

## Design
ARCHITECTURE §5.7 `check` (the table is the contract), §5.8 (the content and signatures checks that two policies reuse), FORMATS §7 (agent marks, `register.check.agent`), FORMATS §8 `check`, DECISIONS D52 points 8 to 13 and D54 points 1 to 5 (where they differ, D54 counts). Verdicts come from `crates/core/src/check.rs` (M5-1); this packet collects their inputs and prints.

Fixed:
1. Arguments: `--policy <name>` at least once (a name twice counts once; an unknown name is status 2 with the three names), one `<range>` (the forms of `show`; no limit on its length, read with the walk of `log`, M5-2), `--fetch` (only meaningful with `transcripts`; accepted with the others and without effect), `--json`.
2. Author and committer addresses and the message come from plumbing, one batch per piece.
3. `transcripts` reuses the content check of `verify` for exactly the snapshots it needs, and `transcript --fetch`'s way of getting a session that is not here; `signed` reuses the signatures check of `verify` over the whole history of each remote's ledger copy. No second implementation of either: where the existing code cannot be called for a subset, change its interface in the smallest way and say so.
4. Text: one line per policy with its result and count; then each failure and each thing not checked, one line each, with the commit's digits or the session's and the reason in words, and for `no link to the named session` the `resolve --write` command; then the sentences of what the policy does not establish. Results on standard output; with status 1 or 2 one closing line on standard error that says which.
5. The order of policies in the output is `linked`, `transcripts`, `signed`, whatever the order of the arguments.
6. The verdict is complete before the first byte is written, and a closed pipe does not change the status (§7.5). The same holds for `verify`, `doctor` and `redact --check`, which today end with 0 when their output is closed (`crates/cli/src/output.rs`): change the one place so that a listing command still ends with 0 and a command with a verdict keeps it, and add the test for each of the four.
7. `--fetch` keeps apart what M4-5a's fetch reports: found, every remote asked and none has it, a remote not reached or refused.

D58 (after this packet was written): `transcripts` is not checked over a queue that was not read to its end, whatever the transcripts are (`queue not read`); `signed` gets each remote's ledger history with a statement that it was listed whole, and a history that was not is not checked (`history not read`), never judged from the part.

## Files
May create or change: `crates/cli/src/check.rs`, `crates/cli/src/check/**`, `crates/cli/src/verify.rs` and `crates/cli/src/verify/**` (only to share), `crates/cli/src/transcript.rs` and `transcript/**` (only to share), `crates/cli/src/code.rs`, `crates/cli/src/config.rs` (the new key), `crates/cli/src/output.rs` and the tests of the three other commands (point 6 only), `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/check.rs`, `docs/plan/reports/M5-5-check.md`.

## Acceptance
1. e2e for each cell of the table in ARCHITECTURE §5.7: holds, each reason of a violation, each reason of "not checked", with the exit status and the whole `--json` document.
2. e2e: the precedence: one violated and one not checked policy give 1; not checked and holds give 2. With the queue unreadable: a marked commit without a link is not checked (2), and a purged transcript in the same range still gives 1. A newer-format record on a marked commit that has its link gives 2, not 0.
2a. e2e: each of `check`, `verify`, `doctor`, `redact --check` with a failing verdict and standard output closed before it writes ends with its verdict's status, and `sessions | head -1` still ends with 0. Also (audit of M5-2): `log <a name that is no revision> --json` and `show <the same> --json` with standard output closed end with 2 as their text forms do, not 0; a command that failed keeps its status whatever became of its output.
3. e2e: `register.check.agent` adds an address; an author address of the built-in list marks a commit; a co-author line with different case marks it.
4. e2e: a shallow clone gives 2 for `linked` and for `transcripts`, and 0 for `signed` alone over a signed history; no store gives 2 and a store without a local ledger gives 2, both with the `{error}` document alone; an empty range gives 0 with `checked` 0 for `linked` and `transcripts`; a queue that cannot be drained gives 2.
5. e2e, three cases apart: a commit that names a session and has no link is violated, and holds after `resolve --write`; a commit marked by an agent's address whose only relation is a candidate is violated, still violated after `resolve --write`, and holds after `resolve --write --accept-candidates`; a commit without a mark that has a candidate asks for nothing and holds.
6. e2e with two clones and a bare remote: a fresh clone that ran `fetch` checks `linked` with 0; `transcripts` gives 2 without `--fetch` and 0 with it at level `all`, 1 at level `ledger` (`no remote has it`), and 2 with `--fetch` when the remote cannot be reached (`remote not reached`). A diverged session with one snapshot here and one missing is judged for each.
7. e2e: `signed` with a test key made for the test in a scratch `HOME` (never a key of the machine's user or agent): signed history holds; one unsigned published commit is a violation that names the commit and the remote; an unsigned first publication (the commit without a parent) is a violation too; a signature program that cannot be started is `cannot verify` and status 2.
8. The footprint test covers `check` without `--fetch`. `scripts/gate fast` and the e2e package pass.

## The black-box tests are written (M5-6, 2026-12-27)
`tests/e2e/tests/reading_check.rs` (19 tests, written from the specification without the code; patch `.work/_architect/m56-r2-check.patch` until this packet lands them; their helpers are on dev in `tests/e2e/src/reading.rs`). They pass against a stand-in that their author wrote, so one program can satisfy all of them. Where the specification left two readings, these are decided, and the tests hold them:
- A `manual` link satisfies `linked` (REQ-FORGE-003 now says "of any kind").
- Links over the size limit of §7.2: `check` gives a verdict document with the reason `links not read`, not `{error}` alone.
- The text names the result, each reason and each fixed sentence word for word, whatever the line breaks.
- An empty range holds, also over an unread queue, and the text says that it looked at nothing (the tests accept "nothing", "no commit", "0 commits" or "empty").
- A commit that is marked by a name and by an address and has no link is one item, with `mark` `named`.
- A cut range has the word "shallow" in its text.
Not covered by them, for this packet's own tests: a bare and a partial clone; `--fetch` with one remote away and another that has the transcript; `signed` with SHA-256; a single revision in place of a range.

## Out of scope
`forge comment`, the CI definitions (REQ-FORGE-004), other policies.
