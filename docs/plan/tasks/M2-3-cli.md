# M2-3-cli: the command line, `init`, `status`, `doctor`

Milestone: M2    Agent: implementer    Depends on: M2-1-host, M2-2-store-io (both accepted)

## Goal

After this packet `gitregister` is a real command-line program: it parses arguments the same way under both names, explains itself, fails with a message that says what to do, and has its first three commands working in a real repository. Every later command is added to the table this packet builds and inherits its rules.

## Requirements

- REQ-INST-005: works as `gitregister …` and as `git register …`; every command has `--help`; errors say what to do next.
- REQ-INST-003: `doctor` prints one line per check, with a fix for each failure.
- REQ-QUERY-009: `status` answers in one screen (the rows that exist in M2; the others are named below).
- REQ-STORE-001, REQ-STORE-003: `init` creates the store; nothing else in the repository changes.
- REQ-NFR-006, REQ-NFR-008: no content in messages; foreign text is escaped for the terminal.

Read: ARCHITECTURE §4.1, §4.5, §7.1, §7.3, §7.5 (new: commands, output and exit status); DECISIONS D26, D27, D29, D30; the reports of M2-1 and M2-2. The store is read through `register_host::Store` (`ledger_head`, `read_ledger_part`, `read_ledger`); `StoreError::Damaged` carries what the `ledger` check of `doctor` prints. The empty directories under `refs/register/tmp/` that a killed Git can leave are not leftovers for `doctor` (nothing can remove them before M2-6).

## Design

### Arguments (pure, in `cli`)

One table describes every command: its name, a one-line summary, its options (long name, whether it takes a value, summary), its positional arguments and its long help. Parsing, `--help`, `gitregister help [<command>]`, the "nearest known name" for a typing error and the tests all read that table, so help can never disagree with what is accepted. Rules:

- `--name value` and `--name=value`; `--` ends options; an option given twice is an error unless the table says it repeats; no abbreviations of long options; no short options except `-h`.
- Arguments are `OsString`. A value that must be text (a session key, a remote name) and is not valid UTF-8 is refused with status 2; a path may be any bytes.
- Global options before or after the command: `--help`, `--version`, `-C <dir>` (as Git: run as if started there), `--json` only on commands whose row says so.
- `gitregister`, `gitregister --help` and `gitregister help` print the command list in one screen (under 40 lines, lines under 80 columns: a test measures it). `--version` prints `gitregister <version>`.
- Commands that later packets add appear in the table only when they exist. There is no hidden or unfinished command.

The parser returns a value (which command, which options) or a usage error; it does no I/O. Property test: for generated argument lists it never panics, and everything it accepts round-trips (the parsed value printed back as arguments parses to the same value).

### Running a command

`main` builds the real host, calls `run(host, arguments, out, err) -> exit status`, and maps a closed pipe to 0. `run` is what the tests call, with the real host in a temporary repository or with the fake. Exit statuses and output rules are those of ARCHITECTURE §7.5; a table test covers each row there (unknown command, unknown option with a near name, not a repository, no store yet, Git too old through a fake, closed pipe).

Terminal escaping lives in `render` (`render::terminal`): one function that every foreign text passes through, as §7.5 defines it, and a small type for "text that is safe to print" so that a message cannot be built from an unescaped foreign string by mistake. Property test: the output never contains a control character, an escape, a C1 character or a bidirectional formatting character, and text without any of those is unchanged. Colour: the three conditions of §7.5, decided once from the host's environment and whether standard output is a terminal (the host gains nothing for this: `std::io::IsTerminal` is called in `main` and passed in).

### `init`

Creates the store (`ensure_store` of M2-1) and prints what exists now: the store's path, the object format, and the two things a new user needs next (`gitregister import`, `gitregister status`), in at most six lines. Run again, it changes nothing and says that the store is already there. It never touches hooks, configuration or agent settings in this packet (REQ-INST-001 and 002 are M3; the help text of `init` describes only what it does today). In a bare repository it works. Outside a repository: status 2, "not a Git repository" and the directory, escaped.

### `status`

One screen, plain text, and `--json` with the same facts. Rows in this packet:

| Row | Source |
|---|---|
| store | absent ("run `gitregister init`"), or its path and object format |
| capture | on, or paused (`state/paused`); "no agent hooks installed" until M3 adds them |
| recorded | number of sessions (with at least one current snapshot), of sessions without local transcript, of linked pairs (not withdrawn), of withdrawn pairs; "N records of a newer format" when not zero |
| waiting | number of event files, and of failed ones (both zero until M3; the row is there) |
| last failure | the newest error entry of the log: time, operation, kind of error; never free text |
| disk | bytes used by `register/` (walked through the host, bounded: say "more than …" past a ceiling rather than walk without end) |

