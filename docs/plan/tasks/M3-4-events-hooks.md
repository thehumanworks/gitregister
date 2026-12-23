# M3-4-events-hooks: the event files and the hook entry points

Milestone: M3    Agent: implementer    Depends on: M2-3b-cli-fixes (the command table, the parser, `Safe` output), M2-1-host.

**Two parts.** Part a is the pure code in `core`: section 1, section 2 and the last bullet of section 5 (where the trailer goes), with their tests and the markers' acceptance line. It depends on nothing that is still open and runs first, in a copy of its own. Part b is everything else and needs M2-3b.

## Goal

What Git and the agents call when something happens: `gitregister hook …`. Each entry point writes one small event file (or, for the trailer, one line into a commit message), starts the drain, and returns. It never prints, never fails the user's command, and a Git hook returns within 20 ms. After this packet a repository with the hooks wired by hand has a queue of correct events; the drain (M3-5) empties it and `init` (M3-6) does the wiring.

## Requirements

- REQ-CAPTURE-009 (a hook only records a small event and returns), REQ-CAPTURE-008 (fail open), REQ-NFR-004 (20 ms, no network, no scan of the repository), REQ-LINK-005 (the trailer), REQ-STORE-004 (nothing in the code repository is written except the trailer), REQ-NFR-006 (nothing read from anywhere reaches the log), REQ-CAPTURE-001 and REQ-CAPTURE-002 (the part that is the entry point).
- ARCHITECTURE §5.1 (events, the table), §5.2 ("A marker that names its session", the last paragraph on `prepare-commit-msg`), §7.1 (rules for running Git, the environment inside hooks), §4.5 (`paused`, the log). FORMATS §6 (event files: names, keys, order), §7 (the trailer). DECISIONS D33. `docs/research/agent-hooks.md` (what the agents give a hook; read its confidence table).

## Work

### 1. Events as values (`core::event`, pure)

