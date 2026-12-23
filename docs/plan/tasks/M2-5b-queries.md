# M2-5b-queries: `link`, `unlink`, `show`, `sessions`, `transcript`

Milestone: M2    Agent: implementer    Depends on: M2-2b-store-hardening, M2-3-cli, M2-3b-cli-fixes, M2-4-import, M2-5a-render-pages (all accepted)

## Goal

After this packet a person who has imported sessions can connect them to commits and read them back: `git register link HEAD my-agent:run_42`, `git register show HEAD`, `git register sessions`, `git register transcript my-agent:run_42 --format html > run.html`, and `git register unlink` when the link was a mistake. Every one of them has `--json`. This is the first point at which the tool is useful by hand, so the output of these five commands is what a new user judges it by: it has to be right, calm and readable.

## Requirements

- REQ-LINK-009: `link` records a `manual` link, `unlink` a void; link after unlink and unlink after link, any number of times.
- REQ-LINK-001, REQ-LINK-003, REQ-LINK-004, REQ-LINK-006: many to many; a link without a transcript; a repeat is a success that writes nothing; queries show one link with its kind and the evidence of all its observations.
- REQ-QUERY-001: `show <rev>…`. REQ-QUERY-005: `sessions` with its filters, `transcript` in four forms with the kind filter. REQ-QUERY-006: `--json` everywhere, stable shapes.
- REQ-CAPTURE-005 (the reading side): a diverged session is shown as diverged, and both captures can be read.
- REQ-NFR-007: a record of a newer format is never read as nothing; the answer says when the commit or session asked about has one.
- REQ-NFR-005: `show HEAD` under 100 ms with 100,000 links (measured here, release build).
- REQ-NFR-006, REQ-NFR-008: errors name operations and paths, never content; everything untrusted is escaped.

Not in this packet, and the output must not pretend otherwise: there is no drain yet (M3), so no command drains first; there are no remotes yet (M4), so the availability of a transcript is `here`, `not here` or `purged` (the words `on <remote>` and `never captured` come with M4, and the JSON field is shaped so that they fit: an object with a `state` word, not a boolean); the lineage fallbacks of REQ-LINEAGE-002/003 come later, so a commit without a link has no sessions, and `show` says "no sessions linked" for it.

Read: ARCHITECTURE §5.7, §7.2, §7.3, §7.5, §7.6; FORMATS §3.1 to §3.3, §4, §5.2; DECISIONS D25, D28; the reports and STATUS notes of M2-2b, M2-3, M2-4-import and M2-5a ("for the queries packet": four notes, each a rule here).

## Design

### How things are named on the command line

- A commit: anything `git rev-parse --verify --end-of-options <rev>^{commit}` resolves in the code repository. `show` takes several, and each may also be a range (`a..b`), expanded with `rev-list` up to 1,000 commits; more is refused with status 2 and the count.
- A session: its session key (`<provider>:<native id>`), its session ID (64 hex digits), or a prefix of the ID of at least 8 hex digits that exactly one session of the ledger has (`link` with a session key needs no known session: a link can come before any capture, REQ-LINK-003; a prefix that fits none or several is status 2, and for several the message lists them, at most 10). A session key is tried first; a provider name is never hex-only by accident, because the key has a colon.

### Core: `core::query` (pure)

The answers as values, so that the rules have table tests without Git and three outputs (text, JSON, later the forge comment) cannot disagree:

- `commit_sessions(part: &Ledger, commit) -> CommitAnswer`: the pairs of the commit that count, each as one logical link per kind (kind, origin, every evidence of its observations, earliest time), the session's state from the ledger (current snapshots, the one shown, diverged, purged, scrubbed), the fields of the shown SessionEntry (provider, model, client, times, counts), `withdrawn` pairs only when asked (`show --withdrawn`), and whether records of a newer format touch this commit or its sessions.
- `session_list(ledger_or_part, filter) -> Vec<SessionRow>` and `session_detail(...)`.
- What only the shell knows comes in as values: which snapshots have content here, the manifest's title, the first prompt.

Use what `Ledger` has (`pairs_of_commit`, `session`, `sessions`, `plan_link`, `plan_unlink`, `unknown_format`); add to `Ledger` only a query for "a record of unknown format among the records of this commit or this session", which STATUS has asked for since M1 (file list below).

