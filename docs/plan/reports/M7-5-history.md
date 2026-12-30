# M7-5, reading history

REQ-QUERY-002, REQ-QUERY-003, REQ-QUERY-004, REQ-QUERY-006, REQ-LINK-008, REQ-NFR-005, REQ-NFR-008, REQ-NFR-009.

## History and authorship

* **21, 25.** Gitregister follows original objects and parents. The host sets `GIT_GRAFT_FILE=/dev/null` on code and store Git calls alongside `GIT_NO_REPLACE_OBJECTS=1`. The help and user guide explain why ordinary Git can disagree. With both pinned Gits (2.34.8 and 2.56.1) a synthetic three-commit history fell to one commit with a graft at HEAD. Disabling replacements alone fixed a replacement ref, but only ignoring the graft file too restored both the original count and the original line owner. Extended `what_differs_from_git_blame_is_in_the_help` to check both log and blame. No change to how other programs run.
* **25.** With both Gits, a change to a gitlink with `ignore = all` in .gitmodules was missing from the drain's raw `diff-tree`, with and without a literal path filter. Both forms returned the path with `--ignore-submodules=none`. Added this flag to the shared history query. The regression `a_hidden_submodule_still_changed` checks an actual files link with no marker or matching commit call.
* **72.** D79 and `a_sub_agent_that_somebody_unlinked` already exclude a withdrawn sub-agent's own pair. This preserves the withdrawal even when the parent remains linked.
* **73.** The shallow-clone test `a_shallow_clone_says_that_the_line_can_be_older` distinguishes the cut boundary from a newer line. FORMATS §8 uses `mayBeIncomplete` here. Kept that contract. The old fake could never reject an empty stdin. A zero-line allowance now rejects the command even with no stdin. Extended `the_advice_is_that_of_this_command` to require status 2 and the exact advice for a blame too big for the five-line question.
* **74.** The log test in tests/e2e checks `--agent-only -n 3` with only filtered commits left and requires `hasMore=false`. The blame tests exercise positive and invalid forms of `-L` in `the_numbers_of_the_lines` and `what_cannot_be_blamed_is_said`. Extended `the_log_of_a_shallow_clone` with a one-commit range inside a shallow history (`rangeIsCut=true` describes the clone). Added `a_commit_whose_links_alone_exceed_the_limit`. One commit over the 512 MiB limit in the first batch refuses that batch and stops the walk with status 2. The newer range alone still reads. For a later failure `log::run` preserves previously written pages and reports the break.
* **85, 100.** Kept D79 and D84. The generic format has no durable repository root at edit time or guarantee of separate old/new content. The guide now names old text, moves, partial lines, short lines and files deleted before both trees. A short block can skip searching the transcripts altogether. With both pinned Gits, a synthetic uncommitted two-parent merge gave a line from MERGE_HEAD and a line from the common ancestor in `git blame --porcelain --no-textconv -- f`. HEAD still referred to the first parent. The guide explains how to ask about the other tree. No real sessions were used. A transcript cannot establish authorship beyond the documented evidence.

## Original ancestry during transfers

At `6c7da97` three host transport environment tests failed. Both Git versions
treated the deliberately empty `GIT_GRAFT_FILE=/dev/null` as a graft
file to convert. A successful push could leave two copies of the
advice in its diagnostic text. The test that records every variable
also expected the old environment from before items 21 and 25.

At `49194fc`, [the transport environment](../../../crates/host/src/environment.rs)
keeps the empty file and the disabled file-system monitor. For fetch
and push it adds `advice.graftFileDeprecated=false` as a second
setting. [The tests](../../../crates/host/tests/transport/environment.rs)
provide a caller's graft path, check the exact path and settings for
each Git and retain the checks for empty diagnostics and absent traces.

Eight tests passed in 344.80 s in a focused harness compiled with the
pinned Rust compiler and the new host against the earlier dev core and
kernel libraries. All dual-version cases used Git 2.56.1 and 2.34.8.
The test for invalid command forms uses the Git on PATH. To run that
selection in Cargo, use

```sh
RUST_TEST_THREADS=1 cargo test --offline --locked -p register-host \
  --test transport -- environment:: push::a_remote_that_moved \
  fetch::a_remote_that_cannot
```

The new settings check failed against the preceding host. Re-enabling
the advice and omitting the observed graft variable separately failed
the two corresponding tests. In a separate local `file://` trial
on both Git versions, a rejecting receiver kept its own advice
setting and inherited no graft path. The hook message and rejection
status reached the client. Its configuration file was unchanged.

### An unsigned ancestor behind a local graft

