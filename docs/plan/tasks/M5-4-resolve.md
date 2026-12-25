# M5-4-resolve: `resolve`
Milestone: M5    Agent: implementer    Depends on: M5-2-log-named

## Goal
`git register resolve` shows what a commit's message names and which linked commits have an equal patch, and with `--write` records `derived` links. After this packet a team that squashes or rebases on a forge can record the lineage with one command.

## Requirements
- REQ-LINEAGE-003: patch equivalence gives candidates, labelled as such.
- REQ-LINEAGE-005: nothing is written silently; `resolve <commit>… [--from <range>] --write` records `derived` links, a candidate only when the user says so.
- REQ-LINK-004, REQ-NFR-006 (a killed run leaves a ledger the next run continues from), REQ-QUERY-006.

## Design
ARCHITECTURE §5.7 `resolve`, FORMATS §3.1 and §8 `resolve`, DECISIONS D52 points 3 to 5 and D54 points 6 and 7 (where they differ, D54 counts). What is written and what is left out is decided by `crates/core/src/resolve.rs` (M5-1).

Fixed:
1. Arguments: `<commit>…` (commits and ranges as `show`), `--from <range>` (then exactly one commit, else status 2), `--write`, `--accept-candidates` (only with `--write`, and not with `--from`: status 2), `--json`.
2. Patch IDs: `git patch-id --stable` over the patch of each commit, in as few processes as the host allows (a stream, not one process per commit). Candidates are looked for among every commit that has a pair that counts and that this clone has, when the ledger is read whole; else `candidatesNotSearched`. The commits asked for are not their own candidates. In a partial clone the rule for paths applies (patches need files).
3. `--write` is one transaction as `link` makes it today: drain, lock, one ledger commit for all commits asked, the same crash behaviour. What is written and left out is decided once, under the lock, on the ledger as it is then; the answer shows that decision and not an earlier look. Without anything to write no commit is made and the status is 0.
4. Text output per commit: named sessions, candidates with their origin and sessions and the words that equal patches are not proof, what was written, what was left out and why, and when nothing was written although something could be, the exact command that writes it.
5. Status 0 when the command did what was asked (also when it found nothing); 2 for the errors of §7.5.

## Files
May create or change: `crates/cli/src/resolve.rs`, `crates/cli/src/resolve/**`, `crates/cli/src/code.rs`, `crates/host/src/code_commands.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/resolve.rs`, `docs/plan/reports/M5-4-resolve.md`.
Must not change: `crates/cli/src/link.rs` beyond sharing its transaction (no change of what `link` does).

## Acceptance
1. e2e, both Gits: a cherry-pick with the trailer made without hooks: `resolve` shows it named; `resolve --write` records it; `show` then lists a `derived` link with evidence `trailer`; a second `--write` says `already recorded` and makes no ledger commit.
2. e2e: a rebase made without hooks of three linked commits: each new commit has its original as candidate; `--write` alone writes nothing of them and says how; `--write --accept-candidates` writes three links with evidence `patch-id` and the origins.
3. e2e: a squash made with `git merge --squash` and no hooks, whose message has the trailers of the branch's commits: `resolve <squash> --from <base>..<branch> --write` gives the squash every session of the branch with evidence `range` and the right origins, and records no `trailer` link (the named sessions are `not stated`); a `--from` range that holds the squash itself leaves that commit out with its reason; after `--accept-candidates` wrote a `patch-id` link, `--from` for the same origin writes the `range` observation and `show` lists one link with both evidences.
4. e2e: a pair that was unlinked is neither proposed nor written by any of the three ways; nor is a pair that was unlinked and then linked again by hand.
5. e2e: a merge commit and an empty commit have no candidates and no error.
6. e2e: `verify` passes after each write; the footprint test covers `resolve`; a run killed after each write step is continued by the next run (the suite kills a command at each of its Git calls for `import`, in `tests/e2e/tests/concurrency.rs`; take that helper out into `tests/e2e/src/` to share it, without changing what the `import` test checks).
7. `scripts/gate fast` and the e2e package pass (the package as it is on `dev` with your file).

## Round 2 (2026-12-25, audit: FIX, four MAJOR, none of them a half-written link)

Held: nothing written without `--write`; 360 kills all or nothing with both Gits, SHA-1 and SHA-256; three writers at once; 45 hostile settings; every `diff-tree` in an allowed form; no fetch in 18 partial clones. The rules of this round are in ARCHITECTURE §5.7 ("Rules that the audit of M5-4 added"), §7.1 (both forms end with `--ignore-submodules=none`) and FORMATS §8 `resolve` (`rangeIsCut`).

