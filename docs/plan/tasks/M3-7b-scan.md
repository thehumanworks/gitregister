# M3-7b-scan: `scan` finds what the hooks missed

Milestone: M3    Agent: implementer    Depends on: M3-5d-drain-review, M3-7a-rewrites (its pure function for rewrite pairs)

## Goal

A person who installs gitregister today runs `git register scan --since 2026-10-01` and gets the Claude Code and Codex sessions that worked in this repository since then, captured and linked to the commits that the reflog says were made here. Without `--since` the same command picks up what happened since `init` and the hooks did not tell of.

## Requirements

- REQ-CAPTURE-007: `scan` finds sessions that the hooks missed by reading the agents' transcript folders for sessions that worked in this repository; sessions from before `init` only with `--since`; a session that also worked outside is captured, marked as mixed and not shared automatically.
- REQ-LINK-007, REQ-LINK-008: the scan links only on evidence, by the one decision function. REQ-CAPTURE-008: `register.strict`. REQ-CAPTURE-010: sub-sessions. REQ-STORE-005: limits.

## Design

Fixed: ARCHITECTURE 5.10 (the whole section is this packet), 5.2 (`scan` as observer), 5.3 (capture), 7.2 (files of the agent's), 7.5 (output and status); FORMATS 6 (`state/since`), FORMATS 8 (`scan`); DECISIONS D36 (compressed files) and D43.

- **`state/since`**: `init` writes it when it creates `state/`, never again; `uninstall --delete-data` removes it with the rest. Canonical JSON with a version, like the other state files.
- **Places** are a pure function in `adapters` (worktrees and the agent's directories in, at most a bounded list of directories and name patterns out), beside the one M3-5c uses for a marker-named session. The shell lists and reads; nothing is followed out of the agent's folders (the check of M3-5d point 2).
- **Unpacking** is the host's: `zstd -dc` on a file that begins with the frame mark, output limited to the transcript limit plus one byte (more is "too large", and the process is ended), standard error dropped, with the environment rules of ARCHITECTURE 7.1 for a program that is not Git. Without the program: the reason `compressed`. `import` uses the same function (D36); the drain does not.
- **A session of this repository** is decided from the facts the adapter already gives (the scope of 5.3 step 3). Nothing of a session of elsewhere reaches a file, the log or the output.
- **Commits**: one `git reflog`-style read per worktree (choose the command; `git log -g` formats or reading `logs/HEAD` through Git, not the file by hand unless you show why), entries from the bound on, messages beginning with `commit`, `cherry-pick` or `revert`. Reachability and what the decision needs of each commit are asked as M3-5c asks them (reuse its steps: the observer differs, not the questions). Amend entries go to M3-7a's function.
- The work is bounded in memory as the drain's is (64 MiB of transcripts at a time), and the number of Git processes does not grow with the number of sessions.
- `--dry-run` goes through the same code up to the plan and stops before the write.

Yours to choose: the module layout (`crates/cli/src/scan.rs`, `scan/**`), how much of `crates/cli/src/drain/**` is shared by moving it rather than copying it, the order of work (capture first, then commits, in rounds).

## Files

May create or change: `crates/cli/src/scan.rs`, `crates/cli/src/scan/**`, `crates/cli/src/lib.rs`, `parse.rs`, `help.rs`, `words.rs` (the command and its options), `crates/cli/src/init.rs` and `install/**` (`state/since` only), `crates/cli/src/import.rs`, `import/**` (unpacking only), `crates/cli/src/drain/**` (to share, not to change behaviour), `crates/adapters/src/**` (places; nothing in the readers), `crates/core/src/**` only for a state-file codec of `since` and a config key reader for `register.strict`, `crates/host/**` (unpack, reflog read), `crates/render/**` (the document), tests of these crates.
Must not change: `docs/**`, `crates/core/src/link/**`, the formats.

## Acceptance

1. Cli tests, real Git, scratch `HOME` with fixture transcripts (make them with the helpers the drain tests use):
   - a Claude Code session in the folder of the worktree, no hooks: `scan` captures it; the commit it made (reflog entry, shell call around the committer time with the commit ID in its output) is linked `agent` with `scan` and `tool-commit`; a later commit by a person of a file it edited is `assisted` with `scan` and `files:1`;
   - the same for a Codex rollout file, plain and `.zst`;
   - a session of another project in a folder whose name begins the same (`/x/proj` and `/x/proj-other`): counted as elsewhere, and no byte of it in the store, the register directory or the output;
   - a session that worked here and outside: captured, `mixed`;
   - a session from before `init`: not taken without `--since`, taken with it; `--since all`; a wrong `--since` is status 2 with the three forms named;
   - a commit that was fetched and fast-forwarded (no `commit` entry) that changed a file a session had edited: not linked;
   - an amend whose `rewrite` event was deleted before the drain: `scan` gives the new commit the `rewritten` link;
   - `scan` twice: the second run writes nothing (same ledger commit) and says so in its numbers;
   - `--dry-run`: the store and the register directory are byte for byte as before; its numbers equal those of the real run that follows;
   - paused; a purged session; an excluded session; a file over the limit; `zstd` not on `PATH` (reason `compressed`, status 0, and 2 with `register.strict`);
   - `--json` equals FORMATS 8, checked by key set.
2. `import` of a `.zst` file works with `zstd` on `PATH` and gives the adapter's message without.
3. With 300 fixture files of which 3 are this repository's: the time, and the number of Git processes, in the report.
4. `doctor` or `status` need no change; if you think one does, say so and leave it.
5. `scripts/gate fast` passes; the e2e suite passes; mutation check on the changed lines.

Added on 2026-12-25 (fourth audit of M3-12): one more acceptance point. An agent runs `rebase -i` with `pick`, `fixup`, `fixup`; a drain runs; a person goes back to the state before the last fixup (`git reset --hard HEAD@{2}`). That commit has no link (ARCHITECTURE §5.4, known limits). `scan` links it to the agent's session again, with both Gits; if it cannot by its rules, the report says why and what would.

## Model

`verification/models/drain/Scan.tla`, a new and small model beside `Drain.tla` (which the lead of piece C is changing for M7-5 item 128, so nobody of this packet edits it). A scan is a second writer of what the drain reads: the ledger and the session refs, `state/captured/`, `state/facts/`. The model has the hooks, a drain whose round is one step where `Drain.tla` has the inside of it, a scan with its rounds and the lock between them, and a kill at any point. The modeler's report says which rules below hold; where it finds another one, that one counts. The property tests carry its invariants (`// model: Scan.<Invariant>`).

## Decisions of the lead (2026-12-28)

1. **Two parts.** Part 1 has no protocol and does not wait for the model: `state/since`, the bound (`--since`), the places, unpacking (with `import`), the entries of the reflog with their times, `register.strict`. Part 2 is the command: which sessions, their capture, the commits, the amends, the output. It begins when the model's report is there.
2. **Which sessions, without the lock** (holds in the model, with point 11). The scan drains first, as a reader does. Then it reads the files that the adapter names, one after another, without `lock`, and keeps of each only what it needs: its path, its session, whether it worked here, its first and last time. Only the sessions of this repository are captured, by the drain's own `Looker` in rounds of at most 64 MiB, each round in one hold of `lock`; the lock is given back between rounds, so a hook's drain never waits longer than for a round.
3. **What a capture by `scan` leaves in `state/`** (changed by the model; the first version hid news from commits that wait). A capture is news when its snapshot is not the one that `state/captured/<session id>` names. Then, in the hold that stores it and in this order: `state/tried` with all names out of `decided` (the counts and `unreached` stay); the store; `captured/` and `facts/`, for every session, with or without a file in `state/sessions/`. When `tried` cannot be written, the scan ends there with status 2. A `tried` that cannot be read, or is of a newer version, is left alone. Where there are no locks, `scan` writes the store and none of these files, as `import` does (D89). `scan` never writes a file in `state/sessions/`.
4. **A commit whose `commit` event is still in the queue** (changed by the model) is the drain's until `state/tried` names that event, in `decided` or in `unreached`. From then on `scan` decides it too, with the markers of the event. A commit of `Reflog::made` that an amend of the reflog replaced is decided although nothing reaches it; a replaced commit that is not in `made` was not made here and is not decided, it only passes on the links it has. The pair of every amend in `made` is handled, whatever the queue has, after all decisions.
5. **What is not written again.** `scan` writes nothing for a pair of a commit and a session when the ledger has a void for it, or a link of the same kind that has all of the evidence but `scan`, or, for an `assisted` one, an `agent` link. So a commit that the hooks linked does not get a second row for having been looked at again. All of this is about links of the same session to the same commit: another session's link hides nothing. A link that a person withdrew stays withdrawn (REQ-LINK-009). A test for each.
6. **Which sessions of the store a commit is decided with:** those that this clone captured (a ref under `refs/register/sessions/`) and that the ledger has in that hold, by what is stored of them (`stored_facts`), of which an edit or a shell call lies in the worktree, that began not later than the commit and whose last entry is not more than 30 days before it, the 64 latest: the bounds that the drain has for its candidates. A session whose state says that it is open counts as `Presence::Open`, as in the drain. `drain::decide` gets the observer as an argument; `core/link/**` stays as it is.
7. **The time of an entry of the reflog is the committer time of its new commit** (`--format=%H %ct %gs`, a second exact form beside the drain's in the host's closed list): for the entries that count, Git takes both from the same clock and the same `GIT_COMMITTER_DATE`. The commit that an amend replaced is the one of the next older entry. When 10,000 entries do not reach back to the bound, the text says so. The message of an entry is text that a person can write: it is compared, never printed, logged or stored.
8. **A packed file** is given to `zstd -dc` on its standard input, from the bytes that the host read under the rules of ARCHITECTURE 7.2, so that no second look at the path is needed. The limit on the output is one of the call.
9. **Sessions that began before the bound** are not taken and are counted; the text says how many and names `--since`. A person who installs gitregister today and types `scan` otherwise sees zeros and does not learn why. With zero it says nothing about them. In `--json` the number is `sessions.before` (the architect, 2026-12-28; it goes into FORMATS 8).
10. `core/src/drain/**` may be changed as far as point 6 needs it, with no change of behaviour for the drain; `crates/host/src/code_commands.rs` for point 7. Branch `wip/pause-1228-m3-21-drain-order` changes `drain/family.rs`, `look.rs`, `look/facts.rs`, `news.rs`, `queue.rs`, `round.rs`, `view.rs` and core's `drain/round/**`, `look.rs`, `progress.rs`, `facts.rs`; keep edits there to a line or two each and put new code in new files.

Added after the model's report (`docs/plan/reports/MODEL-scan.md`) and part 1's (`M3-7b-part1.md`). Its section "A scan, step by step" is the order of part 2.

11. **Between two holds** the scan leaves `lock` alone for at least 100 ms: a drain that waits asks only every 50 ms and gives no sign. After its last capture and before the commits it **drains once more**, as a reader does. Each hold asks anew for the pause, the tombstones, `tried`, the queue and the ledger; what was read without `lock` says only where to look. The commits are decided also when nothing was captured and while capture is paused. They can take several holds with the bounds of a drain's round; the pairs come last. A void also stops the copy of a pair.
12. **What the text says of commits that wait:** one line, only when there are any: how many commits wait for a session that is still open or that could not be read yet, and to run `scan` again later. Nothing for it in `--json`.
13. **`--dry-run`** does not drain, so its numbers equal those of the real run only when the queue is empty. The acceptance point is meant so.
14. **`cherry-pick: fast-forward`** does not count (part 1 has it so): that commit can be anybody's.
15. **`archived_sessions/` of Codex** is looked at too, as one more place: a person archives a thread, and it is no less a session of this repository. The names there begin with `rollout-` like the others. When a thread is there and in a day directory, it is one session.
16. **A name that leads out of the agent's folders** (`Found::outside`) counts as `unreadable`.
17. **Of a plain Codex file and its `.zst` twin** the plain one is taken. `Origin::Amend(Some(old))` counts only when both commits have the same parents. An `InWorktree.reflog` of none is no fault while the branch has no commit.
18. Acceptance changes with point 4: the first `scan` finds a commit whose event waits for another session (the weaker test, that a later one finds it after the drain dropped the event, stays). The test of the fetched commit gets a second half: somebody amends it here, and still no session is linked to the fetched one. The traces `family`, `waits` and `beside` of the model are tests of their own.
19. The property tests are those of the model's report, in `crates/cli/tests/cli/scan/steps.rs`, with the names that `verification/models/README.md` gives.

## Out of scope

Links for commits older than the reflog; `resolve`; reading a rebase's pairs out of the reflog; any network.
