# M3-5d-drain-review: what the review of the drain found

Milestone: M3    Agent: implementer    Depends on: M3-5c-drain-commits (same agent, same copy, after its report)

## Goal

The second-model review of M3-5b (`docs/plan/reviews/M2-5d-M3-5b.md`, verdict BLOCK) found ways in which the drain captures what it should not, settles an event that is not done, or loses state. After this packet each finding below has a test that failed before and passes now. Findings 3 (a ledger of a newer format) and 10 (leftovers of a killed `gc`) are already in packets M3-5c and M2-6.

## Requirements

REQ-CAPTURE-001, REQ-CAPTURE-002 (Codex sessions are captured automatically in the same way), REQ-CAPTURE-005, REQ-CAPTURE-009, REQ-CAPTURE-010, REQ-STORE-007, REQ-NFR-004, REQ-NFR-007, REQ-NFR-008.

## Work (the numbers are the review's)

2. **Transcripts only from the agent's folders** (ARCHITECTURE 7.2). An event is a file that anybody with access to `.git` can write, and a repository can arrive as an archive. The drain reads a transcript only when its path, after every symbolic link is resolved, lies in a transcript folder of that provider: for Claude Code `projects/` in `CLAUDE_CONFIG_DIR` and in `~/.claude`, for Codex `sessions/` and `archived_sessions/` in `CODEX_HOME` and in `~/.codex` (take the list from where the adapters and `docs/research/agent-hooks.md` have it; say in the report if they disagree). Both the environment's directory and the default count, so that a drain started from another shell still reads what a hook queued. The same for every sub-session file and for a marker-named file. Checked before the first byte is read, for the prefix read and the whole read. A path outside is not a failure to try again: the event is set aside at once, with a log line of a kind of its own and no path. `import <file>` stays the way to record any other file. Tests: a file link out of the folder, a directory link out of it, a path with `..`, a sub-session link, a provider `generic` event (decide by the spec what folder it has, if any, and say so).
4. **Two drains without locks** (DECISIONS D41, ARCHITECTURE 5.1 "Leftovers"). As decided there: `state/drains/<time>-<random>`, give way to another that is younger than one hour, remove one's own, remove older ones. `status` and `doctor` show a drain that seems to run, with its age; `repair --nothing-running` removing it belongs to M2-6's agent, so only say in the report what it has to remove. A test with a host whose lock is `Unsupported`: the interleaving of the review (A reads `start`, the `end` arrives, B drains, A goes on) ends with phase `end` and no event lost; two announcements at once both give way; a stale announcement is removed and the drain works. With working locks the directory is never created (a test).
5. **A cached capture and the session tree.** `Store::have_snapshots` (or its caller) also learns, in the same batch, that the session's tree is one this version reads: the content of `format`. A tree of a newer format is the `Newer` answer of M3-5c point 6, also when the source did not change; one whose `format` is missing or damaged takes the slow way, which says what is wrong. The number of Git commands of an unchanged drain stays fixed. Say in the report what the fast way still does not check, so that `verify` (M2-6) is known to be the one that finds it.
6. **Codex threads of several files** (FORMATS 5.4). The drain finds every part of a thread (the first file and each `rollout-<time>-<thread ID>_<another ID>.jsonl` beside it or in the other folders of that provider), puts them in order with `codex_order`, joins them with `codex_join`, and captures the result as one transcript, under the size limit for the whole. A refusal of `codex_order` is a failure of that session with a log kind of its own. The `captured` cache has one `path`: decide how an unchanged thread of several files is known without reading them all (sizes and times of every part must enter; if the format of `captured` cannot say that, stop and report rather than changing FORMATS). Tests: a continuation that arrives after the first capture (the new snapshot continues the old), a sub-session of several files, parts in two folders, a part that states another thread. Say in the report what `import <one part>` does today; do not change it.
7. **A `captured` file of a newer version stays** (FORMATS 6, ARCHITECTURE 5.1 point 3). The drain and `import` tell newer, damaged and absent apart: newer is neither read nor replaced, damaged is replaced, absent is written. A test for each in both commands, and add `captured` to the state-version test in `drain/quiet.rs`.
8. **Facts are those of the snapshot they name.** When the source is shorter than the stored transcript and the longer snapshot stays current, the facts file must describe that snapshot: keep the facts that are there, or build them from the stored transcript. Never label facts of one text with the snapshot of another. This one is wanted before M3-5c's link decisions read facts: do it within M3-5c if you have not passed that point. A test that captures two edits, shortens the source to one, drains, and compares the facts with the snapshot that is current.
9. **The whole queue is looked at.** The visitor must not stop at 100,000 names that this drain leaves alone (`rewrite`, `pushed`, events of a newer version) and so never reach an event that it would handle; walk the directory in bounded pieces and keep only what the round needs. A name that is not text is counted and set aside like any damaged file, not dropped silently. Tests with a fake host that lists more than the bound.
11. **The memory limit holds inside a family.** One capture is required so that a round makes progress, not the whole family of the first session: with 64 MiB reached, the remaining sub-sessions wait for the next round and the parent's event stays until all are captured (ARCHITECTURE 5.1; if core's round cannot say "part of a family is done", say what it needs instead of changing it widely). A test with a family whose transcripts together are over the limit: at no time more than the limit plus one transcript is held (measure through the fake host's reads), and after enough rounds everything is captured.

## Files

May create or change: `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, `crates/cli/src/import.rs` and `import/**` (point 7 only), `crates/cli/src/status.rs`, `status/**`, `doctor/**` (point 4, the line only), `crates/host/**`, `crates/adapters/src/**` only to make public what point 2 or 6 needs, `crates/core/src/drain/**` and `crates/core/src/capture/state.rs` only for points 7 and 11, tests of these crates.
Must not change: `docs/**`, the formats of FORMATS, `verify`/`repair` code of M2-6.

## Acceptance

1. Each point has the tests named in it; each test fails on the tree before the fix (say how you checked for two of them).
2. An unchanged drain still runs a fixed number of Git commands for 1, 10 and 200 sessions; say the number.
3. Nothing private in the log or in `state/drains/`: an announcement holds no path and no session.
4. `scripts/gate fast` passes; the e2e suite passes; mutation check on the changed lines as usual.
5. The report says, for each of the review's findings 2, 4, 5, 6, 7, 8, 9 and 11, the test that covers it.

## Out of scope

Rewrites (M3-7), `scan`, sync. Findings 1 and 12 of the review are packet M2-5e.

## Added on 2026-12-24 (after M3-5c and M3-6 part b met; DECISIONS D42, ARCHITECTURE 5.2 "A named session that is not here yet")

13. **A marker-named session elsewhere.** The search for the transcript of a session that a marker names goes through every folder where the agent keeps transcripts (Claude Code: every directory under `projects/`, the file is `<session ID>.jsonl`; Codex: the day directories under `sessions/`, newest first, the thread ID is in the file name), with a bound on the directory entries looked at that you choose and state, and never outside those folders (point 2 of this packet applies). Tests: a Claude Code session whose transcript lies in the folder of another directory and whose marker is on a commit here is captured and linked `agent` with `env:claude-code`; the same for Codex; the bound is met and the commit then waits (point 14).
14. **The commit waits.** A commit whose marker names a session with no snapshot, no event and no file found is not decided: it waits as for a transcript that is behind, is decided when a session with that ID is captured, and one last time when its day is over. `status` counts it under `waitingForTranscript`. Tests in core (`crates/core/tests/drain/`) for the three outcomes, and in the cli: restore the assertion in `crates/cli/tests/cli/install/drained.rs::what_the_hooks_queue_is_done_in_the_background` that the architect loosened at the merge: after the session is captured, `status` has "1 link of a commit and a session" and no event waits. The test must pass 20 times in a row.
15. **One place for "this Git could fetch"**: `standing.rs` repeats the check of `code.rs` (your observation in the M3-5c report); `crates/cli/src/code.rs` is in your file list for this.

Files added to the list for 13 to 15: `crates/core/src/drain/**`, `crates/core/tests/drain/**`, `crates/cli/src/code.rs`, `crates/cli/tests/cli/install/drained.rs` (that one test only).
