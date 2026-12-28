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
May create or change: `crates/core/src/stats.rs`, `crates/core/src/patch.rs`, `crates/core/src/agent_trace.rs`, `crates/core/src/lib.rs`, `crates/cli/src/stats.rs`, `crates/cli/src/export.rs`, `crates/cli/src/code.rs`, `crates/host/src/code_commands.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/{stats,export}.rs`, `docs/plan/reports/M5-8-stats-export.md`. For round 3: `crates/host/src/environment.rs` (point 4 alone), and the file that holds the function by which `sync` reads a session's `private` mark (a `pub` at most, point 7).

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

## Round 3, after the audit (2026-12-27)
The audit: `docs/plan/reviews/M5-8-audit.md`, FIX (narrow). Decided: DECISIONS D97; FORMATS §9 and ARCHITECTURE §5.7 `export` are changed today, read them again. Nothing here is a protocol: no model.
1. **Binary is by content alone** (D97 point 1, finding 1). No attribute and no setting takes a file out of a record. How you ask Git is yours; one way is to ask again with `--text` for the paths that Git called binary and whose two sides have no NUL byte in their first 8,000 bytes (read with a limit), another may be better. The limit of 64 MiB holds for what is read in all. Tests with both Gits: the auditor's trial (`*.lock -diff` in a later commit); `binary`; an uncommitted `.gitattributes`; `info/attributes`; the user's `core.attributesFile`; a driver with `diff.<name>.binary`; a file with a NUL byte and no attribute stays out; a file with a NUL byte and the attribute `diff` stays out; for each text case `why` of a line and the record name the same session. If one of the two Gits cannot be made to give these lines, stop and say so: the text of §9 is then changed, the code is not bent.
2. **Failures in a row** (D97 point 2, finding 2). A success starts the count again. The note tells how many commits Git could not give and how many it was not asked for; FORMATS §9 has the words for `patchNotRead`. The same for `stats`. Test: the auditor's trial at a size the fast gate can carry (a clone with `--filter=blob:limit`, unreadable commits scattered among readable ones, more than 25 of them): exactly the unreadable ones have `patchNotRead`; and a clone in which nothing can be read ends its asking at the limit and says so.
3. **A true root is not a shallow end** (finding 5): by the clone's own list of the commits where its history ends, for `export` and `stats`. At a real shallow end the note does not advise `git show`; it says that the clone is shallow.
4. **`GIT_DIFF_OPTS`** (finding 6) does not reach Git from `for_code`. A host test, and an e2e test of `export` with `GIT_DIFF_OPTS=-u3`.
5. **A register over its limit is tried once a run** (finding 4), not for every 100 commits. Say the auditor's measurement again afterwards (1,000,004 files, 50 and 500 linked commits: time and peak memory), on the Mac alone.
6. **Tests for the ten breaks** of finding 3: 07, 15, 17, 18, 19, 20, 21, 22, 24, 28. Each test fails with its break put back: say that you tried it, break by break. One that cannot be written without a hook into the code: say which and why, and do not add the hook.
7. **A private session is not exported** (D97 point 3). The mark is read by the function that `sync` uses, called and not copied; a sub-session goes with its root. Tests (e2e): the output before `private` names the session, the output after has neither its key nor its ID in any byte, its lines are `unknown`, a commit whose only link is that session's has no record, `timestamp` and `tool` come from the links that are left, standard error says how many sessions were left out and names none, `allow` brings it back, a session that a private one started is left out with it, and what `stats` and `why` print is the same before and after. The help page of `export` says it in one line (the table's limits hold).
8. Report on top of the report file. The Linux gate is run alone: `scripts/remote` now waits for its turn on the build machine, so start it and wait. If one of the two tests outside the packet fails again, say the name and the count of tries; they are not yours to change.
9. **Two widenings of the file list, asked by the implementer (2026-12-27, yes to both).** (a) For point 7: the body of `Run::states` in `crates/cli/src/sync/there.rs` becomes a free public function that `Run::states` calls, and `crates/cli/src/sync/mod.rs` makes it reachable; `sync` behaves as before and none of its tests changes. (b) For point 1: the patch is asked of the store, with the code repository's objects as alternates, as the three commands of `fetch` that see both; `-c core.attributesFile=/dev/null`; and `GIT_ATTR_NOSYSTEM=1` in `for_store` of `crates/host/src/environment.rs`. Shown also: `attr.tree` in the user's configuration, `GIT_ATTR_SOURCE` in the environment, an `info/attributes` in the store and a `.gitattributes` in the tree that the store's `HEAD` names change no record, with both Gits; a clone without blobs and a shallow clone give the records of points 2 and 3, and Git contacts no remote. ARCHITECTURE §7.1 gets the fourth command at landing.

