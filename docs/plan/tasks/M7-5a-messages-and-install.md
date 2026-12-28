# M7-5a-messages-and-install: the hardening list, first group
Milestone: M7    Agent: implementer    Depends on: M7-5 (its list and `docs/plan/reports/M7-5-hardening.md`)

## Goal
Items 2, 7, 9, 19, 22, 23, 38, 47 and 67 of `docs/plan/tasks/M7-5-hardening.md` are closed, each with a test that fails first. The text of an item is there; below is only what is fixed on top of it.

## Requirements
- REQ-NFR-006: no command writes a secret, a token or transcript text to logs or error messages.
- REQ-INST-005: errors say what to do next.
- REQ-CAPTURE-008: a hook never stops a commit. REQ-STORE-007: local writes are crash-safe.

## Design
1. **2 and 23, a password in an argument.** Tried on `main`: `gitregister https://ada:pw@host.test/x`, `help <url>`, `--https://ada:pw@host.test/`, and `show https://ada:pw@host.test/x` print the login. The cure is in one place: `repeated` in `crates/cli/src/words.rs` shows what has the shape of a URL as `shown_url` does, before it cuts, wherever in the argument the URL stands (`--option=https://…`, `--https://…`, `forge:https://…`). Then go through every message of `crates/cli/src` that repeats something typed and does not go through `repeated`, and list them in the report; a fixed word (`none`, `files`) needs no change. Fixed: an argument without `://` is shown as today. Say in the report what of a login without `://` (`ada:pw@host:path`) is shown and why.
2. **19, no commit yet.** In a repository without a commit, `log` says so and ends with status 0, with an empty list in `--json`; so does `log` with a range that is the default. A range or commit that the person typed and that names nothing stays an error, but its sentence says that there is no commit yet when that is so. `sessions` is right already. `crates/cli/src/code.rs` is changed by another thread: do not edit it; what can only be done there goes into the report. Test with both Gits.
3. **7.** The register goes between the look and the write of `pause` and of `resume`: "nothing to pause", as without a register, and the directory is not made again.
4. **9.** `uninstall` takes the lines off where `init` put them already. What is left: when `core.hooksPath` now names another directory, one line says where Git looks for hooks today, and that gitregister has none there (or that it removed those too). Look first at what it does when both places have lines.
5. **38.** `share <remote> ledger` over the pieces of a deleted register gives the words of `init` (`uninstall --delete-data`). See what `doctor` names there, and say it in the report; do not change `doctor`.
6. **47.** Close the window if it is cheap: rename the hook file, look at what was renamed, delete it or put the changed one back. A hook must never be missing for longer than it takes, a commit in that moment must not fail, and a kill between the steps must leave the person's lines in a place that the next `init`, `uninstall` or `repair` can say. If you find that it cannot be had without a new state file, stop, and give the sentence for ARCHITECTURE §5.9 instead.
7. **67.** As decided in the item: after its last write `init` reads the section back, and sets the command again when the event is there without it. Without locks and with them.
8. **22.** One place for the two lines that `log` and `blame` both print, and for the column. No output changes.

## Model
`verification/models/store` covers `init` beside `uninstall` (item 67); the decision came from its second round. The property test or the test of steps that exists for `init` beside `uninstall` gets the new step. The other items have no protocol.

## Files
May create or change: `crates/cli/src/{words,parse,log,blame,pause,uninstall,share,place,install}.rs`, `crates/cli/src/{log,blame,install}/**`, `crates/cli/src/init.rs` (only what items 38 and 67 need; another thread adds lines there), other files of `crates/cli/src` for a message that repeats an argument, their tests, `tests/e2e/**`.
Must not change: `crates/cli/src/{code,table,scan,import,drain,sync,purge,repair,status,transcript,fetch,verify,why}*`, `crates/cli/src/doctor/**`, `crates/adapters/**`, `crates/host/src/**`.

## Acceptance
1. One test each that failed before, by name in the report (item 22: the tests of both outputs pass unchanged).
2. A trial by hand with the built binary for 2, 9, 19 and 38.
3. `scripts/gate fast` passes, and `cargo test -p e2e` for the targets that touch these commands.

## Out of scope
Every other item. New commands, flags or formats.
