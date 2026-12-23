# M3-5b-drain-sessions: the drain runs, for sessions

Milestone: M3    Agent: implementer    Depends on: M3-5a, M2-2c, M2-3c

## Goal

`gitregister drain` exists and does the work that the hooks only queue: it takes the lock, turns `session` events into captured sessions (with the sessions they started), writes the state files, deletes the events that are settled, removes what a killed writer left, and packs. After this packet a `session` event of phase `stop` or `end` in `events/` is a snapshot in the store a moment later, with no command run by a person. `commit` and `rewrite` events stay in the queue untouched; packet M3-5c takes the commits.

Every decision is already made in `core::drain` (M3-5a) and `core::capture`. This packet reads files, runs Git and writes what those functions say, and decides nothing itself.

## Requirements

- REQ-CAPTURE-009: reading transcripts and writing Git objects happen after the hook, outside the user's command.
- REQ-CAPTURE-008: fail open. A failed event is logged, tried again by the next two drains, then set aside in `events/failed/`; nothing is lost, and nothing a drain does can fail somebody's commit or session.
- REQ-CAPTURE-005: capturing again after a session grew replaces the snapshot; capturing it unchanged stores nothing.
- REQ-CAPTURE-010: a session that an agent started from inside another one is captured as a session of its own.
- REQ-CAPTURE-001, REQ-CAPTURE-002: the half of "captured automatically" that follows the event (the half before it is M3-4 and M3-6).
- REQ-STORE-007: a drain killed at any step leaves a store that the next drain completes.
- REQ-PRIV-004: nothing is captured while `paused`; the scope of a session is decided as `import` decides it.
- REQ-NFR-004: capturing a 30 MiB transcript, measured here and reported.
- ARCHITECTURE 5.1 (all of it), 5.3, 7.1; FORMATS 6; DECISIONS D26, D29, D30, D31, D35, D37.

## Design

**Fixed.**

1. **One function, two callers.** `cli::drain` has one entry that runs a whole drain with a host and a layout. The command `gitregister drain` (plumbing in the help, beside `hook`) calls it as the *detached* drain: it prints nothing on either stream, ends with status 0 whatever happens (a panic too), waits at most 10 seconds for `lock` and ends quietly when it stays busy, and packs at the end. The second caller, a command that drains before it reads, comes with M3-5c; leave the entry so that it can say "do not pack" and get an error value back instead of silence.
2. **Rounds.** The shell follows `core::drain::round` step by step: `begin`, `Begun`, `Folded`, `Captured`, `Sorted`, `Matched`, `Weighed`, `Drafted`, `Planned`, `Applied`, `Ended`. The table in `crates/core/src/drain/round/mod.rs` says what each step asks; the shell in memory of `crates/core/tests/drain/` shows one way to answer. The files of `events/` are listed again for every round, and after the last round once more before the lock is given up: an event that arrived while the drain worked gets a round. A drain is over when a round ends with nothing more to do and that last listing shows nothing new.
3. **Only `session` events in this packet.** A file of `events/` whose name says `commit` or `rewrite` is not given to the round and not read, moved or counted. Everything else is given: `session` events, damaged files, names that are no event names (the round says what happens to them). The three steps that ask about commits therefore ask nothing and get empty answers. This is one filter in one place, with a comment that names M3-5c, which removes it.
4. **A transcript, in the order that `LookAt` documents:** `capture::prepare` with the adapter that the provider names; resolve `directories()` and `files()` and call `decide_scope` with the worktrees and the neutral places exactly as `import` does (share that code with `import`, do not copy it: the function that collects the neutral places is private to `crates/cli/src/import/neutral.rs` today, and a drain without it would give its sessions a stricter scope than `import` gives the same file); `capture::to_compare`, `capture::decide`; `SessionFacts::read` from the transcript as it is stored; hold on to the prepared value for `Stock`. A reader that left edits out is said twice: `has_more_files` for the scope and `is_partial` for the link facts. `captured/<session id>` is consulted first, so that a file that did not change is not read (`Looked::AsCaptured`).
5. **Sub-sessions.** The adapter says where they lie; the shell lists those places, asks `SubSessions::has_room` before it reads a file and calls `leave_out` otherwise, and goes down at most 16 levels. A directory listing ends at 100,000 entries: more is a failure of that look (`Fault::Unreadable`), not a shorter family.
6. **Bounded memory.** The shell holds at most 64 MiB of prepared transcripts in a round and answers `Looked::NoRoom` beyond that, never for a question that `is_required`. Say in the report what a round with a 30 MiB transcript holds at its peak.
7. **Writing.** The store plan goes through `host::store_io` as `import` writes (objects, then one ref transaction, then state), with the lock handed to every Git that writes (D31). The writer removes leftovers first (`Store::tidy`), under the rules of D35 with and without locks. State files are replaced atomically; an event is deleted only where `Ended` says so; `tried` and the log lines are written as `Ended` gives them.
8. **Packing** (D30): after the last round, while the lock is held, `git gc --auto` in the store with the thresholds and the two weeks that ARCHITECTURE 5.1 names, in the foreground. A failure to pack is logged and changes nothing else.
9. **Fail open, and say nothing private.** No store, no `events/` directory, or `paused`: the drain ends at once (for `paused` the round is still told, so that events fold into state as it decides). An error of the host is a log line of the fixed form and, where the round has a place for it, a `Fault`; no path of a transcript, no text from one and no value of the environment is written anywhere but where FORMATS 6 puts paths. Git is run with the environment of ARCHITECTURE 7.1 (no network, no prompt, no lazy fetch).

