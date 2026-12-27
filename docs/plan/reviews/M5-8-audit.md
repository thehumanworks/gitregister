# Audit of M5-8 (`stats`, `export`), rounds 1 and 2

Date: 2026-12-27. Auditor: `spec-auditor` (read-only; the architect saved this text). Audited: `.work/_architect/m58-r2.patch` on `e10139f`, in a clean clone of the auditor's own.

VERDICT: **FIX** (narrow)

- **Sound:** the mapping of FORMATS §9, the privacy side and the shared `why` module.
- **To fix:** two reproduced cases where a record says something false about a commit (findings 1 and 2), and tests missing for several sentences and limits (finding 3).

## 1. Requirements and acceptance points

| Requirement / point | Met | Tested (would fail without it) | Evidence |
|---|---|---|---|
| REQ-QUERY-008 `stats` | Yes | Yes, except two "may be incomplete" sentences (finding 3) | e2e `the_numbers_of_a_history`; core `any_history_is_counted`; breaks 13 and 14 caught |
| REQ-QUERY-007 `export` | Mostly; findings 1 and 2 | Mostly; finding 3 | e2e `export.rs`, core `agent_trace.rs`, hand trials |
| REQ-PRIV-005 | Yes | Yes | e2e helper `export()` searches every output for prompt and title; hand trials |
| Acc. 1 reference record | Yes | Yes | the auditor regenerated both files with a script of its own, byte-equal |
| Acc. 2 ai / unknown / no `human` | Yes | Yes | e2e `who_wrote_the_lines` |
| Acc. 3 kinds of change | Yes, but "binary" follows Git attributes (finding 1) | Yes, not with attributes | e2e `every_kind_of_change` |
| Acc. 4 patch parser | Yes | Yes | breaks 9 to 12 caught by core `patch.rs` |
| Acc. 5 `stats` whole | Yes | Yes | e2e `the_numbers_of_a_history` |
| Acc. 6 footprint | Yes | Yes | `register_watched` in both e2e files. The whole gate and the whole e2e package were not run by the auditor |
| Round 1, decision 1 | Yes | Yes | one line in `commands.rs` |
| Round 1, decision 2 (started sessions) | Yes | Yes | e2e `the_lines_of_a_sub_agent`; cli `whose_sub_agents_are_looked_at` |
| Round 1, decision 3 (§9 members, 64 MiB) | Yes, except `patchNotRead` (finding 2) | The 64 MiB limit has no test (break 19) | hand trial with a 70 MB patch |

## 2. Findings, most severe first

**1. MEDIUM, reproduced. A text file with the attribute `-diff` or `binary` disappears from the record without a word.**
- Cause: `ADDED_LINES` (`crates/cli/src/code/changes.rs:38`) lets Git apply attributes. Git then prints "Binary files … differ", and the parser accepts that line (`crates/core/src/patch.rs:26`).
- Trial: `a.lock`, written by a linked session, committed; `*.lock -diff` added in a later commit. `export HEAD~1` gives `"files":[]`, with no note and no `patchNotRead`. `why a.lock:1` on the same line says `exact`.
- The commit itself never had the attribute; Git takes it from the worktree, or from the index when the file is gone. An uncommitted `.gitattributes` and the user's `core.attributesFile` do the same.
- Against: ARCHITECTURE §5.7 ("every other added line of the commit is `unknown`"), REQ-NFR-009, and the host's comment "the same whatever the user has set for a diff". By FORMATS §9, `files` empty means that the commit adds no line.

**2. MEDIUM, reproduced. After 200 failures of Git, readable commits are reported as `patchNotRead`.**
- Cause: `MOST_FAILURES` (`changes.rs:64`, `:120`, `:132`) counts over the whole run. One unreadable commit costs about 8 failures, because the question is halved each time. So about 25 scattered unreadable commits end all reading.
- Trial: a clone with `--filter=blob:limit=1k`, 2,000 linked commits, 50 of them adding a file over the limit. Result: 869 records with `patchNotRead`, where 50 were expected.
- The note says these lines "could not be read here" and never says that Git was not asked.
- Against: §9 ("`true` only when the added lines of the commit could not be read here") and REQ-NFR-009.
- `stats` uses the same `some_of`, so by reading it has the same fault for clones without trees (not reproduced).

**3. MEDIUM. Ten of 28 breaks were caught by no test that was run.** The code is right today, but nothing holds these:

| Break | Place |
|---|---|
| 07 a run not looked for in every call is named all the same | `agent_trace/search.rs:152` |
| 15 no note that a commit has records of a newer format (REQ-NFR-007) | `export.rs:169` |
| 17 no note that the clone is shallow (REQ-NFR-009) | `export.rs:155` |
| 18 no note that the search was ended | `export.rs:328` |
| 19 the 64 MiB limit for a patch | `changes.rs:128` |
| 20 `MOST_QUESTIONS` 64 → 1 (more lines become `unknown`) | `export/tree.rs:17` |
| 21 `stats`: unreadable author or message not said | `stats.rs:135` |
| 22 `stats`: unknown record classes not said (REQ-NFR-007) | `stats.rs:71` |
| 24 a transcript of a newer format counts as damaged | `why/sessions.rs:199` (code moved from `why`, so probably an older gap) |
| 28 the tip taken anew in every 1,000 commits, which changes who is named | `export.rs:143` |

**4. LOW to MEDIUM, measured. A register over its size limit is tried whole again for every 100 linked commits.** `export.rs:245-246` reuses a register only when it is whole. With 1,000,004 files in the ledger:

