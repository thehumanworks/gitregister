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

## Out of scope
`forge sync` (REQ-LINEAGE-004). A cache of patch IDs.

Added on 2026-12-25 (the implementer's questions before building; decided by the architect in ARCHITECTURE §5.7 "What `resolve` asks Git" and §7.1, FORMATS §8): the two `diff-tree` forms; partial and shallow clones (no status 2 for the whole command: the named sessions and `--from` work everywhere, candidates as far as files are here); `--accept-candidates` when candidates cannot be looked for is status 2; `--write` without a store as `link`; patch IDs before the lock, the decision under it. Tests for each, with both Gits: a program in `core.fsmonitor` is not run and no daemon starts; `diff.suppressBlankEmpty=true` does not change the candidates; the host refuses every other form of `diff-tree` that this command could build; a partial clone of each kind (no fetch: count the objects before and after); a shallow clone's edge commit; a second writer between the first look and the lock.
