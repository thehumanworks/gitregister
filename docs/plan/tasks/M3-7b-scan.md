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

## Out of scope

Links for commits older than the reflog; `resolve`; reading a rebase's pairs out of the reflog; any network.
