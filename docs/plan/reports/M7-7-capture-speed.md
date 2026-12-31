# M7-7-capture-speed

## Large captures on 31 December

GATE-BLOCKED: The first [full-size trial](verification-integration.md#an-open-session-in-the-drain-fixture)
missed three latency limits. The [checklist](../COMPLETION.md) tracks
the follow-up checks and the workspace gates. The stage timings below
use CPU time on a shared Linux host. Only the end-to-end measurements
of a release executable can establish user-visible latency.

### Reading the identity without indexing every tool call

When a capture needs only the identity of a Claude Code session, it
now [reads the initial header](../../../crates/adapters/src/format.rs).
The full reader uses the same header routine and subsequently adds a
cleaned model name. The first conversation turn already determines the
main and sub-agent keys. The other formats still use the full reader.
Compressed data gets the same refusal as before. Reading facts or
checking file exclusions still builds the index.

On a generated 31,459,679-byte Claude session with 22,383 lines the
previous full index took 109.78 ms at the median. Three batches of
10,000 identity lookups took 28.144 ms per batch at the median.
These are separate measurements of one stage. The narrow path returns
the session key, without materialising entries for the caller.

A focused release-linked driver checked the key and error against the
full reader in four tests, including 20,000 generated examples. Cases
include the first-turn search bound, line and depth limits, bad names,
side chains, all four formats and compressed inputs. The driver also
had the proposed JSON changes. Run the checked-in tests with

```sh
cargo test --offline --locked -p register-adapters --test claude --test claude_properties
```

### Finding line ends and JSON string boundaries

The [line reader](../../../crates/core/src/json/mod.rs) keeps the
line feed, including in malformed input. Both the adapters and the
redactor use it. For a JSON string the search still stops at the
first quote, backslash or control byte. The loop checks the first
16 bytes individually for short keys. It can then compare whole
16-byte blocks before locating the exact offset. Formatting, escapes,
input limits and errors are unchanged.

Twelve alternating passes over the same generated Claude text measured
97.41 ms of CPU time at the median for splitting and parsing originally
and 61.96 ms with the new search. A trial with short keys exposed a
regression in a version that read a whole block first. On batches of
300,000 short objects it took 324.0 ms against 316.6 ms. Checking
the first bytes individually brought that to 303.4 ms.

The original and revised readers gave the same digest for 100,000
generated inputs including malformed bytes, custom literals,
environment values and small limits. The comparison covered JSON
values, locations, errors, transcript bytes, findings and line counts.
It included 37,491 valid inputs, 154,456 findings and 991 refusals.
Both digests were
`0cf18f0307e19f34ceb0adea013c01ac4b39698d3f819bf37f8bea4ed675bcfd`.

All 19 [JSON tests](../../../crates/core/tests/json.rs) passed in
a focused build. A deliberately missed prefix exposed a gap in the
first test. The revised test covers offsets zero through 64 and
caught that change, a lost control check and changes to the block
comparison. The line test also caught a changed separator.

The two `|` to `^` mutations in the string byte predicate are
equivalent. A byte cannot be both a quote and a backslash and each
of those values exceeds 31. Checking all 256 possible bytes against
the scalar predicate gave the same result for each mutation. This
argument does not apply to the aggregation across a block, which
can contain several matches.

### Cost of reading the generated session

The combined CPU measurement covered identity, redaction and facts
in a release build on one logical CPU. Each implementation saw the
same 31,459,679 bytes. The first 12 samples per version were noisy
(798.80 ms before, 730.29 ms after at the median). The next 16,
alternating a sample at a time, gave 871.23 and 503.81 ms. Pooling
all 28 samples per version gave the following medians.

| Reader | CPU ms |
|---|---:|
| Original | 866.83 |
| Block search with full indexing | 658.31 |
| Block search with header lookup | 572.95 |

Peak resident memory for the first and last versions was 65,172
and 65,068 KiB. These counts omit Git and the rest of the CLI.

### Keeping the pack of a large stream

[The command](../../spec/ARCHITECTURE.md) and
[decision D111](../../spec/DECISIONS.md) cover the 16 MiB threshold,
the complete input, compression level and the unchanged durability
and maintenance rules. The measurements below used separate bare
stores, pinned Git and synthetic inputs. Each pair of passes took
the alternatives in opposite orders. The CPU times include user and
system time in `git fast-import`. They exclude all work by the CLI
and cannot establish a wall-clock bound.

| 30 MiB input | Git | Passes per version | Previous CPU ms | Level 4 CPU ms | Previous KiB after gc | Level 4 KiB after gc |
|---|---|---:|---:|---:|---:|---:|
| Growing Claude session | 2.56.1 | 4 | 1,153 | 861 | 7,392 | 7,565 |
| Growing Claude session | 2.34.8 | 4 | 1,500 | 1,005 | 7,829 | 8,149 |
| Code, diffs and logs | 2.56.1 | 2 | 682 | 485 | 5,568 | 5,744 |
| Code, diffs and logs | 2.34.8 | 2 | 1,179 | 589 | 5,574 | 5,920 |
| Base64 text | 2.56.1 | 2 | 2,077 | 1,171 | 23,140 | 23,140 |
| Base64 text | 2.34.8 | 2 | 3,964 | 1,925 | 23,272 | 23,272 |

Each stream produced the same output and object IDs across settings.
The CPU columns give medians. The space columns use the first store
per setting after a full object check and packing. The peak memory
of Git was no higher at the median on these inputs.

The repeated-capture trial on Git 2.56.1 packed both stores after
eight and sixteen updates. After sixteen, keeping the level 1 pack
left 25,373 KiB against 14,796 KiB in the original store. Level 4
left 15,143 KiB, including 7,563 KiB of reachable and 7,577 KiB of
unreachable objects. Both stores had the same 48 object IDs and
passed `git fsck --full`.

The boundary test passed just below and at 16 MiB. It caught
using the short command at the boundary. The store test passed
with both Git executables. It compared the complete object lists
of a retained pack and an unpacked import, including IDs, kinds
and sizes. A missing object caused status 128 and left no refs
or temporary files. Six related tests passed, including a killed
writer, the short command and the treatment of a kept pack.

```sh
cargo test --locked --offline -p register-host --lib \
  store_io::apply::tests::a_large_stream_keeps_its_pack_from_sixteen_mib -- --exact
cargo test --locked --offline -p register-host --test store \
  apply::a_large_import_keeps_the_same_objects_in_a_pack -- --exact
```

In a separate interruption trial a temporary Git wrapper supplied
the proposed arguments to the previous binary. A killed Git left
a `.keep` file and a temporary pack after a checkpoint. The next
import removed both, and a previous 30 MiB blob still matched byte
for byte. Both `verify --full` and `git fsck --full` passed with
each Git version on SHA-1 and SHA-256 stores.

### Repeating the interruption with installed commands

The [installed draft](verification-integration.md#installation-after-the-capture-changes)
at `3ca8ec0` repeated the interruption on Git 2.56.1 and 2.34.8,
each with SHA-1 and SHA-256. These four trials used Git directly.
After a checkpoint on a synthetic blob, the driver waited for the
index, `.keep` and temporary pack to exist together and killed only
that `git fast-import` process.

In each fresh repository the driver ran `git register import --json`
on a synthetic 30 MiB Claude session containing a configured literal
once. The import removed both remnants. The earlier blob was
unchanged and readable and the new pack remained. The literal was
absent from the 31,459,951 stored bytes. Its redaction appeared
once. `git register verify --full` and `git fsck --full` passed.

The control was the installation at `1a52120`. A first comparison
used a different worktree path. Transcript bytes matched but the
snapshot IDs differed. The only differing manifest field was `scope`,
which correctly changed from `repo` to `mixed` because the transcript
referred to the original worktree. In a fresh repository at the
same path, the old and new commands produced identical manifests,
snapshot IDs, transcript bytes, blob IDs and session commits in all
four trials.

## Second pass (2026-12-28)

The search for secrets finds what it found before; I found no place that the one pass misses. Reading the whole ledger now takes 0.50 to 0.53 of the time before the packet (`sessions` 2.68 to 1.41 s, `transcript` 2.65 to 1.34 s, the second with the Git 2.43.0 of the host), because the reader of Git's answers now pauses in large ones. A transcript of 30 MiB is captured in 1.3 to 1.65 s with the Git of the dev shell. **With the Git 2.43.0 of the host (Ubuntu) it takes 1.9 to 2.4 s**, so there the bound of 2 s is met only in part.

### Faults found

| Severity | What | Now |
|---|---|---|
| medium | The time of a capture depends on the Git. The first report measured only with Git 2.56.1. With 2.43.0 everything is slower, before and after: a grown transcript of 30 MiB 6.9 and 1.9 s, an answer that is captured 6.7 and 2.1 s, a text of code and logs 4.4 and 2.3 s | Stated here; see "Open" |
| low | The proposed patch of `reader.rs` bounded its pauses only by what Git does: with a Git that prints a few bytes at a time it paused before every read. It also paused about 400 times in a transcript of 30 MiB, because Git writes a large object in pieces of 16 KiB | Built in differently, see below |
| low | The reason given for the patch was wrong for the content of objects. Git does not write it 4 KiB at a time: with `--buffer` it writes the line of a blob and its content by themselves, so 100,000 records were 166,000 reads. Only the answers about kinds and sizes come 4 KiB at a time | Comment in the code is right |
| low | No test failed when the error of a later question was told instead of the first one that the checking thread found | `many_records_are_read_like_few` asks for it |
| low | The tables of the one pass and the lists of names in `assignment.rs` had only the recorded digests between them for some letters | `the_one_pass_stops_at_every_name`, `the_one_pass_knows_a_left_boundary` |
| low, left | A made-up line of 30 MiB that is nothing but beginnings (`sk sk sk ...`) needs 115 MiB in the search where it needed 34, because each place is kept. It is faster than before, and below what the same size with findings needs (395 MiB) | not changed |

Read and found right: `Hashed`, `--depth=0`, `replace` and the assembler in the kernel, the records that keep their own bytes, `Files`, the thread. If the thread cannot start, the read fails with "start a thread for the ledger". That is no new way to fail: every question to Git has needed a thread before.

### What changed

- `crates/host/src/reader.rs`: in an answer the reader pauses 0.2 ms before a read when it has read more than 16 KiB since the question or since the last pause, and the last read found less than 16 KiB. So an answer of up to 16 KiB never waits; all pauses together are at most 0.2 ms for each 16 KiB of the answer, whatever Git does; and after the end or the failure of Git there is at most one, because it can only be seen by reading. A transcript of 30 MiB has about one pause.
- Tests in `reader.rs`, `tests/store/reader.rs`, `tests/store/read.rs` and `detect/tests.rs`; three lists in `detect/assignment.rs` can be seen by the tests of the module.
- Nothing was taken out. I tried to do without the thread in `store_io/ledger.rs`: `sessions` then takes 2.09 s and not 1.74 (seven runs in turns), so it stays.

### Measurements

Fixture `sha1`, the program of before the packet and this one in turns, load 0.9 to 1.3, Git 2.56.1 of the dev shell. `perf drain --runs 5 --warm-ups 1 --seconds 5`, medians in ms:

| | before, turn 1 | now, turn 1 | before, turn 2 | now, turn 2 |
|---|---|---|---|---|
| an answer in a session of 30 MiB, captured | 3,756 | 1,619 | 3,613 | 1,564 |
| `import` of 30 MiB that has grown | 3,452 | 1,430 | 3,611 | 1,335 |
| a commit of an agent, its session has 30 MiB (out of scope) | 3,939 | 1,653 | 3,715 | 1,635 |
| an answer in a session of 1 MiB, captured | 183 | 93 | 168 | 97 |
| `redact --check`, 30 MiB | 1,198 | 259 | 1,117 | 256 |

| Single commands, five times in turns, median | before | first pass | now |
|---|---|---|---|
| `sessions` | 2.68 s | 2.18 s | 1.41 s |
| `resolve HEAD` | 3.02 s | 2.56 s | 1.82 s |

`perf ledger` with Git 2.43.0, one turn each: `sessions` 2,856 and 1,470 ms, `transcript` 2,654 and 1,338, `log` 5,580 and 4,019, `sync` of one link 12,149 and 7,327, `resolve <commit>` 3,269 and 1,957. Everything else stayed or became faster. Memory did not grow: `sessions` 216 and 190 MiB, a capture 128 and 128, `sync` 934 and 905.

`resolve` and `log` do not reach half: the rest of them is `diff-tree` and `rev-list`, not the ledger. Of the 1.4 s of `sessions` Git needs 0.75.

### Checks

- The old search and the new one side by side, with a generator of my own: 15,716,974 texts of a grid (every token, name with separator, header, URL and key block, with every ASCII byte, escape and marker before and after it, cut at each place, and with each of its bytes replaced by each ASCII byte) and 1,241,728 random ones made of fragments of the grammars, with literals and environment values cut out of the text itself, and as JSON lines, cut lines, lines over a limit and lines that are not UTF-8. No difference in the findings or in the redacted bytes.
- 58 changes to the tables and early exits (each byte of `PAIRS` left out, each letter pair, each escape, each list in `is_plain`, the first bytes of the custom patterns), one at a time: the tests catch all.
- 84 damages of one object of the ledger of 100,000 links (the first, second, 500th, 1,024th, 1,025th, one in the middle, the 99,000th, the last but one and the last; missing, cut off, half, empty, other content, shorter, a tree): the old program and the new one end with the same status and message.
- 9 changes to `reader.rs` and `store_io/ledger.rs`, one at a time: eight were caught, and the ninth is the missing test in the table above, which now catches it.
- The new test of a Git that ends or closes its output within an answer passes with the old reader too, so the errors are the same.
- Kani: the 7 harnesses of K4 (`replace` and the assembler, which the first pass changed) verified again, 15 to 183 s each. This pass changed nothing in the kernel.
- End-to-end package: 484 tests, no failure. All other tests of the workspace with `--no-fail-fast`: 3,068, no failure. `scripts/gate fast`: `RESULT: PASS` in the last run. Three runs before it were red: one for a lint in a new test (fixed), and two for one test each in `tests/host`, which this packet does not touch. `process::a_program_that_lost_its_reader_has_failed_and_was_not_killed` fails when whoever starts it ignores SIGINT, as a shell does for a command behind `&` (shown by hand). `deleted::files_that_go_meanwhile_stop_no_deletion` failed once under load and passed three times by itself: its other thread had removed all 4,000 files before the deletion began.
- Not tested: that the count starts again with each question (without it a small answer after a large one could have one pause of 0.2 ms), and a thread that cannot start.

### Sentences for the specification

ARCHITECTURE section 5.1, step 1: the sentence of the first pass below holds as it is.

ARCHITECTURE section 7.1, to the paragraph about the reading Git that stays open:

> The records of a ledger are asked for 1,024 at a time; with more than that, a second thread checks them while Git prints the next ones. In an answer the host pauses 0.2 ms before a read when more than 16 KiB came since the question or the last pause and the last read found less than 16 KiB: Git writes each small object by itself, and waking up for each takes longer than all the rest.

### Open

1. The bound of 2 s with an older Git. `pack.compression=0` in place of 1 saves 0.1 to 0.3 s with Git 2.43.0 (0.1 with short words, 0.3 with code and logs), but a pack that is kept (more than 100 objects) then lies uncompressed until the next `gc`. I recommend to leave it at 1 and to name the version of Git with the bound of REQ-NFR-004.
2. "At most half" for the ledger is met by `transcript` and missed by 1 to 3 in 100 by `sessions`. I recommend to accept that. What is left to take is small: the hash (0.05 s) and `touched_sessions` (0.07 s), both named below.
3. `Transcript::New` is used by tests only now. Taking it out needs changes in `crates/cli/tests`, which are not in the packet's list.

# First pass (2026-12-28)

A transcript of 30 MiB is captured in 1.4 to 1.7 s where it took 3.6 to 4.0 s, by `import` and by a drain, so the bound of 2 s is met. Reading the whole ledger takes a sixth to a fifth less, **not half**: more than a second of it is Git and this program waking each other for every 4 KiB in the pipe, in `crates/host/src/reader.rs`, which is not in the packet's list of files. A patch of 40 lines there was tried and brings `sessions` from 3.0 to 1.5 s; it is at the end and needs a decision.

## Measurements

Cloud container, 4 cores, Linux, the fixture `sha1` of M7-1 (a copy). `perf drain` and `perf ledger` with `--runs 7 --warm-ups 1 --seconds 6`, the old program and the new one in turns. Load 1.0 to 1.5, but for the second turn of the new one, where another check had started: load 9.

| `perf drain`, median | before, turn 1 | after, turn 1 | before, turn 2 | after, turn 2 (load 9) | bound |
|---|---|---|---|---|---|
| an answer in a session of 30 MiB, captured | 3,869 ms | 1,599 ms | 3,790 ms | 1,856 ms | 2,000, met |
| `import` of 30 MiB that has grown | 3,729 | 1,446 | 3,633 | 1,650 | 2,000, met |
| a commit of an agent, its session has 30 MiB | 3,872 | 1,721 | 3,961 | 1,915 | 1,000, missed (out of scope) |
| an answer in a session of 1 MiB, captured | 171 | 97 | 176 | 200 | |
| `redact --check`, 30 MiB | 1,150 | 267 | 1,181 | 317 | |
| memory of the capture | 127 MiB | 128 MiB | 127 | 128 | |

A second text of 30 MiB made of code, diffs, logs and Base64 (`import`, five times in turns): 3.75 s before, 1.69 s after; the text of `perf` in the same way 3.98 and 1.56 s.

| `perf ledger`, median | before, turn 1 | after, turn 1 | before, turn 2 |
|---|---|---|---|
| `sessions` | 3,042 ms, 216 MiB | 2,361 ms, 190 MiB | 2,402 ms |
| `transcript`, 1 MiB | 2,757 | 2,206 | 2,086 |
| `resolve <commit>` | 3,269 | 2,743 | 2,827 |
| `resolve HEAD`, the commits absent | 5,856 | 5,367 | 4,223 |
| `sync` of one link | 12,771, 932 MiB | 11,561, 905 MiB | 10,586 |

The two turns of the old program differ by a fifth, so I also ran single commands strictly in turns, five times each at a load of 0.6 to 0.8. "With the patch" is this packet and the change of `reader.rs` below. The output was the same byte for byte.

| median (processor time with the Gits) | before | after | with the patch |
|---|---|---|---|
| `sessions` | 3.02 s (3.41) | 2.48 s (3.30) | 1.47 s (1.96) |
| `resolve HEAD` | 3.36 s (3.81) | 2.86 s (3.75) | 1.91 s (2.51) |

Everything else in both lists stayed as it was or became faster. `log` needed 42 MiB where it had needed 37, once in three runs; since then the list of the files has its room from the start, and three runs each gave 37 MiB before and 33 after (`sessions` 215 and 190, `resolve HEAD` 217 and 190). That is the only change after the tables; `sessions` takes the same time with it. I stopped the last `perf ledger` of the new program at a load of 9, because it says nothing beside the others.

## What took the time of a capture

Each stage by itself, in a program that has the old code and the new one, over the text of `perf`.

| | Processor time before | after | What changed |
|---|---|---|---|
| Search for secrets | 0.83 s | 0.08 s | Every detector walked the whole text. Now one pass looks at two bytes at a time and gives each detector the places where it can find something (`detect/places.rs`). The grammars and the detectors are the same |
| `fast-import` | 1.5 s | 0.47 s | `pack.compression=1` took it to 1.0 s, and `--depth=0` to 0.47: Git tried to make the transcript a delta of its manifest |
| Hashing the redacted transcript | 0.45 s | 0.15 s | It was hashed three times: for the manifest, to check the plan, and for its beginnings. `Hashed` does it once and keeps the state every 64 KiB. Only that type can put a digest beside a text, so the check of the plan still compares a digest of these bytes |
| Markers and JSON strings in the kernel | 0.14 s | 0.06 s | Runs of bytes are copied, not single ones |

## What took the time of a ledger

Of 3.0 s: Git's listing 0.3 s, Git's `cat-file` 0.47 s when nobody has to be woken and 1.5 s through a pipe, the check of the records 0.5 s, the pairs of commits and sessions 0.25 s.

- Each record was decoded, encoded again and hashed, and each tag of evidence was read twice. A decoded record is canonical, so its bytes are used as they are; the property test of records now demands that what `parse` gives makes exactly the same record again. Check of 100,000 records: 0.50 to 0.35 s. Every check is still made: canonical form, schema, rules, hash, path.
- `SessionKey` held its text twice.
- The records are checked by a second thread while Git prints the next ones. The measurement that shows the need: reading the fixture took 1.7 to 1.8 s with the thread and 2.0 to 2.1 s without, and with the patch below 0.9 to 1.0 s and 1.2 to 1.5 s. A ledger of up to 1,024 records has no thread. Reading in parts also made the memory smaller, 216 to 190 MiB.

The rest is the pipe. Git writes 4 KiB at a time. The reader waits for each, about 5,000 times, and on this machine (a virtual one) that costs about 0.2 ms each time. Shown by hand with Git alone: `cat-file` of all records into a file 0.55 s, into a pipe 1.55 s, into a pipe with all cores busy 0.83 s. So a loaded machine hides it, and on real hardware it will be smaller; I could not measure that.

## Checks

- `the_search_finds_what_it_found_before` compares the search with digests that the old code gave for 15 sets of texts (recorded before any change), with at least 100 findings of every kind. By hand, old and new code side by side: 200,000 generated texts (seeds 0 on) and, after the last change, 200,000 others (seeds 1,000,000 on), 1,110,030 findings, with custom patterns and with a small line limit: no difference in the findings or the redacted bytes.
- Kani: all 7 harnesses of K4 verified again (`replace` and the assembler changed; 14 to 187 s each). No other function of the kernel changed. `json_string` has no harness of its own; its property tests compare it with a second writing.
- Git 2.34.8 takes the new command line of `fast-import` (tried by hand with one blob).
- Mutation check, eight lines broken one at a time and each caught: a prefix missing in the one pass, a kept state of the hash one step off, the rule for `env` evidence, the origin of a link not read, a repeated path in a tree, the backslash in a JSON string, a failed question to Git ignored, `--depth=0` left out.
- Both transcripts of 30 MiB, one of them with 41,845 redactions, imported by the old program and by the new one into copies of one store: the same 122,697 blobs and trees by ID, and the same commits of the sessions. A pack that is kept (more than 100 objects) is about 2 % larger without deltas (2,000 new links: 5,939 and 6,065 KiB; after `gc` 5,177 and 5,301).

## For the architect

**ARCHITECTURE section 7.1** (or 5.1, step 1), beside `fast-import`:

> The objects of a plan are written with exactly `git --git-dir=<store> -c core.fsync=loose-object -c pack.compression=1 fast-import --depth=0 --quiet`. Git first writes a pack, and below 100 objects it unpacks it and compresses each object again at level 1, so a better compression of the pack and the search for deltas (which Git would try between a manifest and its transcript) are time lost; a pack that is kept is about 2 % larger.

If the text of the reading Git is kept exact too: the records of a ledger are asked for 1,024 at a time, and more than that are checked by a second thread.

**New files** that Nix does not see until they are staged: `crates/core/src/detect/places.rs`, `crates/core/src/hashed.rs`, `crates/core/tests/support/texts.rs`.

### Needs a decision: `crates/host/src/reader.rs` (decided; the second pass built it in differently)

I recommend this patch (in a second pass, with a test beside the others of the reader). Within an answer of more than 16 KiB it waits 0.2 ms before it reads, as long as it finds the pipe less than half full, so it is woken once for about 64 KiB. Small answers are not touched, and the 30 MiB of a transcript come in large pieces, so it does not wait there. It was only built and measured, not tested. With it `sessions` takes 0.49 of the old time and `resolve HEAD` 0.57; the rest of `resolve` is `diff-tree` and is no reading of the ledger.

```diff
--- a/crates/host/src/reader.rs	2026-12-28 04:15:52.934953782 +0000
+++ b/crates/host/src/reader.rs	2026-12-28 08:30:48.401853700 +0000
@@ -6,10 +6,11 @@
 //! process makes or removes the store, and at the latest with the host. When this process is killed its input ends, and so
 //! it ends by itself.
 
-use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
+use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
 use std::os::unix::process::ExitStatusExt;
 use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
-use std::thread::Builder;
+use std::thread::{Builder, sleep};
+use std::time::Duration;
 
 use register_core::ids::CommitId;
 
@@ -94,7 +95,7 @@
     child: Child,
     /// None after a question that Git did not take whole.
     stdin: Option<ChildStdin>,
-    stdout: Option<BufReader<ChildStdout>>,
+    stdout: Option<BufReader<Answers>>,
     answers_both: bool,
 }
 
@@ -118,7 +119,7 @@
             .map_err(HostError::io("start", "git"))?;
         Ok(Reader {
             stdin: child.stdin.take(),
-            stdout: child.stdout.take().map(BufReader::new),
+            stdout: child.stdout.take().map(Answers::of),
             child,
             answers_both,
         })
@@ -160,6 +161,7 @@
         let writer = Builder::new()
             .spawn(move || stdin.write_all(&input).ok().map(|()| stdin))
             .map_err(HostError::io("start a thread for", "git"))?;
+        stdout.get_mut().read = 0;
         let answers = read_answers(stdout, question, count, MAX_OUTPUT_BYTES)?;
         if answers.1 {
             self.stdin = writer.join().ok().flatten();
@@ -194,6 +196,45 @@
     }
 }
 
+/// What Git prints. Git writes 4 KiB at a time, and a reader that waits for each of them is woken thousands of times in a
+/// large answer, which costs more than the reading. So within a large answer it lets the pipe fill first, as long as it
+/// finds little there.
+#[derive(Debug)]
+struct Answers {
+    pipe: ChildStdout,
+    /// How much of the answer to the present question was read.
+    read: usize,
+    /// How much came last.
+    last: usize,
+}
+
+/// The bytes that a pipe holds.
+const PIPE: usize = 64 * 1024;
+
+/// The bytes of an answer for which nobody waits longer than Git takes.
+const SMALL: usize = 16 * 1024;
+
+/// Less time than Git needs to fill the pipe.
+const PAUSE: Duration = Duration::from_micros(200);
+
+impl Answers {
+    fn of(pipe: ChildStdout) -> BufReader<Answers> {
+        BufReader::with_capacity(PIPE, Answers { pipe, read: 0, last: 0 })
+    }
+}
+
+impl Read for Answers {
+    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
+        if self.read > SMALL && self.last < PIPE / 2 {
+            sleep(PAUSE);
+        }
+        let read = self.pipe.read(into)?;
+        self.read = self.read.saturating_add(read);
+        self.last = read;
+        Ok(read)
+    }
+}
+
 /// The lines of an input. The last one can lack its line feed.
 fn lines(names: &[u8]) -> impl Iterator<Item = &[u8]> {
     let lines = names.split_inclusive(|byte| *byte == b'\n');
```

### Seen outside the packet

- `cli/src/content.rs`, `touched_sessions`: it builds all 100,000 pairs (0.07 s) also when no record is of a newer format, which `Ledger::unknown_format` says at once.
- `adapters/src/claude`: the file is read as JSON once more just for its header (0.06 s), and the redacted text twice for the facts (0.14 s). It is the largest part of a capture that is still done twice.
- `kernel/src/sha256.rs`: `compress` moves 16 words and 8 variables in every round. Written out in rounds of 16 it took 0.087 s where it takes 0.137 (400,000 blocks, same digests), so about 0.1 s for a capture. I left it, because the bound is met without it and K5 would have to be verified again.
- A commit of an agent with 30 MiB takes 1.7 s, not 1 s: the link waits for the capture (M7-1, finding 2; out of scope here).
