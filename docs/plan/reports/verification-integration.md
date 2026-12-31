# Verification on the integration branch

This record accompanies the [completion checklist](../COMPLETION.md).
The reference is [the verification layer](../../spec/PRODUCT.md)
and the exit conditions in the [roadmap](../ROADMAP.md).

GATE-BLOCKED: D112, the 30 MiB processing limits and the incomplete
checks below prevent acceptance. The owner subsequently merged
[PR #1](https://github.com/thehumanworks/gitregister/pull/1).
For the later native packaging checks see [the binary preview](M7-6-release.md#binary-preview).

## Checks on 31 December 2026

The ordinary release checks used a clean checkout of the GitHub draft
`c8cc0a396631975c58f28cd53721c6caf56fcb40`, which has the same tree
as original commit `2e8a0f7434859835f865994521c5871db5c1ebae`. The
checkout was clean afterwards. The pinned Linux shell had Rust 1.99.1
and Cargo 1.99.0. I used fresh Cargo home and target directories,
`CARGO_BUILD_JOBS=2`, `CARGO_NET_OFFLINE=true`, `GIT_ALLOW_PROTOCOL=file`
and `GITREGISTER_REV=$(git rev-parse HEAD)`. Times are elapsed wall time.

| Command | Result |
|---|---:|
| `cargo fmt --all --check` | Pass, 5.869 s |
| `cargo fmt --manifest-path verification/proofs/Cargo.toml --check` | Pass, 0.135 s |
| `nixfmt --check flake.nix` | Pass, 0.035 s |
| `scripts/qa/shell-lint.sh` | Pass, 0.943 s |
| `cargo check --workspace --bins --lib --locked --offline --keep-going` | Pass, 30.388 s |
| `cargo clippy --workspace --bins --lib --locked --offline --keep-going -- -D warnings` | Pass, 30.624 s |
| `cargo build --release --workspace --lib --bins --locked --offline` | Pass, 8 min 35.851 s |

These commands checked workspace libraries and binaries. The earlier
all-target results below apply only to their listed revisions.
A comparison from `3ca8ec0` to `c8cc0a3` found no changes in
`crates/*/src`, the crate and workspace Cargo manifests, `Cargo.lock`,
`tests/perf`, `flake.nix` or `flake.lock`. The installed suite and demo
results still belong to the exact builds that ran them.

For REQ-INST-005, I staged the release binaries in a temporary prefix
and generated 36 manual pages. With Git 2.56.1 and 2.34.8 first on
`PATH` in turn, the installation check started outside any repository,
using a clean home. Both `gitregister --version` and `git register --version`
returned the tested revision. The check also verified `git help register`,
`git register --help` and `git register show --help`. It passed despite a
mandoc index warning. Both runs passed without warnings after indexing
a separate copy with `makewhatis "$prefix/share/man"`.

```sh
prefix=$(mktemp -d)
mkdir -m 700 "$prefix/bin"
cp "$CARGO_TARGET_DIR/release/"{gitregister,git-register,gitregister-man,perf} "$prefix/bin/"
"$prefix/bin/gitregister-man" "$prefix/share/man/man1"
for git in "$(command -v git)" "$GITREGISTER_OLD_GIT"; do
  PATH="$(dirname "$git"):$PATH" bash scripts/qa/check-install.sh \
    "$prefix" "gitregister 0.1.0 ($GITREGISTER_REV)"
done
```

| Staged executable | SHA-256 |
|---|---|
| `gitregister` | `df25e22e951561b0974e717caa8b6447e447a81ac9b6a252bb9e4eabff3c4aa2` |
| `git-register` | `ab7269861af4964eadaaa054d1166fff21d9057df7a8d0018b35afd9339f8019` |
| `perf` | `b5f5807b65221057dd8a4b8b0577a6b9a74df919f368335b07edbe55229dcb8e` |

### Large session timings

REQ-NFR-004 remains open. In the draft build only the growing import
on Git 2.56.1 met its 30 MiB limit. Both runs missed the one-second
bound for linking an agent commit and the two-second bound for capturing
an answer. Import also exceeded two seconds on Git 2.34.8.

| Binary | Git | 30 MiB operation | Runs | Median ms | p95 ms | Limit ms | Peak MiB | Result |
|---|---|---|---:|---:|---:|---:|---:|---|
| `c8cc0a3` | 2.56.1 | Agent commit to link | 5 | 2171 | 2889 | 1000 | 101 | **missed** |
| `c8cc0a3` | 2.56.1 | Answer capture (Stop) | 7 | 1836 | 2098 | 2000 | 99 | **missed** |
| `c8cc0a3` | 2.56.1 | Import after growth | 13 | 1592 | 1875 | 2000 | 98 | met |
| `c8cc0a3` | 2.34.8 | Agent commit to link | 5 | 2047 | 2184 | 1000 | 101 | **missed** |
| `c8cc0a3` | 2.34.8 | Answer capture (Stop) | 8 | 1957 | 2324 | 2000 | 100 | **missed** |
| `c8cc0a3` | 2.34.8 | Import after growth | 11 | 1830 | 2147 | 2000 | 98 | **missed** |
| `1a52120` | 2.56.1 | Agent commit to link | 4 | 2128 | 2288 | 1000 | 101 | **missed** |
| `1a52120` | 2.56.1 | Answer capture (Stop) | 5 | 2274 | 4350 | 2000 | 99 | **missed** |
| `1a52120` | 2.56.1 | Import after growth | 11 | 1858 | 2410 | 2000 | 97 | **missed** |

| Binary | Git | Elapsed | Load at start / end | Quiet |
|---|---|---:|---:|---|
| `c8cc0a3` | 2.56.1 | 5m28.117s | 1.53 / 1.55 | yes |
| `c8cc0a3` | 2.34.8 | 5m0.637s | 1.51 / 1.34 | yes |
| `1a52120` | 2.56.1 | 6m7.859s | 1.36 / 1.94 | yes |

The timing limit is 20 s per row, with up to 20 warm-ups and 200 timed samples. Each reported 30 MiB row has fewer than 20 samples, so its p95 equals the maximum. The p95 must be strictly below the limit. Peak memory comes from an extra run and excludes Git. The harness marks a run quiet when both one-minute load averages are at most 2.

I ran the release `perf` from `c8cc0a3` sequentially on separate copies of the existing synthetic SHA-1 fixture with 10,000 commits, 100,000 links, 20,000 sessions, 200 transcripts and 520 ledger commits including 20 merges. The host ran Linux 6.18.64 on four AMD EPYC 9V74 cores with an overlay filesystem. Each run used the selected Git first on PATH, the intended release binary via `--program` and the default limits. Each completed run returned 11 timing rows.

```sh
perf drain "$copy" --format sha1 --program "$program"
perf report "$copy" --format sha1 --program "$program" --to "$copy/results.md"
```

On Git 2.56.1 the earlier installed `1a52120` binary missed all three
targets. The new build took less time at p95 for capture and import.
The commit p95 increased from 2,288 to 2,889 ms. The small samples
limit the comparison. These results do not identify the cause.
Peak memory on this Git version changed by at most 1 MiB per row.

### Incomplete gates

| Check and revision | Evidence and outstanding work |
|---|---|
| D112, `c8cc0a3` | The regressions remain red. Work stopped at the cybersecurity safety flag. No correction for this item was integrated or verified. See the [open requirements](../COMPLETION.md#handoff-on-31-december-2026). |
| `scripts/gate fast`, `65a5c81` | The run reached the workspace tests. Nine cases failed before it stopped. Eight fixture failures have later focused corrections. There is no passing workspace rerun. |
| `cargo test --locked --offline -p e2e --no-fail-fast`, draft `3ca8ec0` | The rerun against the installed binary stopped with 170 passes and zero failures in 13 completed nonempty targets. The empty library target also completed. Remaining targets have no result. Only the [earlier build](#uninterrupted-run-against-the-installed-release) at `1a52120` passed all 712 and the documentation test in one run. |
| Two-clone demonstration | The [offline demonstration](#installation-after-the-capture-changes) passed at `3ca8ec0` in 45.48 s on Git 2.56.1 and 42.51 s on 2.34.8. There is no rerun on `c8cc0a3`. |
| REQ-VER-003, `251353c` | `scripts/qa/kani.sh` with Kani 0.69.0 and CBMC 6.11.0 recorded 22 successes out of 82 required harnesses before it stopped. `k2_canonical::an_array_of_four_bytes_comes_back` timed out at ten minutes. No success is inferred for the others. |
| REQ-VER-004, draft `3ca8ec0` | The inventory lists 7,339 mutations. Nine exceptions matched. The targeted results below leave the full run outstanding. |
| REQ-VER-007, `2e8a0f7` | `scripts/qa/tla.sh fast` completed all 50 small configurations in 81.675 s with eight fresh results and 42 cached. This was a standalone model run. [Eight of 33 full configurations](#repeating-the-full-drain-configurations) have earlier results at `6c7da97`. The full set has no pass. |
| Milestone and host checks | `scripts/gate full` lacks a pass. The Linux host cannot start a strict Nix sandbox because it lacks kernel namespace support. Flake evaluation at `8984099` covers derivations only. No fresh native macOS, live forge, live Antigravity or hosted CI trial was performed. |

The workspace, installed suite and proof jobs were stopped deliberately
when the scope narrowed. The timing misses are measured failures. The sandbox
limitation is specific to this host.
Both independent review passes are complete. The [second review](../reviews/integration-2026-12-30.md)
blocked `7d957d7`. There is no independent approval of later changes.
Older sections below retain the evidence for their named revisions.

## Two clones on Linux

Revision `6c7da97fb30208097550cc2d23c2eb6665ae32ac` has the same tree
as the GitHub checkpoint `199fa5e`. Run these commands in the pinned
shell at that revision. The first build used Cargo's dev profile with
optimisation and debug information off. The demonstration uses only
temporary homes, invented sessions, a bare Git remote on disk and
loopback HTTP.

```sh
git rev-parse HEAD
export CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_DEV_DEBUG=0
CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 cargo build -p gitregister --bins --offline --locked
scripts/demo "$PWD/target/debug"
PATH="$(dirname "$GITREGISTER_OLD_GIT"):$PATH" scripts/demo "$PWD/target/debug"
```

Both invocations used `gitregister` with SHA-256
`e0cc2aef0fe6f1ea00c6054053bef9ce8a389313090e80d0ea3d6751d87bab5a`
and the matching `git-register`. Each also used `--page` with a fresh
path to save local excerpts. The [walk-through](../kit/demo/DEMO.md)
gives the individual Git commands.

| Observation | Git 2.56.1 and 2.34.8 |
|---|---|
| Author attribution | Two files and a tool commit for the first session, one file and an amend for the second. No session for the manual commit. `why cache.py:7` was exact. |
| Ledger only | The peer saw the second link. Neither transcript was available. |
| Explicit consent | One session ref on the remote, no private blob. The peer still could not fetch the private session or the child session. The allowed transcript matched all 14,998 redacted bytes in its author's store. |
| Checks | Both ledgers passed structure and history. The author's content check and the peer's linked and transcript policies passed. The peer's `verify --full` did not check content under a remote ref. |
| Local preview | The viewer required its key. The read-only GitLab stand-in allowed a comment preview. No comment was posted. |
| Purge | The remote ref disappeared. The peer could no longer fetch the transcript. Both stores and the bare remote passed `git fsck`. |

Each run generates fresh timestamps, so the script compares the
author's bytes with the peer's bytes during that run.

## Workspace build

The same checkout at `6c7da97` built offline with all workspace
members, including the performance and end-to-end packages.

```sh
export CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_DEV_DEBUG=0
CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 cargo build --workspace --offline --locked --keep-going
sha256sum target/debug/gitregister target/debug/git-register
```

| Executable | SHA-256 in that build |
|---|---|
| `gitregister` | `e0cc2aef0fe6f1ea00c6054053bef9ce8a389313090e80d0ea3d6751d87bab5a` |
| `git-register` | `274e81d02bbc54ba8c7b1f87a91494224fbac494d0b38666e623e0ebb89cbad0` |

The [two-process trial](M3-22-drains-without-locks.md) used these dev
libraries, with a separate driver to control the clock and the order
of Git calls. The ordinary-lock control used the stock binary.

### Repeat after the drain, purge and transport changes

At `949a7342429bdf8bc0837c298c0e4315210d9f3a` the same offline
workspace build completed in 146 min 23 s. It included the unwritable
marker correction, process cleanup, durable purge and the change to
Git's graft advice. Both command names were present.

| Executable | SHA-256 |
|---|---|
| `gitregister` | `a12d00616dd8ad1e2d33cf355e5b6293d30d55549930f22a5669b6ed413223bc` |
| `git-register` | `ac5a3433195a0ec057c70fea71a64ee4c1567678b14e21b4f71eb065a6c21a8c` |

Both [two-clone runs](#two-clones-on-linux) repeated all the checks.
The first commit had two files and a tool commit, the amended one
had one file and the manual commit had no session. The peer could
not retrieve the private transcript. The other session required
explicit consent and the peer fetched exactly 14,998 matching
redacted bytes. The loopback viewer, offline comment preview,
withdrawal, refusal after purge and three integrity checks passed.
Git 2.56.1 took 194.935 s and Git 2.34.8 took 214.003 s.

### Demonstration on the reviewed GitHub commit

The [final review](../reviews/integration-2026-12-30.md) covered tree
`09975dac7f21bbbcf8589b89a6458edc91f36792`. A clean checkout of draft
commit `7d957d78a3959baebe5b7eda88900283af60b024` from an independent
fetch had that tree. Both commands reported that exact revision.
The offline workspace build took 113 min 33 s. This reproduces the
demonstration before the four corrections. It does not exercise the
four faults or change the review verdict.

```sh
export GITREGISTER_REV="$(git rev-parse HEAD)"
export CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_DEV_DEBUG=0
export CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1
export GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0
cargo build --workspace --locked --offline --keep-going
target/debug/gitregister --version
target/debug/git-register --version
pages=$(mktemp -d)
scripts/demo "$PWD/target/debug" --page "$pages/new"
PATH="$(dirname "$GITREGISTER_OLD_GIT"):$PATH" \
  scripts/demo "$PWD/target/debug" --page "$pages/old"
```

| Git | Elapsed | SHA-256 of the matching 14,998 redacted bytes |
|---|---:|---|
| 2.56.1 | 205.660 s | `4944f9534b26575eefdb20b936d5321d7ea8adf65b4641b658dfdc520fee5338` |
| 2.34.8 | 193.075 s | `97c4660ba23f4ea3df2f77124532e53d1fdd59b287fe1029718cc8cdf5494b2f` |

In both runs the author saw `files:2, tool-commit` and
`files:1, rewrite:amend`. The manual commit had no session and
`why cache.py:7` was exact. The peer read the shared link but could
fetch neither transcript until the author gave consent for the
second session. The private blob was absent on the bare remote.
The viewer checked its key. The read-only local stand-in accepted a
preview of one comment. Purge removed the shared ref, the peer's
next fetch failed and all three Git stores passed `fsck`.

### Repeat on the corrected draft

The same commands at `45bdfe03b896a68ed3fd1aaf11ca4741175760db`
used the GitHub tree `01142d757f2ffb92a87507c11e23ac9edd5e8c92`.
It matched the source at `9d6fdd2`, including the four corrections
from the review, the concurrent-reader change and the scan test.
The offline workspace build finished in 65 min 12 s. The binaries
reported the draft commit. The SHA-256 of `gitregister` was
`58dbd25b7365ae841dbb503715dbcd300a588296c1f361f19fca305ee79f5fad`.

| Git | Elapsed | Tool commit | Amended commit |
|---|---:|---|---|
| 2.56.1 | 150.828 s | `2e63fe2cb2` | `5627824593` |
| 2.34.8 | 145.062 s | `95f6f6a4fd` | `ebf401972f` |

Each run used new synthetic commits and its own bare Git remote.
Both repeated the attribution, private refusal, consent for a
different session, 14,998-byte comparison, policy checks, loopback
viewer, local comment preview, purge and three integrity checks.
Neither contacted a forge or posted a comment.

## Installed release binaries

In the pinned shell at `b26d14d872784270879187274d3550da7ed275b6`,
Cargo installed the release binaries offline. The only changes from
there through `6c7da97` were in the gate and mutation scripts. The
installation used a separate prefix and a reusable target directory.
The checks below use a new home outside any repository.

```sh
prefix=$(mktemp -d)
unset GITREGISTER_REV
cargo install --path crates/cli --locked --offline --root "$prefix"
"$prefix/bin/gitregister-man" "$prefix/share/man/man1"
sha256sum "$prefix/bin/gitregister" "$prefix/bin/git-register"
(
  for git in "$(command -v git)" "$GITREGISTER_OLD_GIT"; do
    export PATH="$(dirname "$git"):$PATH"
    git --version
    bash scripts/qa/check-install.sh "$prefix" 'gitregister 0.1.0'
    scripts/demo "$prefix/bin"
  done
)
```

| Installed executable | SHA-256 |
|---|---|
| `gitregister` | `5e44d04881095c611440ad652acdfcb0efe81619d055704175c5add0048c1622` |
| `git-register` | `cc3ca60005f22ad860bad39790ab4debea36f92e867da3b56dfa2307a264053a` |

Git 2.56.1 and 2.34.8 found both names and displayed both manuals
through the three help commands. Mandoc warned about its outdated
index. The content checks all passed. Both [two-clone runs](#two-clones-on-linux)
again transferred exactly 14,998 redacted bytes for the allowed
session and refused the private one. Each ended with a verified
withdrawal and three successful integrity checks. The clean-target
check for REQ-TOOL-003 uses `scripts/qa/install.sh` separately.

At `7bf2aeff3ebfbab1dca08128fe031097f2050530` the latter script
passed in 500 min 55 s with Cargo 1.99.0 and Git 2.56.1. The script
used an empty Cargo home and target, installed all three programs
offline outside the checkout and generated the manual pages. Both
command names and all three help checks passed. Mandoc again warned
about the index. This run predates the final review fixes.

### Offline release build after the four corrections

At `8ae5e4f5fba06a0a69f914769da4039ce0b6ad51` the offline installation
above used an empty Cargo home, a fresh target and a new prefix.
This invocation set `GITREGISTER_REV` to the full commit ID and
passed the matching version to `check-install.sh`. Cargo 1.99.0
installed all three programs in 281 min 33 s. The build includes
the four review corrections. It predates the [reader warning
correction](#two-readers-of-a-transcript).

| Installed executable | SHA-256 |
|---|---|
| `gitregister` | `f152fa79b70b842b24afcbaf65d2f509dec0e90ff4459559f26ffff0f587f243` |
| `git-register` | `33369206d1d9444af2d512f1fca2e4075f13e27ab5bfc1e5a60704983c0598a5` |

Both Git versions found both command names and displayed the correct
manuals despite the outdated index warning. The two-clone demonstration
took 125.716 s on Git 2.56.1 and 113.698 s on Git 2.34.8. The private
blob stayed off the remote, the peer fetched the 14,998 redacted bytes
of the other session, and purge stopped the next fetch. The three
integrity checks passed in each run.

### Installed draft with all product corrections

The host restarted during a build of the earlier draft. A new offline
installation from the GitHub commit
`1a5212010f1593dce9e7558b1bb483910f1322a3` used an empty Cargo
home and an empty target directory outside the checkout. It took
19 min 30 s. The release includes the reader correction. Both Git
versions found both commands and displayed the installed manual pages.

```sh
prefix=$(mktemp -d)
export GITREGISTER_REV="$(git rev-parse HEAD)" GIT_ALLOW_PROTOCOL=file
export CARGO_BUILD_JOBS=1 CARGO_HOME="$prefix/cargo" CARGO_TARGET_DIR="$prefix/target"
mkdir "$CARGO_HOME"
cargo install --path crates/cli --locked --offline --root "$prefix"
"$prefix/bin/gitregister-man" "$prefix/share/man/man1"
for git in "$(command -v git)" "$GITREGISTER_OLD_GIT"; do
  (
    export PATH="$(dirname "$git"):$PATH"
    bash scripts/qa/check-install.sh "$prefix" "gitregister 0.1.0 ($GITREGISTER_REV)"
    scripts/demo "$prefix/bin"
  )
done
```

| Installed executable | SHA-256 |
|---|---|
| `gitregister` | `e2c1aafed38413c0e6fea429e24708800787210493a837ae8bbbd904cbd40e4c` |
| `git-register` | `6e7f7bbeb90f297d2683e219b170d5b2c32f2af425ea3b3e737319b4dde569b9` |

The [two-clone trial](#two-clones-on-linux) passed on Git 2.56.1 in
40.47 s and Git 2.34.8 in 38.94 s. Each run also generated a local
page with `--page`. The peer was refused the first transcript. It
retrieved 14,998 matching redacted bytes from the separately authorised
session. The loopback forge proposed one comment. The purge stopped
a subsequent fetch and all three stores passed `fsck`.

### Installation after the capture changes

The clean GitHub checkout at `3ca8ec0ba9babff3a5ba5e6a89dca853d4cbe7ec`
has the tree of `018b9c8`. Through `8984099` only CLI test cases
and reports changed. The offline installation above took 28 min 59 s
with an empty Cargo home and target directory. Both command names and
the installed manual pages passed `scripts/qa/check-install.sh` on both
Git versions. The temporary prefix again had no mandoc index.

| Installed executable | SHA-256 |
|---|---|
| `gitregister` | `8874f15e32768c40dce551b5fe649c33cab749175147cc751be81f5710a888b6` |
| `git-register` | `fd055b627f377feea309f34b1adbf54af9a9f49bd076c8de7eb7c91ab8a1a845` |

`scripts/demo "$prefix/bin" --page "$prefix/demo"` took 45.48 s on
Git 2.56.1 and 42.51 s on 2.34.8 with separate output directories.
The tool commit had two files and the amended commit one. The
manual commit had no session. `why cache.py:7` returned exact evidence.
In both runs the ledger crossed to a second clone. Its first fetch
was refused and the private blob never reached the bare remote.
After consent for a different session, the peer received all 14,998
redacted bytes. The local viewer and read-only comment preview
passed. Purging the shared session prevented another fetch. All
three stores passed `git fsck`. No network forge participated.

## Drain and library tests

At `6c7da97` all 177 library tests in the following selection passed
with the unoptimised test profile. The counts were 122 CLI, 35 host,
15 core, two render, two serve and one adapter. This selection excludes
the kernel, integration targets and end-to-end package.

```sh
CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_TEST_DEBUG=0 \
  GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 \
  cargo test --locked --offline --no-fail-fast --workspace --lib \
    --exclude register-kernel --exclude e2e
```

Also at `6c7da97` the adapter, render, serve and performance
packages passed all 353 tests across 36 targets. These comprise
199 adapter tests, 117 render tests, 25 serve tests and 12 tests
of the performance tool. Five library tests overlap the first
selection. The [report changes](#how-the-report-describes-a-short-run)
came later. Performance tool tests do not measure response times.

```sh
CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_TEST_DEBUG=0 \
  CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 \
  GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 \
  cargo test --locked --offline --no-fail-fast -p register-render \
    -p register-adapters -p register-serve -p perf
```

The standard optimised test profile at `b3e94a4` passed 128 cases
in eight core targets. Capture accounted for 71, policy for 17,
events for 15 and scan for six. The event, ledger, record and session
tree vectors accounted for 4, 4, 7 and 4 respectively. To repeat this
selection in a fresh checkout, use

```sh
CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 \
  RUST_TEST_THREADS=1 GITREGISTER_TESTS=whole \
  cargo test --locked --offline -p register-core --no-fail-fast \
    --test event --test event_vectors --test capture --test scan --test check \
    --test ledger_vectors --test session_tree_vectors --test record_vectors
```

The complete unoptimised drain target at `6c7da97` finished in
44,492.66 s with 311 passes and six failures. It ran all 317 cases.
One of the 300 fixed cases failed. Four of the 17 generated cases
failed on the [cross-worktree expectations](#an-edit-in-another-worktree).
The fifth generated failure was [seed 1114](#a-marker-kept-for-an-unwritten-state).
The reruns below distinguish changes to the assertions from the
change to production code.

The one failing fixed case was about a waiting child.
The [waiting-child test](../../../crates/core/tests/drain/failures.rs)
expected a child to remain active after a marker at time 100 and a
parent end at time 160. Under [D106](M7-5-106-107.md), that end closes
the child. The expectation also failed in the full drain executable.

`c1e2d16` changes only the fixture and assertions. A parent stop at 160
or end at 95 must leave both events queued through two idle drains
with no transcript reads or Git queries. An end at 160 must close
the child and clear the queue. Both repeated and distinct commit IDs
are exercised. Clearing the record of earlier attempts in a scratch
trial triggered four Git queries. Substituting a stop for the later
end left the child open. Both changes failed the checks.

The corrected run used `rustc --test` on the drain target with the
unchanged core and kernel test libraries from `6c7da97`. All 301 fixed
cases passed in 4,237.58 s with one test thread. The 17 generated tests
were excluded from this count. The generated property
`held_up::no_event_is_held_up` failed in the Cargo run at `6c7da97`
and in isolation at `c1e2d16`. Seed 1 shrank to size 1, input
`(13274060131603364635, 1)`.

### An edit in another worktree

Two events reported the same commit at time 140. The first was in
`/work/project` with no marker. The second was in `/work/other` and
named `codex:three`. That session had edited `/work/project/c/d.rs`.
Both events could legitimately wait for the open session. The event
in a third worktree retired. The old test used only directories from
hooks and markers, so it treated the first wait as an error.

`fc3df08` changes the test harness. It records the direct evidence
from edits and call directories that the simulated shell actually
handed to the round. It keeps the latest observation separately for
each event and chooses the innermost enclosing worktree. The property
checks now use that evidence both for which sessions can hold up an
event and for which links must appear. The simulation does not model
the CLI's optional search through cached facts.

Both added cases passed in the 320-test executable built with
`rustc --test` and the same libraries as above. A separate reduced
harness passed nine properties for seeds 0–11 and the held-event
property for seeds 0–127. Three changes in scratch copies tested the
assertions. Ignoring the direct evidence brought back seed 1 and broke
both new cases. Reusing stale observations broke the replaced-file
check. Dropping the required link broke the link check.

The full `held_up::no_event_is_held_up` run on the corrected test tree
at `fc3df08` passed seeds 0 through 2,999 in 2,654.99 s. It used the
same 320-test executable as the two new cases. This result covers
one of the 17 generated tests. All 303 fixed cases in that executable
passed in 3,949.19 s with one test thread.

Three other generated properties that failed with the earlier
assertions passed at `fc3df08` with all 3,000 inputs each.
`overlooked::no_link_is_overlooked` reproduced at seed 342, size 11,
on `c1e2d16`. The corrected test passed in 5,032.61 s in the same
320-test executable used for the held-event run. The two properties
about every event being decided passed together in 1,779.23 s in
the binary built by Cargo with its standard test profile. They use
the observation associated with the event to decide whether it can
still be waiting. All four generated runs preceded the separate
product change for seed 1114.

To repeat the two cases and the four properties in Cargo, use the
following selection. Omit the arguments starting at the lone `--`
to run the whole drain suite.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --locked --offline -p register-core --test drain -- --exact \
    properties::a_commit_can_wait_for_work_seen_in_another_worktree \
    overlooked::an_edit_seen_in_another_worktree_requires_a_link \
    held_up::no_event_is_held_up \
    overlooked::no_link_is_overlooked \
    properties::every_event_is_decided_by_some_drain \
    properties::two_drains_that_take_turns_decide_every_event
```

### A marker kept for an unwritten state

The equivalence test failed on `6c7da97` and again with the improved
worktree assertions from `fc3df08`. Seed 1114, size 35, generated
`(18059517332725663337, 35)`. The second run failed after 728.23 s.
The same events could yield different attribution depending on whether
the drain released its lock between rounds.

In the smaller case, the first commit names a session whose state cannot
be written. The second commit is in another worktree. Its session edited
`src/a.rs` in the first worktree, but the round has room for only one
transcript. The first commit was kept for its missing state and passed
over when the direct edit evidence became available. A new turn saw it.
The continuous drain lost the assisted link.

At `c596b24`, the [round](../../../crates/core/src/drain/round/finish.rs)
counts the first judgment for scheduling. It postpones the kept marker
commit when a postponed commit still needs a first look at a main
session and there is more than one worktree. A rewrite on its own
cannot trigger the extra look. This uses D104's queue rule and D106's
direct evidence. See `CannotWriteStates` in [Drain](../../../verification/models/drain/Drain.tla)
and [the evidence model](M7-5-106-107.md). Neither model by itself
checks the equivalence of the two Rust executions.

The [new case](../../../crates/core/tests/drain/properties.rs) compares
one continuous drain, two separate turns and a drain with room for all
transcripts. It checks the capture, one assisted link with `files:1`,
zero retries, no final decision for the unwritten marker and an empty
queue after writes resume. The old library failed both the isolated seed
and the new case with the other 13 controls passing. The changed library
passed all 15 in 15.22 s. This focused harness used the pinned Rust
compiler and selected one generator input in a scratch copy. The
checked-in property still runs its original 3,000 inputs.

The 320-test Cargo run at `fc3df08` was stopped during its second
test when the 321-test run at `c596b24` started. To exercise both
affected tests first, then the other 319, use the pinned shell.

```sh
export GITREGISTER_TESTS=whole RUST_TEST_THREADS=1
x=properties::a_drain_in_turns_leaves_what_one_drain_leaves
y=properties::a_kept_commit_sees_work_that_had_no_room_until_the_next_round
cargo test --offline --locked -p register-core --test drain -- --exact "$y" "$x" --nocapture
cargo test --offline --locked -p register-core --test drain -- --skip "$x" --skip "$y" --nocapture
```

The first command passed both tests at `c596b24` with Cargo's
standard optimised test profile. The full 3,000 inputs, including
seed 1114, and the fixed regression took 320.09 s in total.
The second command passed all 319 other tests in 11,443.64 s. Neither
group ignored a test. Together they cover the 321 cases at this
revision, before the [second review](../reviews/integration-2026-12-30.md).

A further eight targets at the same commit passed all 133 cases.
The ledger targets accounted for 32, links for 60, markers for four,
record links and properties for 16, and the session tree for 21.
The previous and following runs both used one build job and disabled
incremental compilation.

```sh
export GITREGISTER_TESTS=whole RUST_TEST_THREADS=1
export CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0
cargo test --locked --offline -p register-core --no-fail-fast \
  --test ledger --test ledger_properties --test marker --test link \
  --test record_links --test record_properties \
  --test session_tree --test session_tree_properties
```

### A squash interrupted during retirement

At `6c7da97`, the squash recovery test failed twice. It expected
the queue to be empty immediately after every restart. A trace of
the real queue showed that the first unsuccessful file removal had
left the temporary commit (3) and rebase (0). The drain had removed
the amend (4). On restart, no pair identified 3. It had to wait the
minute required by [§5.1](../../spec/ARCHITECTURE.md).

The [test at `eecfb5b`](../../../crates/cli/tests/cli/drain/rewrites.rs)
interrupts the drain after removing each prerequisite, then separately
fails each removal. It checks the names left in every case. For the
failed removal of 3 it checks the recorded start of the wait at second
23, the event still present at 82 and its retirement at 83. In all
four cases `show --json` must return one link with the original commit
ID and only `rewrite:rebase` evidence.

Both squash tests passed in a focused `rustc --test` harness against
the same dev libraries in 87.84 s. The dev CLI reproduced the restart
and real-time expiry. In a scratch copy, changing 4 into a rebase
failed the queue check. Removing 0 too early left an extra
`rewrite:amend` origin in the CLI output.

### Packing and command counts

Five [packing cases](../../../crates/cli/tests/cli/drain/due.rs)
replaced the last prompt at every turn, so they made divergent
snapshots under §5.3. Each correctly produced more than one version.
The [counting test](../../../crates/cli/tests/cli/drain/counted.rs)
still budgeted for a single ref transaction and no packing note.
All six failures reproduced at `6c7da97`.

At `1fadf49` each capture appends complete prompts and checks every
byte of the single stored version. The first round requires exactly
eight Git calls, eleven reads and twelve opens, including two
`update-ref --stdin` transactions (D72), one `count-objects -v` and
one read of `state/packed` (D102). The next three rounds have their
original budgets and must perform none of these operations.

The six cases passed in a focused harness in 462.41 s. Both full
modules passed all 19 cases in 1,622.56 s. The tests that iterate
over Git versions ran on 2.56.1 and 2.34.8. Two negative
controls failed. One swapped a recorded ref update for another command
at the same total cost. The other stored a different prompt while
keeping just one snapshot. The [real packing trial](M3-23-packing.md)
checks growth and damage separately.

To run the two squash tests and both packing and counting files
together, use the pinned shell at `1fadf49` or later.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p gitregister --test cli -- \
    drain::rewrites::a_squash drain::rewrites::the_squash \
    drain::counted:: drain::due::
```

### Removing a watched session

The guard in `drain::waiting::a_purge_removes_the_observations_of_its_session`
caught a write to `state/tried` without a disk sync during `purge` on
`6c7da97`. D39 lets the drain skip a sync for its own retry hints.
The command that removes a session must preserve the other entries while
removing the observations and decisions that mention this session (D108).

The [locked removal](../../../crates/cli/src/sync/leaving.rs) at
`7bf2aef` uses the durable atomic write when these entries change.
A removal without locks still avoids rewriting the file. The
[test at `92e03ee`](../../../crates/cli/tests/cli/drain/waiting.rs)
combines the actual watch with an unrelated decision and a failure count
of two. It checks the exact bytes after the last watch is gone.
The earlier guard on unsynced writes is unchanged.

Three focused checks used the changed branch, the actual `Tried` parser
and a synthetic host. They covered the locked replacement and replay,
the cases where the file is left alone and a write failure reaching
the caller. Reinstating the unsynced write failed the guard.
To run the complete CLI case in the pinned shell, use

```sh
GITREGISTER_TESTS=whole cargo test --offline --locked -p gitregister \
  --test cli -- --exact drain::waiting::a_purge_removes_the_observations_of_its_session
```

### Combined checks of recovery and sharing

Cargo at `1fadf49` passed 41 cases in 2,918.43 s. They included the
[twenty earlier cases](../reviews/integration-2026-12-29.md#combined-cargo-run),
nine command counts, ten packing cases and the two squash recoveries.
The complete CLI executable had 1,748 tests. Only the stated selection
ran.

At `92e03ee` the watched-session purge case passed in 8.47 s.
The next selection passed all 52 cases in 3,307.76 s. Together the two
selections include all 41 above and every test in `drain::waiting`.
The 53 distinct names can be selected in one command. Leave out the
last filter to repeat the earlier 41.

```sh
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_DEV_OPT_LEVEL=0
export RUST_TEST_THREADS=1 GITREGISTER_TESTS=whole
cargo test --locked --offline -p gitregister --test cli -- \
  workspace_overflow a_paused_ a_watch_cannot_open_a_session_or_override_a_pause \
  scrub::remotes sync::ledger a_drain_that_was_taken_over_replaces_nothing \
  drains_without_locks_in_any_order_lose_no_event drain::counted:: drain::due:: \
  drain::rewrites::a_squash drain::rewrites::the_squash drain::waiting::
```

Three more CLI cases passed at `92e03ee` in 545.13 s, bringing the
total to 56 distinct tests. They check that a capture survives a cut
between ref transactions, cleanup after a lockless removal leaves no
copy of the session and a fetch can resume after the tombstone lands
while the old session ref is still present. With the same settings, run

```sh
cargo test --locked --offline -p gitregister --test cli -- --exact \
  interrupted::a_capture_killed_between_its_transactions_has_a_snapshot_but_no_new_entry \
  purge::lockless::settling::what_ends_a_removal_left_nothing_of_the_session \
  sync::meanwhile::links::when_the_tombstone_has_just_arrived_the_ref_is_still_there
```

At `949a734`, two further Cargo runs with the unoptimised test
profile, incremental compilation and a single test thread passed
10 cases in 623.25 s and 20 in 1,290.23 s. The first included the
stalled fetch and oversized ledger cases below, five packing checks,
the round with room for all events, squash ordering under a clock
change and purging a waiting observation. The second repeated
the [first review selection](../reviews/integration-2026-12-29.md#combined-cargo-run).
These overlap with earlier runs. On the same build, `cargo test
--locked --offline -p gitregister --lib --bins` passed all 122 library
tests in 1,433.37 s. The three binary test targets had no cases.

### CLI test selection since the handoff

The CLI target registered 1,758 tests at both `bd99338` and `85235f4`.
The selection matches the last component of each registered name
against added zero-argument function names in
`git diff -U0 c90b674 85235f4 -- crates/cli/tests/cli`.
It includes 301 distinct cases. This method can include a renamed
test and misses edits confined to a test body. All 301 and 21 other
cases passed across the selections, using one test thread and
`GITREGISTER_TESTS=whole`. This is a subset of the workspace suite.

At `bd99338` the first selections covered 159 distinct cases. A
further 161-case selection logged 94 passes and the
[paused drain failure](../reviews/integration-2026-12-30.md#a-paused-drain-with-an-unwritable-state-file)
before the host restarted. Both command digests and the test executable
matched their recorded values at restart. The two CLI builds differ
only in the pause test. At `85235f4`, Cargo passed all 13 related
cases and then all 66 unfinished cases in 1,390.66 s. The final
selection covered purge, repair, scrub, status, sync, transcript and
verification. It included the previously interrupted case.

### The lock warning in doctor

In the fast gate at `65a5c81` the [doctor fixture](../../../crates/cli/tests/cli/doctor.rs)
got the expected warning and advice on the simulated filesystem without
locks. The command exited with status 1. Repeating that case on its own
with the same CLI test binary reproduced the failure.

The fake host had no reply to the combined query for remote and
signing settings. It reported that Git was missing. The fixture now
answers the version and configuration queries and checks that every
expected call was made and that there was no other call. The warning,
advice and status checks are unchanged.

A focused build against the gate’s libraries passed. Removing just
the combined reply reproduced the failure of the remote check and
status 1. The Cargo command for this case is

```sh
cargo test --locked --offline -p gitregister --test cli -- \
  --exact doctor::the_lock_is_free_or_held_or_not_supported
```

### The last cut in a silent capture

The [silent-session scenario](../../../crates/cli/tests/cli/drain/scenarios.rs)
at `65a5c81` finished all its recovery checks but saw only five of
six expected states. `be38001` had replaced an unconditional
`git gc --auto` with a read-only weight check on this small store.
The test counted writes. The last one used to be the collection
command, even though the test called it the unlock.

A trace showed writes at host calls 82 to 88. The last three
recorded the attempt, the capture and the facts. The unlock was
at call 94. The revised case cuts after every write and also at the
last call. It checks that every cut was reached and each requested
cache write really was missing. The six expected states, one read
of the grown transcript, stored bytes, queue, log and unique link
are unchanged.

A focused build against the gate libraries passed with Git 2.56.1
and 2.34.8. Moving the final cut one call later failed because call
95 was never reached. Omitting the cut reproduced the original
failure. To run the case under Cargo use

```sh
cargo test --locked --offline -p gitregister --test cli -- \
  --exact drain::scenarios::silent
```

### Real pushes and repair advice after a comment

Three more cases from the same CLI binary failed again together
at `65a5c81`. Two still expected only a version 1 reminder when a
push had a concrete update. The third looked for a different spelling
of the repair command after a ledger read failed.

- The [push assertions](../../../crates/cli/tests/cli/hook/git.rs)
  now build the exact [version 2 event](../../spec/FORMATS.md)
  independently from the endpoint, destination ref and known tip.
  The test pushes `main` while checked out on a different branch.
  It also pushes `HEAD` to `refs/heads/two`. No update and a proposal
  with 3,000 tags still require version 1. Git started by gitregister
  must leave no event.
- The [comment assertion](../../../crates/cli/tests/cli/forge.rs)
  at `844b3a5` checks the whole sentence advising `gitregister repair`.
  Since `5dd8c08` the advice uses the invocation name. It still checks
  status 2, empty standard output, no secret in the error, and the
  exact description of work done before each failure.

A focused build against the gate libraries passed all five cases on
Git 2.56.1 and 2.34.8. The two controls cover the oversized push
and a push address. The forge test used local responses only.

```sh
cargo test --locked --offline -p gitregister --test cli -- --exact \
  forge::a_run_says_what_it_did_whatever_stops_it \
  hook::git::every_command_of_git_leaves_its_events_and_nothing_else \
  hook::git::a_push_of_gitregister_leaves_no_event \
  hook::git::a_push_of_many_refs_succeeds \
  hook::git::the_address_of_a_push_goes_nowhere
```

The two hook cases failed when the expected tip of `main` was
replaced by `HEAD` and the expected destination `two` by `one`.
Restoring the older repair spelling also failed. In that run
only these three cases failed and the other two controls passed.

### Interruption checks during fetch

In the fast gate at `65a5c81` the three [fetch interruption tests](../../../crates/cli/tests/cli/fetch/ended.rs)
stopped before fault injection. The fixture expected 40 through
279 host calls. A first fetch made 286 and a later fetch 309.
Those counts repeated on both Git versions. They include two
traversals added after the fixture was written.

| Fetch | Before fetch, D102 point 6 | After collection, M4-8 point 2b | Remaining calls |
|---|---:|---:|---:|
| First | 26 | 4 | 256 |
| Later | 31 | 4 | 274 |

The test checks the exact set of directories in the first traversal
against the saved store, including the loose object directories.
There is also a query for temporary refs. After collection, four
directories must be checked for signs of an interrupted write.
The test checks the order of operations and separately applies the
original range to all other calls. On both versions a trace replay
rejected a missing or repeated traversal, substitution of a duplicate
object directory and 280 other calls. A change in the order of
loose object directories passed.

Every call still receives a fault. Each interruption and each
partial input must now be reached. On Git 2.56.1 the focused build
against the gate libraries passed in 624.24 s, including 286 first
fetch and 309 later fetch interruptions, all partial inputs, and
309 one-call failures. Each retry had to restore the expected
ledger, session refs, files, retained remote ledger and consent.
The same binary, with SHA-256
`c53689dacbee7283ae768f718fc2401f7a7da4632b5938e84b606a1866758d8b`,
passed all three cases on Git 2.34.8 in 1,165.23 s. Both runs
exercised every cut. These checks started without an abandoned
session draft. The next case starts with one.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --locked --offline -p gitregister --test cli -- --exact \
  fetch::ended::a_fetch_in_which_one_call_fails_is_completed_by_the_next_one \
  fetch::ended::a_first_fetch_that_ends_anywhere_is_completed_by_the_next_one \
  fetch::ended::a_later_fetch_that_ends_anywhere_is_completed_by_the_next_one
```

### An abandoned draft in a receiving clone

The workspace test
`purge::arrived::what_a_killed_writer_left_alone_is_something` failed
at `65a5c81` and with the same CLI test executable in isolation. It
expected a record of local deletion before accepting a tombstone. The
temporary ref was the last thing naming the session. The fetch deleted
the ref before it decided whether the clone had anything to remove.

On both Git versions a normal session ref passed. The temporary one
failed even if an unrelated write ran first. Ending the first fetch
after the ref deletion and retrying did not remove the objects. A
separate command trial found the synthetic bytes after two successful
fetches and a sync. The user could see that the session was purged.

The [decision and model](MODEL-draft.md) cover the order in which to
save the session ID and retire the ref. The two new end-to-end cases
start with a loose copy and a packed copy. Both failed on both Git
versions with the installed draft `3ca8ec0`. Each first fetch succeeded
and accepted a single purge tombstone. No ref of the session remained.
`transcript` returned status 2 and reported `purged`, yet a scan of all
objects taken just after fetch still found both a manifest and a
transcript. The 712-case suite on the earlier tree omitted this case.

In a separate trial with the same installed binary, an explicit
`git register purge <full-session-key>` in the affected clone removed
the remaining content in all four cases. The unrelated session and
its link survived. The bare remote accepted the operation. This is
an explicit order to delete, including on relevant remotes. See the
[upgrade guidance](../../user/deleting.md#after-upgrading-a-clone-that-already-received-a-purge).

### A capture note during an interrupted scan

At `92e03ee`, 90 of 94 scan tests passed together in 11,747.20 s.
The excluded-session count, environment directories and Git-error
cases then passed individually and in a group of three (152.26 s)
on the same executable. Their first failures remain unexplained.
The interrupted scan check failed at operation 172 in the group
and 171 in isolation (1,852.50 s). Both failures were at seed 2,
size 3 and left the same two commits waiting. The test used the
presence of an older capture note to infer that the newest
transcript had been announced.

In a synthetic replay, the first drain had advanced the two session
refs. Both capture notes still named the earlier snapshots. Their
ledger lengths and digests matched the prefixes without the commits.
The seed 2 probe found prefixes of 263 and 291 bytes inside new
transcripts of 2,589 and 1,958 bytes respectively. In the instrumented
run, ending within the ledger update at 171 reproduced the two
missing links. Ending just after the same update left both links
present. The interruption left four events queued. A drain from
the interrupted state found both tool calls, linked the commits
and advanced the capture notes. A further scan left the links
unchanged. The transaction number varied across temporary directories.

[Scan.tla](../../../verification/models/drain/Scan.tla) distinguishes
`CapturedMeansTold` during a scan from `NoNewsIsHidden` after a drain.
At `bd99338` the [test world](../../../crates/cli/tests/cli/scan/world.rs)
resolves the exact captured snapshot against the ledger and the bytes
in the store. This fixture only appends bytes. Missing evidence fails
the test. After the drain it still checks the whole stored transcript.
The [control](../../../crates/cli/tests/cli/scan/steps.rs) removes an
announcement and checks that the two assertions detect it according
to the snapshot each covers. The product and model are unchanged.
In a focused harness the old predicate failed. The revised check
detected a changed digest and a truncated transcript. A real link
satisfied both obligations.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p gitregister --test cli -- --exact \
  scan::steps::only_the_snapshot_named_by_captured_has_been_announced \
  scan::steps::a_scan_that_ends_anywhere_hides_no_news \
  scan::steps::what_a_scan_captures_is_told_to_the_commits_that_wait
```

At `bd99338` the compiled CLI test executable (`6614750f`, first
eight SHA-256 digits) passed the control in 22.75 s and the two
interruption cases in 4,555.39 s. These use the in-process driver
with real Git. The executable's digest was unchanged between runs.
Under Cargo the control passed again in 19.41 s. The three earlier
discovery failures also passed together in 118.52 s.

The seven exclusion tests in the [review rerun](../reviews/integration-2026-12-30.md#unavailable-stored-evidence)
included that discovery group's excluded-session case. Cargo ran the
remaining 83 scan cases together in 4,153.16 s. The union of passing
names matched all 95 `scan::` entries from the same executable's
`--list --format terse` output. To run the whole group together, use
`GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 cargo test --locked --offline -p gitregister --test cli -- scan::`.

### The last reply of a scrub

The selection at `92e03ee` passed 17 of the 18 scrub tests.
`scrub::steps::the_redacted_transcript_is_always_somewhere` failed
at line 79. The single-case repeat failed at the same assertion after
write 26 in 2,224.05 s. The assertion found clean bytes where the
test expected none.

A trace of the fault-injection host showed that write 26 of 26 had
already removed the recovery note. The local session and tracking
refs had gone and the store had neither the old transcript nor
the replacement. The remote held the replacement. The fixture
started another `sync` for every even interruption after the
tombstone, including this completed operation. That separate
command fetched the clean session into the remote's tracking ref
under [D86 point 5](../../spec/DECISIONS.md). There was no local
capture. A replay of just this prefix failed on the original
assertion in 127.07 s.

At `25d63af` every unfinished prefix still has to recover. At
completion the [test](../../../crates/cli/tests/cli/scrub/steps.rs)
checks the actual bytes and refs before a separate sync, then
compares the remote-tracking commit with the remote after it. With
consent to share, the temporary copy must go and the remote must
have exactly one clean transcript. Without consent, the local copy
must survive because nobody took it. Neither case may retain
the old bytes. A reader checking someone else's scrub without
authority to write has a [separate test](../reviews/integration-2026-12-29.md#reader-cleanup-after-a-scrub).

In the reduced Rust harness the last write passed with both
settings, write 26 with `all` in 187.12 s and write 22 with `none`
in 133.84 s. A control that fetched before checking local cleanup
failed. Removing the tracking ref after the subsequent sync also
failed, this time on the commit comparison.

The same reduced harness ran the entire revised test against the
`92e03ee` libraries. All 48 interruption points passed in 2,119.69 s,
22 with `none` and 26 with `all`. The checkout adds a requirement
comment to that test body.

At `bd99338` the ordinary Cargo test passed with all four remote
controls in 1,569.19 s. These cover a reader without consent, the
wait for the last remote, keeping an unsent replacement and sending
one only with consent for that session.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p gitregister --test cli -- --exact \
  scrub::steps::the_redacted_transcript_is_always_somewhere \
  scrub::remotes::a_reader_can_confirm_a_scrub_without_sharing_the_session \
  scrub::remotes::a_temporary_copy_waits_for_the_last_remote_then_goes \
  scrub::remotes::what_was_sent_nowhere_is_kept_here \
  scrub::remotes::only_a_consent_to_share_this_session_sends_its_replacement
```

### A pending push and its clock

The same CLI sweep and a 13.04 s repeat found one push instead
of three in `sync::auto::status_counts_every_push_even_when_the_remotes_repeat`.
The synthetic markers used the wall clock. Sync used the test machine's
fixed clock, about 15.7 days ahead. The two markers for `origin`
therefore exceeded the one-hour limit for a push without a process
number. Only the marker for `mirror` survived.

The [test](../../../crates/cli/tests/cli/sync/auto.rs) at `9da028b`
gives the three recent pushes the same clock as the sync and adds
an expired push to the same remote. On a separate local trial with
the `92e03ee` binary, a bare origin and a bare mirror, `git register
status --json` counted four push events and no failures. After
`git register sync origin --json`, the 3,601-second marker was
gone. Both forms of status counted three pushes, including both
30-second markers for origin. Each remote still had work waiting.

The earlier test failed again in a reduced Rust harness in 20.10 s.
On the same libraries the corrected test passed in 20.20 s and
13.00 s. Advancing the clock by one hour, turning it back two
seconds and dropping one of the two recent origin markers all
failed as expected. The observed counts were one, four and two.

At `bd99338`, Cargo ran the repeated-remote test and
`sync::auto::a_marker_without_a_process_stays_for_an_hour` together.
Both passed in 17.59 s with Git 2.56.1 and one test thread.

To repeat both cases with the ordinary CLI test executable, use

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p gitregister --test cli -- --exact \
  scrub::steps::the_redacted_transcript_is_always_somewhere \
  sync::auto::status_counts_every_push_even_when_the_remotes_repeat
```

### Two readers of a transcript

At `92e03ee` the set of 61 CLI tests passed 58 and failed three.
Two were the scrub and push-count fixtures above. The third was
`transcript::schedules::a_reader_that_finishes_late_does_not_undo_a_second_reader`.
The lockless schedule generator immediately before it completed all
160 schedules with each Git version.

The late reader case failed again in 145.15 s when run alone on
the same executable. The local copy still held the old state. During
the first reader's look a second reader kept a newer state. The
first reader preserved the new ref and printed the new content, but
exited 2 with advice to run `repair --nothing-running`. The expected
status was 0. The earlier assertion on the retained ref passed.

At `97e727d` the reader distinguishes a stale look at an already
local commit from an interrupted transfer. When locks are unavailable,
replacing a remote state or yielding a local copy to a concurrent
reader now checks the actual objects of the register. Only a clean
result can omit the warning. A failed look at those objects, a previous
warning, a failed fetch or a scrub keeps the conservative path.
The [new control](../../../crates/cli/tests/cli/transcript/schedules.rs)
drops the local ref before the replacement. It requires the warning
and status 2 if this leaves an object.

Both tests passed in 388.65 s in a focused harness using the
`949a734` dependencies and the transcript change from `97e727d`.
The earlier transcript code was unchanged from `949a734` through
`8ae5e4f`. With and without locks, with and without an earlier kept
copy, both readers displayed the newer bytes and exited 0 on each
Git version. The first reader looked twice and fetched nothing.
The second fetched the newer state. In the control, removing the
local ref at publication stranded the old commit. The reader still
displayed the new transcript but exited 2 and named the repair
command on both Gits. The combined Cargo selection is

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p gitregister --test cli -- --exact \
  transcript::schedules::a_reader_that_finishes_late_does_not_undo_a_second_reader \
  transcript::schedules::a_replacement_without_locks_checks_what_still_keeps_the_old_state
```

At `bd99338`, both cases passed under Cargo in 365.08 s. The
unoptimised test executable had 1,758 cases. This selection used
the same executable as the [configuration upgrade](M4-5c-push-outcome.md#evidence)
and the pending-push clock checks.

### A reader during a stalled fetch

At `6c7da97` the [stalled upload-pack test](../../../crates/cli/tests/cli/fetch/stalled.rs)
failed twice because it expected `show HEAD` to refuse a read when
the store already existed. [Architecture §5.1](../../spec/ARCHITECTURE.md)
requires an answer about the recorded state with a warning that the
pending events are missing.

In a diagnostic run with both Git versions the hook drain paused 199
times in silence. The foreground reader also paused 199 times, issued
the waiting notice and returned the recorded HEAD with the warning.
The stalled fetch failed with status 2. The next read captured the
session and the next fetch succeeded. Dropping the warning from the
captured response failed the corrected assertion.

At `ffc5d5d` the test also checks the queued event byte for byte,
the full answer before and after recovery, the recovered transcript
and the advertised ledger. The fetch, command and cleanup limits
remain five, twenty and three seconds. Run the integrated test with

```sh
GITREGISTER_TESTS=whole cargo test --offline --locked -p gitregister \
  --test cli -- --exact fetch::stalled::a_stalled_pack_releases_the_lock_and_the_next_reader_takes_the_event
```

### An oversized ledger in text and JSON

The [partial history test](../../../crates/cli/tests/cli/partial.rs)
put 8,193 links of 65,536 bytes each under one commit. The first
8,192 alone reach the 512 MiB limit. At `6c7da97` the test failed
twice because the text helper required empty standard output even
for a JSON error. [FORMATS §8](../../spec/FORMATS.md) requires
an error document for that request.

At `949a734` both full queries require exit 2 and the exact diagnostic
with the ledger ID. Only the JSON request writes the error document
on standard output. Both narrower queries must succeed with exactly
the newer commit and no sessions. The test body passed in 81.07 s
through a focused driver using the original dev CLI and Git 2.56.1.
A separate run of the four commands agreed. Replaying the responses
with missing JSON, an extra commit, an incorrect status or missing
standard error failed the corresponding checks. To run with Cargo, use

```sh
GITREGISTER_TESTS=whole cargo test --offline --locked -p gitregister \
  --test cli -- --exact partial::a_commit_whose_links_alone_exceed_the_limit
```

### Host suite before the fixes

The following selection at `6c7da97` exercised both Git versions on
Linux. Cargo reported failures in all three integration targets.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 \
  cargo test --locked --offline --no-fail-fast -p register-host
```

| Target | Passed | Failed | Follow-up |
|---|---:|---:|---|
| Library | 35 | 0 | Two tests added for process cleanup |
| Host | 166 | 2 | [Late child exits](M7-5-143.md#when-the-shell-joins-but-has-no-time-to-run) |
| Store | 195 | 12 | [Two interrupted operations](#killed-writers-and-a-missing-index), [nine lock and object checks](#lockless-removal-and-damaged-copies), [one ref update](M2-10-session-refs-first.md#interrupted-ref-updates-without-a-store-lock) |
| Transport | 105 | 4 | [Three environment checks and one signature check](M7-5-history.md#original-ancestry-during-transfers) |
| Documentation | 2 | 0 | Both examples passed |

The forge case starts another copy of the host test executable.
The inner process and the parent both printed its failure. The
table counts that test once.

### Child process cleanup

The [host report](M7-5-143.md#when-the-shell-joins-but-has-no-time-to-run)
records two failures in 168 integration tests at `6c7da97`, the earlier
retry that still failed intermittently and two focused regressions at
`8921437`. The affected callers include the local forge process, fetches
without a controlling terminal and hook discovery. The original
foreground wait limits are unchanged.

### Killed writers and a missing index

Two `register-host` store tests at `6c7da97` failed before they could
exercise their intended checks. The [import trial](M7-5-1.md#when-the-reader-of-gits-diagnostics-dies)
isolated a write to a dead diagnostic pipe and checked all bytes of the
recovered transcript. The other failure concerned
[`a_damaged_pack_goes_only_when_every_ref_can_be_walked`](../../../crates/host/tests/store/index.rs).

D72 keeps the ledger ref loose through a person's `git gc`. When its
pack had already lost its index, `git pack-refs --all` exited zero with
a diagnostic about an invalid object and left the loose ref in place.
Removing a line from `packed-refs` could then have no effect on that
ref. This happened on Git 2.34.8 and 2.56.1 with SHA-1 and SHA-256.
All four controls packed the ref when the index still existed.
The test now verifies both the absence of the loose ref and the exact
ledger entry it later removes. A successful no-op in place of
`pack-refs` failed the new check.

The two corrected tests at `900712e` passed together in 89.99 s in a
focused Rust test harness with the integrated dev libraries. To run
them with Cargo in the pinned shell, use

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p register-host --test store -- --exact \
    import::a_git_whose_writer_died_gets_the_whole_merge \
    index::a_damaged_pack_goes_only_when_every_ref_can_be_walked
```

### Lockless removal and damaged copies

Five more index tests and four removal tests still assumed the older
order of operations. All nine failed on the `6c7da97` store executable.
The [index tests](../../../crates/host/tests/store/index.rs) at
`27ae8c5` check what D102 removes before indexing. With a lock or an
explicit assertion that nobody else is writing, an empty loose object
is removed and one indexing attempt suffices. A nonempty damaged copy
still forces the isolated second attempt. One test starts a concurrent
gc during that attempt.

The [removal tests](../../../crates/host/tests/store/unreferenced.rs)
at `adc4834` require an ordinary lockless removal to leave pack bytes,
keep files and crash reports unchanged, without running Git or trying
to supply an index. The store portion of D94's explicit repair then
probes for gc, recovers indexes, takes the ledger lock file, prunes,
checks for remaining content and releases the lock file. The tests
inject failures in the held-lock removal and in recovery before
taking the ledger lock file. The [CLI cases](M4-8-removal-without-locks.md)
also cover interruption and the pending removal note.

The damaged-copy test passed all 36 combinations of two Gits, two
object formats, three forms of damage and three callers. The first
focused run also caught an unrelated call in a new packing assertion
that the test host did not support. After supplying a loose object and
calling the packing operation directly, the remaining four index tests
and all four removal tests passed together in 51.13 s. These were
focused Rust test runs against the existing dev libraries. In two
negative controls, refusing the isolated indexing attempt and claiming
a successful prune without performing it both failed the new checks.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --locked --offline -p register-host --test store -- index:: unreferenced::
```

### Store suite after the fixes

At `56156f1` all 207 store tests passed in 8,372.21 s on Linux.
The selection included all twelve earlier failures. The damaged
object cases deliberately cause Git to report empty files and invalid
compressed data. No test was filtered out or ignored.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 \
  cargo test --offline --locked --no-fail-fast -p register-host --test store
```

### What Git removes during collection

The executable at `92e03ee` passed 16 of the 17 new CLI repair tests.
The failure at `repair.rs:3097` expected a damaged loose copy to
remain after a plain repair without locks. It failed on Git 2.34.8
and 2.56.1. Refusing only the non-pruning collection made the original
check pass on both.

In separate bare stores, both Gits discarded the damaged loose copy
on `git gc --prune=never` when a pack already held that object.
An unrelated damaged file stayed and `git cat-file blob` returned the
original bytes. The [store model](../../../verification/models/store/Store.tla)
already removes loose copies by name in `GcDropsIndexes`. The distinction
is now explicit in [D96, points 6 and 7](../../spec/DECISIONS.md).

At `e8390a4` the [first test](../../../crates/cli/tests/cli/repair.rs)
refuses collection, checks the damaged bytes are still present and
requires explicit repair to remove them. The second lets Git run
and checks the duplicate just before collection, the unrelated file
afterwards and every byte of the original transcript. Both passed in
53.46 s in a focused Rust harness with the `92e03ee` libraries.
Four negative controls failed as expected. They deleted the file early,
omitted `--nothing-running`, removed the duplicate at entry to collection
or deleted the session ref before reading the transcript.

The same executable passed 14 of 15 selected purge cases, including
an interruption at each write of the final repair. In the failing
[fixture](../../../crates/cli/tests/cli/purge/lockless/settling.rs),
`objects/pack/tmp_pack_late` appeared **before** `git gc --prune=now`.
The CLI returned success twice where the test expected an open removal.
On both Gits, `git prune --expire now` and a separate `git gc --prune=now`
with the store settings deleted that temporary pack and left
`fast_import_crash_456`. At `72d42f7` the test creates each file when
the real collector has succeeded and before gitregister gets its answer.
This first correction exposed a second cleanup. A trace showed the
temporary pack still present during the inventory. The command
returned status 2 and named the file. After the push, updating the
local copy of the remote ledger tidied the store again. The file was
gone while the outstanding local removal was still recorded.

The Cargo run at `72d42f7` reproduced the missing file at
`settling.rs` line 105. The preceding assertions on exit 2 and an
open local removal passed. Both repair tests passed in this run.
The three tests together took 105.45 s. A further 16 repair cases
passed in 636.87 s. The host transport test for rejecting an
incomplete signed history also passed in 17.41 s. These results
leave the earlier purge failure in the record.

At `a4ccbbc` the test denies removal of that one file until the retry.
It requires the diagnostic to name the file, the remote list to be
empty, the local removal to remain open and the file to contain the
original marker without disclosing it in either output stream. The
retry must finish the removal and leave no file.

The exact revised test passed in 362.63 s in a focused harness using
the `92e03ee` libraries. It covered both files on both Gits. A separate
control used the earlier Cargo executable with a Git wrapper and a
temporary restriction on the fixture directory. Protecting the file
through the ledger update passed on both versions (184.95 s and
211.48 s). Without that protection both failed the file check.
Only the test changed.

To repeat the three cases from `a4ccbbc` in Cargo, run

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 \
  cargo test --offline --locked -p gitregister --test cli -- --exact \
  repair::a_file_that_is_no_object_waits_for_the_word \
  repair::a_lockless_gc_takes_only_the_duplicate \
  purge::lockless::settling::a_file_left_by_git_during_the_gc_keeps_the_removal_open
```

The combined command on `bd99338` passed all three in 226.57 s.

## Policy and forge commands

The end-to-end run at `6c7da97` used the dev executable above. Four
targets passed all 99 tests. To run just these targets after the build,
use the same pinned shell and target directory.

```sh
GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 \
  cargo test --offline --locked --no-fail-fast -p e2e \
  --test check --test forge --test forge_comment --test harness
```

| Target | Passed | What it exercised |
|---|---:|---|
| [check](../../../tests/e2e/tests/check.rs) | 8 | Policy decisions and exit codes |
| [forge](../../../tests/e2e/tests/forge.rs) | 34 | Attribution from merge and pull requests, invalid responses, and concurrent links and withdrawals |
| [forge_comment](../../../tests/e2e/tests/forge_comment.rs) | 43 | Preview, comment updates, withdrawn links and work by another clone |
| [harness](../../../tests/e2e/tests/harness.rs) | 14 | Test isolation, including the transport stand-ins |

The tests use local stand-ins for GitHub and GitLab. They do not check
the permissions of a real token, the behaviour of a hosted pipeline or
the rendering of a posted comment. The [earlier GitLab trial](../reviews/M5-9-real-gitlab-trial.md)
covered sync on an older revision.

## Queued captures and partial clones

The two failures below reproduced at `6c7da97`. They came from the
parked acceptance tests. They also appear in the [earlier sync
report](M4-2c-sync.md). Both fixes change only the tests.

* `sync --dry-run` consumed a queued event but recorded no snapshot.
  The generic import file was outside the folders a hook can read.
  `760698a` uses a synthetic Claude Code session in the agent's project
  folder. The dry run must capture it locally, publish nothing and
  predict the subsequent sync. Moving just the file outside the agent
  folder in a scratch copy reproduced the missing snapshot.
* In a partial clone Git 2.34.8 stopped with exit 2. The old test
  expected a successful send. [Architecture §7.3](../../spec/ARCHITECTURE.md)
  requires the refusal because that Git could download missing code.
  `b8fc903` requires a new remote link to arrive, the local link to stay
  here and the message to name Git 2.45. A receive hook, refs, missing
  objects and object counts check the limits. Omitting the incoming
  link made the test fail on `unchanged` instead of `merged`.

The same queued event had made the deletion check inconclusive.
The [purge case](../../../tests/e2e/tests/deletion.rs) now demonstrates
capture and publication **before** deletion. After deletion it checks
the grown native file and explicit generic imports in both clones.
The partial clone must still publish on Git 2.56.1 and the shallow
clone must publish with either Git.

All four cases passed on Git 2.56.1 and 2.34.8. The runs used separate
copies of `c1e2d16` with the respective changes above, the same dev
executable as the [demonstration](#two-clones-on-linux), and one test
thread. To repeat both selections together at `b8fc903` or later, use
the pinned shell.

```sh
export CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_TEST_OPT_LEVEL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build --offline --locked -p gitregister --bins
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 cargo test --locked --offline \
  -p e2e --no-fail-fast --test sharing --test deletion --test transport -- \
  --exact a_dry_run_takes_in_what_waits a_purged_session_cannot_come_back \
  a_partial_clone_reads_and_shares a_shallow_clone_reads_and_shares --nocapture
```

### Combined sharing, deletion and transport targets

The full selection used the corrected end-to-end tests at `080c15b`
and the [workspace executable](#workspace-build) from `6c7da97`.
The product sources and manifests did not change between them. The
executable's digest was identical before and after the run. It took
310 min 16.54 s including compilation of the test programs.

```sh
# With the debug gitregister in target/debug as above
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 \
  cargo test --locked --offline --no-fail-fast -p e2e \
    --test sharing --test deletion --test transport
```

| Target | Passed | Failed | Seconds |
|---|---:|---:|---:|
| Deletion | 24 | 0 | 6,758.89 |
| Sharing | 40 | 0 | 8,166.98 |
| Transport | 21 | 0 | 3,060.53 |

No test was ignored or filtered out. This repeat covers the two
earlier failures, the stronger purge case and the shallow-clone
control. The harness uses local repositories and transport fixtures.
The table below still counts the original eight failures.

## End-to-end suite

At `6c7da97` the complete end-to-end package ran against the
unoptimised [workspace build](#workspace-build). Of 710 integration
tests, 702 passed and eight failed. The documentation test passed.
Cargo exited 101. No test was ignored or filtered out.

```sh
# After the workspace build above, with the same target directory
GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 \
  cargo test --offline --locked --no-fail-fast -p e2e
```

| Target | What failed | Count |
|---|---|---:|
| `sharing` and `transport` | Queued capture and old-Git partial clone. See the [fixture corrections](#queued-captures-and-partial-clones). | 2 |
| `drain_ends` | Waiting for the queue to empty in the second worktree | 1 |
| `messages` | Git exceeded 120 s during `fast-import` of the very large message and the clone history. A separate case exceeded 120 s in `gitregister log`. | 3 |
| `scan` | `scan --json` on the 10 MiB transcript exceeded 120 s | 1 |
| `viewer` | The answer for one part of the large transcript did not finish within 60 s | 1 |

The Git setup timeouts occurred before any assertion about the
program's memory use. Other targets included 28 passing Git transport
experiments, 18 verification and repair cases and 25 cases of `why`.
The machine was compiling several builds throughout this run.

Three of the six timeouts passed when rerun individually with the
same test executables and the [installed release](#installed-release-binaries)
at `b26d14d`. The runner found a copy of the program beside the test
directory. Its digest matched the installed `gitregister` above.
The tests and their time limits were unchanged. Elapsed time for a
whole test includes setup and multiple commands.

| Target | Passing case | Elapsed |
|---|---|---:|
| `scan` | `a_transcript_of_ten_megabytes` | 194.57 s |
| `viewer` | `a_large_transcript_is_shown_in_parts_that_are_named` | 133.98 s |
| `drain_ends` | `a_commit_in_a_second_worktree_is_linked_and_commands_answer` | 215.68 s |

### The 712-case suite after the review fixes

At draft `45bdfe03b896a68ed3fd1aaf11ca4741175760db` the first
27 integration targets passed 472 cases and timed out on four.
A host restart interrupted the next target, `scan`. The resumed
run repeated that target from the start and passed all 236 cases
in the remaining ten targets in 9 min 44 s. The documentation
test passed separately. The 29 partial results from `scan` did
not count. Together the 37 integration targets account for 708
passes and four timeouts, with no ignored or filtered cases.

The unoptimised command had the [same digest](#repeat-on-the-corrected-draft)
before the interruption and on both sides of the repeat. The
checkout was clean. To run the complete suite in the pinned shell
at this revision, use

```sh
export GITREGISTER_REV="$(git rev-parse HEAD)"
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 GITREGISTER_TESTS=whole
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_TEST_OPT_LEVEL=0
cargo build --locked --offline -p gitregister --bins
RUST_TEST_THREADS=2 cargo test --locked --offline --no-fail-fast -p e2e
```

All four timeouts passed under the repository's standard optimisation
at the same revision. The worktree test took 13.90 s. The four
`messages` tests took 323.10 s together. All individual commands
finished within their original limits on Git 2.56.1 and 2.34.8.
The highest of 32 memory readings was 18,036 KiB against a bound
of 62,500 KiB. Two controls from the earlier run passed as well,
the 10 MiB scan in 5.36 s and the multipart viewer in 3.96 s.
The command's SHA-256 before and after these tests was
`0da1164974164af4c9da1a5f0cc421454ac0c35beb8e7529925cb1e80bfc3653`.

```sh
unset CARGO_PROFILE_DEV_OPT_LEVEL CARGO_PROFILE_TEST_OPT_LEVEL
export RUST_TEST_THREADS=1
cargo build --locked --offline -p gitregister --bins
cargo test --locked --offline --no-fail-fast -p e2e \
  --test drain_ends --test viewer --test scan -- --exact \
  a_commit_in_a_second_worktree_is_linked_and_commands_answer \
  a_transcript_of_ten_megabytes a_large_transcript_is_shown_in_parts_that_are_named
cargo test --locked --offline -p e2e --test messages -- --nocapture
```

### Uninterrupted run against the installed release

All **712 integration tests** in the 37 targets of `e2e` and the
documentation test passed in one Cargo invocation. There were no
ignored or filtered tests. This includes the second worktree, all
four large-message tests, scan and the viewer. The earlier failed
runs remain recorded above and below.

The [installed draft](#installed-draft-with-all-product-corrections)
at `1a5212010f1593dce9e7558b1bb483910f1322a3` ran on Linux x86-64.
The pinned shell supplied Git 2.56.1 and 2.34.8. Cargo compiled the
test harnesses at normal test optimisation in 3 min 03 s. The
single-threaded run took 53 min 28 s and exited zero. The executable
was byte-identical to the installed `gitregister` both before and
after the run. Its SHA-256 began `e2c1aafe`. The checkout stayed clean.

After the installation above, run these commands in the same shell.
The harness finds the command in the parent of its `deps` directory.

```sh
export CARGO_TARGET_DIR="$(mktemp -d)" CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1
export GITREGISTER_TESTS=whole RUST_TEST_THREADS=1
unset CARGO_PROFILE_TEST_OPT_LEVEL CARGO_PROFILE_DEV_OPT_LEVEL
cargo test --locked --offline -p e2e --no-run
cp "$prefix/bin/gitregister" "$CARGO_TARGET_DIR/debug/gitregister"
cmp "$prefix/bin/gitregister" "$CARGO_TARGET_DIR/debug/gitregister"
cargo test --locked --offline --no-fail-fast -p e2e
cmp "$prefix/bin/gitregister" "$CARGO_TARGET_DIR/debug/gitregister"
```

### Waiting for a worktree on the corrected draft

The rerun on [the corrected draft](#repeat-on-the-corrected-draft)
used the same unoptimised command as the demonstration. In
[`drain_ends`](../../../tests/e2e/tests/drain_ends.rs) an agent
records 34 MiB of synthetic text and makes a commit in each of two
worktrees. The test allows two minutes for each background wait.
It failed at line 120 with three events pending after the second
commit. An isolated repeat with the same command failed at line 94
with two pending after the first.

To distinguish a slow drain from an endless one, a temporary copy of
the test recorded each missed deadline and continued to observe the
same run. It retained the 50 ms polling interval and failed at the end
if any deadline was missed. The normal test and its limits are unchanged.

| Wait | At the original deadline | Elapsed until the condition held |
|---|---|---:|
| Settle after the first commit | Two events waiting | 146.362 s |
| Link the second commit | Three events waiting | 257.875 s |
| Release the lock after linking | Already finished within the limit | 0.551 s |

The store passed its integrity check after 512.411 s. The diagnostic
exited 101 because of the two late waits. The original test executable
with the earlier installed release at `b26d14d` passed in 134.49 s
overall. Substituting the [release build at `8ae5e4f`](#offline-release-build-after-the-four-corrections)
passed in 95.68 s. The test executable's SHA-256 was identical in
the three unmodified individual runs. The command in the failed run
had optimisation disabled.
[Cargo.toml](../../../Cargo.toml) specifies level one for ordinary
dev and test builds. To check those profiles together, use

```sh
cargo build --offline --locked -p gitregister --bins
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --offline --locked -p e2e --test drain_ends -- --nocapture
```

### Large messages on both Gits

The three remaining timeouts belong to the [message suite](../../../tests/e2e/tests/messages.rs).
To run it with the release profile and its original limits, use

```sh
cargo build --release --offline --locked -p gitregister --bins
GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 \
  cargo test --release --offline --locked -p e2e --test messages -- --nocapture
```

On this machine the three timed cases also exceeded a deadline when
the test executable used the installed release. To check the output
and memory separately, a diagnostic driver recreated each history
with `git fast-import --quiet --force` in a new temporary repository.
It used file transport, `git register init --no-agents` and the installed
`git-register` at `b26d14d`. It allowed 2,400 seconds per process.
That choice applies only to the diagnostic. The tests still allow
120 seconds and all three timeouts count as failures.

For each row the driver checked `log`, `show main~N..main`, `blame f`
and `blame --json f`, where N is one less than the number of commits.
It compared the subjects, the order of commits and the truncation
flags, and checked the number of lines attributed. A Git wrapper
read the parent's Linux `VmHWM` after each child Git exited. The
table gives the largest reading from the four commands, in KiB.
The test's limit is 62,500 KiB.

| History | Git 2.56.1 | Git 2.34.8 |
|---|---:|---:|
| 40 short messages | 7,260 | 6,908 |
| 40 first paragraphs of 160,000 lines | 15,300 | 15,296 |
| 40 messages with 150,000 co-author lines each | 13,516 | 13,508 |
| 120 long first paragraphs, cloned with `--no-local` | 15,988 | 15,948 |

All 32 commands passed those checks. In the clone, `show` took
402.481 and 429.569 seconds respectively.

A separate history placed a 300,000,006-byte message between two
short commits. Git alone took 241.753 and 301.688 seconds to import
it. On both Gits the middle subject was unavailable, `log` and
`show` reported incomplete information in JSON, the adjacent
messages remained readable, and `blame` returned all three lines.
There was no memory assertion for this history.

The unoptimised [corrected draft](#repeat-on-the-corrected-draft)
reached the `log` command in all three histories on Git 2.56.1.
Each invocation exceeded 120 s. In the oversized-message case it
was `log --json main~1`. The two other cases used plain `log` in
the original history and the clone respectively. The fourth test,
which checks a missing memory reading, passed. This run supplied
no memory verdict for any of the three large histories.

## Timing-sensitive tests

At `6c7da97` the unoptimised kernel run passed 85 of 86 tests. The
failure in `cost::k4_replacement_takes_one_pass_after_sorting` compares
the best of ten replacements at 1 KiB and 128 KiB. The larger case
must take less than 1,536 times as long. The default optimised test
profile also missed this bound while compilations were active.

| Profile | 1 KiB | 128 KiB | Result |
|---|---:|---:|---|
| Unoptimised | 277.366 µs | 4.664 s | Failed |
| Unoptimised, one test | 399.863 µs | 1.402 s | Failed |
| Standard test profile | 51.015 µs | 163.460 ms | Failed |
| Same test binary with five compilers paused | 54.137 µs | 73.287 ms | Passed |
| Standard profile after the host restarted | 37.787 µs | 6.150 ms | Passed |

The run with compilers paused passed all 16 tests in that target.
After restart all 86 kernel tests passed at `6c7da97` with the
standard profile. Omit `--test prop` to include every target.
The kernel, test
inputs, sample count and threshold are unchanged from the base.
Run the standard profile without competing builds.

```sh
RUST_TEST_THREADS=1 cargo test -p register-kernel --offline --locked --test prop -- --nocapture
```

The [34 MiB worktree case](../../../tests/e2e/tests/drain_ends.rs)
exceeded its two-minute wait for an empty queue on the unoptimised
build. With the same test and an optimisation-level-one CLI it passed
in 210.18 s overall. The limit applies to each wait. The latter build
overlapped edits, so that diagnostic run cannot certify a revision.

### Hook event counts under load

At `6c7da97` the 15 installation tests and the pipeline test passed.
The speed target runs ordinary functional checks too. Its installed
hook case passed. The direct hook case returned 796 events instead
of 800 for 200 calls to `post-rewrite` with 1,000 pairs per call.
A repeat of the same executable preserved all 800 but counted
199 pushes instead of 200. Both count assertions were active.
Neither run set `GITREGISTER_SPEED_STRICT`. The failures preceded
any check of the 20 ms timing bound.

```sh
export CARGO_PROFILE_TEST_OPT_LEVEL=0 CARGO_PROFILE_DEV_OPT_LEVEL=0
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1
export GITREGISTER_TESTS=whole RUST_TEST_THREADS=2
cargo test --locked --offline --no-fail-fast -p gitregister \
  --test install --test speed --test pipelines --bins
```

The repeat used Git 2.56.1. Its direct one-pair rewrite had a
95th percentile of 1,920.7 ms. With 1,000 pairs that rose to
6,222 ms. The test keeps the events by simulating a rebase.
Concurrent drains then list a growing queue. These times describe
a loaded debug build.

A diagnostic used the same command binary and synthetic input from
a seekable file. Each invocation received 82,000 bytes of pairs.
The first repository provided 84 complete observations. To limit
contention we stopped that run and collected another 116 on fresh
repositories in groups of at most eight. Of those 200 observations,
199 calls consumed every byte and wrote four files with 256, 256,
256 and 232 pairs in order. Call 187 returned success after
3,723.8 ms without consuming a byte or writing any event or log.
The one-minute load average was 142.95. No earlier events disappeared.

A controlled delay of `git rev-parse` gave the same result in
2,217 ms. The [lookup limit](M7-5d-hook-lookups.md#needs-a-decision)
allows a hook to return before it knows where the repository is.
That explains the controlled observation and is consistent with the
zero-byte call. The original two count failures did not record input
offsets, so the cause of each remains uncertain. See [recovery after
a missed hook](../../user/troubleshooting.md#the-agent-finished-but-nothing-appeared).

At `5205e35` the [assertion](../../../crates/cli/tests/speed/main.rs)
reports the maximum duration, earlier event count, group sizes and
log presence on failure. It uses filenames only, outside the timed
work. Two negative controls removed a four-event group and a single
event. Both versions of the assertion rejected 796 and 799 events
and accepted 800. The diagnostic distinguished the missing group
from a partial group of three. The discovery deadline, number of
samples, event counts and timing budgets are unchanged.

The test source at `c04eb0e` was also run against the installed
`b26d14d` release. Its two cases passed in 518.08 s. Each of the eight
direct batches made all 200 calls. This includes the 800 rewrite
events and 200 pushes that previously fell short. The installed hook
case uses its normal shorter functional sample. To repeat the run,
set `program` to the absolute path of the installed `gitregister`
and run from the checkout with the pinned tools.

```sh
(
  cd crates/cli
  trial=$(mktemp -d)
  CARGO_BIN_EXE_gitregister="$program" rustc --edition 2024 --test \
    -D warnings tests/speed/main.rs -o "$trial/speed"
  GITREGISTER_TESTS=whole RUST_TEST_THREADS=1 GIT_ALLOW_PROTOCOL=file \
    GIT_TERMINAL_PROMPT=0 "$trial/speed" --nocapture
)
```

The load average started at 11.43 and ended at 15.79. The 95th
percentiles were 1,812.4 ms for 1,000 rewrite pairs and 1,532.3 ms for
a push. All eight direct batches missed the 20 ms target. This was
a functional check on the installed binary. The strict performance
check remains open.

### Core selection on a long chain

At `c596b24` the standard test profile ran four more core targets.
All four event properties, 23 planning cases and 43 verification cases
passed. Sync passed 235 of 236 cases. Cargo exited 101.

In the [20,000-session case](../../../crates/core/tests/sync/walk.rs)
all checks of the result passed. The walk asked about a single commit,
selected 40,000 records, held 40,000 records when the root was private
and held 20,001 when the root had pending work. The final assertion at
line 376 measured 387.299 s for the selections on this loaded host.
The bound is 60 s.

After the host restarted the same test executable at `c596b24`
passed the single-case repeat. The entire test took 12.45 s
including setup. The 60 s bound was unchanged.

```sh
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 GITREGISTER_TESTS=whole RUST_TEST_THREADS=1
cargo test --locked --offline -p register-core --no-fail-fast \
  --test plan --test sync --test verify --test event_properties
cargo test --locked --offline -p register-core --test sync -- \
  --exact walk::a_chain_of_twenty_thousand_sessions_is_selected_in_one_pass --nocapture
```

## Performance fixture on Linux

The first offline release install was from `2d1ddc2`, before the review
fixes. Both Git versions passed `scripts/qa/check-install.sh` with the
two installed commands and 36 generated pages. The [manual trial](M7-2-man-pages.md)
explains the index notice. The offline demo also passed on Git 2.56.1.
The tested `gitregister` had SHA-256
`096eefde9ab2cef8c289584ea6f09c7b8677d5debe64619827fb885f32f476e3`.

The expanded [performance program](../../../tests/perf/) built three
small fixtures with that executable and Git 2.56.1. The SHA-1 and
SHA-256 repositories each had 100 commits, 1,000 links, 200 sessions,
two transcripts and 11 ledger commits including two merges. The third
fixture had the links but none of the linked commits. Reproduce with a
fresh directory and the release build in the pinned shell.

```sh
cargo build --locked --offline --release -p perf -p gitregister
trial=$(mktemp -d)
target/release/perf fixture "$trial" --part 100
for op in hooks ledger drain
do
  target/release/perf "$op" "$trial" --runs 1 --warm-ups 1 --seconds 1
done
```

The hook and ledger exercises completed. The load average ranged
from 14.51 to 20.50 at their start and end. These are individual
observations on the small SHA-1 fixture. The count of Git processes
comes from a separate invocation.

| Command | Elapsed | Git processes |
|---|---:|---:|
| `stats` | 2,395 ms | 12 |
| Export ten commits as Agent Trace | 3,012 ms | 15 |
| Check links on ten commits | 1,393 ms | 11 |
| Preview a scan of one 1 MiB session | 1,463 ms | 13 |
| Purge one local session with a remote on disk | 5,174 ms | 22 |
| `why` with a linked parent and 99 children | 20,328 ms | 215 |
| Sync one new link | 5,652 ms | 40 |

For [item 93](M7-5-history.md), 105 of the calls in `why` were
`for-each-ref` and 103 were `ls-tree`. The fixture checks that the
parent has all 99 children before timing the lookup. It has no
matching edit. The measurement says nothing about which call wins
when several transcripts have matching edits.

The drain exercise timed out waiting for a process to exit after
the unchanged 30 MiB case. The capture of a new answer in a 30 MiB
session took 68,682 ms and the import took 51,326 ms. Both missed
the two-second target. A separate diagnostic invoked just the last
two benchmark cases on a fresh copy. The marked 4 KiB commit
(`learn_all`) took 5,153 ms with 25 Git processes. The rebase of
100 commits took 5,822 ms with 14. This isolates those cases from
the earlier large sessions. The full sequence remains unverified.

The repeat used an isolated copy of the [installed release](#installed-release-binaries)
from `b26d14d` with the same digest. The benchmark finds running
drains by the executable path. This copy let it distinguish its own
drains from those in the parallel [packing trial](M3-23-packing.md).
With the same small fixture and Git 2.56.1, the 30 MiB capture
took 97,013 ms and the import took 95,083 ms. After the unchanged
session, the wait for the next drain again exceeded 120 seconds.
At more than six minutes the detached process was waiting for
`git gc`, with `repack` and `pack-objects` still running. All those
processes subsequently exited. No duration or limit was changed.

The [earlier report](../../perf/REPORT.md) uses the reference size.
REQ-NFR-004 and REQ-NFR-005 still need the complete workload and
repeated measurements on an idle machine.

### Full-size hook and ledger trials

On 30 December, `perf hooks` and `perf ledger` ran on copies of
the [100,000-link SHA-1 fixture](M7-8-sync-ledger.md#completed-sha-1-fixture).
The measured program was the [installed release](#installed-release-binaries)
at `b26d14d` on Linux x86-64 with Git 2.56.1. The `perf` executable
had SHA-256 `99551ce373f64124c5f732b822531479fc56905e0e1c30cb6a632b00b071bf00`.
These runs used the short options below. Both reports said
**quiet: no**. A quiet machine would have load at most two.

```sh
# Set fixture to the parent of the completed sha1 directory.
# Set program to the path of the installed gitregister executable.
target/release/perf hooks "$fixture" --format sha1 --program "$program" \
  --runs 3 --warm-ups 1 --seconds 1
target/release/perf ledger "$fixture" --format sha1 --program "$program" \
  --runs 1 --warm-ups 1 --seconds 1
target/release/perf report "$fixture"
```

The hooks run began at load 12.85 and ended at 17.12. With three
timed samples per row the 95th percentile is the maximum. Each of
the nine hook measurements missed the 20 ms bound. For comparison,
plain `git rev-parse HEAD` had a median of 68.6 ms and a maximum of
172 ms. Startup alone matters under this load.

| Hook and input | Median (ms) | Maximum (ms) | Git processes |
|---|---:|---:|---:|
| Post-commit, person | 126 | 177 | 1 |
| Post-commit, agent | 271 | 280 | 1 |
| Post-rewrite, one pair | 566 | 638 | 1 |
| Post-rewrite, one pair with an agent | 345 | 428 | 1 |
| Post-rewrite, 1,000 pairs | 233 | 567 | 1 |
| Pre-push | 212 | 231 | 2 |
| Pre-push with an agent | 145 | 203 | 2 |
| Prepare-commit-msg, person | 97.8 | 97.9 | 0 |
| Prepare-commit-msg, agent with trailer | 196 | 317 | 2 |

The ledger run began at load 21.79 and ended at 13.10. It took
91 min 30.67 s. Each time below is one sample. The Git process
counts come from separate invocations. All five measurements with
bounds missed them. These results cannot establish idle performance.

| Operation | Elapsed (ms) | Bound (ms) | Git processes |
|---|---:|---:|---:|
| Show one commit | 1,214 | 100 | 8 |
| Show one commit with a local transcript | 1,589 | 100 | 8 |
| Record one link | 1,620 | 100 | 10 |
| Verify 100 new ledger commits | 2,485 | 1,000 | 10 |
| Verify the entire ledger | 197,186 | 60,000 | 9 |
| Sync one new link to disk | 288,671 | — | 40 |
| Stats | 171,768 | — | 60 |
| Export ten commits as Agent Trace | 36,627 | — | 15 |
| Check ten linked commits | 837 | — | 11 |
| Preview scanning one 1 MiB session | 58,786 | — | 13 |
| Purge one local session with a remote | 136,381 | — | 22 |
| Explain a line with a linked parent and 99 children | 85,816 | — | 215 |

### How the report describes a short run

The old explanation promised at least three samples even for
`--runs 1`. It also called the checkout of the performance program
“source”. That checkout was at `42ed008` during the ledger run and
`bab3bd2` during the hooks run. Both measured the same release binary.

At `da16a5f` the [renderer](../../../tests/perf/src/report.rs)
explains that the three-run minimum governs the time limit, while
the explicit count can stop sampling earlier. The machine table
distinguishes the measured program's version from the checkout
at measurement time. The saved input format is unchanged.

The old renderer reproduced the two original reports byte for byte.
After the change, comparing both reports without the explanation and
with the two labels normalised gave identical results, including all
21 ledger rows and 16 hook rows. Controls caught the incorrect
sampling floor and the ambiguous label. No timing or threshold changed.

### Quiet hook and ledger trials

On 31 December the same full-size SHA-1 fixture ran on the restarted
Linux host. The [installed program](#uninterrupted-run-against-the-installed-release)
and the performance driver were both built from the draft at
`1a5212010f1593dce9e7558b1bb483910f1322a3`. The driver's SHA-256 was
`58956596f8a691aa2d510ff6e11339d0fea298fcc5eac5f35b7f60f2e93663fb`.
The host had four CPU equivalents on AMD EPYC 9V74, Linux 6.18.64,
overlayfs and Git 2.56.1. The sample limits were the defaults.
Load went from 1.38 to 1.59 for hooks and 0.12 to 1.49 for the ledger.
The report classified both runs as quiet.

```sh
cargo build --locked --offline --release -p perf
bench=target/release/perf
# Use a disposable fixture directory and the installed gitregister path.
"$bench" fixture "$fixture" --format sha1 --program "$program"
"$bench" hooks "$fixture" --format sha1 --program "$program"
"$bench" ledger "$fixture" --format sha1 --program "$program"
"$bench" report "$fixture"
```

The 16 hook and 21 ledger measurements finished. Each of the nine
Git hook cases used 200 samples. All nine met the 20 ms bound at
p95, from 4.9 ms for the manual message hook to 19.4 ms for an
agent's one-pair rewrite. All five REQ-NFR-005 measurements passed.

| Operation | Median (ms) | p95 (ms) | Bound (ms) | Samples |
|---|---:|---:|---:|---:|
| Show one commit | 30.2 | 48.8 | 100 | 200 |
| Show with a local transcript | 27.6 | 47.8 | 100 | 200 |
| Record one link | 54.3 | 94.1 | 100 | 200 |
| Verify 100 new ledger commits | 90.9 | 192 | 1,000 | 192 |
| Verify the entire ledger | 4,970 | 5,975 | 60,000 | 5 |

For the one-link sync to a local bare remote the median was 6,496 ms
and the p95 was 7,306 ms over three runs. The instrumented run used 40
Git calls and 767 MiB excluding Git. The absent-commit fixture and
SHA-256 object format were outside this run.

### An open session in the drain fixture

The first full-size `perf drain` attempt on that host stopped after
nine rows. It timed out on the 4 KiB marked commit. Status showed
one commit waiting for a transcript, zero failed events and 207
sessions. The benchmark had sent `Stop` for sessions 21, 22 and 23
and left them open while session 24 committed in the same worktree.
Under [the drain rules](../../spec/ARCHITECTURE.md) a stop ends a
turn. Until the agent ends its session, a later turn can supply new
evidence for that commit.

These timings had already been printed when the run ended. There was
no completed drain report. All three 30 MiB cases missed their limits.

| Operation | Median (ms) | p95 (ms) | Bound (ms) | Samples | Peak MiB excluding Git |
|---|---:|---:|---:|---:|---:|
| Agent commit with 1 MiB | 304 | 523 | 1,000 | 37 | 14 |
| Agent commit with 30 MiB | 2,376 | 2,521 | 1,000 | 5 | 100 |
| Manual commit | 66.6 | 131 | 1,000 | 177 | 10 |
| Stop with 30 MiB | 2,138 | 2,731 | 2,000 | 6 | 99 |
| Import a growing 30 MiB transcript | 2,074 | 2,455 | 2,000 | 10 | 98 |

### Closing a synthetic session between measurements

The [fixture](../../../tests/perf/src/drain.rs) now sends `SessionEnd`
outside the timed section after each of sessions 21 to 23. The same
helper already closed the earlier commit sessions. The benchmark
still requires an empty queue and checks the final link for each
series of commits and the 100-commit rebase. No time limit changed.

With the same installed binary as above, the corrected driver
completed all 11 rows on a smaller SHA-1 fixture with 100 commits,
1,000 links, 200 sessions and two transcripts. The earlier sessions
all had phase `end` before the marked session stopped. The 4 KiB
marked commit read the session heads and the final rebase had ten
links per commit. The sample limits and the load of 4.24 to 5.20
make this a check of the workload only. The three 30 MiB cases
still missed their bounds in that run.

```sh
cargo fmt -p perf -- --check
cargo clippy -p perf --all-targets -- -D warnings
cargo test -p perf
cargo build --release -p perf
target/release/perf fixture "$small" --format sha1 --part 100 --program "$program"
target/release/perf drain "$small" --format sha1 --program "$program" \
  --runs 1 --warm-ups 1 --seconds 1
```

Formatting, Clippy and all 12 performance driver tests passed.

## Kernel proofs (REQ-VER-003)

The full `scripts/qa/kani.sh` run exited 1. Kani 0.69.0 and CBMC
6.11.0 verified 10 of the 82 [listed harnesses](../../../verification/harnesses.txt).
There was no unlisted harness. The kernel source, proofs, harness
list and runner are unchanged from `c90b674`. The integration
checkout changed during this run.

| Property | Verified | Required |
|---|---:|---:|
| K1 | 2 | 7 |
| K2 | 3 | 25 |
| K3 | 0 | 4 |
| K4 | 0 | 7 |
| K5 | 1 | 5 |
| K6 | 3 | 33 |
| K7 | 1 | 1 |

The runner lists every unverified harness but keeps only the last
40 diagnostic lines. That tail consisted of the final failure list
and total. It cannot establish the cause of all 72 failures.

Two individual repeats at `8258a46` reported `CBMC timed out`. The
default ten-minute limit on each harness was unchanged. Including
preparation, the two commands took 13 min 16 s and 13 min 58 s. Neither
run produced a counterexample or a proof. Both passed after the
host restarted. At `a176744` the individual commands below took
109.08 s and 82.29 s respectively, including preparation, under
the original ten-minute limit. A complete green run is still due.

```sh
scripts/qa/kani.sh
scripts/qa/kani.sh --harness k1_hex::decode_gives_back_what_encode_wrote
scripts/qa/kani.sh --harness k4_replace::without_spans_the_text_stays
```

## Mutation results (REQ-VER-004)

Before `6c7da97`, the wrapper could succeed when the runner timed out
with an empty list of survivors. It also compared exceptions by
substring. An exception for a mutation in `step` would excuse a
different mutation in `step_elsewhere`. Both cases returned success
in controlled trials. A runner reporting survivors with an empty list
also returned success.

The wrapper now requires the pinned runner's completed report. The
exit status, list of survivors and counts must agree. It rejects an
empty run, any timeout and every survivor lacking an exact entry with
a reason. The seven [documented exceptions](../../../verification/mutants-accepted.txt)
at that revision were unchanged.

The [control script](../../../scripts/qa/mutation-results.sh) exercised
twelve synthetic reports. All twelve gave the expected verdict at
`6c7da97`. With the previous wrapper the first mismatch was the similar
name. The controls are also a step in the fast and full gates.

The following commands run in the pinned shell. Run the last one in a
clean, disposable checkout because `--in-place` temporarily changes
the file under test.

```sh
scripts/qa/mutation-results.sh
cargo mutants --package register-kernel --package register-core \
  --package register-adapters --package register-render --no-shuffle --list
CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0 \
  scripts/qa/mutants.sh --in-place --file crates/kernel/src/hex.rs \
  --re 'hex.rs:23:40:' --cargo-arg=--test=hex
```

The last command tested two real mutations with cargo-mutants 27.1.0.
The tests caught the replacement with `&`. The replacement with `^`
survived and matched the existing entry for non-overlapping nibbles.
The wrapper passed and Git showed a clean tree afterwards.

The inventory at `d060bfb` contained 7,219 mutations across the four
crates. All seven exceptions matched. Listing them does not establish
which tests catch them. In the [D109 trial](M3-25-real-source.md#d109-mutation-replay),
eight mutations were caught, four survived and one could not compile.
Two new tests caught all four survivors on replay.

The same listing command with cargo-mutants 27.1.0 on the
[corrected draft](#repeat-on-the-corrected-draft) found 7,326 mutations.
Of those, 361 were in kernel, 5,632 in core, 834 in adapters and 499
in render. The seven unchanged exceptions still matched exactly.
The [D110 trial](M4-5c-push-outcome.md#checking-the-whole-advertisement)
caught 12 of 14 changes to `advertises_update` before the new test
and all 14 at `f54a4b2`. A complete run over all four crates is still due.

### Mutations of the new readers

The listing on draft `3ca8ec0` found 7,339 mutations. Of these, 361
were in the kernel, 5,642 in core, 837 in adapters and 499 in render.
All nine exception names matched. The four crates and exception list
were unchanged from `a4c53bf`, where the two selections below ran with
cargo-mutants 27.1.0. Use a separate disposable checkout for each
invocation. Both worktrees were clean after the runs.

```sh
export CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1
export CARGO_PROFILE_TEST_OPT_LEVEL=0 RUST_TEST_THREADS=1 GITREGISTER_TESTS=whole
scripts/qa/mutants.sh --in-place \
  --file crates/core/src/json/mod.rs --file crates/core/src/json/parse.rs \
  --re 'mod.rs:(19|23|34|39):|parse.rs:187:' --cargo-arg=--test=json
scripts/qa/mutants.sh --in-place \
  --file crates/adapters/src/format.rs --file crates/adapters/src/claude/mod.rs \
  --re 'format.rs:167:|mod.rs:299:' --cargo-arg=--test=claude
```

| Selection | Tested | Caught | Could not compile | Survived | Timed out | Elapsed |
|---|---:|---:|---:|---:|---:|---:|
| JSON and lines | 18 | 13 | 3 | 2 | 0 | 4 min 51 s |
| Claude session key | 5 | 3 | 2 | 0 | 0 | 3 min 27 s |

The three line iterator replacements returned mutable references
where shared slices are required. The two other replacements
required `Default` for types without it. The two survivors were
exactly the [disjoint byte predicates](M7-7-capture-speed.md#finding-line-ends-and-json-string-boundaries).
Changing the block aggregation in the same way was caught. Both
selections passed the result checker. These runs cover 23 of the
7,339 entries.

## Protocol checks (REQ-VER-007)

Before the [additional push model](#the-additional-push-model), the
[catalogue](../../../verification/models.txt) contained 48 fast and
33 additional full configurations across 19 models. A consistency
check accounted for every configuration, found each named property
in the configuration and found no disabled deadlock check. The
minimum distinct-state counts sum to 6,707,972 and 74,350,300
respectively. These thresholds are inputs to TLC.

The first full gate started before the last small configuration
landed. Eleven of its 47 small configurations passed. The other 36
ran out of time at 180 seconds. A timeout provides no verdict about
the properties. The [D109 model runs](MODEL-real-source.md) include
the later configuration and negative controls. They cover only
those models.

The checkout changed during that run. Once it was 56 commits ahead
of the starting point and short on disk, the lead stopped the failed
gate at Clippy and its competing `cargo test --no-run` build. The
separate checks in this report use fixed revisions.

The model step of `nix flake check --no-update-lock-file --keep-going
--cores 2 --max-jobs 2 -L` at `a3f2700` included all 48 small
configurations. Fifteen passed and 33 exceeded 180 seconds. The
passing runs reported 117,937 distinct states in total, counting
each configuration separately. They included both purge loss cases,
`RealSource`, `SourceBatches`, `SessionEvidence`, `Watching`,
`Workspaces` and `AutoSyncMarkers`. These results leave the gate
red. See [Linux validation](M7-4-linux.md) for the sandbox limitation.

The package branch of that Nix run compiled the release binaries in
513 min 4 s. The lead interrupted the check during `cargoCheckHook`.
Twelve test files had changed, including two known failures in the
earlier snapshot. The package install and install check have no
result from that run.

An earlier diagnostic run used `TLA_WORKERS=1 TLA_FAST_TIMEOUT=1200
scripts/qa/tla.sh fast`. Eleven of the 37 configurations in that list
completed (634,189 distinct states in total). Twenty-six timed out.
The run took 615 minutes and 56 seconds. Both the list and some models
changed during the run, so these passes cannot be added to the 15 above.

At `6c7da97` five configurations that timed out in the Nix gate were
run separately with `scripts/qa/tla.sh one`, two workers and its default
1,800-second limit. The three drain counts below are the last progress
reports before the timeouts. They are lower bounds on the work already
done and give no verdict about the properties.

| Configuration | Distinct states | Outcome |
|---|---:|---|
| `OnDemand.readers.unlocked.cfg` | 33,711 | Passed at depth 28 in 2 min 30 s |
| `Scan.cfg` | 268,287 | Passed at depth 34 in 23 min 25 s |
| `Drain.news.cfg` | 36,134 | Timed out |
| `Drain.cfg` | 57,753 | Timed out |
| `Drain.files.cfg` | 55,474 | Timed out |

A separate diagnostic at `6c7da97` used `TLA_TIMEOUT=9000` for
`scripts/qa/tla.sh one`, with two workers, a 1,536 MiB Java heap
limit and `nice -n 7`. It left the gate settings, model and property
lists unchanged. All three commands exited 124.

| Configuration | Last reported distinct states | Queue | Stage at timeout |
|---|---:|---:|---|
| `Drain.news.cfg` | 44,282 | 1,790 | Generating states |
| `Drain.cfg` | 78,591 | 0 | Checking three branches of temporal properties |
| `Drain.files.cfg` | 77,757 | 4,932 | Generating states |

An empty queue alone gives no verdict on the temporal properties.

### Drain runs with a longer diagnostic limit

At the same revision, a diagnostic at normal scheduling priority used
two workers and a four-hour limit per configuration. The model files,
configured properties, state thresholds and gate runner were unchanged.
For example, to repeat the first run, use

```sh
TLA_WORKERS=2 _JAVA_OPTIONS=-Xmx1536m TLA_TIMEOUT=14400 \
  scripts/qa/tla.sh one verification/models/drain/Drain.tla Drain.news.cfg
```

`Drain.news.cfg` finished in 1 h 10 min. TLC generated 142,575 states
and found 61,819 distinct states at depth 94, exceeding the 43,000
minimum. The queue was empty. All three branches of the temporal
properties completed in 39 min 5 s. TLC reported no error. This run
exceeded the small gate's 180-second limit.

`Drain.cfg` finished in 1 h 3 min with 193,750 states generated,
78,591 distinct states, depth 66 and no states left on the queue.
The minimum is 78,000. The three branches of temporal properties
completed in 17 min 1 s and TLC reported no error. The earlier
9,000-second run had reached the same distinct count but timed out
before completing that last step.

`Drain.files.cfg` finished in 1 h 7 min with 211,819 states generated,
121,480 distinct states, depth 100 and none left on the queue. The
minimum is 121,000. All three branches of the temporal properties
finished in 11 min 18 s, and TLC reported no error.

### Other configurations of the changed models

Through `6ee3c98` the integration changed twelve TLA+ modules relative to `c90b674`.
The catalogue has 22 fast configurations for those modules, of which
16 are new or changed. The other six exercise an updated model using
the existing settings. The Nix check at `a3f2700` passed 13 of the 22
(103,974 distinct states, summed across configurations). The model
sources, configurations, catalogue and TLC runner were unchanged from
that revision through `6ee3c98`.

In addition to the individual runs above, two unchanged configurations
of the purge model and two configurations of the on-demand model
ran at `6c7da97` with the same four-hour diagnostic limit. All four
reported no error.

| Configuration | Distinct states | Minimum | Depth | Time |
|---|---:|---:|---:|---:|
| `Purge.pair.cfg` | 88,167 | 88,100 | 46 | 4 min 14 s |
| `Purge.cfg` | 240,787 | 240,000 | 57 | 10 min 5 s |
| `OnDemand.ends.cfg` | 291,522 | 290,000 | 72 | 26 min 49 s |
| `OnDemand.cfg` | 1,270,505 | 1,200,000 | 27 | 43 min 1 s |

```sh
export TLA_WORKERS=2 _JAVA_OPTIONS=-Xmx1536m TLA_TIMEOUT=14400
scripts/qa/tla.sh one verification/models/purge/Purge.tla Purge.pair.cfg
scripts/qa/tla.sh one verification/models/purge/Purge.tla Purge.cfg
scripts/qa/tla.sh one verification/models/sharing/OnDemand.tla OnDemand.ends.cfg
scripts/qa/tla.sh one verification/models/sharing/OnDemand.tla OnDemand.cfg
```

The 13 Nix results and nine separate diagnostics cover all 22 fast
configurations of the changed modules, including all 16 new or
changed configurations. TLC found 2,558,843 distinct states summed
across those runs. Each configuration contributes its own count.
This does not establish the time limit for the fast gate or a result
for any of the full configurations.

### The additional push model

At `40c3487` the [push model](MODEL-push-witness.md) added a
thirteenth module with one fast configuration. The prior twelve
modules, their configurations and the TLC runner are unchanged.
The new run found 7,134 distinct states and caught nine deliberate
faults in separate copies. Counting each configuration separately,
the 23 fast results cover 2,565,977 states, including all 17 new or
edited configurations of the changed modules. Nine runs used longer
diagnostic limits. The gate with its original limits remains open.

The current catalogue has 20 models, 49 fast configurations and 33
additional full configurations. The two sets require at least 6,715,072
and 74,350,300 distinct states respectively.

### Repeat with all 49 fast configurations

At `873a09b` the small-model step of `scripts/gate fast` failed.
It reported 19 successful configurations and 30 timeouts at the
original 180-second limit. Six results came from the runner's cache
(97,440 states). The 13 fresh successes accounted for 127,937 distinct
states. These included `PushWitness.cfg` with 7,134 states in 44 s.
There was no counterexample in the step's report. A timeout gives
no result for that configuration.

```sh
unset TLA_FAST_TIMEOUT TLA_TIMEOUT GATE_ALLOW_SKIP GITREGISTER_TESTS
GATE_TAIL=150 RUST_TEST_THREADS=1 CARGO_BUILD_JOBS=1 \
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
  _JAVA_OPTIONS=-Xmx1280m scripts/gate fast
```

### All 49 fast configurations at the original limit

On 31 December, at `67bdfbe`, the standalone model step passed in
20 min 10.754 s on the restarted Linux host. The model sources, catalogue
and runner were unchanged. The runner matched all 49 configurations
to their required properties and state minima.

```sh
unset TLA_FAST_TIMEOUT TLA_TIMEOUT TLA_NO_CACHE GATE_ALLOW_SKIP
TLA_WORKERS=2 _JAVA_OPTIONS=-Xmx2048m scripts/qa/tla.sh fast
```

Thirty fresh runs checked 6,619,374 distinct states across their separate
searches. The slowest, `Drain.news.cfg`, took 112 s of the 180 s allowed.
The other 19 results came from the runner's cache and accounted for
225,377 states. Full mode checks every configuration afresh.

### Changed full configurations

The eight full configurations changed since `c90b674` ran one at a
time on `6c7da97`. Each used two TLC workers, a 1,536 MiB heap limit
and the full gate's one-hour timeout. Other tests and builds shared
the host. The eight files, their models and the runner were unchanged
on the corrected draft. Each configuration named all its required
properties and left deadlock checking enabled.

| Configuration | Minimum | Distinct states | Result |
|---|---:|---:|---|
| `OnDemand.unlocked.cfg` | 1,120,000 | 1,120,302 | Passed in 19 min 01 s, depth 29 |
| `OnDemand.unlocked.ends.cfg` | 200,000 | 203,713 | Passed in 14 min 04 s, depth 52 |
| `Scan.ends.cfg` | 268,000 | 234,969 | Timed out |
| `Scan.full.cfg` | 931,000 | 837,353 | Timed out |
| `Scan.anew.cfg` | 1,420,000 | 1,184,114 | Timed out |
| `Drain.ends.cfg` | 236,000 | 198,693 | Timed out |
| `Drain.full.cfg` | 4,718,000 | 519,134 | Timed out |
| `Drain.files.full.cfg` | 8,717,000 | 1,569,721 | Timed out |

The two completed runs emptied the queue and reported no error.
For exit 124 the count is the last progress message. All six of
those searches were incomplete. The following commands repeat the
selection. Check the final counts against [the catalogue](../../../verification/models.txt)
because the runner's `one` mode prints TLC output without checking
the minimum.

```sh
export TLA_TIMEOUT=3600 TLA_WORKERS=2 _JAVA_OPTIONS=-Xmx1536m
for cfg in OnDemand.unlocked.cfg OnDemand.unlocked.ends.cfg
do
  scripts/qa/tla.sh one verification/models/sharing/OnDemand.tla "$cfg"
done
for cfg in Scan.ends.cfg Scan.full.cfg Scan.anew.cfg \
           Drain.ends.cfg Drain.full.cfg Drain.files.full.cfg
do
  scripts/qa/tla.sh one "verification/models/drain/${cfg%%.*}.tla" "$cfg"
done
```

### Repeating full checks with three workers

The repeats below used the same checkout with
`TLA_WORKERS=3`, `_JAVA_OPTIONS=-Xmx2048m` and the same
`TLA_TIMEOUT=3600`. The following runs reported no error and zero
states left in the queue. The table uses TLC's elapsed time.

| Configuration | Distinct states | Depth | Time |
|---|---:|---:|---:|
| `Scan.full.cfg` | 931,237 | 48 | 21 min 47 s |
| `Scan.anew.cfg` | 1,420,829 | 37 | 25 min 28 s |
| `Scan.ends.cfg` | 268,287 | 34 | 14 min 24 s |

### Repeating the full drain configurations

The host restarted during a repeat of `Drain.ends.cfg`. That attempt
has no result. The next three runs used the same `6c7da97` checkout,
`TLA_WORKERS=2`, `_JAVA_OPTIONS=-Xmx2048m` and `TLA_TIMEOUT=3600`.
TLC reported no errors and no states left to explore.

| Configuration | Distinct states | Depth | Time |
|---|---:|---:|---:|
| `Drain.ends.cfg` | 236,888 | 65 | 11 min 41 s |
| `Drain.full.cfg` | 4,718,899 | 86 | 15 min 47 s |
| `Drain.files.full.cfg` | 8,717,909 | 166 | 14 min 38 s |

Each of the eight changed full configurations now has a completed
run under the one-hour limit. Their counts sum to 17,618,064 across
the eight separate state spaces. Each met the minimum for its line
in the current catalogue. The model inputs, configuration files,
listed properties and runner for those eight are unchanged at
`67bdfbe`. The full catalogue also includes 25 other configurations,
seven of them for `Purge` and `OnDemand` with unchanged configuration
files and changed models.
