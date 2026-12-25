# M6-5-hooks-antigravity: Antigravity is captured by itself, and foreign callers are ignored

Milestone: M6    Agent: implementer    Depends on: M6-4-adapter-antigravity, M3-6d-hand-calls (the installer as it stands after its review), M3-7a-rewrites (the hook and drain code as it stands after it).

## Goal

After `git register init`, a conversation in Antigravity is captured and linked without a step of the user, as Claude Code's and Codex's are; and a hook that `init` wrote for Claude Code records nothing when Grok Build runs it.

## Requirements

- REQ-CAPTURE-004: Antigravity sessions are captured automatically; a hook that gitregister wrote for one agent records nothing when another program runs it.
- REQ-INST-002: the agents' hook files are changed as text, and `uninstall --agents` gives them back.
- REQ-CAPTURE-008: capture and hooks fail open.
- REQ-CAPTURE-009: a hook only records a small event and returns.

## Design

Fixed: ARCHITECTURE §5.2 "Agent hooks", the two bullets on Antigravity and on a hook that another program runs; DECISIONS D60 points 2, 3 and 5; `docs/research/more-agents.md`.

- **Installer.** A third agent file, `~/.gemini/config/hooks.json` (no variable moves it as far as is known: say what you found in the program's guide under `~/.gemini/antigravity-cli/builtin/skills/agy-customizations/docs/`, which you may read; it is the vendor's text, not a conversation). Its shape differs from the two others: the top level maps a name to `{ "SessionStart": [handler], "Stop": [handler] }`, and ours is the member `gitregister`. All rules of the existing installer hold: the file is changed as text and every other byte stays, a file that is no object, a symbolic link or not writable is left alone with the lines to add by hand, a second `init` changes nothing, `uninstall --agents` removes the member and nothing else, a file that `init` created is `{}` afterwards. A member `gitregister` that no version of `init` writes is left alone and reported.
- **The command** is the shape of the others, with two differences: it ends by printing `{}` on every path (binary found, missing, failing), and it has a `timeout` of 5 beside it. Its status is always 0.
- **`gitregister hook agent antigravity`** reads the input with keys in camel case (`conversationId`, `transcriptPath`, `workspacePaths`; `terminationReason` is not needed). It records the event in each of the first eight `workspacePaths` that is an absolute path inside a repository with a store, with that path as the session's directory. An input without a valid `conversationId`, or with no such path, records nothing. It runs no Git command more than the hook for Claude Code does for one repository, times the number of paths; state the cost you measured for one path and for eight.
- **Drain.** A session of the provider `antigravity` is read by the reader of M6-4 with the ID and the directory of its event. Where `transcript_full.jsonl` lies beside the named file, that one is read. A commit is linked by `tool-commit` and `files`; `core`'s table of markers gets no row for Antigravity (D60, Open).
- **`scan`** (if M3-7b has landed when you start; otherwise leave a line in the report): no folder is read for Antigravity, and `scan` says in one line that its sessions are found through hooks only.
- **Foreign callers.** `gitregister hook agent claude-code` records nothing when its input has the key `cursor_version`, or its environment has `CURSOR_VERSION` or `GROK_HOOK_EVENT`. One place decides this, and one table says for each provider which keys and variables mark a foreign caller. `doctor` gets the line of ARCHITECTURE §5.2 when `~/.cursor` or `~/.grok` exists.
- `doctor` and `status` name Antigravity's hooks as they name the others.

Added on 2026-12-24 (report of M6-4): what the adapter packet left for this one. `drain::facts::Reader` becomes `fn(format: &str, given: capture::Given<'_>, transcript: &Redacted) -> Option<Stated>`, `SessionFacts::read` passes `given` and the drain's `stated` calls `facts_known`; `format_of` in `crates/cli/src/drain/places.rs` knows `antigravity`; `Source` carries the directory of the event so that `prepare` fills `Given.directory`; the drain calls `header_known` and `is_excluded_known` (the old `is_excluded` answers no for every Antigravity file). The ID and the directory from the hook do not pass through redaction as the file does: a `conversationId` is accepted only when it is a UUID, and the directory only as a path that the kernel's limits allow. Whether Antigravity has a directory of its own for the neutral scope of the drain is decided here: none is named until a source says where it is.

Added on 2026-12-25 (report of M6-4 round 3): two more. A file with too many entries (`AdapterError::TooManyEntries`) must reach the drain as a file with too many lines does, with that reason: today `read::facts` gives `None` for it, and `prepare` would report a name that redaction changed, which is the wrong reason. And the drain brings the hook's `conversationId` into lower case before it makes the key (FORMATS §5.5), or one conversation gets two keys, one from the hook and one from an import of its folder. A test for each.