### `link <commit> <session>` and `unlink <commit> <session>`

Lock (bounded wait), read the ledger part for the commit and the session, `plan_link` / `plan_unlink`, a `StorePlan::records`, `apply`; `Moved` means read and plan again, at most three times. One line of output: `linked`, `already linked` (nothing written), `linked again` (after a withdrawal), `withdrawn`, `already withdrawn`, and for `unlink` of a pair that was never linked what core's rule says (FORMATS §3.2: the void stands and withdraws what is observed later; say so in the line). The line names the commit (12 digits and its subject line, escaped, when the commit is here) and the session key. `link` to a purged session is allowed and says that the session's content was purged. No store: status 2, "run '<program> init'".

Crash test as in M2-2 and M2-4: stopped at every host call, the next run of the same command leaves the state of an undisturbed run and no second record.

### `show [--withdrawn] [--json] <rev>…`

For each commit, in the order given: a heading line (12 digits, subject), then one block per session:

```
3f786850e387  Fix the parser
  my-agent:run_42   My-Agent m-1   2026-09-29 17:38 UTC   4 steps, 54 s
    link        agent (marker in the committing process; commit command in the transcript)
    transcript  here
    title       Pick up issue 1.
    prompt      Pick up issue 1.
```

This is a sketch, not a specification: make it better, and show me the real output for the cases below. Rules: two links of different kinds between the same two are two `link` lines; evidence is written in words, one phrase per tag of FORMATS §3.1, from one table; a diverged session says so and shows the snapshot that readers show; a purged one shows `transcript  purged` and no title; `title` and `prompt` only when the transcript is here, the prompt cut to 3 lines or 240 bytes with what was left out; a commit with no sessions says "no sessions linked"; a commit or session touched by a record of a newer format says "also recorded by a newer gitregister: update to see everything". Colour only as §7.5 allows. Exit 0 also when nothing is linked.

Reads: one `read_ledger_part` for all commits asked about and the sessions they name (two rounds: commits, then the sessions found), then per session with content here one manifest read, and one transcript read for the first prompt. Measure `show HEAD` with 100,000 links, and `show HEAD` when the linked session has a 30 MiB transcript; if the first prompt costs more than 50 ms there, say where the time goes and what would avoid it (do not build a cache).

### `sessions [--provider <name>] [--path <path>]… [--json] [<range>]`

One line per session, newest first by `ended` (then by session key): key, agent and model, when, steps, how many commits it is linked to, `here` / `not here` / `purged`, `diverged`, and the title when the transcript is here. With `<range>` and/or `--path`: the sessions linked to the commits that `rev-list <range> [-- <path>…]` gives (`HEAD` when only paths are given), up to 10,000 commits (more: status 2 with the count and the advice to narrow the range).

Without a filter it needs every session and, for the link count, every link. Rules for size (ARCHITECTURE §7.2 ceilings): up to the read ceiling it reads the ledger whole (measure 100,000 links: about 1.4 s is known and accepted for a listing; say what you measure); past the ceiling it lists the sessions from the ledger's paths (`Store::ledger_paths`, M2-2b) and the entries of those sessions, leaves the link count out, and says in one line that the ledger is too large to count links. It never fails for size.

### `transcript <session> [--format text|markdown|json|html] [--kind prompt|tool|response]… [--snapshot <id>] [--json]`

`--json` is `--format json`: the AgentSession v1 view of FORMATS §5.2 (`adapters::write_view`). `markdown` and `html` are M2-5a's writers. `text` is new: `render::terminal` writes the session for a terminal, with the same facts and structure as the Markdown page, each untrusted text of several lines printed line by line and indented under a heading of ours, with the rule of §7.5 for every character (colour only for our own words, and only as §7.5 allows). Default format: `text`.

