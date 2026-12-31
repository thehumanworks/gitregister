PACKET: M4-5c-push-outcome
STATUS: partial
REQS: REQ-SYNC-008, REQ-SYNC-002, REQ-SYNC-004, REQ-INST-001, REQ-INST-004, REQ-CAPTURE-008, REQ-PRIV-001

## What changed

[Review two](../reviews/integration-2026-12-30.md#a-push-with-an-older-record-waiting)
found that the worker took the end of a process as permission to
publish older records. [D110](../../spec/DECISIONS.md#d110-an-automatic-sync-needs-evidence-of-a-code-update-2026-12-30)
requires a proposed update to appear at the code remote first.

- `e8d6275` adds the [local event](../../spec/FORMATS.md). A version 1
  marker still counts in status. It cannot establish an update.
- `8ab2b8d` lets Git supply its proposals to the hook. Rerun
  `git register init` to update an earlier hook. A chained file hook
  still gets its input and its exit status decides the push. Its shell
  wrapper replays the whole input, as for post-rewrite. The Rust hook
  keeps at most 65,537 bytes, including one byte to detect overflow.
- `5169c25` compares the code remote, its endpoint, the full destination
  ref and its new object ID. A peeled tag cannot prove that the tag
  object moved. Only digests are saved in the marker and passed to the
  worker. No network round trip runs in the hook.
- `d155b30` checks evidence before automatic recovery, signing or
  publication. The first round uses its own proposals. A further
  round uses only new markers since a complete look. Repair combines
  reminders without copying evidence. A manual sync needs no witness.
- `cfd2aaf` checks the code remote again at publication and under the
  signing lock. A settings change cannot switch a witnessed push to
  a different code remote.

## Evidence

[PushWitness](MODEL-push-witness.md) found 7,134 distinct states.
Nine controlled faults all failed. The [model index](../../../verification/models/README.md)
maps the properties to executable tests. All seven transport cases
passed in an isolated Rust harness. Substituting an unrelated endpoint
in a scratch copy failed two cases, including the admission property.

Under Cargo, the four core targets below passed at `8ab2b8d`.
There were 16 event tests, four event properties, four vector tests
and 45 installation tests. At `873a09b` the seven transport listing
tests passed, including the bounded proposal set and the requirement
for a witness. These runs used the unoptimised test profile.

At `949a734`, on both Gits a bare remote refused the second code
push exactly once. The push exited 1 and the earlier commit stayed
on `main`, yet a ledger and a session appeared. The
[reach tests](../../../tests/e2e/tests/reach.rs) added at `2031b92`
also reproduced the dry-run failure. The [worker tests](../../../crates/cli/tests/cli/sync/auto.rs)
at `8ae5e4f` cover old reminders, a read failure, blind waiting,
a second round and [signing races](../../../crates/cli/tests/cli/sync/auto/races.rs).

The direct rejection replay used a bare local remote and the same
test executable before and after the change. An older linked commit
was already on the branch. There was no intervening dry run.
The receiver got one attempt, rejected it and left the code branch
unchanged. The table counts ledger and session refs together.

| Executable | Git | Before push | After rejection | After acceptance |
|---|---|---:|---:|---:|
| `949a734` | 2.34.8 and 2.56.1 | 0 | 2 | 2 |
| `cfd2aaf` | 2.34.8 and 2.56.1 | 0 | 0 | 2 |

Six local upgrade trials used the executable from `6c7da97`, then
the one from `cfd2aaf`. Both Git versions used file hooks with
SHA-1 and SHA-256 repositories. Git 2.56.1 also used configured
hooks in both formats. Each started with a user hook, a dry run
and a version 1 reminder. Running `gitregister init` twice upgraded
the hook. The user hook still received the proposal unchanged and
could veto a push. The accepted update gave the expected digest.
No event contained the endpoint, full ref name or object ID in
clear text. For file hooks the user hook also received an input
larger than 65,536 bytes unchanged and its exit status 31 survived.
The oversized input produced only a reminder.

The offline workspace build at `cfd2aaf` took 109 min 19 s.
The three push-outcome tests in `reach` then passed in 164.70 s
under Cargo. Each used Git 2.34.8 and 2.56.1. They included the
older linked commit, an unchanged branch, a proposed copy of a
branch, a different push endpoint, a server rejection and an
accepted annotated tag. A setting without consent sent nothing.
The 30 hook tests passed in 754.50 s. The other 21 reachability
tests passed in 2,641.34 s. Together these runs covered all 54
tests in both targets, including signature and refusal handling.

With D110 in place at `cfd2aaf`, the entire host transport target
passed all 109 cases under Cargo in 3,025.19 s. The unoptimised test
build used Git 2.56.1 and 2.34.8 with one test thread. It included
the [earlier history and signing regressions](M7-5-history.md#complete-transport-rerun).
All 50 core transport cases passed in 29.16 s with the same settings.

At `bd99338` the new [configuration upgrade](../../../crates/cli/tests/cli/install/sections.rs)
test first ran directly while Cargo was still linking the commands.
The installer copies the program at `CARGO_BIN_EXE_gitregister`.
That path still held the `d7aa756` binary, digest beginning `d46ec714`.
As expected of that version, its pre-push command discarded standard
input. The test failed because the newly installed command was
identical to the simulated earlier one. The other 19 selected cases
passed.

After linking, Cargo ran all eight `install::sections` and all 14
`hook::inside` cases. All 22 passed in 133.95 s. The test executable
was unchanged (`6614750f`). The command digest began `5ae0a474`.
The digests of both commands and the test executable matched before
and after the second run. There was no change to the test.

At the same revision all 25 `sync::auto` tests passed. The
[two clock checks](verification-integration.md#a-pending-push-and-its-clock)
took 17.59 s and the other 23 took 774.28 s. The latter included
combining pending pushes, keeping a reminder when the worker could
not confirm a push, manual sync, a second push while a signing key
was busy and a change in consent.

Run in the pinned shell with both Git versions. Build into the same
target directory that the end-to-end tests use.

```sh
export GITREGISTER_TESTS=whole RUST_TEST_THREADS=1
cargo build --locked --offline --workspace
cargo test --locked --offline -p register-core --test event --test event_properties --test event_vectors --test install
cargo test --locked --offline -p register-core --test sync -- transport::
cargo test --locked --offline -p register-host --test transport
cargo test --locked --offline -p gitregister --test cli -- install::sections:: hook::inside::
cargo test --locked --offline -p gitregister --test cli -- sync::auto::
cargo test --locked --offline -p e2e --test reach --test hooks
```

### Checking the whole advertisement

At `cfd2aaf` all seven listing tests passed before mutation.
cargo-mutants 27.1.0 changed `advertises_update` in 14 ways.
The tests caught 12 changes. Replacing `||` with `&&` at 251:13 or
252:13 in [listing.rs](../../../crates/core/src/sync/transport/listing.rs)
survived. Both changes could let a malformed line pass alongside
a valid witness. No mutation timed out or failed to compile.

At `f54a4b2` the new [regression](../../../crates/core/tests/sync/transport/listing.rs)
supplies a matching ref with an invalid companion before and after
it. The companion has a different object ID width, a non-hex digit,
an invalid ref name or a duplicate name. A valid pair is the positive
control. The new case caught both changes in a focused harness.
The unchanged implementation passed all eight listing tests and
all 51 core transport cases under Cargo. The transport run took 21.47 s.

The replay at `f54a4b2` passed in 28 min 58 s. Both runs listed the
same 14 mutations. The eight listing tests caught all 14, including
the two replacements at 251:13 and 252:13. None timed out or failed
to compile. The working tree was clean after the run.

Use a clean, disposable checkout for the following command.
`--in-place` temporarily edits the file under test.

```sh
export CARGO_INCREMENTAL=1 CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0
export GITREGISTER_TESTS=whole RUST_TEST_THREADS=1
scripts/qa/mutants.sh --in-place \
  --file crates/core/src/sync/transport/listing.rs \
  --re advertises_update --cargo-arg=--test=sync -- -- transport::listing
```

## Not done / known gaps

The result of each combined check belongs in the [integration record](verification-integration.md).
If another writer publishes the very same update, the remote shows a
match. A ref that moves again before the look can require a manual
sync. The [user guide](../../user/sharing.md#signing-and-automatic-sync)
explains when to check status.

## Needs a decision

None.

## Out-of-scope observations

None.

GATE-BLOCKED: Combined checks and milestone gates still need a passing result.
