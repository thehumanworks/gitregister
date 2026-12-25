# M3-11-register-stays-deleted: no writer brings a deleted register back

Milestone: M3    Agent: implementer (the M3-6d implementer; it found this)    Depends on: M3-6d-hand-calls, M2-5c-host-reads

## Goal

After `uninstall --delete-data`, nothing that was running at that moment makes `register/` again. M3-6d closed two ways (the lock file, the log). Four writers are left that hold no lock and create missing directories up to and including the register: a hook that records an event, `pause`, `private`/`allow`, and `verify`'s note. Such a leftover holds no transcript, but an event can hold a session ID and the path of its transcript, and the person asked for everything to be deleted.

## Requirements

- REQ-INST-004: `uninstall` removes what `init` added; with `--delete-data` the recorded data too.
- REQ-STORE-007: local writes are crash-safe and safe under concurrency.
- REQ-CAPTURE-008: a hook fails open: it never makes a commit or a push fail, also when it finds no register to write to.

## Design

Fixed:

- One rule in the host: a write below the register creates the directories that are missing below `register/`, one by one, and never `register/` itself. When `register/` is not there, the write fails with "no register" and nothing is created. The M3-6d report names the place: `create_parent` in `crates/host/src/files.rs`. Creating one directory after looking whether its parent is there is still a race of two steps; close it by creating each directory with a call that fails when the parent is missing (`create_dir`, not `create_dir_all`), from the register downwards.
- `ensure_store` (`init`, `import`, `link`) is the one place that creates the register, as today.
- What each caller does with "no register": a hook ends with status 0 and writes nothing (not even a log line: there is no log); `pause`, `private`, `allow` and `verify` say that there is no register here, as they do when they are run in a repository without one, with the status they have for that today.
- File systems without locks (DECISIONS D41): the drain's writers get the same rule, so a drain that outlives the deletion creates nothing either. `state/drains/<name>` included.

Yours: where the layout of the register is known to the host today and how the rule learns which directory is the register (a path given by the caller, a type, a method of `Layout`); whether the in-memory host of the unit tests follows the rule or keeps creating (say which tests rely on it).

Found on 2026-12-24 by the agent of M2-5c (round 2): `init` could bring a deleted register back, because `try_lock` made the directory again. M3-6d closed that window (commit `0f59228`: `open_lock` in `crates/host/src/files.rs` no longer makes the parent; `wait_for_lock_of_store` in `crates/cli/src/place.rs` turns the failure into no store; `init` says that somebody deleted the register and ends with status 2). With 100 ms put before `try_lock` the test `install::serial::a_register_that_is_deleted_meanwhile_stays_away` fails 0 of 40 times, and 25 of 40 with the old line put back (M2-5c, 2026-12-25).

Still open, found by the same agent on 2026-12-25, and part of this packet: that test deletes the register with one rename, but a real deletion (`crates/host/src/store.rs`, the steps of `delete`) takes the store away first, then the files, then the directory. Between the last two steps there is a register directory with no store and no lock file. `init` finds no store but a directory (`crates/cli/src/install.rs`, the look before the lock), asks for the lock, `open_lock` makes a new lock file in the directory that is about to go and gets the lock, nothing looks again, and `init` installs the hooks and ends with status 0 with no register there. With a pause of 500 ms before the directory goes this happened 5 of 5 times with the built program; without a pause it was not seen. The hooks then make `register/` again at the next event. Close it: under the lock, look again whether the directory is there and whether the file at the lock's path is still the file that is locked (or have the deletion keep the lock's file until the directory goes, if that is simpler and holds on a file system without locks too; say which and why). The test controls the moment through a seam, not a sleep: a host that pauses the deletion between its steps.

## Files

May create or change: `crates/host/src/files.rs`, `crates/host/src/host.rs`, the in-memory host, the callers named above in `crates/cli/src/` where their handling of "no register" changes, tests beside them, `crates/cli/tests/cli/install/drained.rs`, `tests/e2e/tests/hooks.rs` (new tests only).
Must not change: `crates/host/src/transport/**`, the drain's decisions, the formats.

## Acceptance

1. For each of the four writers a test in which the deletion happens between the writer's start and its write (a host that deletes inside the call, as M3-6d's tests do; no sleeps): afterwards `register/` is not there, and the command's status and words are as the design says. Each test is seen to fail on the code before the change.
2. The same for a drain on a host without locks that writes `state/tried`, a `captured` file and a `state/drains` note after the deletion.
3. A test that a write below a register that is there still creates every missing directory below it (`state/sharing/`, `events/failed/`).
4. End to end: with the built binary and real Git, a commit whose `post-commit` hook is held by a stand-in until `uninstall --delete-data` has ended leaves no `register/` and ends with status 0. The stand-in's wait has an end of its own.
5. `uninstall --delete-data` no longer needs to say that a hook may have left `register/events/`; if the sentence is still printed anywhere, it is removed with its test.
6. The gate; a mutation check of the changed lines.

## Out of scope

Deleting single sessions (`purge`, M4-4a). Copies of the `.git` directory that somebody made.
