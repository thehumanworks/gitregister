# M3-1-link-decision: which sessions a commit is linked to

Milestone: M3    Agent: implementer    Depends on: M1 (records), M2-4-adapter-generic (the facts of a session). Runs beside the M2 packets: it touches nothing of theirs.

## Goal

One pure function in `core` that says, for one commit and the sessions that worked in its worktree, which links exist, of which kind and on what evidence, and says nothing when the evidence does not hold. The commit hook's drain, session end and `scan` (later packets) all call it. This is the part of the product that people will argue with ("why does it say the agent wrote this?"), so every rule has to be one a person can check, and every boundary has a test.

## Requirements

- REQ-LINK-007: a commit is linked only on evidence; never because a session is merely open in the repository, runs a command that is not a Git command while someone else commits, works in another worktree, or edited a file of the same relative path in another worktree.
- REQ-LINK-008: one pure function, used at commit time, at session end and by the scan; evidence scoped to the repository, the worktree and the session, so two sessions at once are told apart.
- REQ-LINK-006: each link says its kind and its evidence.
- REQ-CAPTURE-010, the part that is the decision's: a sub-agent's session is a session of its own with a parent; only the marker goes to the root of its family (DECISIONS D32).

Read: ARCHITECTURE §5.2 (it is the specification of this packet; every sentence of it is a rule or a test), §5.4 only to know what is not yours; FORMATS §3.1 (kinds, evidence tags, the allowed sets per kind); `crates/core/src/record/link.rs` (`Link`, `LinkKind`, `Evidence` and their validation: build records only through it); `crates/adapters/src/facts.rs` (`Edit`, `Call`: the shape in which the facts arrive; `core` cannot depend on `adapters`, so the function takes types of its own that an adapter's facts convert into without loss).

## Design

`core::link` (a new module):

- Input types, all values: the commit (ID, time, worktree as an absolute path, changed paths relative to the worktree, and for each changed path the time of the previous commit that changed it, or none); the markers of the committing process (for each provider at most one, with the native ID of the session it names or none, DECISIONS D33; empty for a scan); the sessions (key, the key of the session that started it if any, the absolute paths and times of their edits, their shell calls with start, end, working directory, command and output); and how the observation is made (`Hook` or `Scan`) with its time.
- Output: for each session at most one decided link: kind (`agent` or `assisted`) and evidence, already in the form that `record::link` accepts, and for each session that got none the reason, as a value of a closed set (no call at that time, another worktree, edits before the previous commit, two sessions qualified, and so on). The reason is not recorded anywhere; it is what `gitregister why-not` style diagnostics and the tests read, and it makes "no link" checkable. Say in the report what the set is.
- The rules, each a small function with its own table test, composed in one place:
  1. **Worktree scoping.** An edit counts for the commit when its absolute path lies in the commit's worktree (by path components, never by string prefix: `/work/project2` is not in `/work/project`) and its path relative to the worktree is a changed path. A shell call counts when its working directory is the worktree or inside it. A call without a working directory counts for no worktree.
  2. **`tool-commit`.** Call start ≤ commit time ≤ call end, and the command has the word `git` followed, anywhere later, by one of `commit`, `merge`, `cherry-pick`, `revert`, `rebase`, `am`, `pull`, `stash`, or the output has the first 7 or more characters of the commit ID. Words are split exactly as §5.2 says. A call without an end is running until the transcript's last time (say what you do when there is none, and why). If it holds for more than one session: only those whose output has the commit ID; if still more than one: none.
  3. **`env:<provider>`.** The marker is present, the session is of that provider, and either `tool-commit` holds for it, or `tool-commit` holds for no session of its family and it is the root of the only family of that provider working in the worktree at that time. A family is a session with the sessions it started and those they started; build it from the parents among the sessions given (a parent that is not given makes the session a root; a walk of more than 16 steps or into a cycle makes the session its own root, as FORMATS §3.3 says). A session works in the worktree at a time between its first and its last entry there, ends included; a family works there when one of its sessions does. Never in a scan.
  4. **`files:<n>`.** The number of changed paths that the session edited in this worktree after the previous commit that changed the path (strictly after; a path with no previous commit counts from the start) and not after this commit (at or before). The time of an edit is the start of its call. `n` above 99,999 is written 99,999.
  5. **Result.** `agent` when `env` or `tool-commit` holds, with `files:<n>` added when it holds too; `assisted` when only `files` holds; nothing otherwise. A scan adds `scan` and never has `env`.
- Times are compared as the type `Time` gives them (seconds). Equal times are inside every interval whose end is included above; each such boundary is a row of a table.
- The command-word rule is a heuristic and is named as one in the code: its doc comment says what it accepts that is not a commit (`echo git commit`) and why that is tolerated (the ambiguity rule of 2).

Not in the function: reading Git or transcripts (the shell does that and passes values), rewrites (§5.4), the trailer, voids (the ledger hides a withdrawn pair; the decision does not know about them), choosing which sessions "worked in the worktree" (the caller gives all sessions it knows for the repository; rule 1 does the scoping, so a caller that passes too many gets the same answer).

### Tests

- A table per rule, and the rows §5.2 lists by name: equal times at each end of each interval; the same relative path in two worktrees; two sessions at once (one with the commit ID in its output, both without, both with); two overlapping shell calls of one session; a long-running command without `git` during a person's commit (no link, no marker); the same with a marker present and two sessions of that provider (no `env`); a path edited before an intervening commit; a path edited after the commit; more than 99,999 paths; a session of another provider than the marker; a scan of each of these. Families: a sub-session that committed (it gets `env` and `tool-commit`, its root gets neither); a root with three sub-sessions, none with `tool-commit`, marker present (the root gets `env`); two families of one provider (no `env`); a codex session with `tool-commit` beside one claude-code family with the marker (both linked: the marker rule looks only at its own family); a parent that is not among the sessions; a cycle of parents; a chain of 17.
- The command-word splitter: `git commit`, `git -C x commit`, `GIT_AUTHOR_NAME=a git commit`, `(cd x && git commit)`, `git add . ; git commit -m "a|b"`, `` `git commit` ``, `gitk commit` (no), `git log --grep commit` (yes: the heuristic says so, and the test says that it does), `digit commit` (no), an empty command, a command of 1 MiB (time bound: linear).
- Properties, with the generator style of `crates/core/tests`: (a) every decided link is accepted by `record::link`'s validation; (b) removing a session that got no link changes no other session's result, except through the two ambiguity rules, which the property states exactly; (c) adding sessions that never worked in the worktree changes nothing; (d) the result does not depend on the order of sessions, edits or calls; (e) a scan never yields `env`; (f) no link without at least one of the three evidence kinds.
- The function is total: generated garbage (empty paths, times of 0, a commit time before every session) gives a result and never a panic.

## Files

May create or change: `crates/core/src/link.rs` or `crates/core/src/link/**`, `crates/core/src/lib.rs` (the module line), `crates/core/tests/link*.rs` and a folder for them.
Must not change: anything else. If `record::link` lacks a constructor you need, say so under "Needs a decision".

## Acceptance

1. Every sentence of ARCHITECTURE §5.2 that states a rule has a test that fails when the rule is broken; the report maps sentence to test.
2. `scripts/gate fast` prints `RESULT: PASS`; mutation testing of `core::link` leaves no surviving mutant, or each is listed with its reason.
3. Under "Needs a decision": every place where §5.2 did not decide and you had to (I expect some: calls without an end, a session's working interval, edits without a time). Give what you chose and what the alternative would link or not link.

## Out of scope

Reading commits or transcripts, events, the drain, rewrites, the trailer, `scan` itself, any command.
