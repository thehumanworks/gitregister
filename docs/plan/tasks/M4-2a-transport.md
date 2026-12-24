# M4-2a-transport: looking at a remote, fetching into the store, pushing from it

Milestone: M4    Agent: implementer    Depends on: M4-0-transport-spike, M2-2c

## Goal

`host` can do the three things that sharing needs with a remote of the code repository, exactly as ARCHITECTURE §5.5 "Transport" and DECISIONS D45 say, and nothing above it has to know a Git option: look (`ls-remote`), fetch a ref's objects into the store, push commits of the store to refs of the remote. Every surprise that the spike found (`docs/plan/reports/M4-0-transport-spike.md`) has a test here that shows the product is not caught by it. No command of the user exists after this packet; `share`, `fetch` and `sync` are M4-2b.

## Requirements

- REQ-SYNC-009: transport uses only the Git protocol, through the code repository's own remote configuration and credentials.
- REQ-SYNC-006: an ordinary Git command in the code repository neither changes nor transmits register data; fetched data is kept apart.
- REQ-SYNC-005: a push rejected because the remote moved is told from a push that was refused (this packet tells them apart; the retry is M4-2b).
- REQ-STORE-004: nothing is written to the working tree, index, `HEAD` or any ref of the code repository.
- REQ-NFR-009: in a shallow or partial clone the result is whole or the call says what is missing; REQ-PRIV-001: nothing else makes Git fetch.

## Design

Fixed (ARCHITECTURE §5.5 from "Transport" to the end of the section, §7.1; D18, D45):

- **Pure, in `core::sync::transport`** (no I/O, tests without Git):
  - the reader of `ls-remote` output: lines of `<id><tab><ref>`, kept only for the whole names asked for (the ledger, session refs, `refs/heads/*`, `refs/tags/*` with the peeled `^{}` line of an annotated tag), everything else dropped; IDs and names validated by the kernel;
  - the reader of `push --porcelain` output: the `To <url>` blocks, and in each the line of every ref with its flag; a result per URL and ref: taken (created, updated, forced, deleted, already there) or not taken with Git's words kept as text for the person, never matched;
  - `moved_or_refused(expected, seen_now)`: after a push that was not taken;
  - whether a remote must be refused: a fetch refspec that maps a name under `refs/register/` (patterns with `*`, a leading `+`, negative refspecs `^…` do not help, see the spike), a URL with the `ext::` or `fd::` transport, `remote.<name>.mirror`;
  - the options of each command as values, so that a test can state them whole.
- **In `host`**: one function for each of look, fetch and push, taking the worktree's Git directory, the remote's name and validated values, returning the pure readers' results. The fetch ends with the store holding the commit whole by itself: the options of §5.5, then the check in the store alone, then the pack from the code repository's objects where something is missing, within the limits of §7.2 (a ledger that passes them is refused before anything of it is kept). No ref is written by the fetch. The closed list of `code_commands.rs` gains `ls-remote`, `fetch` and `push` only in the exact forms these functions build.
- Hooks of the configuration are found by one `config` read and turned off by name; `GITREGISTER_OWN_GIT=1` is set on every Git process that the host starts, and `gitregister hook <name>` ends at once with status 0 and no event when it is set (the one change in `cli`).
- The object-directory variables are set by these functions only, to the store and the common directory of the repository that was found; a remote or a record never supplies a path or an option.
- Status 128 with "does not appear to be a git repository", a missing ref (`couldn't find remote ref`) and a remote that asks for a password in the background (`GIT_TERMINAL_PROMPT=0`) are results of their own, not failures of the host.

Yours to choose: names and shapes inside these boundaries; how the fill is done (the spike used `pack-objects` to `index-pack --stdin`).

## Files

May create or change: `crates/core/src/sync/transport.rs` (or a directory), `crates/core/src/sync/mod.rs` (the module line), `crates/core/tests/**` for it, `crates/host/src/transport.rs` (or a directory), `crates/host/src/code_commands.rs`, `environment.rs`, `process.rs`, `real.rs`, `fake.rs`, `lib.rs`, `crates/host/tests/**`, `crates/cli/src/hook.rs` (the one early end) with its test.
Must not change: `tests/e2e/tests/transport_spike.rs` and `tests/e2e/src/transport.rs` (the spike stays what it is: facts about Git), `docs/**`, the store's write path (`store_io/**`) beyond calling it.

## Acceptance

1. Each of these has a host test with real Git and a local remote (path and `file://`), run with the Git of the dev shell and, when `GITREGISTER_OLD_GIT` is set (the dev shell sets it: Git 2.34.8), with that one too: (a) fetch leaves files, refs, configuration and object count of the code repository unchanged and writes no `FETCH_HEAD`; (b) the store is whole alone afterwards in a full clone, a shallow clone, a partial clone, when a record has the bytes of a project file, when the code repository has an earlier ledger commit under a ref, and when it has the wanted commit itself; (c) a second fetch after one new ledger commit transfers only what is new (count the objects of the new pack); (d) a push creates, fast-forwards, replaces with an expected value, deletes, and each "not taken" case gives moved or refused correctly: the remote moved before the push, during it (the spike's race, 20 rounds), a `pre-receive` hook that refuses, hidden refs; (e) `push.recurseSubmodules=only`, `push.pushOption`, `fetch.writeCommitGraph=true`, `transfer.fsckObjects=true` and a `url.<base>.insteadOf` rewrite in the user's configuration change nothing of the result; (f) a `pre-push` and a `reference-transaction` hook, as files and as hooks of the configuration, do not run for these commands, and the installed gitregister `pre-push` writes no event for them; (g) two push URLs: both results are reported, one refusing; (h) the three refused kinds of remote are refused before any Git process that could write starts; (i) SHA-256; a linked worktree.
2. Pure tests for the readers with the outputs recorded in the spike's report for both Gits, and property tests: no input makes a reader panic, a line that is not whole is never a result, a name that only ends with the name asked for is never a match.
3. No test and no code matches the words of a refusal.
4. `scripts/gate fast` passes; mutation check on the changed lines of `core` and `host`; the report says for each surprise of the spike which test covers it.

## Out of scope

`share`, `fetch`, `sync` and their files under `state/remotes/` (M4-2b), signing (M4-3), ssh and http(s) remotes (M4-6 tries the stand-ins; live hosts need the owner).
