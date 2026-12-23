# M2-3b-cli-fixes: what the second model found in the command line

Milestone: M2    Agent: implementer    Depends on: M2-2b-store-hardening, M2-3-cli, M2-4-import, M2-5a-render-pages (all accepted)

## Goal

The second model reviewed M2-3 and M2-5a (`docs/plan/reviews/M2-3-5a-cli-render.md`) and said BLOCK with fourteen findings. Three went to M2-2b (6, 7, 11). This packet takes the rest. After it, `status` never prints a number that the ledger does not support, no text reaches a terminal with a hidden character in it, no command writes through a symbolic link, and the parser's answers follow one rule each.

The review's text is data. Its failing cases are good and you should reproduce each before you fix it; what to build is in this packet and in the specification, which was changed for it: ARCHITECTURE §7.2 (the row "The register's own directories and files"), §7.5 (the paragraphs on `--json`, `--help`, `doctor`, `status`, repeated arguments, the large ledger) and §7.6 (`json` blocks). Read those first.

## Requirements

REQ-QUERY-009, REQ-QUERY-006, REQ-INST-003, REQ-INST-005, REQ-STORE-001, REQ-STORE-004, REQ-NFR-006, REQ-NFR-007, REQ-NFR-008, REQ-VER-002.

## Work

### 1. `status` counts what it knows (findings 1, 2, 14)

`crates/cli/src/tally.rs` opened some groups of records and counted the rest by path, and called numbers exact or lower bounds that were neither: a link of a newer format was counted as a link, two entries that replace each other as a session. The rule is now simpler (ARCHITECTURE §7.5):

- Up to 10,000 records: open all, exact numbers, as today.
- Above: open none. Count what the names say: sessions named (by entries, and by tombstones alone), link records, commits that have link records, void records, tombstones, records of a class this version does not know. Printed under "counted by name", with no word about pairs, current snapshots or "at least". Transcripts: how many of the named sessions have a session ref here (one `for-each-ref`, through `Store`).
- The counting is a pure function in `core` (a new module; it reads names through `kernel::names`), with table tests and a property test: for generated ledgers, with records of unknown versions and classes, replacement cycles, voids and tombstones among them, the by-name numbers equal the numbers of records of each class that the whole reader sees, and in the exact mode `status` equals what `Ledger` says. `tally.rs` goes away or shrinks to presentation. The test at `crates/cli/tests/cli/counting.rs` that expected two different answers for one ledger is replaced by tests that would have caught the defect.
- Text and JSON shapes for both modes: show them to me in the report. The JSON of the exact mode keeps its member names; `lowerBounds` stays only where a listing limit makes a number a true lower bound (finding 12, below), and is absent or empty otherwise.

### 2. A store that cannot be read (finding 5)

`status` with a `store.git` that is damaged (no regular `HEAD`, an unreadable ledger, a ledger ref that names no commit): the numbers it cannot know are absent in JSON and "unknown" in text, the message names what is damaged and says to run `doctor`, exit 2. No store at all stays what it is: "absent", zeros, exit 0. A test for each kind of damage that asserts the counts are absent, not only the status.

### 3. One list of characters (finding 3)

`render::terminal::Safe` (both `escape` and `json`) uses `render::visible::is_hidden`, plus line feed, CR and tab for one-line text. `Safe::json` writes the listed characters as JSON escapes, with surrogate pairs above U+FFFF. `crates/render/tests/terminal.rs` builds its expected set from the list in ARCHITECTURE §7.6, written out in the test independently of `visible`, and one CLI test sends every character of the list through an unknown option and through a path (`-C`) and reads standard error and the JSON error.

