PACKET: M2-2-store-io
STATUS: done
REQS: REQ-STORE-002, REQ-STORE-006, REQ-STORE-007, REQ-LEDGER-001, REQ-REDACT-001, REQ-NFR-008, REQ-NFR-005 (measured). Also named by tests: REQ-STORE-001, REQ-STORE-003, REQ-STORE-004, REQ-LEDGER-002, REQ-LEDGER-003, REQ-PRIV-001, REQ-PRIV-002, REQ-CAPTURE-005, REQ-NFR-006, REQ-NFR-007, REQ-NFR-009

The gate passes, and so does `nix flake check` on a copy of the tree. Six points need you, under "Needs a decision". The first two matter most: a Git that is killed can move some refs of a transaction and not others, and nobody ever packs the store. The new files are untracked, so Nix needs your `git add`.

## What changed

`crates/core` (pure):
- `src/plan/mod.rs`: `StorePlan` (`records`, `merge`, `replace_session`, `delete_session`), `Snapshot`, `Transcript`, `Word`.
- `src/plan/stream.rs`: the `fast-import` stream. `src/plan/refs.rs`: temporary refs, the ref transaction, `Decision`.
- `src/lib.rs`: the module line.

`crates/host`:
- `src/store_io/`: `Store` with `ledger_head`, `read_ledger`, `read_ledger_part`, `read_session`, `read_session_content` and `apply`; `StoreError`; removal of leftovers.
- `src/code_commands.rs`: the closed list for `Repo::Code`, used by the real host and the fake. New error `HostError::NotReading`.
- `tests/store/`: 43 tests. `tests/host/`: the existing tests that ran commands now forbidden use allowed ones, and one new test lists the closed list.

## What you wanted to see first

1. **Crash test.** `crash.rs` counts the host calls of an undisturbed `apply` (8; 15 when there are leftovers to remove) and asserts that number, so a new call cannot go untested. At each call it fails the call, ends the process while Git gets half its input, or ends it after the call. The next run must give exactly the undisturbed refs, no temporary ref, no leftover file, and a clean `fsck`. In between, either all real refs have moved or none. The next writer uses the same plan and, separately, a new one. `killed.rs` adds real SIGKILLs: 40 writers per run at spread moments, 30 together with their Git and 10 without it.
2. **Race.** `race.rs`: two threads with their own hosts read the same ledger, wait for each other and then write, without the lock. Exactly one gets `Moved` in every round. It runs at least 12 rounds and goes on until each writer has won, and fails if one never does. All records are there, and `extends` holds along the whole history.
3. **Nothing removes or changes a ledger path.** `StorePlan` has no way to say it. As a second barrier, `apply` compares the new commit with each parent by `diff-tree` before any ref moves, and accepts only additions; against the base they must be exactly the planned paths. A file where a record needs a directory, which Git would silently replace, is refused this way (`a_plan_that_would_take_something_away_is_refused`).
4. **Transcript bytes** enter a plan only as `Transcript::New(&Redacted)`. The other variant, `Kept(BlobId)`, holds an object ID and no bytes. Types that hold transcripts have no `Debug`.
5. **Untrusted objects**, all in `untrusted.rs`, planted with `fast-import`, `hash-object`, `mktree` and `update-ref`:

| Planted | Result | Test |
|---|---|---|
| modes 100755, 120000, 160000, as a record, as each directory above it, as `format`, in a session | refused with the path | `a_ledger_with_another_mode_is_refused`, `a_session_tree_that_is_not_valid_is_refused` |
| the target of a symbolic link, a blob over the limit | never asked for | `what_is_refused_by_mode_or_size_is_not_read` |
| record of 65,537 bytes; transcript over the limit | refused by size | `a_ledger_with_a_path_or_a_size_…`, `a_session_tree_…` |
| more files or bytes than the ceiling; one directory repeated to 100,000,000 files | refused | `a_ledger_with_more_than_one_read_accepts_is_refused`, `a_ledger_that_repeats_one_directory_many_times_is_refused` |
| ref to a tag, blob, tree or missing object; unreadable ref; commit without its tree | `Damaged`, with the name and ID that a repair needs | `a_ref_that_does_not_lead_to_a_whole_commit_is_a_damaged_store` |
| missing blob or directory; a directory that is there twice | refused | `a_ledger_that_lacks_…`, `a_directory_that_is_there_twice_is_refused` |
| path with a newline, quote, escape or bytes that are not UTF-8 | refused, shown escaped | `a_ledger_with_a_path_…`, `a_session_tree_…` |
| session commit with a parent, another time or another message | refused (decision 3) | `a_session_commit_with_a_parent_or_other_text_is_refused` |

6. **Every Git command of the module.** All run on `Repo::Store`, and `commands.rs` fails when one is added or changed:

| Command | For |
|---|---|
| `for-each-ref --format=%(objectname) %(objecttype) <ref>` | one ref and the kind of its object |
| `for-each-ref --format=%(refname) %(objectname) refs/register/ledger [refs/register/tmp] [<session ref>...]` | the refs of a plan; also a single name after an error |
| `cat-file --batch-check` | kinds and sizes |
| `cat-file --batch` | content, only after its size |
| `ls-tree -r -z -l <tree>` | a whole ledger, or a session |
| `-c core.fsync=loose-object fast-import --quiet` | objects and temporary refs |
| `diff-tree -r -z --raw --no-renames <parent> <new>` | the check that the ledger only grew |
| `-c core.filesRefLockTimeout=1000 -c core.packedRefsTimeout=1000 update-ref --stdin` | the transaction, and deleting temporary refs |

