VERDICT: BLOCK

The installer can leave Git unable to run hooks, and the drain can permanently lose links. Several failures already have follow-up work planned in `M3-5d`, but they remain present in the reviewed diff.

I verified the supplied diff against `3c65647`, inspected the implementation and tests, and ran read-only Git checks. `git diff --check` passed. I did not run the Rust tests or quality gate because the read-only sandbox prevented Nix from opening its cache lock. I made no file changes.

## Findings

### 1. Blocking — Concurrent installation and removal can break commits and pushes

`crates/cli/src/install/git_hooks.rs:218–234,245–254`  
`crates/cli/src/uninstall.rs:39–54`

Installation writes the command and event in separate Git processes. Ordinary uninstall takes no lock.

A failing sequence is:

1. `init --hooks config` writes the command.
2. `uninstall` sees the command and removes its section.
3. `init` writes the event.

The repository now has an event without a command. I confirmed with Git 2.56.1 that this configuration makes `git hook list` abort with status 128, including when asked about another hook.

**Fix:** Serialize installation, migration and removal from before reading the hook configuration until all changes are complete. Add a deterministic interleaving test using two processes.

### 2. Blocking — Uninstall can remove another repository's shared hooks

`crates/cli/src/uninstall.rs:37–54`  
`crates/cli/src/install/git_hooks.rs:168–179,462–465`

The existence of a register is passed as permission to change shared hooks. A repository-local `core.hooksPath` also counts as permission, regardless of where it points.

Suppose repositories A and B use the same global hooks directory. A installs shared hooks. B creates its own register using configuration hooks. Uninstalling B removes A's shared hooks too.

The existing test at `crates/cli/tests/cli/install/somebody.rs:332` covers a second repository **without** a register and misses this case.

**Fix:** Require explicit permission or recorded ownership before removing shared hooks. A local configuration setting does not establish ownership of its destination.

### 3. Blocking — A named session that arrives after its commit loses the link

`crates/core/src/drain/round/candidates.rs:104–136`  
`crates/cli/src/drain/places.rs:107–146`  
`crates/cli/tests/cli/install/drained.rs:84–95`

`Searched::NotFound` contributes no candidate. With no other waiting session, the commit is settled immediately.

An agent commits before its transcript appears. The detached drain wins the race, removes the commit event, and the subsequent Stop event captures the session without linking it.

The existing integration test explicitly accepts this outcome by checking only `"recorded      1 session, "`.

The Claude search also remains restricted to the commit worktree's project directory, contrary to D42.

**Fix:** Implement the named-session wait and bounded search specified in D42. Restore the assertion for exactly one link and test both event arrival orders. This is already assigned to `M3-5d` points 13–14.

### 4. Blocking — A temporarily missing transcript defeats `Round::missing`

`crates/core/src/drain/round/candidates.rs:179–194`  
`crates/core/src/drain/round/decision.rs:25–34`  
`crates/core/src/drain/round/finish.rs:305–309`

A missing file is a retryable capture failure, but `Round::missing` checks only `Unreadable` and `Git`. The decision also excludes `Missing` from its unread-session classification.

Queue an End event and an unmarked commit for a session that edited a committed file. Temporarily remove the transcript. The session event retries, but the commit can be settled with no evidence. Restoring the transcript fixes capture and cannot recover the discarded commit event.

**Fix:** Use the same retryable-failure classification for capture and commit decisions. Extend `a_commit_is_not_decided_without_a_session_that_is_tried_again` with `Fault::Missing`, including a missing sub-session.

### 5. Blocking — Failure to list session state silently discards candidates

`crates/cli/src/drain/round.rs:155–166`  
`crates/host/src/files.rs:283–292`

`list(host, &directory).ok().flatten()` converts every listing error into an empty session directory.

A transient filesystem error, or 100,001 entries in `state/sessions`, therefore makes a commit appear to have no known candidates. Its event can be deleted without a link or failure indication.

This bypasses the new `has_unread_state` protection entirely.

**Fix:** Distinguish an absent directory from a failed or incomplete listing. Stop the affected decisions and preserve their events. Test both an injected listing error and the directory limit.

### 6. Blocking — Pause can lose queued links and does not synchronize with a running drain

`crates/cli/src/pause.rs:12–23`  
`crates/cli/src/drain.rs:245–254`  
`crates/core/src/drain/round/decision.rs:105–114`

There are two separate problems.

- A drain reads the pause flag once per round. `pause` can return successfully while an earlier round continues to read and store transcripts.
- A paused round keeps session events but can settle commit events using incomplete stored facts. A queued Stop and commit for a previously uncaptured session can therefore lose their link before `resume`.

The paused-commit test at `crates/cli/tests/cli/drain/waiting.rs:321` checks that the session event survives. It does not check that resuming eventually produces the link.

**Fix:** Synchronize pause with active capture and retain commit events whose decisions depend on postponed capture. Test a pause during a blocked capture and the complete pause–resume sequence.