**Yours to choose:** the modules under `crates/cli/src/drain/`, how the steps are tested with the fake host, what moves from `import` into shared code.

## Files

May create or change: `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, the command table, parser and help in `crates/cli/src` (keep that change small: other packets add commands there too), `crates/cli/src/import.rs` and `crates/cli/src/import/**` only to share code, `crates/cli/tests/**`, `crates/host/**` only for something the trait cannot do today (say what and why, add it to the fake).

Must not change: `crates/core/src/drain/**` and `crates/core/src/capture/**` (a decision that seems wrong or missing there is a line in the report, not an edit; the one exception is the doc comment of `LookAt` in `round/mod.rs`, which should say that `decide_scope` takes the resolved names and the places that say nothing, `capture::Neutral`), `tests/e2e/**`, `docs/spec`, `scripts`, `verification`.

## Acceptance

1. Through the built binary in a temporary repository with a store, events written by hand as `core::event` encodes them, fixture transcripts of Claude Code and of Codex:
   - a `stop` event: after `gitregister drain` the session is in `import`'s sense captured (`status --json` counts it; the ledger has its entry and the session ref its snapshot), `state/sessions/`, `state/captured/` and `state/facts/` have its files, the event is gone, both streams are empty, status 0;
   - the transcript grows and a second `stop` event comes: one current snapshot, which replaces the first; the same event again with the file unchanged: nothing written, and the fake host or a count of Git calls shows that the transcript was not read;
   - a `start` event alone: state written, nothing captured, event gone;
   - a Claude Code session with two sub-agents and one of the second level: four sessions, each naming the one that started it; with 1,001 sub-agent files (empty fixtures made by the test): 1,000 captured, one counted;
   - a transcript that is missing: the event stays, `tried` says 1, then 2, and the third drain moves it to `events/failed/`; when the file appears before that, it is captured and `tried` has no entry;
   - a transcript over the size limit, one of another session, and one in no known format: the event goes, nothing is stored, the log says why in the fixed form;
   - `paused`: nothing captured, events wait; after the file is removed the next drain captures;
   - a session that edited a file outside the worktrees is `mixed`; one that wrote only to the agent's own directory and a temporary directory is not (D37);
   - `commit` and `rewrite` event files are byte for byte where they were.
2. Two drains at once (the second started while the first holds the lock, held open by a test hook of the fake host or by a large fixture): one captures everything, the other ends with status 0 and no output; an event written while the first is in its last round is captured by it.
3. A drain killed after each write step (objects made; refs moved; state written; the event not yet deleted), by a host that fails at that step: the next drain ends with the same store as a run that was never killed, no temporary ref remains, and no event is lost or captured twice as two snapshots.
4. Leftovers and packing: a planted temporary ref of our shape and a planted `tmp_` object file are gone after a drain that writes; with more loose objects than the threshold the detached drain packs, and a drain that writes nothing takes no lock and starts no Git that writes.
5. No store, no `events/` directory, an `events/` that cannot be listed, a state file that is damaged, a `tried` of a newer version: status 0, no output, and what the round says happens.
6. Nothing private: after every case above a planted string from a transcript, from a prompt and from the environment occurs nowhere under `.git` outside the store's redacted blobs, and no line of the log holds a path.
7. Time and memory, printed by a test in the manner of the store's measuring tests and written into the report: one drain with one 30 MiB transcript (wall time, peak of prepared bytes), and one with 1,000 `stop` events of small sessions. No bound is asserted in this packet beyond "ends"; say under which load you measured.
8. `scripts/gate fast` is green; `cargo build --release -p gitregister` and `cargo test -p e2e` pass with `tests/e2e/**` unchanged (a test of the help or of the closed list of commands that fails because `drain` now appears is reported by name, not changed).

## Out of scope

- `commit` events, candidates, the file a marker names, links, decided again (M3-5c). `rewrite` events (M3-7). `scan` (M3-7).
- Draining before a command reads, and what `status` shows of the queue and of `events/failed/` (M3-5c). `repair` retrying failed events (M2-6).
- The hooks that write events (M3-4) and their installation (M3-6); `pause`, `resume`, `private` as commands (M3-6).
- A real Claude Code or Codex session (M3-8).