## Files

May create or change: the installer's modules in `crates/core` and `crates/cli` that know the agents' files, the hook command for agents, the drain's choice of reader, `doctor`, their tests, `tests/e2e` only if a stand-in agent there needs a third kind, `docs/plan/reports/M6-5-hooks-antigravity.md`.
Must not change: `crates/adapters` beyond a fix that a test of yours proves necessary (say so), the link rules in `crates/core`, the Git hooks.

## Acceptance

1. `scripts/gate fast` passes.
2. Installer tests for the new file: created, added to a file with other named hooks (bytes around stay), second `init`, `uninstall --agents` byte for byte, a foreign member `gitregister`, a file that is an array, a symbolic link.
3. The installed command, run by `sh`, `bash`, `dash` and `zsh` with the binary present, missing and failing: prints exactly `{}` and a line end, status 0, within its time limit.
4. A test with a stand-in for Antigravity: `SessionStart`, a transcript that grows, a commit made by its `run_command`, `Stop`; afterwards `show` gives the commit an `agent` link with `tool-commit` to `antigravity:<id>`. The same with two `workspacePaths` in two repositories: each has the session, each links only its own commit.
5. Foreign callers: the Claude hook with an input that has `cursor_version`, with `CURSOR_VERSION` set, with `GROK_HOOK_EVENT` set, and with the terminal program's camel-case input: nothing is queued, status 0, nothing printed; with none of these the event is queued as before.
6. A hand trial is the architect's; leave the commands for it in the report (scratch `HOME`, never the user's files).
7. Mutation testing of what you added: no survivor outside the accepted list.

## Round 3 (2026-12-25, audit of rounds 1 and 2: FIX, one MAJOR)

The specification for this round is in the work copy `.work/m65` (it lands with the packet): ARCHITECTURE §7.1 ("An agent's hook is different for the paths that the agent's input names"), §5.3 step 3 ("The scope of a session only ever goes from `repo` to `mixed`"), the paragraph on `register.exclude` ("A name that is not absolute is tried from every directory"), FORMATS §6 `session-state`.

1. MAJOR (F1), for every agent's hook, not Antigravity's alone: a path that the agent's input names (`cwd`, a workspace path) is looked up in that directory without the variables of `git rev-parse --local-env-vars`. Today `crates/host/src/discover.rs` `ask` keeps the environment, so with `GIT_DIR` set (Git sets it for a `!` alias and for the editor of `git commit` in a linked worktree) every path answers with one repository: `[wt, z]` is `repo`, `[b]` alone is recorded in `a`. The Git hooks keep the environment as before. The drain that the hook starts gets the `GIT_DIR` and `GIT_WORK_TREE` of what this lookup found, never a foreign directory as work tree. Tests, both Gits: the auditor's cases (a stand-in started through `git -C wt -c alias.x='!...' x` with `[wt, z]`, `[z, wt]`, `[wt, b]`; `GIT_DIR=a/.git` exported with `[a, b]`, `[a, plain folder]`, `[b]` alone, for Antigravity and for Claude Code); `discover::a_hook_goes_back_to_a_place_that_it_looked_at` no longer expects that every lookup is the repository of `GIT_DIR`; a Git hook (`post-commit` in a linked worktree with `GIT_DIR` set by Git) finds what it found before.
2. F4: when the state says `outside` and the current snapshot is `repo`, the drain makes a new snapshot, also with an unchanged transcript. Never the other way. A state file that is there and cannot be read counts, for an agent whose hook can say `outside`, as one that said it. Tests: `Stop [a]`, drain, `Stop [a, b]` with the same transcript, drain: the current snapshot is `mixed`, and a third drain makes nothing; a damaged state file, then an event without the key: `mixed`.
3. F2: a name that is not absolute is tried against `register.exclude` from every directory of the session's state; one match excludes. Test: workspace `[a, a/private]` in both orders with `register.exclude=private` and an `edit_file` of `x`: excluded. Say in the report what else uses "the first directory" (`state.directories().next()`), and what it decides there.
4. F5: the tests and the report cite the requirement of the link kinds they check, not REQ-LINK-005 (the trailer; Antigravity has no known mark, D60, so no trailer is written for it: one test says so).
Not in this round: the time limit for lookups (M7-5 item 24); the input over the size limit (a known limit, ARCHITECTURE §5.3).

## Out of scope

A real run of Antigravity (needs the owner). Adapters for Cursor, Grok Build and OpenCode. The documentation page on the generic format for other agents (M7).
