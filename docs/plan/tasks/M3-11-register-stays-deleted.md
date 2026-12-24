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

Found on 2026-12-24 by the agent of M2-5c (round 2), and part of this packet: `init` can still bring a deleted register back. Between the look at the store in `wait_while` and `try_lock` (`crates/cli/src/place.rs`, `install.rs`) the register can be deleted; `try_lock` then makes the directory again, and `init` installs hooks and ends with status 0. The test `install::serial::a_register_that_is_deleted_meanwhile_stays_away` shows it in about 1 of 48 runs, and in 41 of 48 with 100 ms of waiting put between the two steps. Close the window (the lock must not make what was deleted, or the look is taken again under the lock), and make the test show it without a wait in the product: a seam that the test controls, not a sleep.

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
