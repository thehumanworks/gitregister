# M2-4-import: the capture decision, `import`, `redact --check`

Milestone: M2    Agent: implementer    Depends on: M2-2-store-io, M2-2b-store-hardening, M2-3-cli, M2-4-adapter-generic (all accepted)

## Goal

After this packet a person can run `gitregister import run.jsonl --provider my-agent` in a repository with a store and have the transcript redacted, stored as a snapshot, described in the ledger and visible to `status`; run it again and have nothing happen; let the file grow, run it again, and have the new snapshot replace the old one. `gitregister redact --check <file>` says what would be redacted without storing anything. The capture decision built here is the one the hooks and `scan` of M3 call.

## Requirements

- REQ-CAPTURE-003: `import <file> --provider <name>`; an unsupported file is refused with an explanation.
- REQ-CAPTURE-005: incremental and idempotent; unchanged stores nothing; two different captures are both kept and shown as diverged.
- REQ-REDACT-001: redaction before any Git object; REQ-REDACT-005: `redact --check`.
- REQ-REDACT-003: `register.redact.literal`, `register.redact.env`, refused when unusable.
- REQ-STORE-005: over `register.maxTranscriptBytes`, source or redacted: refused whole.
- REQ-STORE-007: an interrupted `import` is completed or repeated by the next run with no duplicate.
- REQ-PRIV-005: nothing free-text reaches the ledger (the entry is the manifest's projection).
- REQ-NFR-004 (measured here): capturing a 30 MiB transcript takes under 2 s.

Read: ARCHITECTURE §5.3 (the nine steps; this packet is those steps), §4.5 (`captured/<session id>`, configuration keys), §5.1 (write steps), §6, §7.5; FORMATS §3.3, §4, §5; DECISIONS D14, D20 to D22, D29; the reports of M2-2, M2-3 and M2-4-adapter-generic, and the notes "For the capture packet" in `docs/plan/STATUS.md` (four of them are rules for this packet).

## Design

### Core: `core::capture` (pure)

The decision is a function of values, so every step of §5.3 has a table test without Git:

1. **Prepare**: source bytes, format, redaction rules, limits → the redacted transcript (`&Redacted` from `redaction::redact_transcript`), its size and SHA-256, what was found (kind, line, length), and the session's facts. Facts are computed by the adapter **from the redacted bytes**, never from the source: title (`record::derive_title` on the redacted first prompt), provider fields, times, counts, scope. `core` must not depend on `adapters` (the dependency goes the other way), so the function takes the facts as a value or a function argument: decide the shape and say why. A source over the limit, a redacted form over the limit, or a line that breaks a limit of FORMATS §5 refuses the whole capture with the reason (REQ-STORE-005).
2. **Scope**: `repo` when every directory the session worked in is inside one of the repository's worktrees (given as absolute paths), else `mixed`; `mixed` also when the adapter's facts are partial in directories or a directory is relative. Compare paths by components, not by string prefix (`/work/project2` is not inside `/work/project`).
3. **Decide**, from the prepared capture, the session's state in the ledger (`Ledger::session`), which current snapshots have local content, the `captured/` state, and the clock: one of
   - `Purged` (step 1): nothing is written, ever;
   - `Unchanged` (step 5a, 5b), with "write this content again" when the ledger knows the snapshot and the store lacks its content;
   - `Known` (step 7): this exact snapshot ID already has an entry, current or not;
   - `Capture`: the manifest, its SessionEntry, the snapshots it replaces (step 6: by content, by local knowledge, at most 16, smallest IDs first), the snapshots the new tree holds, and the new `captured/` state.
   Step 5b and the "by local knowledge" rule of step 6 need bytes that the decision does not have (a stored transcript; the source as it was). Give the decision what it needs as values (for 5b: the stored transcripts of the current snapshots that are longer than the new one; for 6: the size and SHA-256 that `captured/` recorded, checked against the same prefix of the source now) and say in the report how many bytes the shell reads in the common cases (unchanged file: none beyond the source; grown file: none beyond the source).
4. A session with no time in its transcript: `ended` is the modification time of the source file (FORMATS §3.3; `Host::metadata`), never the clock, so that the same file gives the same snapshot ID on every run, also on the run that completes an interrupted one. `started` stays absent.
5. A session that already has 511 current snapshots with local content takes no further one (FORMATS §4): the capture is refused with the reason, nothing is written, and the command exits 2. `StorePlan::replace_session` refuses such a tree as well.

Table tests: each of the nine steps, each row of "what it replaces", the limit of 16, a rewritten source (diverged), a source that went back to a prefix, redaction rules changed between two captures (with and without `captured/`), a purge between two captures, the same capture made twice with different clocks (the snapshot ID must not depend on the clock when the transcript has times), a secret in the first prompt (the title has the marker), a secret that is the session ID (refused).

Properties: for generated sequences of grow / rewrite / truncate / rule change, (a) no step loses bytes: after every capture, each earlier source is a prefix of some current snapshot's source or stands beside it as a current snapshot; (b) capturing twice in a row is `Unchanged` or `Known` the second time; (c) the entry is always the projection of the manifest; (d) every snapshot ID in `replaces` was current.

### State file `captured/<session id>`

Canonical JSON with `t` and `v` as FORMATS §6 says: source path, size and SHA-256 at the last capture, a digest of the redaction rules, the snapshot it produced. Give me the exact keys in the report (I add them to FORMATS §6). It is a cache: every test of the decision also passes with the state absent, except the two that are about it.

### Configuration

Read through `git config` on the code repository (reading forms only, with `-z`): `register.maxTranscriptBytes`, `register.redact.literal`, `register.redact.env` (values come from the host's environment), `register.exclude`. A value that cannot be used (a literal under 4 bytes or inside a marker, a size that is not a number) stops the command with status 2 and names the key, never the value. `paused` and `register.exclude`: `import` of a file is an explicit request, so it is not skipped by `paused`; say this in its help. `register.exclude` applies (the session's edited paths against the pathspecs): implement the match for literal paths and directory prefixes and `*` globs as Git's pathspec without magic, and say what you left out.

### `import <file> [--provider <name>] [--format <format>] [--json]`

1. Find the repository and the store (no store: status 2, "run `gitregister init`").
2. Read the file through the host with the size limit; detect or take the format; `--provider` must agree with the header of a generic file when both are there (status 2 and which two values, escaped), and is required when the format has none.
3. Take the lock (bounded wait as §5.1 says; busy past it: status 2, "another gitregister command is running; try again").
4. Read the ledger part for the session, decide, build the `StorePlan` of M2-2 (the new session tree with the snapshots that stay and the new one; the SessionEntry), apply it. `Moved`: read again and decide again, at most three times.
5. Write `captured/`, release the lock, print one or two lines: what happened (`captured`, `completed`, `unchanged`, `already recorded`, `purged: not captured`), the session key, the size, the number of redactions by kind, and what it replaced. `--json` gives the same facts. Never a byte of the transcript.

Crash test as in M2-2: the host wrapper stops at every call; the next `import` of the same file leaves exactly the state of an undisturbed run. Two more starting states, built by hand with plain Git, are the halves that a killed Git can leave (DECISIONS D29), each also with a transcript that has no times and a clock that moved on between the two runs: the ledger has the SessionEntry and the session ref is still at its old commit (or absent), and the session ref has the new tree while the ledger lacks the entry. One `import` of the same file completes each, adds no second record, and prints `captured` or `completed` and not `unchanged`.

The store API as built (report of M2-2): `Store::read_session` gives the manifests and `SessionManifests::kept` the snapshots that stay; `Store::read_session_content(session, chosen)` checks every transcript against its manifest and returns one; `StorePlan::records(base, at, Word::Records, records)` then `replace_session(session, old, snapshots)`; new transcript bytes enter only as `Transcript::New(&Redacted)`. `StoreError::Session` and `StoreError::SessionCommit` name the commit of a session ref that is not valid: a capture that has a tree to write replaces that commit (FORMATS §4, "Invalid trees"), unless the error says the tree is of a newer format, which stops the import with status 2 and "update gitregister".

### `redact --check <file> [--json]`

Prints one line per finding: kind, line, length. Exit 1 when anything was found, 0 when nothing (ARCHITECTURE §7.5), 2 when the file cannot be read or breaks a limit. It works outside a repository with the built-in detectors, and inside one also with the configured literals and environment names. It writes nothing anywhere: the footprint helper around it finds no change, and it takes no lock.

### Measure

A generated 30 MiB generic transcript with secrets sprinkled in: wall time of `import` (release build), and where it goes (read, redact, facts, hashing, Git). The target is 2 s (REQ-NFR-004). Report it; if it is over, say what dominates and do not weaken anything to reach it.

## Files

May create or change: `crates/core/src/capture.rs` or `crates/core/src/capture/**`, `crates/core/src/lib.rs` (the module line), `crates/core/tests/capture*.rs`, `crates/cli/**`.
Must not change: kernel, the other modules of core, adapters, host (list what is missing under "Needs a decision"), specification, vectors, scripts.

## Acceptance

1. Every rule above has a test that fails when the rule is broken; tests name their requirement.
2. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of `core::capture` leaves no surviving mutant, or each is listed with its reason.
3. In a temporary repository, shown in the report: `init`, `import` of the example of FORMATS §5.1, `import` again, the file grown and `import`, the file rewritten and `import`, `status` after each. The session ref's commit ID equals the one `SessionTree::commit` gives.
4. A planted secret (one of each built-in kind and one configured literal) in every string position of a transcript: after `import`, no object of the store contains it (`git cat-file --batch-all-objects` over the store, compared as bytes), nor any state file, the log, or anything the commands printed.
5. The report gives the keys of `captured/`, every Git command the commands run, and the measurement.

## Out of scope

Hooks, events, the drain and `scan` (M3). Claude Code and Codex formats (M3). `show`, `sessions`, `transcript`, `link` (M2-5). Sharing settings (`private`, `allow`), `pause` and `resume` commands (M3 and M4). `scrub` and `purge` (M5).
