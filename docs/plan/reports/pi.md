# Pi support

The request covers Pi as an agent, including native import, capture after installation, commit attribution and removal. The [user guide](../../pi.md) covers setup and use.

## For the architect

Proposed additions to the capture and install contracts in PRODUCT.md, the transcript table in FORMATS.md and the hook and path rules in ARCHITECTURE.md follow.

### Capture and install

REQ-CAPTURE-003, REQ-CAPTURE-004, REQ-INST-002 and REQ-INST-004 cover Pi. The agent name is `pi`. The agent home defaults to `~/.pi/agent`, with `PI_CODING_AGENT_DIR` as an override. Pi discovers `extensions/gitregister.js` in this directory. gitregister creates this file or updates an exact copy of its template with an older executable path. It removes only an exact copy on `uninstall --agents`. The path and program can be checked by `doctor`. Pi can disable extensions independently.

### Native transcript format

The format name is `pi-jsonl`. The first line identifies a Pi session by `type` equal to `session` and string fields `id`, `timestamp` and `cwd`. The key is `pi:<id>` with the usual native ID limits. The file version is 1, 2 or 3. An omitted version means 1. The reader refuses a newer version. The version describes the file, so it does not supply an agent version.

The view follows file order across branches. It shows user and assistant text and each assistant tool call. A call pairs by ID with a subsequent tool result before the next user or assistant message. A result supplies the end time, status and text. A result can also report nested calls with individual status and arguments. The containing call supplies their time interval. Confirmed successful `edit` and `write` paths provide file evidence. Exclusion checks attempted paths, including failed writes and copied history. The reader recognises `bash` and `powershell` as shell tools. It ignores direct user shell commands as agent evidence.

A session name comes from `session_info` or the first prompt. The last responding model takes precedence over a model selection. Reported token totals take precedence over summing input, output and both cache counters. The reader also counts usage in tool results, context summaries and usage records. Text that is absent from the view, such as thinking and system messages, can still be present in the stored redacted file.

A file with `parentSession` can include history copied from a different checkout. Its scope is mixed. The view and link evidence omit messages dated before the new header and undated messages in such files. A fork does not establish a sub-agent relationship. Incomplete nested calls or edits with an unknown home also make scope mixed.

### Hooks and paths

The extension reports the session ID, absolute file path, directory and phase to `hook agent pi` for `session_start`, `agent_end` and `session_shutdown` when the session file exists. The phases use the existing start, stop and end events. An ephemeral or unused session creates no file.

Pi supplies `PI_SESSION_FILE` and `PI_SESSION_ID` to its shell tools. A valid pair supplies `env:pi` evidence and is eligible for the opt-in trailer. The Git hook queues a start event with the absolute path and a commit event together. The drain checks the path and session identity. It never searches by a Pi ID alone because custom IDs can recur across projects. The register still requires unique session keys within a repository.

A file must resolve below an agent home's `sessions` folder or be a direct child of the configured `PI_CODING_AGENT_SESSION_DIR`. A hook cannot add a trusted directory. Other files require explicit import.

The queue, drain, ledger and sharing protocols use existing events and records. The new reader adds no dependencies to the Rust workspace.

### Upstream references

The [session format](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/session-format.md), [message types](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/message-types.md), [extensions](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/extensions.md) and [shell environment](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/environment-variables.md) describe the inputs used here.

## Verification

The focused Rust runs passed 305 tests. These include the Pi reader and end-to-end cases, agent directories, marker handling, installation, doctor, hooks and a regression check for attribution.

- All four Pi end-to-end tests failed against the original binary from `c90b674` and passed against the changed binary. The tests also passed on three repeat runs. They cover import, redaction, a growing session, agent hooks, an exact-path commit marker with another project using the same ID, failed edits, the folder boundary and mixed scope for forks.
- Pi 1.12.0 ran offline with its SDK's scripted provider and an isolated home. The real extension loader, session manager, write tool and bash tool handled two prompts and a Git commit. The check asserted redaction, lookup by Pi key, `env:pi`, the opt-in trailer, `verify` and removal of the extension. It also ran an unused session and an in-memory session. No external model service was involved.
- The reader's 11 tests include 2,000 generated sequences. In an isolated copy, changing successful edit recognition to `status != Status::Success` failed `exclusions_see_every_attempt_but_only_confirmed_edits_link`. The test passed on the submitted code. Removing the exact byte comparison for extension ownership failed `even_a_different_spelling_of_the_same_path_is_not_ours`.
- Workspace Clippy with warnings denied, formatting, dependency checks, source checks, verification perimeter, requirement trace and shell lint passed. The checks used the pinned Nix tools on Linux. The focused test build ran without optimization or debug symbols.
- The fast gate timed out checking the unchanged `verification/models/comment/Comment.tla` with `Comment.cfg` at 180 seconds. The termination check `Comment.ends.cfg` passed with 14,386 distinct states. The remaining model sweep was stopped after the timeout. The full workspace suite and macOS remain unverified.