1. MAJOR: a second `resolve <c1> <c2> <c3> --write --accept-candidates` writes six more links, each copy from the others (`crates/cli/src/resolve.rs:304` `commits_with_links`, `crates/core/src/resolve.rs:202` `origins`). A session that a commit has only by `patch-id` links gives no candidate. Tests: the three cherry-picks, run twice, both Gits and SHA-256: the second run writes nothing and offers no command; 30 commits with one equal patch; `--from <copy>` still records.
2. MAJOR: a patch with a part that is no text (`Binary files … differ`) is not compared. Tests with both Gits: `*.lock -diff` and two different bumps (no candidate, `mayBeIncomplete`, the text says why); a real binary file; a commit with a text file and a binary one; `--from` records for such a commit.
3. MAJOR: `rangeIsCut` in the document, as `show` has it. Test: the auditor's clone (depth 2, `old` fetched at depth 1, `resolve old..main --write --json`). Example documents updated.
4. MAJOR: the command to copy. Whole IDs; no braces in a shown range. Tests: a commit that is not in the clone; a branch named like the first twelve digits of the commit; branches `m{1`, `1}` and `m1`. The test runs the printed line through `sh` and compares what is recorded with the preview.
5. Wording: "an equal patch", in the page, the help and the hint that `show` prints. A purged session that is recorded is said as `link` says it. `--from <branch>` says that it took one commit. With several candidates the text says that `--from <candidate>` records one.
6. `--ignore-submodules=none` in both forms, in `compare.rs` and in the host's check. Test: `ignore = all`, a commit that adds `f` and moves the submodule is no candidate for one that only adds `f`.
7. One linked commit that Git cannot diff no longer ends the command: found in halves, counted as not compared; what a message names is recorded all the same. Tests: a lost blob of one linked commit; a bad `diff.<driver>.xfuncname`.
8. Tests for two behaviours that had none: linked commits older than a shallow clone (`compare.rs:128-131`); `hasEntry` with `--from` (`resolve.rs:295-298`).
9. `blame` (decided on the report of M5-3 round 2, built here because that packet is in acceptance): of Git's words the first line that begins with `fatal: ` is passed on, and the first line of all when none does (ARCHITECTURE §5.7). Tests: `blame.coloring=bad` with `-L 7,9` on a file of one line, both Gits, says that the file has only 1 line; words without such a line; an empty answer.
Not in this round: the time with 100,000 linked commits that the clone lacks (M7-1); `--from=--output=x` called a bug of gitregister (M7-5 item 20).

## Out of scope
`forge sync` (REQ-LINEAGE-004). A cache of patch IDs.

Added on 2026-12-25 (the implementer's questions before building; decided by the architect in ARCHITECTURE §5.7 "What `resolve` asks Git" and §7.1, FORMATS §8): the two `diff-tree` forms; partial and shallow clones (no status 2 for the whole command: the named sessions and `--from` work everywhere, candidates as far as files are here); `--accept-candidates` when candidates cannot be looked for is status 2; `--write` without a store as `link`; patch IDs before the lock, the decision under it. Tests for each, with both Gits: a program in `core.fsmonitor` is not run and no daemon starts; `diff.suppressBlankEmpty=true` does not change the candidates; the host refuses every other form of `diff-tree` that this command could build; a partial clone of each kind (no fetch: count the objects before and after); a shallow clone's edge commit; a second writer between the first look and the lock.

## Round 3 (2026-12-25, the implementer's own open case)

1. ARCHITECTURE §5.7: a commit gets no candidate for a session that it has already, by a link of any evidence that stands, the links counted that the same run records from its message. Three cherry-picks of a linked commit with an `Agent-Session` line, `--write --accept-candidates` twice: no `patch-id` link is written, in the first run and in the second. A commit that has a session by its trailer alone still gives a candidate to a commit that lacks the session (a copy whose message lost the line): one test. The rule of round 2 (a session by `patch-id` links alone gives no candidate) stays. A withdrawn link does not count as having the session; say in the report what a void does here today.
2. The `resolve` commands that `show` and `log` offer name commits by their whole ID (§5.7). The existing tests of those hints change with the rule; name them in the report.
3. A test of `resolve` with a range in a partial clone that lacks a commit (`rangeIsCut`), which the round-2 report names as missing.

## Round 4 (2026-12-25, the re-audit: PASS, no MAJOR, 4 MINOR; its scripts are in `.work/_scratch/audit-m54-2/`)

Work in a clone of the joined tree (`.work/accept-m54` at `92a0e8e`: today's dev with `blame` and rounds 1 to 3), not in the older copy.

1. Where the output tells the user to take one of several candidates with `--from`, each candidate is shown by its whole ID (`crates/cli/src/resolve/page.rs`, `commands` and `how`). The auditor's `q5b.py`: a branch named like the candidate's first twelve digits made `--from <twelve digits>` record another commit's session.
2. The search goes on after a commit that Git cannot compare instead of asking again in halves (ARCHITECTURE §5.7; the auditor's `flush.py` shows with both Gits that the last ID a failing `diff-tree --stdin` prints is that commit). Keep a limit on the number of calls; what was not looked at when it is reached is said as that and never as "Git makes no patch of the change". Tests: 20 and 150 damaged commits among many, all originals of the good ones found; a rebase of 120 commits of which half touch files with a refused `diff.<driver>.xfuncname`, all 60 good copies find their original (`q4b.py`, `q5b.py`); the number of calls is one more than the number of such commits. If the last printed ID is not the failing commit in some case you find, say so and keep the halves for that case.
3. One candidate for each session of a commit: of several origins the one with the smallest ID, and the answer says how many others had an equal patch (how it says so in the page is yours; the document needs no new key if `candidates` simply has the one). The auditor's `q2.py`: 30 commits with the `Agent-Session` line and 30 copies without it, three runs: 29 links, then 435, then 0; after this round the second run writes nothing.
4. FORMATS §8 now names the third cause of `candidatesNotSearched` and says what `sessions` of a candidate leaves out: check that the examples in `crates/cli/tests/json/` still agree.
