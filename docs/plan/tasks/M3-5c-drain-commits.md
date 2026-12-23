# M3-5c-drain-commits: the drain links commits, and readers drain first

Milestone: M3    Agent: implementer    Depends on: M3-5b, M2-5b

## Goal

After this packet a commit that an agent made is linked to its session with no command run by a person: the `commit` event that `post-commit` wrote is answered by the drain with the link records that `core::link::decide` gives, decided again while a transcript is behind, and `show HEAD` right after the commit shows the session. The commands that read (`show`, `sessions`, `transcript`) drain before they answer, so the answer has what the hooks queued a moment ago. `rewrite` events still stay in the queue (M3-7).

Every decision is in `core::drain` and `core::link`. This packet answers the questions of the four steps about commits and writes what the round says.

## Requirements

- REQ-LINK-005, REQ-LINK-007, REQ-LINK-008: links come from the one link decision, with their evidence; no evidence, no link.
- REQ-CAPTURE-001, REQ-CAPTURE-002: the other half of "captured and linked automatically".
- REQ-CAPTURE-008, REQ-CAPTURE-009: fail open; the work happens after the hook.
- REQ-LINEAGE-001: a `commit` event whose commit no ref reaches any more is dropped; events of a worktree in the middle of a rebase, a cherry-pick sequence or `git am` wait.
- REQ-QUERY-009: `status` says what waits and whether what failed is tried again.
- REQ-NFR-005: a reader with an empty queue pays for no Git process and no lock to learn that.
- ARCHITECTURE 5.1 (with the paragraphs added on 2026-12-23: a ledger of a newer format, readers drain first), 5.2 (all of it), 7.5; FORMATS 6 (`tried.decided`), 8 (`queueNotRead`); DECISIONS D28, D33.

## Design

**Fixed.**

1. **The filter goes.** `crates/cli/src/drain/queue.rs` keeps `commit` and `rewrite` events from the round today. After this packet it keeps only `rewrite` events (comment: M3-7).
2. **The four steps.** `Captured` (what the ledger has of the commits), `Sorted` (how the commits stand in Git: there or not, reachable from `HEAD` or a ref, their worktree in the middle of a sequence, time, parents), `Matched` (the transcripts of the other candidates, and the file of a session that a marker names), `Weighed` (which of the edited paths each commit changed against its first parent, and for each such path the time of the previous commit that changed it). The types in `crates/core/src/drain/round/` say exactly what each asks and in which form; the shell in memory of `crates/core/tests/drain/` shows one way to answer. Answer what is asked and nothing else: no question that a step does not ask is put to Git.
3. **Git calls.** The number of Git processes of a round does not grow with the number of sessions (as M3-5b has it), and grows with the number of commits only where one process per commit cannot be avoided; say in the report which calls those are. Commits are read with their IDs on standard input, never as arguments that Git could read as options or revisions, and with the environment of ARCHITECTURE 7.1. A commit event names its commit by ID: an ID that Git does not have, or that is no commit, is answered as the step's type says and is no failure of the drain.
4. **A transcript is read as it is stored** (§5.2 "What is read"): the facts of a candidate come from `state/facts/` when they are current for its snapshot, else from the redacted transcript of the store, never from the file of the agent. The file that a marker names is captured first, like any session, and then read from the store.
5. **Decided again.** `tried.decided` and what the round carries say which waiting commits are decided in a round; the shell does not decide that. A commit that waits costs no Git call and no transcript read in a round without news: show it with the counting `git` of the tests.
6. **A ledger of a newer format** (FORMATS §3.0) stops the drain before any event is tried: every event waits, no try is counted, the log gets one line (`drain-queue newer`), and nothing is moved to `events/failed/`. The same line for a session tree of a newer format comes from `core` after this packet: `core::drain` gets a way to say it (your choice of name, for example a `Refused::Newer`), and the line that the shell writes by itself today goes. This is the one change to `crates/core/src/drain/**` that this packet makes besides a wrong decision that you find and report first.
7. **Readers drain first.** `show`, `sessions` and `transcript` call `cli::drain::drain` with `Packing::Never` before they read. Wire it in one place (the dispatch in `crates/cli/src/lib.rs` or one wrapper that the three use), not in each command's module: those modules are being changed by packet M2-5d at the same time.
   - A queue with nothing to do is learned from the file system alone: no Git process, no lock.
   - When the drain cannot come to its end (the lock stays busy for 10 seconds, a host error, a ledger of a newer format, an unusable setting), the command still answers from the store as it is. It then says on standard error, in one line, that events wait and are not in the answer, with `'{program} status'` as what to do next, and the documents of `show` and `sessions` have `"queueNotRead": true` (FORMATS 8; `false` otherwise). The exit status is that of the answer. `transcript` has the line and no key: its document is the AgentSession view.
   - Events that the round keeps on purpose (a commit that waits for a transcript, a worktree in the middle of a rebase, `rewrite` events until M3-7, events kept by `paused`) are not "not read": the drain came to its end.
   - `status` and `doctor` do not drain: they show the queue. `link` and `unlink` do not drain either (they name their commit and session themselves).
