PACKET: M2-1-host
STATUS: done
REQS: REQ-STORE-001, REQ-STORE-003, REQ-STORE-004, REQ-STORE-007 (atomic writes, the lock, the store), REQ-PRIV-001 (no fetching), REQ-NFR-006 (errors and log), REQ-NFR-008 (sizes, paths, PATH). Partly touched and named by tests: REQ-NFR-001 (Git version), REQ-NFR-009 (replacements), REQ-CAPTURE-008, REQ-CAPTURE-009

The gate passes. Three things need you: the time a hook has left (decision 1), four changes to the trait (decision 2), and `git add` for the new files, without which Nix cannot see them.

## What changed
All in `crates/host`:
- `src/host.rs`: the trait and its value types. `src/error.rs`: `HostError`.
- `src/environment.rs`: the environment and options of each kind of child, and the search on `PATH`.
- `src/process.rs`: running a program to its end. Ceiling for standard output: 256 MiB. Of standard error 64 KiB are kept.
- `src/discover.rs`: `Layout`, `GitVersion`, `ObjectFormat`. `src/store.rs`: `ensure_store`.
- `src/files.rs`: files, listing (at most 100,000 entries), locks. `src/log.rs`: the log, two files of at most 256 KiB.
- `src/real.rs`: `RealHost`. `src/fake.rs`: `FakeHost`.
- `tests/support/mod.rs`: fresh directory, repository maker, `Footprint`. It uses nothing of this crate, so other crates can include it with `#[path]`.
- `tests/host/`: one test binary, a module per subject. `contract.rs` runs the same cases on the real host and the fake.

How the parts reach their ends:
- **Store.** Built under a unique name and renamed. A lock on the directory `register/` itself (not on `register/lock`, which the caller may hold) keeps creators apart while leftovers are removed.
- **File writes.** One temporary name per directory, `.gitregister.tmp`, locked by its writer. An unlocked one is a leftover, and the next writer removes it. `create_exclusive` uses a hard link, which never replaces.