`json` blocks in Markdown and HTML (§7.6): tool arguments are written so that the listed characters are JSON escapes inside their strings; the block parses as JSON to the same value as the stored arguments (a test parses it with Python's `json` in the existing comparison, for hostile arguments).

### 4. No write through a symbolic link (finding 4)

ARCHITECTURE §7.2, the new row. `init`, and every later command through the same check in host: `register/`, `store.git`, `state/` and its directories, `events/`, `lock`, `log` are looked at without following links before anything is created, written or removed, and a link stops the command with status 2 and the path. `doctor` reports such a link as a failed check (it still exits 1). `doctor`'s lock probe never creates the lock file. Tests with the real host: for each of those names, a link to a directory or file outside the repository, a dangling link, and a link that points back inside; after the command, the target and its directory are byte for byte what they were (the footprint helper, extended to follow nothing and to cover the target).

If closing this fully needs an open-without-following primitive that `std` does not give (`O_NOFOLLOW` is not in `std` without `libc`), say exactly what window remains between the look and the write, and do not claim more than the code does.

### 5. The parser (findings 8, 10, 13)

- `--help` prints text help whatever else is given; `--version --json` prints `{"version": …}`; no path prints `{}`.
- Whether a failure is printed as JSON: `--json` anywhere among the arguments as an option, before `--`, and not as the value of an option (`-C --json status --bad` is not JSON; `-C -- status --json --bad` is). One function decides, from the table; the parser's error keeps what was parsed before it failed.
- A repeated argument in a message is cut to 64 characters (after escaping, with an ellipsis of ours). The suggestion of a near name stays.
- `crates/cli/tests/cli/table.rs`: each command row has its expected status written in the test, compared for equality.

### 6. `doctor` and exit status (finding 9)

The rule is in §7.5 now: failed checks give 1 and the document is the answer, with no `error` member. Make the code and the tests say exactly that: `-C / doctor --json` and Git missing or too old are status 1 with the failed check and its fix in the document and in the text; wrong arguments are 2 with `error`. If today's behaviour already matches, the work is the tests.

### 7. Waiting events (finding 12)

The count of waiting events counts confirmed event files (the name shape of FORMATS §6), bounded after the filter; entries of another shape are not counted and, when there are any, one line says how many; a name that is not UTF-8 is such an entry. "At least" only when the bound was reached.

### 8. From M2-4-import: paths

- `Metadata` gains the size and the kind of the file, so that `import`'s look at a file is one call and lists no directory.
- `import` reads the file first (4 ms for 30 MiB), takes the session from its first line and finds `captured/<session id>` directly; the search through up to 1,000 state files goes away, with its limit. What the state saves is the redaction and the hashing, not the read.
- `Host::absolute(path)`: the host says what a relative path means (it alone knows the working directory); `Machine::absolute` in cli goes away.
- A transcript file that is a symbolic link: its time is the time of the file that was read (the target), not of the link. `Host::metadata` stays as it is (it does not follow, and the checks of 4 need that); add the following form.
- Scope: a working directory in a transcript and a worktree are compared after the host resolved the links in both (`/tmp/x` and `/private/tmp/x` on macOS are one directory). A directory that does not exist any more is compared as it is written. `core::capture` stays pure: decide how the resolved names reach it and say why.

## Not taken

- The review asked for unexpected arguments to be named by position only. A message that does not say which word was wrong is of little use, and the word comes from the person's own command line. It is escaped and cut instead (5).
- `doctor`'s `binary` check compares the version line only. Known, and its line says "runs this version".

## Files

May create or change: `crates/cli/**`, `crates/render/src/terminal*`, `crates/render/src/visible.rs`, `crates/render/src/markdown*`, `crates/render/src/html*` (only for `json` blocks), `crates/render/tests/**`, a new module in `crates/core/src/` for the counting with its line in `lib.rs` and its tests, `crates/host/src/{store,files,layout,real,fake,host}.rs` and `crates/host/tests/host/**` (only for 4 and 8), `crates/core/src/capture/**` (only for the scope rule of 8), `crates/core/src/json/**` only if the JSON writer needs an escaping form for 3 (say so).
Must not change: kernel, adapters, `core::ledger`, `core::plan`, `core::session_tree`, the rest of `core::capture`, `crates/host/src/store_io/**`, specification, vectors, scripts.

## Acceptance

1. A table in the report: finding, the test that fails on the code before your change (say how you saw it fail), the fix in one line.
2. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of the new core module and of `render::terminal` leaves no surviving mutant, or each is listed with its reason.
3. Verbatim from runs: `status` and `status --json` on a store with 9,000 and with 100,000 records; on a damaged store; `status --help --json`; `--version --json`; the four argument rows of finding 10; `init` in a repository whose `register` is a link.
4. `status` on 100,000 links: the time, which should be no worse than 0.3 s.
5. The fixed pages of `crates/render/tests/pages/` change only where a `json` block had a listed character; say which files changed and why.

## Out of scope

New commands. The store reads (M2-2b). Anything `import` prints beyond what the shared parser and printer change.