### 7. Major — A failed ledger-version check allows event processing to continue

`crates/cli/src/drain.rs:198–210`  
`crates/host/src/store_io/ledger.rs:42–56`

The drain stops only when `is_ledger_newer` returns exactly `Ok(true)`. An error reading the format is ignored.

With a newer ledger and a transient failure of the format lookup, a round can still settle Start events, move damaged events and charge retries to other events. The specification requires the queue to remain untouched until the ledger format is known.

**Fix:** Propagate format-read failures as a stopped drain. Test a failed format lookup independently of a successfully read newer format.

### 8. Major — A crash can leave `state/tried` suppressing a required decision

`crates/cli/src/drain.rs:259–268`  
`crates/cli/src/drain/queue.rs:85–96`  
`crates/core/src/drain/round/finish.rs:373–377`

The drain removes settled events before writing the updated `tried` file.

Consider a commit already marked decided and waiting. A session grows, its capture succeeds, but the commit decision fails or is postponed. The round clears the decision marker in memory. If the process dies after removing the session event and before saving `tried`, the old marker survives.

The next drain sees no session news and skips the commit until another event arrives or the day expires.

**Fix:** Persist invalidated decision markers before deleting the events that supplied the news. If that write fails, retain enough events to retry. Add a crash test at this specific boundary.

### 9. Major — Queue limits can permanently hide work

`crates/cli/src/drain/queue.rs:31–41`  
`crates/core/src/drain/queue.rs:90–109`

The directory visitor stops at 100,000 names before determining whether the drain can handle them. A stable listing containing that many `pushed`, rewrite or newer-version events can hide a valid session event indefinitely. Non-UTF-8 names are silently skipped.

There is also a separate ordering problem at the 10,000-event round boundary. A commit in the first batch can be settled before a relevant session event in the second batch is considered.

**Fix:** Traverse the complete directory in bounded pieces and establish session dependencies before settling commits. Test both limits with the relevant session immediately beyond the boundary. The directory traversal problem is already assigned to `M3-5d` point 9.

### 10. Major — Configuration removal assumes ownership of the entire section

`crates/cli/src/install/git_hooks.rs:57–73,222–228,245–254`

`Setting::is_there` detects any content in a matching section. Removal deletes the whole section. The `has_others` field is collected but never protects those other settings.

A user who adds a setting to `hook.gitregister-post-commit` after installation loses it on uninstall. A pre-existing command under the same section name can also be replaced by `init`.

**Fix:** Recognize ownership from the generated command and preserve unrelated entries. Refuse ambiguous collisions with a clear explanation. Test pre-existing sections and additions made after installation.

### 11. Major — An installed hook can become too large to uninstall

`crates/cli/src/install/git_hooks.rs:13,336–369,373–390`

Hook files are read up to 1 MiB. The installer does not check the size after inserting its block.

An executable shell hook of exactly 1 MiB is accepted and enlarged. The next `init` or `uninstall` cannot read it, so byte-exact restoration fails.

The agent-settings editor already checks that its output remains readable.

**Fix:** Apply the same rule to Git hook files. Test the largest accepted original file and the first file whose insertion would exceed the limit.

### 12. Major — Agent settings can be written into the working tree

`crates/cli/src/install/agents.rs:39–58,83–108`  
`crates/adapters/src/home.rs:10–21`

Agent-directory selection checks for an absolute path but does not check whether it lies inside a worktree.

With `CODEX_HOME` set to an existing `<repository>/.codex`, `init` can create or edit `<repository>/.codex/hooks.json`. This violates the working-tree guarantee and the installation design.

**Fix:** Check the actual destination against the repository's worktrees before installation or removal. Leave such files alone and report the manual instructions.

### 13. Major — Newer capture state can be overwritten

`crates/cli/src/drain/round.rs:137–148`  
`crates/cli/src/import.rs:190–192`  
`crates/core/src/capture/state.rs:69–80`

The write guard protects newer `facts` files only. `Captured::parse` collapses a newer version and damaged content into the same `None` result.

A version-2 `state/captured/<id>` followed by a successful capture can therefore be overwritten with version 1.

**Fix:** Distinguish newer, damaged and absent state consistently in both import and drain. Preserve newer bytes. This is already assigned to `M3-5d` point 7.

### 14. Major — `private` and `allow` misreport sessions recorded only in newer formats

`crates/cli/src/named.rs:113–129`  
`crates/cli/src/private.rs:23–29`

The lookup considers decoded session records and decoded links. A session represented only by a newer record can therefore be reported as unrecorded.

The command leaves the sharing state unchanged without explaining that the reader cannot establish whether the session exists.

**Fix:** Return an incomplete or newer-format result when the relevant records cannot be interpreted. Preserve the existing sharing state and give update instructions.

### 15. Minor — Comments can be mistaken for installed hooks

`crates/cli/src/install/git_hooks.rs:279–285,325–328`  
`crates/cli/src/doctor/hooks.rs:205–211`

This executable shell script passes the manual-hook detection:

