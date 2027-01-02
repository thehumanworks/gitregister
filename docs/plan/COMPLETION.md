# Gitregister completion checklist

This is the acceptance record for the integration branch based on `c90b674`.
[ROADMAP](ROADMAP.md) sets the closing conditions. [HANDOFF](HANDOFF.md) §5
is an earlier queue. A tick in the implementation table means the change is
in this tree. The checks and limits below determine whether it is ready to
release. The [product requirements](../spec/PRODUCT.md) and
[required IDs](required.txt) give the exact scope.

## Follow-up on 2 January 2027

The [D112 fix and regression checks](reports/M4-4a-draft-evidence.md)
supersede the abandoned-draft finding in the December handoff below.
They are not a sign-off on the other acceptance work.

## Handoff on 31 December 2026

The owner merged [PR #1](https://github.com/thehumanworks/gitregister/pull/1)
as `d88c037` after the handoff. The [binary preview](reports/M7-6-release.md#binary-preview)
adds installation evidence to the pre-merge results below.

GATE-BLOCKED: D112 remains unresolved. The large-session timings miss
REQ-NFR-004. The workspace, full verification and platform gates lack
a passing run. Both independent reviews are complete. The second
blocked draft `7d957d7` (original `5b75be1`). The four corrections
listed below have focused results, with no independent sign-off on
subsequent changes.

The last tested draft was `c8cc0a396631975c58f28cd53721c6caf56fcb40`.
The [verification record](reports/verification-integration.md#checks-on-31-december-2026)
distinguishes results for this tree from those for earlier builds.
This handoff changes documentation only.

- [x] Format checks, shell lint, Cargo check and Clippy for libraries
  and binaries, offline release build and installed help passed on
  Linux. Both Git 2.56.1 and 2.34.8 found both executable names.
- [ ] M4-4a and M4-6b. The D112 finding blocks REQ-PRIV-002 and
  REQ-STORE-007. Related REQ-PRIV-003 and REQ-SYNC-006 lack final
  verification. Work on the finding stopped at the safety flag.
- [ ] The updated installed suite at `3ca8ec0` stopped after 170 passes.
  Neither the full suite nor the two-clone demo ran on `c8cc0a3`.
- [ ] REQ-VER-003, REQ-VER-004 and REQ-VER-007. See the
  [incomplete gates](reports/verification-integration.md#incomplete-gates).
  There is no pass for `scripts/gate fast`, `scripts/gate full` or
  a strict `nix flake check`.

## Implementation

| In tree | Requirement or handoff item | Evidence |
|---|---|---|
| [x] | M0, TOOL, NFR. Workspace, private store and pinned environment | `M0-done`, `flake.lock`, [flake](../../flake.nix), [gate](../../scripts/gate) |
| [x] | M1, STORE, LEDGER, LINK, REDACT. Data contracts | Kernel and core, [format vectors](../spec/vectors/), [perimeter](../../verification/perimeter.toml). New event and watch vectors accompany D107 and D108. |
| [x] | M2, local product and repair. Recover a cut capture, keep the only copy through maintenance | [M2-9](reports/M2-9-store-beside-git.md) `19f424f`, [M2-10](reports/M2-10-session-refs-first.md) `932573c`, [doctor and repair](reports/M7-5g-doctor-repair.md) `dec2f34`. See D90, D96, D101 and D102. |
| [x] | M3, CAPTURE, LINK, INST, LINEAGE. Hooks, scan and drain termination | Existing `2ca5b33` and `e697efc`, scan `4c6f1b4` and `5b46a8f`. [Real session history](../research/agent-hooks.md) is prior evidence for Claude Code and Codex. |
| [x] | M3-21 through M3-25, queue order, durable news, crashes, packing and silent growth | `d8a49c0`, `4a43c21`, `82f86f5`, `74a9c5a`, `be38001`, `98cf851` and `d41f80e`. [Drain models](../../verification/models/drain/), [D104–D109](../spec/DECISIONS.md), [inference tests](reports/M7-5-106-107.md). [Real sources across turns](reports/M3-25-real-source.md) and [models](reports/MODEL-real-source.md), `90a8cae`, `2d1ddc2`, `3089180` and `3bcaf0a`. |
| [ ] | M4, SYNC, PRIV, LEDGER. [D112 follow-up](reports/M4-4a-draft-evidence.md). Two-clone sharing and withdrawal, signing, deletion and on-demand reads | Main already had M4-3, M4-4a, M4-5a, M4-6a, M4-7 and M4-9. Added [scrub](reports/M4-4b-scrub.md) `f418ee9`, [automatic sync](reports/M4-5b-auto-status.md) `c0d9138`, [evidence of a push](reports/M4-5c-push-outcome.md) through `cfd2aaf`, [lockless recovery](reports/M4-8-removal-without-locks.md) `0682544`, trust advice `3ff5bd2`, [deletion tests](../../tests/e2e/tests/deletion.rs) `f4233d6` and [reader cleanup](reviews/integration-2026-12-29.md) `f7673f2`. |
| [x] | M5, QUERY, LINEAGE, FORGE. Reading, attribution, export, policy and collaboration | [History](../user/reading-history.md), `0266c92`, `5ec41d6`, `83137c0`, M5-8 and M5-10a on main. [Check](reports/M5-5-check.md) and [acceptance](../../tests/e2e/tests/check.rs) `f76bbcd`. [CI templates](reports/M5-10b-forge-ci.md) `a88d49b`. |
| [x] | M6, SERVE and additional agent | [Local viewer tests](../../tests/e2e/tests/viewer.rs), [agent setup](../user/agents.md), Antigravity grouped dispatch `6d67bf7` and [import after source removal](../../tests/e2e/tests/capture.rs) `a4d2e3c`. There is no live Antigravity run. |
| [x] | M7-2, M7-3, M7-6, INST and TOOL. Manual pages, user guides, version and offline install paths | `aeb7961`, [install guide](../user/getting-started.md), [changelog](../../CHANGELOG.md), [release decisions](reports/M7-6-release.md). |
| [x] | M7-4, NFR. Linux compatibility and lock inheritance | [Linux report](reports/M7-4-linux.md), `c21e7dc`. Earlier macOS evidence is dated separately. |
| [x] | V-1 through V-3. Separate proofs and model checking | [Kani harnesses](../../verification/proofs/), [model catalogue](../../verification/models.txt). Unbounded K2 and K3 (VER-006) are a stretch goal. |
| [ ] | M7-1, M7-7 and M7-8, NFR. Performance measurements and sync | [Performance fixture](../../tests/perf/) expanded in `7362e5d`. [Earlier measurements](../perf/REPORT.md). [One-link sync](reports/M7-8-sync-ledger.md) reuses a matching ledger under lock (`7d419cd`). On both Gits one-link sync read two full trees instead of three. The [quiet trials](reports/verification-integration.md#quiet-hook-and-ledger-trials) met the hook and ledger limits. [Full-size 30 MiB results](reports/verification-integration.md#large-session-timings) miss two limits with Git 2.56.1 and all three with Git 2.34.8. |
| [x] | M7-5. Hardening and drain observations | [All 143 dispositions](reports/M7-5-closeout.md) distinguish fixes from measured costs, retained limits and host trials. [Drain report](reports/M7-5-drain.md) includes grouping, retries, waiting counts and memory cost. |

## Integration provenance

The GitHub base had no open issues or pull requests at intake. Three remote
work lines still differed from the implementation on main. Their changes
were reconciled as `dec2f34` (doctor and repair, source `c0b1bb0`),
`4c6f1b4` (scan, `64d3dd9`) and `d8a49c0` (drain, `c04ca9c`). The
already-landed portions of the pause branches were left alone. The two
parked acceptance patches now have live counterparts in the check and
deletion suites. No other branch was changed.

The commit IDs in these notes identify the original local sequence. Git
transport lost authentication. The GitHub connection saved 108 commits
through `5adbc02` as one checkpoint at `2d1a8a9`. The two trees are
identical (`81a60940f6c4654a5c5ce7de8d589a4b33617f10`). The next checkpoint,
`598248f`, has the tree of `f7673f2`. After normal Git access returned,
the first 206 original commits through `3a860c3` were pushed to the separate
branch `codex/gitregister-original-history-1229`. In an independent bare repository
the fetched commit list matched exactly, `git fsck --full` passed and
`3a860c3` had the same tree as draft head `705ed59`. The pull request
targets GitHub `main`. No GitLab branch was pushed. A fresh fetch
of both branches through `018b9c8` verified all 228 original commits,
passed `git fsck --full` and matched the draft at `3ca8ec0` (tree
`2ac4442a7436b3a68288e817636dc19779b62478`). A new bare fetch checked
all 233 original commits through `2cd2d69` and the tree of draft
`8984099` (`a238b982d373f97ec86a0606b7bc3a27008db4f7`).
The original commit list matched its source and `git fsck --full` passed.

Before this documentation update, an independent bare fetch of both
GitHub branches verified all 236 original commits through `2e8a0f7`
and 115 draft commits through `c8cc0a3` after the same base `c90b674`.
Both tips had tree `d46a2458eb7386c8ebf18247f80d5fe5074bf08c`.
The list of original commit IDs matched the local sequence. The bare
repository had no alternates and passed `git fsck --full --no-dangling`.

## Verification and release boundaries

- [x] The 93 due IDs are traceable with `scripts/qa/req-trace.sh --required docs/plan/required.txt`.
  TOOL-001 and VER-003 through VER-007 are established by environment or
  verification work outside product tests. Traceability counts coverage of
  IDs, not test outcomes.
- [x] `python3 -I scripts/qa/pipelines.py` exercised 28 job outcomes across
  two definitions. No hosted pipeline was started.
- [x] [Policy and forge commands](reports/verification-integration.md#policy-and-forge-commands)
  at `6c7da97`. All 8 policy, 34 forge sync, 43 comment and 14 harness
  cases passed with local fixtures.
- [x] The pinned dependencies, source, perimeter, traceability, shell lint,
  pipeline examples, repository isolation, README checks, both Rust
  format checks and `nixfmt --check flake.nix` passed on `5205e35`,
  `d7aa756`, `873a09b`, `9c14e9c`, `f54a4b2`, `85235f4` and `2cd2d69`.
  [All-system flake evaluation](reports/M7-4-linux.md#platform-checks-on-the-integration-branch)
  passed on `6ee3c98`, `8ae5e4f`, `3d04787` and drafts `3ca8ec0` and `8984099`.
- [x] `cargo check --workspace --all-targets --locked --offline --keep-going`
  passed in a separate checkout at `9c14e9c`. Cargo 1.99.0 checked all
  targets without optimisation in 89 min 14 s. The repeat at
  `f54a4b2` with the malformed-advertisement test passed in 1 min 11 s.
  At `85235f4` with the revised pause scenario it passed in 1 min 41 s.
  At `2cd2d69` with the new capture paths and CLI tests it passed in 5 min 37 s.
- [x] `cargo clippy --workspace --all-targets --locked --offline --keep-going -- -D warnings`
  passed at `0b80f46` in 135 min 58 s. The next run caught an unnecessary
  clone in the single-remote signature assertion. Using a borrowed slice
  at `e024437` kept the same expected value. The incremental workspace
  check passed in 59.32 s. The same checks passed with the performance
  report and repair changes at `e8390a4`. Clippy took 11 min.
  With the late purge test at `a4ccbbc` it passed in 6 min 38 s.
  At `25d63af` it passed with the scrub and push tests in 12 min 59 s.
  The updated hook diagnostic at `5205e35` passed in 10.25 s.
  At `d7aa756` the check passed in 49 min 32 s. The workspace with
  all four product fixes and the concurrent-reader change passed
  at `873a09b` in 116 min 42 s. At `9c14e9c` the incremental run
  with the revised scan assertion passed in 4 min 10 s. At `f54a4b2`
  it passed in 32.43 s. At `85235f4` it passed in 53.08 s. At
  `2cd2d69` it passed in 2 min 10 s.
- [x] All 36 [manual pages](reports/M7-2-man-pages.md) passed mandoc.
  Both Gits displayed the right pages in the temporary dev prefix.
- [x] [Mutation result checks](reports/verification-integration.md) at
  `6c7da97`. Twelve controlled cases and two real kernel mutations passed
  the result checks. The corrected draft lists 7,326 mutations. All
  seven exceptions matched. Of 14 targeted [advertisement changes](reports/M4-5c-push-outcome.md#checking-the-whole-advertisement),
  two survived. A new regression caught both in isolation. It passed
  with all 50 earlier transport cases at `f54a4b2`. The replay caught
  all 14 mutations.
- [x] [Mutation checks for large captures](reports/verification-integration.md#mutations-of-the-new-readers).
  At `a4c53bf` the tests caught 16 of 23 changes. Five would not
  compile. The other two were equivalent for every byte. Draft
  `3ca8ec0` lists 7,339 mutations and all nine exceptions match.
  The full run is still due.
- [x] [D109](reports/MODEL-real-source.md) checked 378 and 4,286 distinct
  states. Twelve negative controls failed as expected. [M3-25](reports/M3-25-real-source.md)
  lists 14 focused core checks and two CLI checks. They use a focused
  harness and do not replace the workspace run.
- [x] [D109 mutation replay](reports/M3-25-real-source.md#d109-mutation-replay).
  All 49 baseline tests passed. Two new tests caught the four previous
  survivors. The fifth mutation was a control and was caught again.
- [x] Offline workspace builds at `6c7da97` and `949a734` with the dev profile at
  optimisation level zero. Both executable digests are in the
  [integration report](reports/verification-integration.md).
- [x] [Drain and library tests](reports/verification-integration.md#drain-and-library-tests).
  Six library targets passed 177 tests and eight core targets passed 128.
  The adapter, render, serve and performance packages passed 353 tests
  at `6c7da97`, including five of the same library tests.
  All 303 fixed drain cases passed with the D106 fixtures at `fc3df08`.
  At `c596b24` both groups of the full drain run passed, 321 tests in
  total including all generated cases. Eight more targets passed 133
  ledger, link, marker, record and session tree tests.
- [x] [Installation and pipeline commands](reports/verification-integration.md#hook-event-counts-under-load).
  All 15 CLI installation tests and the pipeline test passed at `6c7da97`.
- [x] [Hook counts on the installed release](reports/verification-integration.md#hook-event-counts-under-load).
  The installed hook case passed twice. The direct hook counts missed
  one rewrite invocation, then one push on repeat. In a separate
  diagnostic one of 200 invocations returned before reading any input.
  The two cases passed on the installed release with all 800 rewrite
  events and all 200 pushes. All eight direct hook timings missed the
  strict bound under load.
- [x] [Additional core targets](reports/verification-integration.md#core-selection-on-a-long-chain).
  At `c596b24` 305 of 306 cases passed. The remaining case got the
  expected selections for 20,000 sessions and missed the 60 s time bound.
  It passed in 12.45 s on the same revision after the host restarted.
- [x] [Cross-worktree evidence](reports/verification-integration.md#an-edit-in-another-worktree).
  Both new fixed cases passed at `fc3df08`. The test harness now accounts
  for the edit disclosed by the other event at seed 1. All four affected
  properties passed 3,000 inputs each. Three negative controls failed as
  expected.
- [x] [Unwritten marker across worktrees](reports/verification-integration.md#a-marker-kept-for-an-unwritten-state).
  The previous library failed seed 1114 and the reduced case. Both
  passed with 13 controls at `c596b24`. The complete 3,000-input
  property and the fixed regression also passed together under Cargo.
- [x] [Squash recovery](reports/verification-integration.md#a-squash-interrupted-during-retirement)
  and [growing transcripts](reports/verification-integration.md#packing-and-command-counts).
  All seven failures reproduced in the earlier CLI suite. The corrected
  cases, a second squash case and both full packing and counting files
  passed in focused harnesses. The CLI also confirmed the one-minute
  wait and original commit ID.
- [x] [Fetch interruptions](reports/verification-integration.md#interruption-checks-during-fetch).
  With `2cd2d69` test sources and the gate libraries, both Git
  versions recovered from 286 first-fetch cuts, 309 later cuts,
  partial inputs and 309 failed calls.
- [x] [An abandoned session draft](reports/verification-integration.md#an-abandoned-draft-in-a-receiving-clone).
  [D112](reports/M4-4a-draft-evidence.md) covers a purge that arrives
  after a temporary session ref was cleaned up. The loose and packed
  cases that failed at `3ca8ec0` pass with both pinned Git versions.
- [x] [Combined recovery and sharing checks](reports/verification-integration.md#combined-checks-of-recovery-and-sharing).
  All 41 selected CLI cases passed under Cargo at `1fadf49`. At
  `92e03ee` the same cases and fifteen additional tests passed,
  including durable removal of the purged session from the watch file,
  interrupted capture, lockless removal and recovery after a tombstone.
- [x] [Host cleanup](reports/M7-5-143.md). At `8921437` both focused
  regressions passed two series of twenty repetitions. Dropping the
  retry and the background worker failed both. The Cargo repeat passed
  all 37 library tests and 168 host tests, including both earlier failures.
- [x] [Original ancestry during transfers](reports/M7-5-history.md#original-ancestry-during-transfers).
  At `49194fc` eight focused cases passed. Both Gits retained a real
  rejection diagnostic while suppressing advice about the empty graft
  file. Three negative controls caught the old or altered settings.
  Both Gits also found the [unsigned ancestor](reports/M7-5-history.md#an-unsigned-ancestor-behind-a-local-graft)
  hidden from the plain Git control. The two altered controls failed.
  At `bab3bd2` all [109 transport tests](reports/M7-5-history.md#complete-transport-rerun)
  passed under Cargo, including all four earlier failures.
- [x] [Oversized ledger](reports/verification-integration.md#an-oversized-ledger-in-text-and-json).
  The focused driver for `949a734` checked both output formats,
  the 512 MiB limit and the readable narrow range. Four controls
  rejected incorrect output or status.
- [x] [Killed writers and a missing index](reports/verification-integration.md#killed-writers-and-a-missing-index).
  Both focused cases at `900712e` passed. Two negative controls failed
  as expected. All four lockless [import retries](reports/M7-5-1.md)
  recovered the full transcript. The CLI repair case passed at `6c7da97`.
- [x] [Deferred removal and damaged copies](reports/verification-integration.md#lockless-removal-and-damaged-copies).
  Nine corrected cases passed in focused harnesses. They include 36
  combinations of damage, Git, format and caller. Both negative controls
  failed as expected.
- [x] [Two-step ref updates](reports/M2-10-session-refs-first.md#interrupted-ref-updates-without-a-store-lock).
  The corrected case passed on both Git versions. Moving the ledger
  early failed the check on the first attempt.
- [x] [Complete store target](reports/verification-integration.md#store-suite-after-the-fixes).
  At `56156f1`, all 207 tests passed, including the twelve earlier failures.
- [x] [Git collection and CLI repair](reports/verification-integration.md#what-git-removes-during-collection).
  Both Gits discarded a loose duplicate during non-pruning collection
  and an unfinished pack during immediate pruning. Two repair cases
  and the late purge case passed in focused harnesses. The latter
  checked that the remote finished while the local removal stayed
  open through the ledger update. Four repair controls and the
  unprotected file on both Gits all failed as expected.
  Both repairs and the late purge case passed together in Cargo at `bd99338`.
- [x] [M3-22 takeover and concurrent writers](reports/M3-22-drains-without-locks.md).
  The fresh two-process trial passed 20 takeovers and 20 same-clock
  controls. Twelve fixed CLI cases passed, including 200 pairs of hooks
  and 200 pairs of pauses. All [100,000 simulated schedules](reports/M3-22-drains-without-locks.md#extended-schedule-trial)
  passed, with seeds 0 through 99,999.
- [x] [M3-23 packing](reports/M3-23-packing.md#both-git-versions-on-the-installed-release).
  Both Git versions processed ten growing captures in each of two stores.
  The intact stores passed Git integrity checks. Each damaged store
  logged exactly two errors at the expected threshold crossings.
- [x] [Offline release install](reports/verification-integration.md#installed-release-binaries)
  at `b26d14d`. Both Git versions passed the command, help and demo
  checks. At `7bf2aef` the fresh target and temporary home in
  `scripts/qa/install.sh` also passed with Git 2.56.1.
  [After the review fixes](reports/verification-integration.md#offline-release-build-after-the-four-corrections),
  both Gits again passed the installation and demo checks at `8ae5e4f`.
  [The installed draft](reports/verification-integration.md#installed-draft-with-all-product-corrections)
  at `1a52120` passed them again on both Git versions. So did the
  [release with the capture changes](reports/verification-integration.md#installation-after-the-capture-changes)
  at `3ca8ec0`.
- [x] [Recover an interrupted large pack](reports/M7-7-capture-speed.md#repeating-the-interruption-with-installed-commands).
  With `3ca8ec0`, all four combinations of Git and object format
  preserved the previous blob and produced the same redacted bytes
  and snapshot at the same path as `1a52120`.
- [x] [CLI selection](reports/verification-integration.md#cli-test-selection-since-the-handoff).
  All 301 selected test names and 21 additional controls passed across
  `bd99338` and `85235f4`. The two runs after restart covered the
  corrected pause case and all 66 cases still outstanding.
- [x] [Uninterrupted installed-release suite](reports/verification-integration.md#uninterrupted-run-against-the-installed-release).
  The installed draft `1a52120` passed all 712 integration tests in
  37 targets plus the documentation test in 53 min 28 s. No test was
  filtered out or ignored. The earlier attempts follow.
- [x] Repeat the failures from the first complete
  [end-to-end package](reports/verification-integration.md#end-to-end-suite)
  at `6c7da97`. That run passed 702 of 710 integration tests and one documentation
  test. Two fixtures were corrected later. Six cases timed out.
  The release reruns of scan, viewer and the second worktree passed.
  The three other timeouts were in `messages`.
- [x] [Rerun after review](reports/verification-integration.md#the-712-case-suite-after-the-review-fixes).
  At draft `45bdfe0` the unoptimised run covered all 712 cases across
  a host restart. It had 708 passes and four timeouts. The documentation
  test passed. All four timeouts and three controls passed with normal
  optimisation and the original deadlines.
- [x] [Timing-sensitive repeats](reports/verification-integration.md#timing-sensitive-tests).
  After the restart all 86 kernel tests passed at `6c7da97`.
  At `c596b24` the 20,000-session test passed in 12.45 s.
- [x] [Large-message diagnostic](reports/verification-integration.md#large-messages-on-both-gits).
  All 32 measured commands returned the expected output on both Git
  versions. The largest memory reading was 15,988 KiB against 62,500 KiB.
  Both Gits also passed the separate oversized-message check. These
  runs used a longer process limit. The subsequent normal-profile run
  above passed with the original limits.
- [x] [Small fixtures](reports/verification-integration.md#performance-fixture-on-linux).
  All three built. The hooks and ledger commands finished.
  The drain sequence timed out. The earlier release executable, load
  and reduced size rule out using these numbers to close M7.
- [x] [Full SHA-1 fixture](reports/M7-8-sync-ledger.md#completed-sha-1-fixture).
  All 100,000 distinct ledger links matched the commit trailers. The
  10,000 commits had ten links each and the 20,000 sessions appeared
  five times each. These are checks of the fixture, independent of timing.
- [x] [One-link sync at full size](reports/M7-8-sync-ledger.md#one-new-link-on-the-full-fixture).
  On identical inputs the two builds published the same tree. The release
  read the local ledger once and the preview twice. Both full checks
  passed for 100,201 records, 521 ledger commits and 200 transcripts.
- [x] [Full-size performance observations](reports/verification-integration.md#full-size-hook-and-ledger-trials).
  The 16 hook and 21 ledger measurements finished. The nine hook
  and five ledger measurements with bounds all missed them under load.
  The report now identifies the actual sample count and the checkout
  used to collect facts separately from the measured program's version.
- [x] [Quiet hook and ledger trials](reports/verification-integration.md#quiet-hook-and-ledger-trials).
  With `1a52120`, all nine Git hook measurements and all five
  REQ-NFR-005 measurements met their p95 limits on the reference
  SHA-1 fixture. One-link sync took 6.50 s at the median.
- [ ] [Large capture and drain timings](reports/verification-integration.md#an-open-session-in-the-drain-fixture).
  The first full-size attempt missed three bounds before an open
  synthetic session held up a later marked commit. With [the session
  teardown](reports/verification-integration.md#closing-a-synthetic-session-between-measurements)
  corrected, all 11 measurements completed on the reduced fixture.
  On the [full fixture](reports/verification-integration.md#large-session-timings)
  at `c8cc0a3` both Git versions finished all 11 rows. Only the growing
  import with Git 2.56.1 met its bound among the six 30 MiB comparisons.
- [x] [Synthetic two-clone demonstration](kit/demo/DEMO.md) on `6c7da97` and `949a734`
  with both Git 2.34.8 and 2.56.1. Attribution, private refusal, explicit
  consent, 14,998 matching redacted bytes, loopback viewer, offline comment
  preview, purge and all three `git fsck` checks passed. The [trial
  record](reports/verification-integration.md) gives the revisions, binary
  digests and commands.
- [x] [Reproduce the demo on the exact reviewed commit](reports/verification-integration.md#demonstration-on-the-reviewed-github-commit).
  Draft `7d957d7` passed on both Git versions, including a fresh
  second clone and a local comment preview. The
  [corrected draft](reports/verification-integration.md#repeat-on-the-corrected-draft)
  at `45bdfe0` passed the same checks with all four fixes.
- [x] [Pending pushes](reports/verification-integration.md#a-pending-push-and-its-clock).
  A repeated push to the same remote counted twice. Only the expired
  marker disappeared in the offline command trial. The corrected
  test passed twice in a focused harness and caught three controls.
  It also passed alongside the one-hour expiry case under Cargo.
- [x] [Interrupted scans](reports/verification-integration.md#a-capture-note-during-an-interrupted-scan).
  The revised capture check, the interruption sweep and the queued
  commit check passed at `bd99338`. The three earlier scan discovery
  failures passed together again. The selections covered all 95 scan tests.
- [x] [Interrupted scrub](reports/verification-integration.md#the-last-reply-of-a-scrub).
  All 48 interruptions passed in a focused harness and both negative
  controls failed as expected. The same test and four remote cases
  passed together under Cargo at `bd99338`.
- [x] [Reader cleanup](reviews/integration-2026-12-29.md) passed the
  original two-clone test on both Gits. Seven scrub tests, three ledger
  tests and two lockless drain tests passed in the focused CLI run.
  The [combined Cargo run](reviews/integration-2026-12-29.md#combined-cargo-run)
  passed all twelve and all eight cases from the first review.
- [x] [Deletion and withdrawal](reports/M4-6b-e2e-deletion.md). All
  24 deletion cases passed on the integrated dev build at `6c7da97`,
  including the five that failed in the earlier run. See the stronger
  queued-event check below.
- [x] [Queued capture, purge and incomplete clones](reports/verification-integration.md#queued-captures-and-partial-clones).
  The four focused cases passed on both Gits. The two negative controls
  failed as expected. The fixtures are together at `b8fc903`.
- [x] [Combined end-to-end rerun](reports/verification-integration.md#combined-sharing-deletion-and-transport-targets).
  With the corrected fixtures at `080c15b`, all 40 sharing, 24 deletion
  and 21 transport cases passed. The CLI digest matched `6c7da97`.
- [x] [First independent review](reviews/integration-2026-12-29.md).
  All three findings have changes in the tree. Seven new regressions
  reproduced the faults on the earlier product. The same tests and a
  control all passed on the corrected product.
- [x] [Final independent review](reviews/integration-2026-12-30.md).
  The reviewer blocked `5b75be1` on four findings. This used pass two of two.
- [x] Reproduce the four failures and integrate corrections. A queued
  stop can hold a commit in another worktree (`170f466`). Missing
  transcript evidence under an exclusion rule withholds a link (`d7aa756`).
  A failed amend move keeps its rebase evidence across worktrees (`3bcaf0a`).
  [D110](reports/M4-5c-push-outcome.md) checks an actual ref update
  before automatic publication (through `cfd2aaf`).
- [x] [Direct rejection and hook upgrades](reports/M4-5c-push-outcome.md#evidence).
  After a rejection, the remote had two register refs at `949a734`
  and zero at `cfd2aaf`. The next accepted push published both
  refs. All six local upgrade cases and all 54 tests in the `hooks`
  and `reach` targets passed. All 109 host and 50 core transport cases
  passed at `cfd2aaf`. At `bd99338` Cargo passed the 22 hook and
  configuration cases after both commands finished linking. All
  25 automatic sync cases passed in two runs.
  [Missing evidence](reviews/integration-2026-12-30.md#unavailable-stored-evidence)
  withheld a marker link on both Git versions. Restoring the source
  allowed the waiting capture to finish. The seven drain and seven scan
  exclusion tests passed in one Cargo invocation at `bd99338`.
- [x] [Pause and work in another worktree](reviews/integration-2026-12-30.md#pause-and-work-in-another-worktree).
  The four new cases and two drain properties passed together under
  Cargo at `d7aa756`. The remaining 319 cases passed in a second run,
  covering the entire 325-test drain target before D110. All 12 queue,
  worktree and scope cases selected at `cfd2aaf` passed with D110.
  A wider CLI run at `bd99338` caught a stale assumption about a
  [second worktree during a pause](reviews/integration-2026-12-30.md#a-paused-drain-with-an-unwritable-state-file).
  The original case failed and the revised one passed against the same
  libraries in a focused harness. All 13 pause and failed-write cases
  then passed together under Cargo at `85235f4`.
- [x] [Concurrent readers](reports/verification-integration.md#two-readers-of-a-transcript).
  M7-5 item 121 has a correction at `97e727d` for a false cleanup
  warning. At `bd99338` both the late reader case and the control
  for genuinely stranded data passed together under Cargo.
- [x] [Failed amend in another worktree](reviews/integration-2026-12-30.md#a-rebase-in-another-worktree).
  All 17 queue tests passed together in the CLI library at `bd99338`.
  The regression runs provide evidence for all four corrections.
  The independent verdict applies to the earlier version.
- [ ] [Kernel proofs](reports/verification-integration.md#kernel-proofs-req-ver-003).
  The initial run verified 10 of 82 harnesses. Two individual cases
  that timed out passed after the host restarted. A separate run at
  `251353c` recorded 22 successes and one timeout before it stopped.
  The complete suite still needs a pass.
- [x] [Extended drain diagnostic](reports/verification-integration.md#drain-runs-with-a-longer-diagnostic-limit).
  `Drain.news.cfg`, `Drain.cfg` and `Drain.files.cfg` completed all three
  temporal branches with 61,819, 78,591 and 121,480 distinct states.
  They needed 70, 63 and 67 minutes under load.
- [x] [Fast configurations of the 13 changed models](reports/verification-integration.md#other-configurations-of-the-changed-models).
  All 23 have a result without errors. Thirteen came from the Nix
  check, nine from separate diagnostics with longer limits and one
  from the [push model](reports/MODEL-push-witness.md).
- [x] [All 49 fast configurations](reports/verification-integration.md#all-49-fast-configurations-at-the-original-limit).
  At `67bdfbe` the standalone model step passed in 20 min 11 s with
  the original 180 s limit. Thirty ran afresh and 19 came from the cache.
  Together they accounted for 6,844,751 states across separate searches.
- [x] At `2e8a0f7` the standalone `scripts/qa/tla.sh fast` passed
  all 50 small configurations in 81.675 s, eight fresh and 42 cached.
- [x] [Eight changed full configurations](reports/verification-integration.md#changed-full-configurations).
  Both lockless on-demand checks passed. The three scan and three drain
  checks reached the one-hour limit on this run. All six passed on
  [repeat at the same limit](reports/verification-integration.md#repeating-the-full-drain-configurations).
  The eight checks account for 17,618,064 states across their separate
  state spaces. They cover eight of the 33 full configurations.
- [ ] Milestone checks, including `scripts/gate full` and `nix flake check`.
  In the first full run 36 of the 47 small model configurations exceeded
  the 180-second limit. At `a3f2700` the Nix gate ran all 48 small
  configurations. Fifteen passed, and 33 timed out. In the
  [49-configuration fast run](reports/verification-integration.md#repeat-with-all-49-fast-configurations)
  at `873a09b`, 19 passed including six cached results and 30 timed out.
  The standalone repeat above passed after the host restarted.
  The fast gate at `65a5c81` reached workspace tests and recorded nine
  failed cases before it stopped. Focused checks on later revisions
  do not establish a passing gate.
  Strict Nix sandboxing could not start on this host.
  [Linux checks](reports/M7-4-linux.md)
  distinguish evaluation from a build in the sandbox.
- [x] [Preview packaging](reports/M7-6-release.md#binary-preview) at `ddeb1f5`.
  Four native archive checks passed, including macOS on both architectures.
  The distribution includes a signed Packslip bundle and a binary Nix flake.
- [ ] External checks. The [compatibility table](../user/compatibility.md)
  separates installation checks from the outstanding live forge and agent trials.
- [ ] A stable release and the licence decision remain with the owner.

## Handoff items outside the repository

The [walk-through](kit/demo/DEMO.md) and its local HTML generator now
include `why`, `purge`, `transcript --fetch` and a read-only preview of
`forge comment`. This checkout cannot update the two private artifacts
named in [the older handoff](HANDOFF.md#9-open-with-the-owner).
The GitLab comment trial and cleanup of its scratch project remain
unverified. The [prior GitLab sync trial](reviews/M5-9-real-gitlab-trial.md)
tested a different command on an earlier build.
