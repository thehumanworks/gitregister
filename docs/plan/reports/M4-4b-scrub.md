PACKET: M4-4b-scrub
STATUS: partial
REQS: REQ-PRIV-003, REQ-REDACT-001 through REQ-REDACT-005, REQ-SYNC-002, REQ-LEDGER-001, REQ-STORE-007

## What changed

- `core/src/sync/scrub.rs` and the capture path use the current redaction rules on a continuing source, otherwise on the stored transcript. Changed snapshots get replacement entries. A changed session also gets tombstones for replaced snapshots that still need them.
- `cli/src/scrub.rs` and `scrub/` implement the command, dry run, checked transfers and per-snapshot result. Absence needs an answer from every candidate. An unavailable remote cannot prove absence. The output contains counts and reasons, never the content.
- `sync/scrubbing.rs`, `sync/removal/scrub.rs`, purging and recovery keep the note before a fetch or write, keep replacement and old content together until the ledger is published, then retire obsolete data. Privacy and consent govern what can go back. A temporary replacement can be the only surviving copy while a remote waits. A purge takes precedence.

## Evidence

Before implementation, the D93 transfer was added to `verification/models/purge/Scrub.tla`. The run of `scripts/qa/tla.sh one verification/models/purge/Scrub.tla Scrub.cfg` with the locked TLC jar and host JRE found no error in 53,711 generated and 19,578 distinct states, depth 35, in 18 s. In three separate copies, fetching by name, dropping the second ledger check or dropping the second session-ref check each violated `UsesOnlyCheckedContent` in five states.

Regressions include `a_rule_found_later_replaces_one_capture_and_nothing_twice`, `a_rewritten_file_does_not_replace_or_reclassify_the_older_capture`, `absence_needs_an_answer_from_every_candidate`, `a_temporary_copy_waits_for_the_last_remote_then_goes`, `what_was_sent_nowhere_is_kept_here`, `a_scrub_does_not_take_a_purge_over` and `a_killed_fetch_of_a_scrubbed_session_leaves_here_for_sync_and_repair`.

A command trial with the integrated preview and each of Git 2.56.1 and 2.34.8 passed. In a new repository, `git register init --no-agents`, import a synthetic JSONL file, then add a literal to `register.redact.literal`. `git register scrub demo:run_42 --json --dry-run` preserved every ref. The real run reported one replacement. The transcript displayed the redaction, and the old literal was absent from the JSON answers and all objects, including unreachable objects read with `git cat-file --batch-all-objects --batch`. The original file was byte-identical, `git fsck --connectivity-only` passed, and rerunning reported unchanged with identical refs.

## Not done / known gaps

The isolated preimplementation `cargo test --locked --offline -p gitregister --test cli scrub::` run stopped during compilation of register-core to free capacity for the integrated build. It supplied no Rust test outcome. The integrated product tests, product mutation and gate results are separate from the TLC results above.

## Needs a decision

None.

## Out-of-scope observations

The lockless final prune belongs to M4-8.
