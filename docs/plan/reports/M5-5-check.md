PACKET: M5-5-check
STATUS: partial
REQS: REQ-FORGE-003, REQ-QUERY-006

## What changed

- `crates/cli/src/table.rs` adds `check`, repeatable `--policy`, help and the shared `--fetch` option.
- `crates/cli/src/lib.rs` dispatches the parsed arguments.
- `crates/cli/src/check.rs` requires a local ledger, drains the queue and gives the collected facts to the three core policies in the specified order.
- `crates/cli/src/check/range.rs` uses the walk of `log`, splits limited link reads down to the affected commits and prefers a named mark when the address asks for the same link. An unread queue still appears in the document for an empty range.
- `crates/cli/src/check/content.rs` checks each current snapshot against its ledger entries with the same content check as `verify`. After a fetch it reads the links and snapshots again because a remote can bring new links, new snapshots and purges.
- `crates/cli/src/check/show.rs` prints the verdict, each failure and gap, and the fixed limits of the selected policies. The result determines the exit status before output.
- `crates/cli/src/config.rs` reads the extra agent addresses.
- `crates/cli/src/code.rs` lets the caller ask for addresses with commit messages.
- `crates/cli/src/code/told.rs` reads the raw author and committer addresses in that same batch. It retains only agent addresses.
- `crates/cli/src/resolve.rs` ignores the extra fields of this shared answer.
- `crates/cli/src/show.rs` does the same.
- `crates/cli/src/verify.rs` shares the history reader.
- `crates/cli/src/verify/signatures.rs` separates the history reader from the summary so `check` can request every signature without reading the earlier result.
- `crates/cli/src/transcript.rs` shares the on-demand fetch.
- `crates/cli/src/transcript/bring.rs` keeps typed remote results until the caller chooses the words.
- `crates/cli/src/transcript/fetch.rs` shares the ordering, limits, lock, retry and cleanup of a fetch. A policy can continue looking for a missing sibling of a snapshot it already has.
- `crates/cli/tests/cli/table.rs` includes the command and its arguments.
- `crates/cli/tests/cli/messages.rs` checks the batch and the response to an unreadable message.
- `tests/e2e/tests/reading_check.rs` lands the 19 specification tests from the supplied patch unchanged.
- `tests/e2e/tests/check.rs` covers a single revision and a walk of more than a thousand commits, a bare and a partial clone, SHA-256 and changed trust, multiple remotes, divergence, a candidate without a mark and closed output.

## Evidence

- gate: reserved for the integrated branch by the lead.
- tests added: the 19 cases in `reading_check`, `checking_marks_uses_a_batch_and_fails_closed_on_an_unread_message`, `check_takes_a_revision_in_bare_and_partial_clones`, `signed_from_is_per_remote_and_check_ignores_the_memory`, `transcripts_fetch_tries_the_next_remote`, `transcripts_reports_only_the_missing_snapshot`, `verdicts_and_errors_keep_their_status_without_a_reader`, `git_register_checks_the_whole_history_of_a_revision`, `unmarked_candidate_does_not_need_a_link`, `check_closes_with_its_verdict_after_a_warning`.
- mutation check: pending.

## Not done / known gaps

The isolated baseline `cargo build --locked --offline -p gitregister` was stopped with SIGINT after 111 minutes while still compiling register-core. Its chained `cargo test --locked --offline -p e2e --test check --test reading_check -- --test-threads=2` did not start. The integrated gates supersede this redundant build.

## Needs a decision

None. The lead approved the small edits in the shared message reader and its callers after that reader moved to `code/told.rs`.

## Out-of-scope observations

The existing `output::print` already keeps the verdict on a closed pipe. The regression tests exercise the existing code for listings and the other commands.