- One type per event of FORMATS §6 (`commit`, `rewrite`, `session`, `pushed`), each built only from checked parts (a commit ID of 40 or 64 hex digits, a provider and a native ID that pass the kernel's rules, an absolute path, a phase from the closed set), with canonical encoding and a decoder that refuses what the table does not allow (unknown key, wrong type, a `v` this version does not know is reported as newer, not as damaged). Encoding then decoding gives the same value; a property test says so.
- The file name: `<time>-<pid>-<n>` exactly as FORMATS §6 gives it, as a function of three numbers, with a parser that refuses every other name. Sorting names as bytes sorts by time, then process, then counter; a test says so at the widths' edges.
- `rewrite`: a function from the pairs to one or more events of at most 256 pairs each, in order.
- `markers`: sorted by provider, one for each provider at most, each with an optional native session ID.

### 2. The marker table (`core::marker`, pure)

One table, the only place that knows the variables' names (ARCHITECTURE §5.2):

| Provider | Marks when | Names the session by |
|---|---|---|
| `claude-code` | `CLAUDECODE` is set and not empty | `CLAUDE_CODE_SESSION_ID` |
| `codex` | `CODEX_THREAD_ID` is set and not empty | `CODEX_THREAD_ID` |

A function from "what is the value of this variable" (a closure; `core` reads no environment) to the markers. A name is kept only when it is a valid native session ID; otherwise the marker stands without one. The value of a variable is never logged and never part of an error. The Codex row rests on a name found in the Codex binary and on nothing else (`docs/research/agent-hooks.md`); a comment at the row says so and names packet M3-8 as the place where it is confirmed.

### 3. `gitregister hook <name> [arguments]` (cli)

A command of the table, shown in the help as plumbing that Git and the agents call. Names and what each does:

| Call | Reads | Does |
|---|---|---|
| `hook post-commit` | the commit ID of `HEAD`, the worktree, the markers | writes a `commit` event, starts the drain |
| `hook post-rewrite <amend\|rebase>` | pairs `<old> <new>` from standard input, one per line (Git may add a third field; ignore it) | writes `rewrite` events, starts the drain |
| `hook pre-push <remote> <url>` | nothing from standard input (it is closed or drained, never parsed) | writes a `pushed` event. No drain |
| `hook prepare-commit-msg <file> [<source> [<commit>]]` | the markers, `register.trailer` | adds the trailer (§5 below). No event |
| `hook agent <provider>` | one JSON object from standard input | writes a `session` event; starts the drain when the phase is `stop` or `end` |

Rules for all of them:

- **They end with status 0 and print nothing**, on standard output and on standard error, whatever happens: a wrong name, wrong arguments, no repository, no store, an old Git, a full disk, a damaged state file, a closed stream, a panic (install a panic hook that prints nothing and make the exit status 0 there as well). The one exception is `hook --help` and `hook <name> --help`. A failure is one line in the log (§4.5), with an operation name of the source code and a kind of the closed set; no path, no ID from the input, no text.
- **Nothing happens** when the repository has no store (`init` was not run there: the agents' hooks are installed for a user and fire in every directory), or when `state/paused` exists. Both are checked before anything is written, and neither is logged.
- **The repository** is found the way every command finds it, with the hook's environment as it is (§7.1). The worktree is its top directory as an absolute path. A path that is not valid UTF-8 cannot be recorded: log once, do nothing.
- **The time** is the host's clock in whole seconds.
- **The event file** is written with `create_exclusive`; when the name is taken, count up and try again, at most 16 times.
- **Starting the drain** is `spawn_detached` of this binary with the one argument `drain`, with the repository named for the child as §7.1 says. The `drain` command itself is packet M3-5; until then the child ends at once with an error that nobody sees. A failure to start it is logged and changes nothing else: the event is in the queue.
- **Git calls.** Count them: `post-commit` needs the repository and the commit ID of `HEAD`, and should get both from one `git rev-parse`; no hook makes more than two calls, and `prepare-commit-msg` without a marker makes none (it ends before it looks for the repository). No hook checks Git's version (an old Git makes the next command say so; the hooks stay silent), reads the store, lists a directory, or opens a transcript.

### 4. The agents' hook: `hook agent <provider>`

- `<provider>` is `claude-code` or `codex`; any other value does nothing.
- Standard input: at most 1 MiB, one JSON object. More, or anything that is not an object: nothing, one log line. The object can hold the model's last message and other private text: nothing of it is logged or printed, and only the four fields below are read.
- Fields, for both providers: `hook_event_name`, `session_id`, `transcript_path`, `cwd`, all strings. Unknown keys are ignored.

| `hook_event_name` | Event written |
|---|---|
| `SessionStart` | `session`, phase `start` |
| `Stop`, `SubagentStop` | `session`, phase `stop`, for the session in `session_id` (for a sub-agent that is the session that started it; its capture brings the sub-agent's file with it, ARCHITECTURE §5.3) |
| `SessionEnd` | `session`, phase `end` |
| anything else | nothing |

- A missing or null `transcript_path`, a relative one, a `session_id` that is not a valid native ID, or a `cwd` that is not an absolute path: nothing is written, and nothing is logged for a missing transcript (Codex documents that it can be null).
- The repository is the one that contains `cwd`. No repository there, or one without a store: nothing.
- Fixtures: one hand-written input per provider and event under `crates/cli/tests/fixtures/hooks/`, with invented values and with the extra fields the research file lists (so that a test shows they are ignored), and inputs that are damaged in each way named above.

### 5. The trailer: `hook prepare-commit-msg`

Exactly the last paragraph of ARCHITECTURE §5.2 and FORMATS §7:

- Order of checks, cheapest first: the source argument is `message` and the environment's `GIT_EDITOR` is exactly `:` (Git sets that for the hook when it will open no editor; with `git commit -m x -e` the source is `message` too and the file already holds comment lines); a marker names a session; then `register.trailer` is true in the repository's configuration (one Git call, `config --type=bool --get`); then the file.
- The trailer is `Agent-Session: <provider>:<native ID>`. With two markers that name sessions there are two trailers, in provider order.
- The file is the path Git gave, relative to the worktree's top. It is read (at most 1 MiB; a larger message gets no trailer), changed as FORMATS §7 says, and replaced atomically. A file that is a symbolic link is not written. A message that already has this exact trailer line, in any letter case of the name, is not changed. The bytes before the added text are unchanged, also when they are not valid UTF-8; the message ends with exactly one newline after the trailer.
- Where the trailer goes is a pure function in `core` from the message bytes and the trailers to the new bytes, with table tests: an empty message, one line, a body, a last paragraph of trailers, a last paragraph that only looks like one (`Note: this` followed by an ordinary line), no final newline, several final newlines, CRLF line ends (kept), a trailer already there.

### 6. Speed

A test in `crates/cli/tests` (in the manner of the store's measuring tests) runs the built binary 200 times for each Git hook in a temporary repository with a store, and prints median and 95th percentile: `post-commit` with and without a marker, `post-rewrite` with 1 and with 1,000 pairs, `pre-push`, `prepare-commit-msg` without a marker, with a marker and `register.trailer` false, and with the trailer written. It fails above 100 ms at the 95th percentile, a bound that only catches a mistake of kind (the machine that runs the gate is often busy). The report gives the numbers of a run on a quiet machine and compares them with the 20 ms of REQ-NFR-004. If one hook is over, say which part of it costs what (process start, each Git call, the file, the spawn), measured, and do not hide it.

## Files

- `crates/core/src/event.rs` (or a folder), `crates/core/src/marker.rs`, `crates/core/src/trailer.rs`, `crates/core/src/lib.rs` (the `mod` lines), `crates/core/tests/` for them.
- `crates/cli/src/hook.rs` and `crates/cli/src/hook/`, the command table and help, `crates/cli/tests/cli/` and `crates/cli/tests/fixtures/hooks/`.
- `crates/host/`: only if a hook needs something the trait cannot do today (for example reading standard input with a limit, or naming the repository for a detached child). Say in the report what you added and why; add it to the fake as well.
- Nothing in `docs/spec`, `scripts`, `verification`.

## Acceptance

- Every row of the two tables above has a test through the built binary in a temporary repository: the event file that appears (name shape, canonical bytes, decoded value), or that nothing appears. Git's own hooks are wired by hand in these tests (a two-line script in `.git/hooks` that calls the binary), and a real `git commit`, `git commit --amend`, `git rebase` and `git push` to a local bare repository produce the events; the commit, the rebase and the push succeed and print nothing that the hook added.
- The environment inside a hook: a test commits with `GIT_DIR`, `GIT_INDEX_FILE` and `GIT_WORK_TREE` set as Git sets them, from a subdirectory, and in a linked worktree; the event names the right worktree and the events lie under the common directory.
- Fail open, each with a test that the user's command still succeeds and that both streams of the hook are empty: no store; `paused`; the events directory not writable; a full disk (the fake host); the binary called with a wrong hook name and with no arguments; standard input closed; standard input that never ends is not a case (Git closes it), but 16 MiB of pairs is, and ends in bounded time and memory.
- Nothing private in the log: after every failing case above the log holds only lines of the fixed form, and a planted string from the hook's input and from the environment (a fake session ID, a path, a message text) occurs nowhere under `.git` except, for the session ID and paths, in the event file where it belongs.
- The trailer: the table tests of §5, and through real Git: `git commit -m` with the marker and `register.trailer` true has the trailer in the commit; without the marker, with `register.trailer` unset or false, with a marker without a name, with `--amend`, with `git merge`, and with an editor (`GIT_EDITOR=true git commit`) the message is byte for byte what it would be without the hook. A second hook in the chain is M3-6, not here.
- The markers: a table test of `core::marker` (each variable set, empty, set to a value that is no valid ID, both providers at once), and a property that the result is sorted and has one marker per provider at most.
- `scripts/gate fast` is green; the mutation check on the changed files of `core` has no survivor that is not explained.
- The report: the numbers of §6; the Git calls of each hook; every field name you could not confirm; what the hooks do that a reader of §5.1 would not expect.

## Out of scope

- `drain` (M3-5); writing `state/sessions` (the drain does); `init`, `uninstall`, the scripts in `.git/hooks` and the agents' settings files (M3-6); `register.<remote>.auto` and starting `sync` after a push (M4); `pause` and `resume` as commands (M3-6; here only the file is respected).
- Looking for a transcript from a marker's session ID (M3-5 with the adapters' function).
- A real Claude Code or Codex session (M3-8).

## From part a (accepted), for part b

- Part a is `core::event`, `core::marker`, `core::trailer`; its report lists what the hooks call. An event value that exists is always a file the drain accepts, so the hook builds the value and writes `encode()`; when the value cannot be built (a path that is not absolute or not UTF-8, a remote that is not a name), the hook writes nothing.
- `pre-push`: when the user pushes to an address, Git gives the hook that address in the place of the name, and it can hold a password. It is not a remote name, so nothing is written and nothing is logged, and the address is never copied anywhere.
- A marker variable whose value is not UTF-8 counts as not set.
- `post-rewrite` can get many pairs: read standard input in blocks of 256 pairs and write one event for each block, so that memory stays bounded.
- A test with real Git for the editor rule: `git commit -m x -e` with `GIT_EDITOR` set to a script that changes nothing gets no trailer.