Rows for remotes and agents come in M3 and M4 and are not printed as empty rows now. `status` reads; it takes no lock and writes nothing, not even a cache. With 100,000 links it must not read every record: say in the report what it reads and how long it takes on the fixture of M2-2; if the counts need the `index/` cache to be fast, say so under "Needs a decision" rather than building the cache here.

### `doctor`

One line per check: `ok`, `warn` or `fail`, the check's name, and for anything but `ok` a second, indented line with the fix (a command to run, or what to change). Exit 1 if any check fails; warnings alone exit 0. `--json` gives the same list. Checks in this packet:

| Check | Fails or warns when |
|---|---|
| git | not found (fail); older than 2.34 (fail); older than 2.38 (warn: `safe.directory` on the command line is ignored, DECISIONS D27); older than 2.45 (warn: partial clones, §7.3) |
| repository | not a repository (fail, and the remaining checks are skipped, each printed as `skip`) |
| store | absent (warn, fix `gitregister init`); present but not a bare repository of the code repository's object format (fail); a `format` this version does not know (fail, "update gitregister") |
| permissions | `register/` readable or writable by others (warn, with the `chmod` to run) |
| lock | the filesystem has no advisory locks (warn, D26); held right now (ok, says so) |
| leftovers | refs under `refs/register/tmp/`, `fast_import_crash_*` files, temporary files of an interrupted write (warn, fix `gitregister repair`; `repair` itself is M2-6) |
| objects | more than about 6,700 loose objects in the store, counted as Git does it (the files of `objects/17` times 256) (warn, fix `gitregister repair`, which packs; DECISIONS D30) |
| ledger | `refs/register/ledger` does not resolve to a commit with a readable tree (fail, fix `gitregister verify`) |
| binary | `git register` on `PATH` is not this binary, or not found (warn, with what to add) |

Each check is a function from facts to a result, tested alone with facts for every outcome; one test per check also produces the state for real (an old Git through the fake, the rest in a temporary repository) and reads the line.

## Files

May create or change: `crates/cli/**`, `crates/render/src/terminal.rs`, `crates/render/src/lib.rs` (the module line), `crates/render/tests/terminal*.rs`.
Must not change: kernel, core, adapters, serve; `crates/host/**` (if a check needs a fact the host cannot give, say so under "Needs a decision"); specification, vectors, scripts.

## Acceptance

1. Every rule above has a test that fails when the rule is broken; the tests name their requirement.
2. `scripts/gate fast` prints `RESULT: PASS`; `nix build` gives a binary whose `gitregister --help`, `git-register --help` and, with it on `PATH`, `git register --help` print the same list (say how you checked the third).
3. In a new temporary repository: `init`, `init` again, `status`, `doctor` run with the outputs shown in the report, and the footprint helper of M2-1 finds no change outside `register/`.
4. No output of any test contains a byte of a planted control sequence (a repository in a directory whose name holds an escape sequence and a newline is one of the cases).
5. Mutation testing of the argument parser and of `render::terminal` leaves no surviving mutant, or each is listed with its reason.

## Out of scope

Hooks and agent settings (M3). `import`, `link`, `show` and every other command (M2-4 onwards). Remotes in `status` (M4). `repair` and `verify` themselves (M2-6). Shell completion, man pages, configuration commands (no requirement asks for them).

## Changed while running (2026-12-23)

Three questions from the implementer, answered by message; this is the record.

1. `doctor`, check `lock`: when `register/lock` exists, `doctor` calls `try_lock` and, on `Held`, `unlock` at once. `Busy` is ok ("held right now"), `Unsupported` is the warning. When the file does not exist it makes no call and prints ok ("not used yet"). `status` takes no lock.
2. `doctor`, check `permissions`: the packet's file list gains, in `crates/host`, exactly one trait method, `Host::metadata(path) -> Result<Metadata, HostError>` with `Metadata { mode, modified }` (permission bits; modification time in nanoseconds since 1970; the file itself, a symbolic link not followed), in the real host, the fake and the test wrappers, with a contract test.
3. `git register --help`: Git turns it into `git help register` and opens a man page; the binary is not started. `git register -h`, `git register help [<command>]` and `git register <command> --help` reach it. One test states this as it is; man pages are M7 (ROADMAP).
