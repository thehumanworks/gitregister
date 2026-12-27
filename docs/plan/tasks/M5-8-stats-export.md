# M5-8-stats-export: `stats` and `export --format agent-trace`
Milestone: M5    Agent: implementer    Depends on: M5-7-why

## Goal
`git register stats [<range>]` counts linked commits by provider, author and path. `git register export --format agent-trace [<range>]` writes Agent Trace records that claim no more than `why` could show.

## Requirements
- REQ-QUERY-008: linked commits and the paths they touch, by author and by provider, with the sentence that a link is not proof of authorship.
- REQ-QUERY-007: Agent Trace records for a commit range.
- REQ-PRIV-005: no free text of a transcript leaves through a record.

## Design
ARCHITECTURE §5.7 `stats` and `export`, FORMATS §8 `stats`, FORMATS §9 (the mapping is the contract, key by key), DECISIONS D53 points 5 to 7, `docs/research/prior-art.md` section 3.

Fixed:
1. `stats`: one walk in pieces as `log`; paths from `diff-tree` with names only, against the first parent, merges without paths; counting is a pure function in core over plain values, so that its ordering rule (FORMATS §8) has a unit test.
2. `export`: the added lines of a commit come from `diff-tree -p` against the first parent with no context; the patch is untrusted input, parsed by a pure function with limits (a patch of at most the host's answer limit; a commit over it gets a record with `files` empty and `metadata.gitregister.patchNotRead` true: add that key to FORMATS §9's metadata row in your report as a proposal, do not edit the specification). Runs of added lines are matched with `core::written` (M5-7).
3. The record's bytes: keys in the order of FORMATS §9, one record a line, UTF-8, a path that is not UTF-8 written with the replacement character and `metadata.gitregister.pathNotUtf8` true (same note as above).
4. `--format` is required and has one value today; another value is status 2 with the list. No `--json` (the output is JSON already): `export --json` is refused with a sentence that says so.
5. Transcripts are read only for commits whose linked sessions have one here; nothing is fetched.

## Files
May create or change: `crates/core/src/stats.rs`, `crates/core/src/patch.rs`, `crates/core/src/agent_trace.rs`, `crates/core/src/lib.rs`, `crates/cli/src/stats.rs`, `crates/cli/src/export.rs`, `crates/cli/src/code.rs`, `crates/host/src/code_commands.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/{stats,export}.rs`, `docs/plan/reports/M5-8-stats-export.md`.

## Acceptance
1. A reference record: for a fixed small repository made in the test (fixed dates and identities, so fixed commit IDs on both object formats), the exported lines are compared whole with a file in `tests/e2e/fixtures/`, and the `id` is recomputed in the test from the rule of FORMATS §9 with an independent few lines.
2. e2e: lines an agent wrote are `ai` with the model ID; lines of the same commit that no call holds are `unknown`; a commit whose session has no transcript here has only `unknown`; no record has `human`; no record holds a title or prompt (the test searches the output for the fixture's prompt text).
3. e2e: a binary file, a deletion, a pure rename, a root commit, a merge, a file without a final line end.
4. The patch parser: a property test (any bytes, no panic) and every patch of the suite's fixtures.
5. `stats`: text and `--json` compared whole for a history with two authors, two providers, a merge and 25 top-level directories (the twenty-first is in `otherPaths`).
6. Footprint for both. `scripts/gate fast` and the e2e package pass.

## After round 1 (2026-12-27)
Reported `partial`; the patch is `.work/_architect/m58-r1.patch`. Decided:
1. `tests/e2e/tests/commands.rs`: `(&["statsu"], "status")` becomes `(&["statsu"], "stats")`. That one line is on the file list now.
2. **A started session can own a run**, as in `why` (FORMATS §9, changed today): the sessions looked at are the linked ones and those they started, by the very function that `why` uses if it can be reached without copying it (the two files that repeat parts of `why` may be joined with it: `crates/cli/src/why/**` is on the list for that, with no change of what `why` prints, which its tests hold). Such a session's conversation has its own `url`; `metadata.gitregister.startedSessions` names it and the session that started it. A started session whose own pair with the commit was withdrawn is not looked at. e2e: a sub-agent's lines are `ai` with that session's `url` and model, `startedSessions` has it, and `why` of one of those lines names the same session.
3. FORMATS §9 has your proposals as written there: `patchNotRead`, `pathNotUtf8`, `tool` without `version`, the session that began last, the path of a call. The limit of 64 MiB for a patch is taken.
4. The two equivalent mutants go into `verification/mutants-accepted.txt` at landing (the architect's file).
5. ARCHITECTURE §7.1 and §7.5 get the two `diff-tree` forms and the two commands at landing.
6. Report on top of the report file: what changed, the tables again where a number changed, the gate on Linux after the last edit, the whole e2e package on both.

## Out of scope
Importing Agent Trace records. Other formats.