7. **Measurements** (REQ-NFR-005). 100,000 links in one pack of 28 MB, release build, Git 2.56.1 on this Mac, 30 repetitions:

| | Median | 95th percentile |
|---|---|---|
| `ledger_head` | 6.8 ms | 7.5 ms |
| `read_ledger_part`, one commit | 26.9 ms | 34.0 ms |
| `apply`, one new link | 48.3 ms | 50.9 ms |
| `read_ledger`, all (once) | 1.41 s | |

Both are under 100 ms. To show a commit's links, head and part add up to about 34 ms. To record a link, reading and applying add up to about 82 ms, before finding the repository and everything else that the command does, so little room is left there. Starting Git dominates: 4 processes for the part and 5 for `apply`, at up to 7 ms each. To repeat: `GITREGISTER_MEASURE=1 cargo test --release -p register-host --test store measure -- --nocapture`.

## Evidence

- gate: `RESULT: PASS`
- Tests added: 14 in `crates/core/tests/plan.rs`, 43 in `tests/store` (one is the body of the killed process, one the measurement, which does nothing unless asked for), 1 in `tests/host`. The host crate takes about 22 s, 16 s of it for this packet.
- Nix sandbox: `nix flake check` passed on a copy that included the untracked files.
- Session commits: Git gives every `session_commits` vector the ID that `git hash-object -t commit` gives, in both object formats.
- Mutation testing of `core::plan`: 98 mutants, 76 caught, 22 did not compile, none survived.
- Mutation testing of the host module (not asked for): 246 mutants, 187 caught, 36 did not compile, 12 ran into the 120 s limit, 11 survived. Nine of those showed weak tests; I added tests, and a second run caught them. I then changed `leftovers.rs` and ran it again: 28 of 29 caught. `apply.rs` was not run again in full after its one-line change there. The two that remain:
  - `leftovers.rs`, "older than an hour" as "at least an hour": differs in one nanosecond.
  - `objects.rs`, a smaller `BYTES_AT_ONCE`: same result with more processes.
- Mutation check by hand: `session.rs`, without the comparison `tree.commit(&top.id) != text`; caught by `a_session_commit_with_a_parent_or_other_text_is_refused`. Restored.
- Bugs that the tests found in my own code, all fixed:
  - Locks on temporary refs, left by a killed Git, stopped every later clean-up.
  - Unfinished objects stayed for good when the clean-up itself was interrupted.
  - A Git killed at the end of its transaction left `packed-refs.lock`, and the next writer then left its own temporary refs. The SIGKILL test hit this in about 1 of 10 runs. After the fix, 72 runs passed.

## Not done / known gaps

- Verified on macOS with Git 2.56.1 only. As I understand Git's history, `core.fsync` exists from 2.36, so 2.34 and 2.35 would ignore it, and a power cut could leave a ref to an object that never reached the disk. Not tried.
- An empty directory `refs/register/tmp/<run>/` can stay when Git is killed while it holds locks there. It is not a ref, and the host cannot remove directories. The leftover check in the tests skips such directories.
- Without the lock (`Locked::Unsupported`), only crash reports and temporary refs older than one hour are removed, because another writer may be at work. Stale Git locks then stay, and `apply` fails after a second.
- In one run, seven older tests of `tests/host` took over 60 s instead of 5 s. They all start freshly written scripts. It did not happen again in at least 6 later runs of that test binary, and I did not find the cause.

## Needs a decision

1. **A transaction is not atomic when Git itself is killed.** Git moves refs one after another. The SIGKILL test met a state with the real refs moved and the temporary ones partly deleted. By the same mechanism, though I did not see it, the ledger could move and a session ref not. The next capture repairs that, since each ref is planned from its own value. I suggest that ARCHITECTURE §5.1 says so, and that readers treat "entry in the ledger, content not there yet" as normal.
2. **Nobody packs the store.** Automatic `gc` is off, and each `apply` adds single objects (6 for one link: the record, four directories and the commit). The measurements are for a packed store. Some command should pack it. It must hold the lock, because `apply` treats `tmp_*` and `.keep` files in `objects/pack` as leftovers.
3. **Session commits are read strictly.** Any commit other than the one FORMATS §4 fixes is refused. A parent would keep purged content reachable, and other text was never redacted. A newer format is recognised before this check. Please confirm it, and add it to FORMATS §4.
4. **Ceilings that I chose:** 1,000,000 files and 512 MiB for one read of a ledger, 1,024 files for a session tree. All are fields of `Limits`.
5. **Names of temporary refs** are built in `core::plan::TempRef`, from three integers and a `SessionId`, because the kernel's `names` has no builder for them. Should that move to the kernel, under K6?
6. **`Host::remove_dir`** for empty directories would close the second gap above. I did not change the trait.

## Out-of-scope observations

- `ensure_store` does not fix the ref format. Removing stale locks assumes refs as files; if a later Git creates stores with `reftable` by default, that part would no longer work. `init --ref-format=files` would settle it, on Gits that know the option.
- `read_session` also checks the size of each transcript, because `ls-tree -l` gives it for free. Only the hash is unchecked there, and the documentation of the type says so.
- A merge without a local ledger takes the other commit as it is. A merge that brings nothing new makes no commit.
