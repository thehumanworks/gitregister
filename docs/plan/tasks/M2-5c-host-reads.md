# M2-5c-host-reads: a query asks Git a few times, not once per thing

Milestone: M2    Agent: implementer    Depends on: M2-6-verify-repair (same agent, same copy, after it is accepted)

## Goal

`show HEAD` on a ledger of 100,000 links answers well under 100 ms, a plain `verify` after 100 new ledger commits under 1 s, and the number of Git processes of every query is a small fixed number that does not grow with what it reads. Today each read of the store starts its own Git process, and the measured times are made of process starts (M2-5b: the first prompt of a 30 MiB transcript 130 to 150 ms; M2-6: over 90% of a plain `verify` in 20 Git commands).

## Requirements

- REQ-NFR-005: with a ledger of 100,000 links, `show` for one commit answers in under 100 ms without reading any transcript, recording a link takes under 100 ms, verifying 100 new ledger commits takes under 1 s, a full `verify` under 60 s.
- REQ-NFR-004 (processing a commit afterwards takes under 1 s) must not get worse. REQ-STORE-007, REQ-NFR-008: nothing about the lock, leftovers and crash behaviour changes.

## Design

Fixed:

- The answers do not change: every existing test passes unchanged. A changed expectation in a test is a finding to report, not a fix.
- The rules of ARCHITECTURE 7.1 for a Git process hold for a long-lived one too: built environment, no configuration from the code repository, the store named with `--git-dir`, never a write through a reader. A Git reader that is kept open (`cat-file --batch`, or `--batch-command` where the Git version has it; the oldest supported Git is in ARCHITECTURE 7.1) is ended when the command ends, also on an error path, and a killed gitregister leaves at most a reader that ends by itself on end of input.
- Limits of ARCHITECTURE 7.2 are checked before content is asked for, as now (type and size first, then the bytes).
- What `crates/cli/src/content.rs` does with Git (the manifests of many sessions, one transcript) moves into `host` behind the `Store` interface, so that `cli` asks for values and does not know how many processes that takes.
- `Host::create_exclusive` has no product caller: remove it with its tests, or say which caller needs it.
- The host test `killed::a_git_that_lost_its_writer_keeps_the_lock_until_it_ends` failed once on a very busy machine ("waited for: the lock"): make its waiting depend on a condition and not on a time that load can pass.

Yours to choose: the shape of the batched reads, whether one reader serves a whole command or one per phase, how `verify`'s 20 commands are joined (the M2-6 report names them).

## Files

May create or change: `crates/host/**`, `crates/cli/src/content.rs`, `crates/cli/src/show.rs`, `show/**`, `sessions.rs`, `transcript.rs`, `transcript/**`, `link.rs`, `verify.rs`, `verify/**`, `crates/cli/tests/**` (new tests and the measuring tests only), `crates/host/tests/**`.
Must not change: `docs/**`, formats, `crates/core/**` (say what you would need), the drain (`crates/cli/src/drain/**`; it has its own counts and its agent).

## Acceptance

1. A test per command that counts Git processes through the recording host: `show <commit>` (1 session and 5 sessions), `show <range>` of 50 commits, `sessions`, `transcript`, `link`, `unlink`, plain `verify` with 100 new commits, `verify --full`. The count is the same for 1 and for 100 things read; the report has the table before and after.
2. Measured on the fixture of `crates/cli/tests/cli/measure*.rs` (100,000 links), release build, each number with the machine's load at that moment: `show HEAD`, `link`, plain `verify` after 100 commits, `verify --full`. Reported, not asserted beyond the generous bounds the measuring tests already have.
3. A killed command leaves no Git process behind (a test that kills gitregister in the middle of a read and waits for the reader's end).
4. `scripts/gate fast` passes; the e2e suite passes with the release build; mutation check on the changed lines of `crates/host`.

## Out of scope

The first prompt in the manifest (M2-8, D40), which removes the transcript read from `show` altogether; the drain; transport.