8. **`status`.** Beside the counts it has today it says, of the events that wait: how many are of sessions, of commits and of rewrites; how many failed once or twice and are tried again by the next drain (from `tried`); how many commits wait for a transcript (from `tried.decided`). In `--json` these are keys of the object `waiting` (your names, camelCase, numbers). Events in `events/failed/` keep their line and get "run '{program} repair' to try them again" (the command comes with M2-6; the words stay true).
9. **Nothing private.** As in M3-5b: no path of a transcript, no text of one, no value of the environment anywhere but where FORMATS 6 puts paths; a log line has the fixed form.

**Yours to choose:** the modules, what `host` needs that the trait cannot do today (say what and why, add it to the fake and to the contract tests), how the Git answers are parsed.

## Files

May create or change: `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, `crates/cli/src/lib.rs` (the one wiring of point 7), `crates/cli/src/status.rs`, `crates/cli/src/status/**`, the two lines in `crates/cli/src/show.rs` and `crates/cli/src/sessions.rs` that put `queueNotRead` into the document (keep them that small), `crates/cli/tests/**`, `crates/host/**` for point "yours to choose", `crates/core/src/drain/**` and its tests for point 6 only.

Must not change: `crates/core/src/link/**`, `crates/core/src/capture/**`, `crates/kernel/**`, `tests/e2e/**` (a test there that fails because readers now drain is reported by name), `docs/spec`, `scripts`, `verification`.

## Acceptance

Through the built binary in a temporary repository with a store, with fixture transcripts of Claude Code and of Codex and events written by hand as `core::event` encodes them (the hooks are tested elsewhere):

1. One row of the table of §5.2 each, end to end: a commit made inside a shell call of the session whose output has the commit ID (`agent`, `tool-commit`); a marker that names the session (`agent`, `env:claude-code`), with the named session not yet captured before the drain; a marker without a name and one family at work (`env`, the root); edited files only (`assisted`, `files:<n>` with the right `n`); a person's commit while an agent's long command without `git` runs (no link); a sub-agent's commit (linked to the sub-agent's session). After the drain `show <commit>` shows kind and evidence, the event is gone, and a second drain writes nothing.
2. Decided again: a `commit` event while the session's transcript stops before the commit gives no `tool-commit` yet and the event stays, named in `tried.decided`; a drain without news asks Git nothing for it and reads no transcript; after the transcript grew and a `stop` event came, the link is there and the event is gone; with the clock one day on and a session that never ended, the commit is decided one last time and the event goes.
3. Sequences and lost commits: the `commit` events of a worktree with a rebase in progress wait (planted `rebase-merge` directory), and are answered when it is gone; a commit that no ref reaches any more is dropped with no link and no failure; an ID that Git does not have likewise.
4. Two worktrees: an edit in a worktree that lies inside the first one is no evidence for a commit in the first one.
5. Failures: Git failing in each of the four steps (the disturbed host) leaves the event, counts a try, and the third time moves it to `events/failed/`; a ledger of a newer format (planted) leaves every event, counts nothing and writes the one line.
6. Readers: after a `commit` event and a `stop` event are written by hand and no drain has run, `show HEAD`, `sessions` and `transcript <id>` each show the session and the link at once. With an empty queue `show HEAD` starts no Git process for the drain and takes no lock (the counting `git`). With the lock held by another process for longer than the wait (use the short wait of the tests), the reader answers from the store, says the one line on standard error, and its document has `queueNotRead` true; status as without it.
7. Killed: a drain killed after each write step of a round that writes links and a snapshot together ends, at the next drain, with the same store as one that was never killed.
8. `status` and `status --json` in a repository with a waiting session event, a commit event that waits for a transcript, an event that failed once and one in `events/failed/`.
9. Measured and written into the report, with the load: one drain with one commit event and one session in a repository of 10,000 commits; one with 100 commit events of one rebase that ended; `show HEAD` with an empty queue against the same command before this packet.
10. `scripts/gate fast` is green; `cargo build --release -p gitregister` and `cargo test -p e2e` pass with `tests/e2e/**` unchanged.

## Out of scope

- `rewrite` events and the lineage of §5.4; `scan` (M3-7).
- `repair` retrying failed events (M2-6). Installing the hooks (M3-6). A real agent session (M3-8).
- Fewer Git processes for the reads of `show` itself (M2-5c).