```sh
#!/bin/sh
# TODO: gitregister hook post-commit
exit 0
```

`init --hooks files` leaves it alone, and `doctor` counts it as installed. No commit event is recorded.

The test at `install/somebody.rs:399` checks the two substrings separately and misses their combination.

**Fix:** Recognize the generated manual command or report an uncertain manual installation. Add the combined comment case.

### 16. Minor — The withdrawal performance test does not measure the public query

`crates/core/src/query/tests.rs:52–58`

The counter surrounds the iterator passed directly to `withdrawals`. The subsequent `commit_sessions` call runs outside that measurement.

Reintroducing a per-pair scan in `commit_sessions` would still satisfy the counter assertion if the helper remained unchanged.

**Fix:** Count record visits through the actual public query path while retaining the existing correctness assertions.

## Requirements checked

“Met” below applies to the reviewed implementation and evidence inspected. It does not imply an independently executed test suite.

| ID | Result | Evidence |
|---|---|---|
| REQ-INST-001 | Not met | Findings 1, 2, 10, 15. All three installation mechanisms exist. |
| REQ-INST-002 | Not met | Agent text edits preserve surrounding bytes by construction, but finding 12 violates the destination guarantee. |
| REQ-INST-003 | Not met | Manual-hook detection can produce a false positive. |
| REQ-INST-004 | Not met | Findings 2, 10, 11. |
| REQ-STORE-003 | Met | Commit identifiers support both lengths. Worktree-aware candidate and hook paths are present. |
| REQ-STORE-004 | Not met | Agent settings can be written inside a worktree. |
| REQ-STORE-007 | Not met | Findings 1, 5, 8. Lockless drain coordination from D41 also remains pending. |
| REQ-CAPTURE-001 | Not met | Late-arriving Claude sessions can lose commit attribution. |
| REQ-CAPTURE-002 | Not met | The same timing problem applies to Codex. Multi-file capture remains pending. |
| REQ-CAPTURE-005 | Not met | Newer capture state can be overwritten. |
| REQ-CAPTURE-008 | Not met | Configuration interleaving can leave Git unable to run hooks. |
| REQ-CAPTURE-009 | Not met | Readers drain first, but findings 3–9 leave incorrect or incomplete results. |
| REQ-LINK-004 | Met | Existing ledger observations and additions within the round are both checked for duplicates. |
| REQ-LINK-005 | Not in this change | Trailer logic predates this diff. Installation wiring is included. |
| REQ-LINK-006 | Met | The revised `tool-commit` wording identifies the evidence as heuristic. |
| REQ-LINK-007 | Not met | Missing named candidates can cause fallback attribution before the named session arrives. |
| REQ-LINK-008 | Not met | The shared pure decision exists, but incomplete candidate sets can reach it. |
| REQ-LINK-009 | Met | Oversized-ledger prefixes are refused. Withdrawal processing preserves the per-session results. |
| REQ-PRIV-004 | Not met | Findings 6 and 14. Local sharing state exists. |
| REQ-QUERY-005 | Met | Transcript output distinguishes unread, partial and complete link lists. |
| REQ-QUERY-006 | Met | `queueNotRead` is wired into `show` and `sessions`. Transcript JSON retains its separate contract. |
| REQ-QUERY-009 | Not met | Status counts are implemented, but the missing named-session wait and stale decision markers can misstate what remains. |
| REQ-NFR-006 | Met | Inspected drain logging carries fixed operation names, counts and identifiers. I found no direct transcript-text logging in the changed paths. |
| REQ-NFR-007 | Not met | Findings 7, 13 and 14. The successful newer-ledger detection path is present. |
| REQ-NFR-008 | Not met | Queue traversal and candidate enumeration mishandle limits. |
| REQ-VER-001 | Met | No newly introduced panicking construct or unbounded recursion identified in the changed pure code. |
| REQ-VER-003, REQ-VER-005 | Not in this change | No proof harness or verified-perimeter changes. |
| REQ-CAPTURE-007, REQ-LINEAGE-001 | Not in this change | Scan and rewrite processing are assigned to M3-7. |

## Questions for the architect

1. **Should `queueNotRead` also cover event-level Git failures?** A failed store transaction can leave events waiting while the drain returns success and the reader reports `queueNotRead: false`. I recommend reporting incompleteness whenever required work failed.
2. **How should an excluded session affect marker-only links?** `Looked::Skipped` can still contribute a named session with no facts to the link decision. Should `register.exclude` suppress that link as well as capture?
3. **Has the reachability command been tested on Git 2.34 and 2.42?** `standing.rs:111` combines `--stdin`, `--not` and `--all`. Git 2.43 changed their interaction. I verified the current Git path only.
4. **Do the installed hooks meet REQ-NFR-004 on the reference fixture?** I could not independently measure the 20 ms budget, including the shell wrapper and `post-rewrite` input preservation.

The highest-priority fixes are the configuration race, shared-hook ownership, and preservation of commit events until their evidence has been considered.