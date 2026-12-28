# Audit of M5-10a (`forge comment`), part C2 (points 27 to 32)

2026-12-28. The auditor read the patch `.work/_architect/m510a-partC2.patch` (on `2e296b5`) in a clone of its own, `.work/_scratch/audit-m510c2/tree`. Saved by the architect; the auditor writes no files. The architect's answers are at the end.

AUDIT: M5-10a part C2 (points 27 to 32)
VERDICT: **PASS** with notes

I found no wrong behaviour. The notes are three small gaps in the tests, two gaps in the texts, and a remark on drift.

Paths below are relative to the clone; probes and logs are one level up.

## 1. The findings of part C

| Finding | Closed | Held by a test that fails without the fix |
|---|---|---|
| 1, an unreadable state file stops the command | yes | the table in `shared_with.rs` (break 1) |
| 2, yes where `sync` refuses | yes: remote for commits removed or refused, `trusted` damaged | the table (breaks 5, 7) |
| 3, untested conditions and the form for two comments | yes: five table rows and one e2e test | the table; for the form I rely on the exact text in the e2e test |
| 4, M4-7 | open, as decided; in the known gaps | not applicable |
| which comment to delete | yes | e2e and cli (breaks 11 to 13, 22) |
| a comment of a newer format is not read | yes | e2e (breaks 14, 16) |
| the run created what it left | yes | cli (breaks 18 to 20) |

Nothing that waits for part D got worse. `q1.py` (findings 1, 2 and 6a) gives the same output as in part C. `q2.py`, `q4.py` and `c2.py` differ only in the new wording.

## 2. `would_send`
**It is half one decision.** The gate is shared, so it cannot drift. The three later stops (state files, `trusted`, remote for commits) are `sync`'s own functions, but they are put in a row a second time in `is_open_here` (`crates/cli/src/sync/gate.rs:83`). If `sync` gets a new later stop, `is_open_here` does not follow, and only a new table row would show it. The report says this openly.