The [signature test](../../../crates/host/tests/transport/signatures.rs)
at `6c7da97` expected local grafts to truncate history even inside
GitRegister. Both Gits returned the original history through the host.
At `db75109` the test first demonstrates the cut with each Git's own
`rev-list --parents`. With replacement objects disabled and a local
graft still active, Git lists only the two signed commits. Through
the host, the judgments must be `Accepted`, `Accepted`, `NotSigned`
for both the single-remote query and the query with a second remote.
A shallow boundary or a missing parent still prevents a complete verdict.

The focused harness used the host from `49194fc`. Both Git versions
passed in 32.84 s overall. Removing the host's graft setting and
forcing the plain Git control to ignore the graft each failed the
corresponding assertion. The Cargo selection is

```sh
cargo test --offline --locked -p register-host --test transport -- \
  --exact signatures::a_history_that_is_not_whole_is_not_read
```

### Complete transport rerun

At `bab3bd2` the signature case passed under Cargo in 20.54 s.
The other 108 transport cases passed in 4,311.65 s, including the
three environment failures at `6c7da97`. The two selections together
covered all 109 tests and ignored none. Both used the same executable.
The Git programs were 2.56.1 and 2.34.8.

```sh
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0
export CARGO_PROFILE_TEST_DEBUG=0 RUST_TEST_THREADS=1 GITREGISTER_TESTS=whole
name=signatures::a_history_that_is_not_whole_is_not_read
cargo test --offline --locked --no-fail-fast -p register-host --test transport -- --exact "$name"
cargo test --offline --locked --no-fail-fast -p register-host --test transport -- --skip "$name"
```

The only subsequent change to this test at `e024437` borrowed the
expected verdict for the first assertion. This removed a Clippy
warning. The host code and both expected verdicts stayed the same.

## Memory and time

* **75, 103.** Git repeats the first line of each distinct commit in porcelain metadata. A dedicated host method drops only the payload of a `summary ` line while reading, using an 8 KiB buffer. File lines start with a tab. The reader still charges every raw byte against the 256 MiB limit. Ordinary `Host::git` returns all bytes. The same capture selection serves the separate reflog reader for item 76. Both unit tests failed with the previous `read_to_end` and passed under pinned `rustc --edition 2024 --test`. One tries every split in a stream containing invalid UTF-8, a summary-like file line and an unterminated record. The other checks a 4 MiB subject and retained capacity.
* **Measurement.** Forty local synthetic commits each appended one line `summary N` to f and used 4 MiB of X as their one-line message. Git 2.56.1 produced 167,785,249 bytes with `git blame --porcelain --no-textconv HEAD -- f`. Two separate pinned `rustc -O` harness processes read the same redirected file with locked stdin. Reading into an empty vector with `read_to_end` retained all bytes, capacity 268,435,456 and Linux VmHWM 166,344 kB. Reading with `process::summaries::skip` retained 13,089 bytes, capacity 24,064 and VmHWM 2,520 kB. Both counted 40 file lines. This isolates the reader and excludes Git and the CLI's separate subject reads. The M5-11 round 3 mixed-message whole-process peaks of 78,064 and 80,112 kB have no new package measurement here.
* **93, 100.** D79 chooses the latest matching call across sessions. The earlier 3.7 s debug observation for one parent and 99 children is not a packaged benchmark. Skipping sessions based on manifest time could change both the winner and the reported count of unread transcripts. Kept the exhaustive search. On a synthetic fixture with a linked parent and 99 captured children, repeat `/usr/bin/time -v git register why HEAD f:1` on Linux with the package first in PATH. Record the call and the unread count with elapsed time.
* **117.** Round 2 retried a whole oversized register for each hundred-commit batch. `export/looked.rs` now remembers failure in `is_too_large` through one run. This prevents repeated allocation and traversal even when a partial answer still requires per-commit work. The same-fixture release remeasurement in M5-8-stats-export.md, “Measurement of point 5”, already covers 1,000,004 ledger files. At 50 linked commits peaks changed from 909/1,027 to 840/874 MB. At 500 they changed from 1,682/1,625 to 870/892 MB. Bytes of output matched. The earlier 548 MB baseline was a different run. There is no evidence tying that exact baseline to the present allocator. For a ledger inside the limits the same report measured 52 MB from 1,000 through 16,000 linked commits and about 9 ms per linked commit.
* **Repeatable regression.** `cargo test --locked --offline -p gitregister --test cli exported::a_register_that_is_too_large_is_tried_once -- --exact` uses 250 linked synthetic commits and a ledger over the byte limit. It checks 250 output lines and exactly one recursive listing. To measure the test process separately from Cargo, run its test binary under `/usr/bin/time -v` with the same exact filter. This checks the retry cause, not package runtime. A latency target still needs M7-1 measurements on a quiet machine.

## Checks still with the integrated tree

Pinned rustfmt and `git diff --check` passed. Cargo, the integrated CLI/e2e tests and the package timing runs were unavailable during this packet. There was no live-agent or external service run.