- The transcript is not here: status 2, with what is known from the ledger (the summary form on standard output for `markdown`, `html` and `json`, as M2-5a and §5.2 define it, and status 0 for those, because a summary is an answer; for `text` the facts and a line that the transcript is not in this clone). Decide and show me; the rule must be one sentence.
- Diverged: the snapshot that readers show, and one line on standard error naming the others with `--snapshot <id>` (a prefix of at least 8 digits).
- Purged: status 1, "purged at <time>", nothing else.
- Output is written piece by piece. `output::Answer` holds whole lines today; give it a second kind of body that writes to the output through a function, and keep the rule that a command cannot print by itself: the body gets a writer that only takes what `render` wrote. For the JSON form, characters that §7.5 escapes must not reach a terminal raw inside strings: write them as JSON escapes (surrogate pairs above U+FFFF), as `Safe::json` does since M2-3b. Memory: a 30 MiB transcript must not be held more than once beyond what the reader holds; measure the peak.
- A closed pipe (`| head`) ends quietly with status 0, in the middle of a 30 MiB transcript too.

### One list of characters

Done in M2-3b: `render::terminal::Safe` uses `render::visible`, and `Safe::json` writes surrogate pairs. Build on it; the text form of `transcript` uses the same list.

### Small, from the notes

- One way of quoting a command in messages (quotes, as the CLI does); the host's "not in a Git repository" message uses backticks: `cli::advice` words it, host's text is not changed.
- `import`: the message for `PlanError::TooManySnapshots` (M2-2b), one line in the mapping M2-4 left.
- `init`'s "Next:" lines name `link`/`show` where that helps a first user; `help` lists the commands in the order a new user needs them. Show me the list.

## JSON shapes

Stable and documented: camelCase members, times as RFC 3339 strings, IDs whole, absent facts absent (not null), lists never null, one document per command, `error` on failure (§7.5). Write each shape as an example file under `crates/cli/tests/json/` that a test compares with the real output of a fixed store, and give me the shapes in the report: I put them into FORMATS as the documented interface, and from then on a change to them is a format change.

## Files

May create or change: `crates/core/src/query.rs` or `crates/core/src/query/**`, `crates/core/src/lib.rs` (the module line), `crates/core/src/ledger/**` (only the unknown-format query named above), `crates/core/tests/query*.rs`, `crates/render/src/terminal.rs` or `crates/render/src/terminal/**`, `crates/render/tests/terminal*.rs`, `crates/cli/**`.
Must not change: kernel, the rest of core, adapters, host, the Markdown and HTML writers, specification, vectors, scripts. If a read you need is missing in `Store`, say so under "Needs a decision" and use what is there.

## Acceptance

1. Each rule above has a test that fails when the rule is broken; tests name their requirement. `core::query` has table tests for: one link, two kinds for one pair, the same link observed three times with different evidence, a withdrawn pair (hidden, and shown with `--withdrawn`), link after unlink after link, two sessions for a commit, one session for two commits, a session without any entry (link only), diverged, purged, scrubbed, a record of a newer format on the commit, on the session, and elsewhere (not mentioned).
2. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of `core::query` and of `render::terminal` leaves no surviving mutant, or each is listed with its reason.
3. A session in the report, verbatim from a run in a temporary repository: `init`; `import` of the FORMATS §5.1 example; a commit; `link`; `show HEAD`; `sessions`; `transcript` in each of the four forms (the first 40 lines); `unlink`; `show HEAD`; `show --withdrawn HEAD`; `link` again; each with its exit status, and the same with `--json` for `show` and `sessions`.
4. Hostile strings (the set M2-3 and M2-5a use) in every position that reaches these commands (session key, provider fields, title, prompt, tool name, paths, commit subject, branch names in a range): no control character reaches the output in any form, the JSON still parses to the same values, and the Markdown and HTML tests of M2-5a still pass through the CLI path.
5. Footprint: `show`, `sessions` and `transcript` change no file anywhere and take no lock; `link` and `unlink` change only the store.
6. The measurements named above, with where the time goes.

## Out of scope

`log`, `blame`, `why`, `stats`, `export` (M5 and M6). The drain, hooks and remotes (M3, M4). Lineage fallbacks. Fetching a transcript. A pager.

## From the end-to-end tests (2026-12-23)

`tests/e2e/tests/queries.rs` has 27 black-box tests for `link`, `unlink`, `show`, `sessions` and `transcript`, written from the specification alone. They are the acceptance of this packet beside its own list: run `cargo test -p e2e --test queries` against the built binary, and report each test that still fails with the reason (a difference from the specification is fixed here; a test that asks for something the specification does not say is reported, not bent). `transcript` for a session that was never captured ends with status 2.

