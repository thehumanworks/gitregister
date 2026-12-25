# M7-5-hardening: what the milestones left as notes
Milestone: M7    Agent: implementer    Depends on: M4 and M5 closed

## Goal
The defects and loose ends that reports and reviews named and no packet took are closed, each with a test that fails first, or are written down as accepted with the reason.

## Requirements
- REQ-STORE-007: local writes are crash-safe: after an interruption at any point the next run completes or repeats the work.
- REQ-NFR-006: no command writes a secret, a token or transcript text to logs or error messages.
- REQ-INST-005: errors say what to do next.
- REQ-NFR-008: everything read from outside is validated against fixed limits before use.

## Design
Each item is its own commit-sized change inside this packet, with its own section in the report.

1. **A killed writer and `git fast-import`.** `git fast-import` (2.34.8 and 2.56.1) does not end, and grows, when its input stops inside a `merge` line (found in M4-2b). A `gitregister` that is killed in the middle of its write could leave such a process holding the lock. First show it: a host test that gives the real Git a stream cut at every byte and waits for Git to end. Then close it in the host, in the way that costs least: the stream goes to Git from a file that is complete before Git starts (under the register, mode 0600, removed afterwards and by `repair`), unless the test shows a cheaper sure way. Measure one write before and after and give both numbers.
2. **An argument that is repeated in an error.** The parser's message for an argument too many, or one it does not know, repeats what was typed, which can be a URL with a password. Every such message shows the argument through `shown_url` when it has the shape of a URL, and at most 80 bytes of it.
3. **`Consent::shown()`** uses `shown_url`.
4. **A remote name with `/`.** Git allows it and `RemoteName` does not: `share` and `fetch` say that the name cannot be used with gitregister and why, instead of "no such remote"; a plain `fetch` or `sync` that meets `register.<such a name>.fetch` says that it left that remote out and why, and does not say "No remote is enabled".
5. **The `.keep` file of a killed fetch** is among what `doctor` counts as leftovers and what the next writer or `repair` removes.
6. **`repair --nothing-running`** names a ref file without an object ID: say what the person should do with it.
7. **`pause` on a register that goes between its two steps** says that there is nothing to pause.
8. **Shell quoting** of `doctor/checks.rs` and `repair.rs` is one function.
9. **`uninstall` after `core.hooksPath` changed** since `init`: it removes what `init` wrote where `init` wrote it, and says where the hooks now are.
10. **The message pass.** Read every message the binary can print (they are fixed sentences in few places: list the places in the report) against three rules: it says what happened, what was not changed, and what to do next; it names a command as the user called the program (`git register` or `gitregister`); no message blames the user. Change words only; a test that compared the old words changes with them and the report lists each.
11. **A remote that stalls.** The store's lock is held while `git fetch` runs (ARCHITECTURE §5.5), and nothing bounds a remote that accepts the connection and then sends nothing. Show first what happens (a stand-in remote that stops answering after the advertisement: how long is the lock held, what do a commit's drain and `show` do meanwhile). Then bound it with what Git offers (`http.lowSpeedLimit` and `http.lowSpeedTime` for http, `ServerAliveInterval` for ssh when the user set no ssh command of their own), passed for gitregister's own fetches only, or report why that is not enough.
12. **Test programs that outlive a killed test run.** Two loops of stand-ins in `crates/host/tests` end when their directory goes but not when the test program is killed (`host/lock.rs` near line 48, `store/killed.rs` near line 127; found in M3-6d round 3). Give them the bound and the group that `crates/cli/tests/cli/running.rs` and `install/held.rs` have, shared if that is cheap, with the trial of M3-6d: the test program killed with signal 9, and nothing of it alive after the bound.

Added on 2026-12-24 (audit of M6-4), item 13: the exclusion and calls that the facts do not keep. In the Claude Code and Codex readers `is_excluded` does not see the path of a file-writing call that has no result yet, nor of one after call 100,000 (`claude/index.rs:72`, `claude/mod.rs:176`, and the same places for Codex). REQ-PRIV-004 says "touched": the exclusion looks at the path of every file-writing call, whatever became of it and however many came before (FORMATS §5.5 says so for Antigravity since M6-4; say it in §5.3 and §5.4 with this packet). Tests per reader: a pending edit of an excluded path, a failed one, and one after 100,000 calls; the files of link evidence stay as they are. This may change `crates/adapters/**`.

Added on 2026-12-24 (audit of M3-12), item 14: `import` of a transcript that grew gives no news (audit of M3-12): `crates/cli/src/import.rs:221` writes `captured/` without touching `tried`, so a commit that waits for that session is decided only at the session's next event, or after a day when it says nothing more. ARCHITECTURE §5.1 step 3 says whoever caused the capture. Test first (a commit waits, the transcript is imported, the next drain decides it), then the fix. Its test is one more of acceptance point 2.

