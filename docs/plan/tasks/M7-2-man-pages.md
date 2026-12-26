# M7-2-man-pages: man pages from the command table
Milestone: M7    Agent: implementer    Depends on: the last packet that adds a command (M4-5b, M5-10a, M6-2)

## Goal
`git register --help` and `git help register` work: Git opens the man page `git-register` and never starts the binary, so the page must exist. Every command has a page made from the same table that the parser and `--help` read, so the three cannot disagree.

## Requirements
- REQ-INST-005: the binary works as `gitregister …` and as `git register …`; every command has `--help`; errors say what to do next.

## Design
Fixed:
- A pure function in `crates/render` turns the command table (`crates/cli/src/table.rs`, as data that render can take without depending on cli: the cli hands it over) into roff: `git-register.1` (all commands, one line each, the exit statuses 0, 1, 2, the files and the configuration keys) and `git-register-<command>.1` for each command (synopsis, description, options, exit status, examples where the table has them, see also).
- `gitregister help --man <dir>` is not added (no new flag without a requirement). The pages are written at build time by a small binary of the workspace, `crates/cli/src/bin/gitregister-man.rs`, which the flake's package runs in its install phase; the architect wires `flake.nix` (man output under `share/man/man1`).
- Text for a man page that the table does not have yet (a longer description, examples) is added to the table, so `--help` shows it too. No second source of words.
- roff escaping is one function with tests: a backslash, a leading dot or apostrophe, a hyphen that must stay a hyphen (`\-`), no control bytes.

## Files
May create or change: `crates/render/src/man.rs` and its tests, `crates/cli/src/table.rs` (words only, no new command or flag), `crates/cli/src/bin/gitregister-man.rs`, `crates/cli/tests/cli/man.rs`
Must not change: the parser's behaviour, `flake.nix` (say in the report what the install phase must run)

## Acceptance
1. Every command of the table has a page, and a test fails when a command is added without one or a page names a flag the table does not have.
2. `mandoc -T lint` (in the dev shell; if it is missing, say so in the report and the architect adds it) reports no error and no warning for every page.
3. In a directory with the pages on `MANPATH`, `git register --help` and `git help register` show `git-register(1)`; `git register show --help` shows `git-register-show(1)`. Tested with both Gits of the dev shell, with `MANPAGER=cat`.
4. `gitregister show --help` (the binary's own help) is unchanged in what it says.
5. `scripts/gate fast` passes.

## Out of scope
Translations, HTML pages, shell completions.