**72 states** (the architect's 30 and 42 of mine) against `sync up --dry-run`:

| Result | States |
|---|---|
| same answer | 63 |
| the allowed difference | 2: the remote for commits is gone; it is a file and no repository |
| the same kind of difference, but not named anywhere | 3: `up` itself does not answer; its ledger is gone there; `protocol.file.allow=never` |
| no answer to compare | 4, see below |

In all five differences `sync` learns the answer only when it asks a remote.

The four without an answer:
- **The store's copy of the remote's ledger is gone (2):** nothing there can count.
- **`state/sharing` cannot be read:** the comment ends with status 2. That is the safe side, because it cannot know what is private.
- **A hook with `=` in its name:** the comment ends with status 2, as `sync` does.

## 3. `sync` itself
**Nothing changed.** I compared the base with the patch on all 72 states with 10 commands: `sync` as text, `--json`, `--dry-run`, `--accept`, `--restore` and without a name, `fetch`, and `share --json`.
- 720 answers were compared: status, both outputs, the state files with their modes, and the refs of the store and the remote. **None differs.** Times and commit IDs were masked.
- A first run showed 15 differences, all in commands that sent something. It printed a short commit ID that depends on the time and did not keep unreadable files exactly, so I repeated it with both corrected.
- By reading, the order of the checks is the same.

## 4. Point 27, and whether a "no" is unsafe
Unreadable consent, directory, `trusted` and `state/remotes` all give a no, and the command goes on.

**A "no" can leave more on the page, but it does not hide it** (`no.py`). Another clone's comment shows the held session, and this clone has withdrawn the link:
- **`sync` would send:** the text is replaced.
- **The consent cannot be read:** the comment is left (2 records against 2) and still shows the link. The sentence says so, names comment 100, and `showingHeld` is `[100]`.

This is what D91 asks for, since no other clone can get that withdrawal.

## 5. Points 30 to 32 against FORMATS §8
- **`showingHeld`:** always there, last in the document, plain numbers in rising order, also beyond 32 bits and when the newest comment is not the last. A comment that is deleted or replaced, or of a newer format, is not in it.
- **The sentences:** right for one, two and three comments, and for a newer format alone, first, second, and first and third.
- **`isOfThisRun`:** there only when true.
- **"This run created comment 8.":** by reading, it is true wherever it is printed, because it needs the ID that this run got from its create and a comment that stays. **`--json` does not say the same.** `found` is the other comment then, and 8 appears only in `showingHeld`, if it shows such a link. FORMATS has no field for it.

## 6. My breaks
23 breaks, 16 caught.

| # | Break | Red |
|---|---|---|
| 1 | what cannot be read is a yes | table |
| 2 | the look for the state files fails: yes | **none** |
| 3 | the state files are not looked at | table |
| 4 | files of another name are no stop, in `may_use_files` | none; older than this patch |
| 5 | `trusted` is not asked | table |
| 6 | nothing accepted yet is a stop | none; same behaviour |
| 7 | the remote for commits is not asked | table |
| 8 | the remote for commits must allow a push | **none** |
| 9 | the comment does not ask | table |
| 10 | `receive` does not look at the files | table |
| 11 | the IDs are not sorted | core |
| 12 | `showingHeld` left out when empty | e2e |
| 13 | IDs with commas | unit test |
| 14 | unread ones not sorted | e2e |
| 15 | the found one is unread whatever the action | none; same behaviour |
| 16 | only the found one is looked at | e2e |
| 17 | `isOfThisRun` without asking for `left` | none; same behaviour |
| 18 | `isOfThisRun: false` is printed | cli, e2e |
| 19 | every found comment is of this run | cli |
| 20 | the created one is not told | cli |
| 21 | the sentence names the first that stays | **none** |
| 22 | a replaced comment counts as showing | core |
| 23 | a closed gate is a yes | table |

**The two rows for a user who may read every file** are not skipped. They then expect `nothing to send` and one more record, so they check the open state and nothing about unreadable files. The test's comment gives the reason, and the report says it under known gaps.

## Findings, all low

**1. Three behaviours are right but no test holds them.**
- **`state/remotes` cannot be read** (break 2, `gate.rs:25`): my state gives the right no.
- **A remote for commits that is a mirror or has two push URLs** (break 8, `gate.rs:95`): `sync` works with it, and so does the comment. A later "tidy up" with `refusal` would pass every test.
- **"This run created comment N" with two or more others that stay** (break 21, `crates/cli/src/forge/comment/page.rs:126`): the wrong number would pass.

**2. The known gaps name too little.** Beside the remote for commits, `up` itself can fail to answer or have lost its ledger.

**3. `--json` cannot say that the run created a comment which stays beside the one it is about.** This is a gap in FORMATS, not against it.

**4. In the `sync` tests nothing holds the stop for state files of another name** (break 4). It is not part of this packet.

## 7. Scope and source rules
- `forbidden`, `perimeter`, `deps` and `req-trace.sh --required docs/plan/required.txt` exit 0.
- Every file is on the packet's list. In `sync`, only `gate.rs`, `mod.rs` (one word) and `receive.rs` changed.
- There is no new flag, key or dependency, and no new `allow`, `ignore` or `unsafe`.
- `help.rs` is untouched, and `table.rs` is as in part C.

## Questions
1. Should `--json` name the created comment in finding 3, for example with a field beside `found`?
2. Shall the three tests of finding 1 come now or with part D? I would take them with part D.

## What I ran
Filtered tests, all passed: core `forge_comment` 36 and properties 21, host `forge` 15, render `comment` 8, cli `forge` 4, the page's unit test 1, `sync::` 99, e2e `forge` 28 and `forge_comment` 35.

## Not verified
- The gate, the whole suite, Linux, the 200,000 cases, TLC and a real forge.
- The red test that the implementer reports from its first gate.
- The two rows of the table as root.
- "This run created comment 8" by hand; for that I rely on the cli test and on reading.

## What I leave behind
- `.work/_scratch/audit-m510c2/` (64 MB): two clones without `target`, three scripts' worth of logs, and the two binaries `reg-base` and `reg-C2`.
- My clone equals the patch again after the breaks. Nothing I started still runs, and the trial repositories are gone.
- No command was refused by a hook.

## The architect's answers

1. **Parts A to C2 stand.** Part D (after D95, from round 2c of the model `comment`) is the last part before acceptance.
2. **Finding 1 (three tests) and finding 2 (the known gaps name `up` that does not answer, its ledger gone there, `protocol.file.allow=never`):** with part D, as the auditor proposes.
3. **Finding 3, question 1 (`--json` and the comment that this run created and left):** yes, the document must be able to say what the text says. The form is decided with part D, because round 2c changes the comment's line (the entry's digits) and FORMATS §8 is opened once: a member beside `found` that is present only then (the architect's leaning: `created: <id>`). Not decided here.
4. **Finding 4:** an M7-5 item (119): a `sync` test for the stop at state files of another name.
5. **The drift named in section 2** (`is_open_here` repeats `sync`'s three later stops): accepted for now and written into the handoff as a thing to look at when `sync` gets a new stop; the table in `shared_with.rs` is the guard.
6. Not checked by the architect: any of the auditor's trials.