Added on 2026-12-25 (report of M4-2b round 4), item 15: tracing by configuration. The transport commands lose the `GIT_TRACE*` variables (ARCHITECTURE §7.1) but keep the user's configuration, and `trace2.normalTarget`, `trace2.eventTarget` and `trace2.perfTarget` there can turn a trace on as well. Find out with both Gits what such a trace writes to standard error when its target is `2` (a URL with a password, an `http.extraHeader` value, arguments), and if any of it is a secret, switch the three keys off for the transport commands (`-c` with an empty value) with a test like the one for the variables. Its test is one more of acceptance point 2. (2026-12-25, later: the third audit of M4-2b showed the leak with `trace2.configParams=http.*`; the rule is in ARCHITECTURE §7.1 and round 5 of M4-2b builds it. What is left here: check that no other command that shows or stores Git's standard error keeps such a trace.)

Added on 2026-12-25 (second audit of M3-12), item 16: a configuration that names a file which never answers. `crates/host/src/process.rs` has no time limit for a command, so a Git that waits for ever (the audit's case: `mailmap.file` is a FIFO and `git log` opens it) makes a drain wait while it holds the lock. Go through every Git command that runs on the code repository with the user's configuration (the closed list of ARCHITECTURE §7.1) and the keys that name a file or a program it would open (`mailmap.file`, `core.attributesFile`, `core.excludesFile`, `commit.template`, `core.sshCommand` and the like); switch off on the command line what the command does not need, with a FIFO test for each key that mattered. Whether the hooks' commands get a time limit at all is to decide here, with its cost (a slow disk must not lose an event).

Added on 2026-12-25 (report of M3-12 round 3), item 17: a waiting commit that nothing reaches and no pair names is kept by one drain and dropped by the next (ARCHITECTURE §5.1). Two drains inside one amend (the user's slow `post-commit` hook, a `Stop` and a second event meanwhile) lose the link for good; the second audit of M3-12 showed it with real Git (`audit2_first_round` in `.work/_architect/audit-m312-2/install-audit.rs`). Close it with a bound in time rather than in drains, as the 60 seconds of D55 do for a pair whose new commit is gone: such a commit is dropped only when 60 seconds have passed since a drain first found it unreached (decide where that time is kept; the commit's event time will not do, a commit can be amended a day later). What an aborted rebase leaves then stays in the queue for a minute and no longer, and `status` counts it meanwhile. The test is the auditor's scenario with both Gits. The same loss needs only one drain when the day of the amended commit is over, because the commit is then due without news (read in the code by the agent of M3-12, not run): the bound in time covers it too. What the second drain does today: the first keeps the event and `state/tried` no longer lists the commit as decided; the second finds it due without news, unreached and named by no rewrite, and deletes it (`Fate::Settled` in `Sorted::answer`, `crates/core/src/drain/round/commits.rs`); the pair then has nothing to copy.

Added on 2026-12-25 (report of M3-12 round 3), item 18: the tests that run with both Gits do nothing when `GITREGISTER_OLD_GIT` is not set, and `nix build` and the gate inside `nix flake check` run without it, so in the sandbox the old Git is never tried. Give the check derivation the old Git (the architect changes `flake.nix`; ask), then make a missing variable a plain failure in every such test (M3-12's `install::temporary` fails today only when `IN_NIX_SHELL` is set, which goes then).

Added on 2026-12-25 (the architect's hand trial of `log`), item 19: in a repository without any commit, `log` and `show HEAD~1` say that Git cannot list the commits of 'HEAD' and that it names no commit. Say what is the case (there is no commit yet) for every command that takes a range or a commit, with status 0 for `log` and `sessions` (an empty list is an answer) unless ARCHITECTURE §5.7 says otherwise; a test in a repository made by `git init` alone, with both Gits.

## Files
May create or change: `crates/host/src/**`, `crates/cli/src/**`, `crates/core/src/sync/**` (item 3), their tests, `crates/host/tests/**` (item 12)
Must not change: formats (`docs/spec/FORMATS.md` is the architect's: a format question goes into the report), the verification layer, `scripts/**`

## Acceptance
1. Item 1: the cut-at-every-byte test passes with both Gits and no Git process of the test is alive afterwards; killing `gitregister import` at its write (the existing kill tests' technique) leaves no Git running after 5 seconds.
2. Items 2 to 9: one test each that failed before.
3. Item 10: the list of places and of changed sentences is in the report; `tests/e2e` passes.
4. `scripts/gate fast` passes; `cargo test -p e2e` passes with both Gits.

## Out of scope
New commands or flags. Performance work (M7-1). Linux (M7-4).
