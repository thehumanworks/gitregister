# M5-5-check: `check` with three policies and three exit statuses
Milestone: M5    Agent: implementer    Depends on: M5-2-log-named, M4-3-signing (policy `signed`), M4-5a-on-demand (`--fetch`)

## Goal
`git register check --policy <name>… <range>` answers for a pipeline whether the policies hold: 0 yes, 1 no, 2 could not be checked.

## Requirements
- REQ-FORGE-003: the policies `linked`, `transcripts`, `signed`; the three statuses; the output says what each policy does not establish.
- REQ-QUERY-006. Principle 8 of ARCHITECTURE §1: fail closed in checks.

## Design
ARCHITECTURE §5.7 `check` (the table is the contract), §5.8 (the content and signatures checks that two policies reuse), FORMATS §7 (agent marks, `register.check.agent`), FORMATS §8 `check`, DECISIONS D52 points 8 to 13. Verdicts come from `crates/core/src/check.rs` (M5-1); this packet collects their inputs and prints.

Fixed:
1. Arguments: `--policy <name>` at least once (a name twice counts once; an unknown name is status 2 with the three names), one `<range>` (the forms of `show`; no limit on its length, read in pieces as `log` does), `--fetch` (only meaningful with `transcripts`; accepted with the others and without effect), `--json`.
2. Author and committer addresses and the message come from plumbing, one batch per piece.
3. `transcripts` reuses the content check of `verify` for exactly the snapshots it needs, and `transcript --fetch`'s way of getting a session that is not here; `signed` reuses the signatures check of `verify` over the whole history of each remote's ledger copy. No second implementation of either: where the existing code cannot be called for a subset, change its interface in the smallest way and say so.
4. Text: one line per policy with its result and count; then each failure and each thing not checked, one line each, with the commit's digits or the session's and the reason in words, and for `no link to the named session` the `resolve --write` command; then the sentences of what the policy does not establish. Results on standard output; with status 1 or 2 one closing line on standard error that says which.
5. The order of policies in the output is `linked`, `transcripts`, `signed`, whatever the order of the arguments.

## Files
May create or change: `crates/cli/src/check.rs`, `crates/cli/src/check/**`, `crates/cli/src/verify.rs` and `crates/cli/src/verify/**` (only to share), `crates/cli/src/transcript.rs` and `transcript/**` (only to share), `crates/cli/src/code.rs`, `crates/cli/src/config.rs` (the new key), `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/check.rs`, `docs/plan/reports/M5-5-check.md`.

## Acceptance
1. e2e for each cell of the table in ARCHITECTURE §5.7: holds, each reason of a violation, each reason of "not checked", with the exit status and the whole `--json` document.
2. e2e: the precedence: one violated and one not checked policy give 1; not checked and holds give 2.
3. e2e: `register.check.agent` adds an address; an author address of the built-in list marks a commit; a co-author line with different case marks it.
4. e2e: a shallow clone gives 2 for `linked`; no store gives 2; a queue that cannot be drained gives 2.
5. e2e: a candidate and a named-only session do not satisfy `linked`; after `resolve --write` the same range holds.
6. e2e with two clones and a bare remote: a fresh clone that ran `fetch` checks `linked` with 0; `transcripts` gives 2 without `--fetch` and 0 with it at level `all`, 1 at level `ledger`.
7. e2e: `signed` with a test key made for the test in a scratch `HOME` (never a key of the machine's user or agent): signed history holds; one unsigned published commit is a violation that names the commit and the remote.
8. The footprint test covers `check` without `--fetch`. `scripts/gate fast` and the e2e package pass.

## Out of scope
`forge comment`, the CI definitions (REQ-FORGE-004), other policies.