| Linked commits | Time | Peak memory |
|---|---|---|
| 50 | 6.4 s | 548 MB |
| 200 | 15 s | 793 MB |
| 400 | 35 s | 1,098 MB |
| 500 | 33 s | 1,607 MB |

`why` of the base needs 7.0 s and 548 MB there. Why memory grows with the range was not found.

**5. LOW, reproduced. A true root commit in a shallow clone gets `patchNotRead`.** `export.rs:275` and `stats.rs:79`, `:136` treat every commit without parents as the shallow end. The clone's `shallow` file tells the two apart. `stats` then says "does not have what 1 commit was made from", which is false for a root. At a real shallow end, "'git show <id>' says more" (`notes.rs:67`) is poor advice (from knowledge of Git, not run).

**6. LOW, reproduced. `GIT_DIFF_OPTS` in the user's environment overrides `--unified=0`.** With `GIT_DIFF_OPTS=-u3`, a commit that changes an existing file gets `patchNotRead`. The parser refuses the patch, so nothing false is attributed. `for_code` (`crates/host/src/environment.rs:105`) passes the variable through.

**7. NOTE, measured. `export` costs about 26 ms per linked commit.** 3,000 linked commits took 78 s on a loaded machine (`stats`: 0.9 s). By reading, most of it is two `ls-tree` processes a commit.

## 3. FORMATS §9 against the bytes

| Case | Result |
|---|---|
| Linked session, started session with `of`, several sessions with one run | As §9 says; of several, the one that began last |
| Run that two calls wrote together, or that a person changed | `unknown` as a whole, as §9 says |
| Tool without a version | `{"name"}` alone, as §9 says |
| Path that is not UTF-8 | U+FFFD and `pathNotUtf8`, valid UTF-8 output |
| Patch over 64 MiB | `files` empty, `patchNotRead`, note; peak memory 226 MB |
| CRLF, symbolic link, submodule, binary | Consistent with §9 |
| Hostile diff settings in the configuration | No effect on the bytes |

Where the text leaves room: the first commit of the range is the newest (right; the same commit, with the same `id`, can be `ai` in one range and `unknown` in another); `of` can name a session that is nowhere else in the record (right by the words, also when that session is purged); `patchNotRead` at the shallow end is right in substance but not in the text's list; `tool` is left out when one session has a version and another has none (the cautious reading).

## 4. Privacy

- Transcript text, prompt, title: never seen in any output of `export` or `stats`.
- Purged session (tombstone planted): its lines become `unknown`; model, agent name and version disappear. Its key and ID stay in `links`, as in `show`. A scrubbed session was not tried.
- Withdrawn link: no record any more.
- **Private session: `export` names it**, in `links`, `conversations` and `startedSessions`, with key and ID. The output is the same before and after `private`. Neither the help nor stderr warns.
- A clone that only ran `fetch`: all lines `unknown`, with a note.
- `transcript --fetch` does not exist in this tree; check again when it lands beside `export`.

## 5. `why` unchanged

Confirmed: `why.rs` (cli and e2e) are not in the diff; all 25 e2e tests and the filtered cli tests of `why` pass; 216 answers of the base `e10139f` and of the patch compared (text and `--json`, 3 revisions, 4 files, 9 lines, 14 sessions with parents, equal starts, failed and late calls, a withdrawn pair and a missing transcript): 0 differ. `export` and `why` agreed on all 9 one-line runs compared.

## 6. Tests

28 breaks, 18 caught, 10 not (finding 3). Changed expectations of existing tests all follow from the two new commands or from decision 1; none is weakened.

## 7. Limits and failure

The whole ledger is held to the end: 280 MB for 100,000 links (`why`: 254 MB). Shallow and partial clones: status 0 with notes; status 2 for a partial clone with the old Git. Exit statuses as ARCHITECTURE §7.5 says.

## 8. Scope and source rules

Nothing without a requirement beyond the two known `diff-tree` forms. `forbidden.sh`, `perimeter.sh`, `deps.sh` and `req-trace.sh --required` each end with 0. No new `allow`, `ignore` or `unsafe`.

## What the auditor did not verify, and its own slips

Not verified: the whole gate, the whole cli and e2e packages, Linux, `nix build`, mutation testing, a scrubbed session, a real transcript, another reader of the format. A first copy made with `cp -R` and `target` against the instruction was stopped and deleted. One command was refused by the guard hook (it held a `git commit` outside `mktemp`); the auditor dropped that trial and did not reword it.

## The architect's answers (2026-12-27)

1. **Finding 1: decided, DECISIONS D97 point 1.** "Binary" in FORMATS §9 is what Git decides from the content alone. An attribute or a setting never takes a file out of a record. How the lines are got is the implementer's, shown with both Gits (packet round 3, point 1).
2. **Finding 2: taken**, D97 point 2: failures count in a row; the note tells "Git could not give them" from "Git was not asked any more"; the same for `stats`.
3. **Finding 3: all ten tests** are asked for (round 3, point 6).
4. **Finding 4: taken** in part: "too large" is remembered for the run (round 3, point 5). Why memory grows with the range is not known: M7-5 item 117, with finding 7.
5. **Finding 5: taken** (round 3, point 3; FORMATS §9).
6. **Finding 6: taken** (round 3, point 4).
7. **The private session: decided, D97 point 3.** `export` leaves out a session that this clone marked `private`, and the sessions that it started. `stats` counts it as before: it prints numbers and no session.
8. The four places where §9 left room are written into §9 as the auditor read them.