## Evidence
- gate: `RESULT: PASS`
- tests added: 7 unit tests, 69 in `tests/host` (one is the body of the second process), 2 doc tests. Together about 6 s, 7 s with cargo.
- The lock: `the_lock_of_a_killed_process_is_free_at_once` kills a real process with SIGKILL and takes the lock in the next call.
- Interruption: 25 rounds each of killing a process that writes a file and one that creates the store, in half of the store rounds together with its Git.
- `Unsupported`: on macOS a pipe under `/dev/fd` really refuses the lock (error 45, for which Rust has no name, so every error of an open file counts as a refusal). Linux locks pipes; there only the unit test covers it. No real network filesystem was tried.
- `GIT_NO_LAZY_FETCH`: by effect, a partial clone in which `cat-file -e` of a missing blob fails and changes nothing, while plain Git fetches it. Also seen in the child's environment through an alias `!env`.
- mutation check: 50 changes in a scratch copy, one at a time. 45 were caught at first. The 5 others showed weak tests (relative `PATH`, language of Git's messages, missing `--git-dir`, store built in place, inherited standard input). I fixed the tests, and each is caught now.

| Rule removed | Caught by |
|---|---|
| repository variables stay, code command | `a_code_command_uses_the_repository_that_was_found_and_no_other` |
| `GIT_*` stay, store command | `a_store_command_in_a_hook_does_not_touch_the_code_repository` |
| a name missing in the list | `the_list_of_variables_is_the_one_of_this_git` |
| system or user configuration read; `gc.auto`, maintenance, hooks path or `safe.directory` option gone | `configuration_of_the_user_and_the_system_is_for_code_commands_only` |
| `--git-dir` gone, code command | `a_code_command_names_its_repository` |
| `GIT_NO_LAZY_FETCH` gone | `no_command_fetches_what_a_partial_clone_left_out` |
| `GIT_NO_REPLACE_OBJECTS` gone | `replacements_are_not_followed` |
| `GIT_TERMINAL_PROMPT` gone | `a_background_host_never_asks_and_every_host_forbids_fetching` |
| process environment inherited | `another_program_gets_the_given_environment_without_the_repository` |
| lock is a file that exists; lock not taken; lock file closed | `a_lock_is_held_until_it_is_released`, `the_lock_of_a_killed_process_is_free_at_once` |
| store built under its own name | `a_store_that_is_not_finished_does_not_have_the_name` |
| file written in place | `a_writer_that_is_killed_leaves_the_old_content_or_the_new` |

- Bugs that the tests found in my own code: a killed creator's Git goes on for a moment and could leave a directory behind for good; a writer failed when the disk was slow and others wrote beside it; a lock survived its host for a moment when another thread was starting a program. All fixed.

Every Git command of the crate:

| Command | Why it cannot write to the code repository |
|---|---|
| `git version` | reads no repository |
| `git rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-dir --show-toplevel` (environment as given, `LC_ALL=C`) | only prints. `finding_a_repository_changes_nothing_in_it` |
| `git -c maintenance.auto=false -c gc.auto=0 -c core.hooksPath=/dev/null -c safe.directory=<new> --git-dir=<new> init --quiet --bare --template= --object-format=<format>` | `<new>` is a fresh directory in `register/`, no variable of the caller names another place. `the_store_is_created_and_the_code_repository_stays_byte_for_byte` |
| for callers, `Repo::Store`: the same options with the store, then the caller's arguments | names the store, and no variable points elsewhere |
| for callers, `Repo::Code`: `git --git-dir=<git dir>`, then the caller's arguments | **the crate does not prevent it.** A caller that passes `update-ref` writes. See decision 3 |

Wall time, release build, Git 2.56.1 on this Mac, median of 100 (95th percentile):

| | |
|---|---|
| `discover` | 11.2 ms (12.3) |
| one store command (`rev-parse -q --verify`) | 5.7 ms (6.5) |
| `create_exclusive`, `write_file_atomic` | 5.0 ms (5.3), nearly all of it the sync |
| `spawn_detached` | 0.3 ms (0.5) |
| `ensure_store`, first / again | 19 ms (one run) / 1 µs. "Again" was measured before it also listed `register/` |

## Not done / known gaps
- Not run: `nix flake check` and `nix build`. The new files are untracked, so Nix does not see them. A hook refused my copy of the tree to a scratch directory, and I did not work around it. Instead I ran the test binaries with an empty environment, no home and only `git` and coreutils on `PATH`: they passed and left nothing behind. That was before the last changes to the tests.
- Not run: Linux, any Git but 2.56.1, `scripts/gate full`.
- I wrote most of the code before the tests, not after them. The mutation check is what shows that the tests can fail.
- `create_exclusive` needs hard links. On a filesystem without them (exFAT) it is an error, so no event can be queued there.
- A writer that waited 250 ms for another in the same directory, or has no locks, uses a unique temporary name. If it is killed just then, that file stays. Listings leave it out.
- The sync before the rename protects against a power cut. No test shows that.
- `capture` waits until the program and everything that inherited its output has closed it. Timeouts are M4.
- Two processes that find the log full at the same moment can lose `log.1`.

## Needs a decision
1. **The time of a hook.** `discover`, one event file and `spawn_detached` take 16.5 ms of the 20 ms of REQ-NFR-004, before our own start. Recommendation for M3: hooks skip `git version` and leave the check to the drain, which saves about 5 ms. Running both at once would do the same without skipping.
2. **Changes to the trait**, for ARCHITECTURE §7.1:
   - `rename(from, to)` is new. The rotation of the log needs it, and moving an event to `events/failed/` will.
   - `list_dir` returns `Listing { entries, not_utf8 }`, because the packet wants the skipped names counted.
   - `now()` is in nanoseconds: event names need them, records take `now() / 1_000_000_000`.
   - Writing methods create missing directories, with mode 0700.
3. **`Repo::Code` accepts any Git command.** The guarantee "never writes to the code repository" rests on callers. Recommendation: a list of allowed subcommands for `Repo::Code` in this crate, in M2-2, when the callers are known.
4. **Store commands lose every `GIT_*` variable except `GIT_EXEC_PATH`**, not only the local ones. `GIT_DEFAULT_REF_FORMAT` would otherwise choose the kind of store, and `GIT_QUARANTINE_PATH` makes `update-ref` refuse. The cost: `GIT_TRACE` shows nothing of the store. Recommendation: keep, and say so in §7.1.
5. **The detached process gets `GIT_DIR` and `GIT_WORK_TREE`** of the repository that was found. Without them a drain started from `git --git-dir=X --work-tree=Y commit` finds no repository or a wrong one. Recommendation: keep.
6. **`ensure_store` and `discover` are methods of `RealHost`, not of the trait.** Callers get a `Layout` as a value, and tests with the fake build one. Recommendation: keep.

## Out-of-scope observations
- The known limit about `safe.directory` seems not to exist for these commands. Git 2.56.1 checks the owner only when it searches for a repository, not when `--git-dir` names it: with Git's own test variable for a foreign owner, `rev-parse HEAD` worked without the setting. Worth a check with an old Git in M7.
- `FORMATS.md` does not describe the line of the log. It is `<seconds> <operation> <kind> [name=number]... [kind of ID=ID]...`.
- `GIT_CONFIG_PARAMETERS` is removed, as the packet says, so settings of `git -c key=value commit` do not reach code commands in the hook.