## Round 4: a fresh pass from the checkpoint (2026-12-28)
The owner's rule since today: a complex change is not only reviewed; a fresh agent takes it over from the point where the last one said "done", looks for what is wrong or weak, and corrects it (three passes at most). The checkpoint is the commit "M5-8: merge the paused work on stats and export (round 3) onto main".

1. Read the code of the packet as if somebody else will be blamed for it, against FORMATS §8 `stats`, §9, ARCHITECTURE §5.7 and D97. Find faults by trying: the built program in `mktemp -d` repositories, with both Gits and both object formats. Correct what you find, each with a test that failed before.
2. Improve what is needlessly hard to read or repeated, where that is safe. No new behaviour without a requirement.
3. Decided, do not open again: `-c attr.tree=` stays; a session with its own `allow` below a private one is exported when it has a link of its own; more than 100 sessions above one count as private; an `info/attributes` inside the store is a known gap; `export.rs` may stay a little under 400 lines as it is.
4. "I found nothing of weight" is a good result if it is true: say what you tried. Do not change code to have something to show.
5. The file list is that of the rounds before, and every file that this packet already changed. The report gets a part "Round 4" at its top.

## Round 5: the last fresh pass (2026-12-28)
As round 4, from the commit "Merge main into M5-8: the marks of the sessions are read in one place" (`forge comment` has landed, and `crates/cli/src/marks.rs` reads the marks for all). Round 4 found three faults that a user can meet, one of them about private sessions, so the packet gets the third and last pass. After it nobody but the architect's reading and the checks looks at the code: leave it finished. Points 1 to 5 of round 4 hold, with "Round 5" for the part of the report. Begin where round 4 looked least:

1. **Private sessions.** Go through every way by which the key, the ID or the text of a session that is private here, or that goes with one, can get into a record or onto standard error: the commit's own links, sessions that others started or that started others, sessions merged from another clone, a register too large to be read whole (`is_whole` is false), a mark that is set or taken back while `export` runs, tombstones and voids. A generated history that is checked for this is worth more than cases by hand.
2. **`forge comment` and `export` both ask who is private, each in its own way** (`forge/comment/private.rs`, `export/private.rs`). They must differ only in what D97 says ("held back by default" is exported). Show that they agree on the rest with a test, or correct the one that is wrong. Join them only if the result is clearly simpler; `forge comment` keeps its behaviour and its tests.
3. **`why` was taken apart for this packet** (`why.rs`, `why/search.rs`, `why/sessions.rs`, `why/tree.rs`). Compare it with `origin/main` for a change of behaviour, in what it prints, how it ends and how long it takes.
4. When `export` ends midway with status 2, it says only what went wrong, not what it left out until then. The records before that were already given, so the notes belong to them: print them too. A pipe that was closed (`| head -1`) stays quiet.
5. **Cost.** A history of some 20,000 commits with a few thousand sessions, and a commit that adds 100,000 lines: how long, how much memory, and whether anything grows with the square of something. Correct only what a person would notice.

## Out of scope
Importing Agent Trace records. Other formats.
