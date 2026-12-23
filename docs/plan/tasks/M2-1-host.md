# M2-1-host: the shell's floor (finding the repository, the store, running Git, files, the lock, the log)

Milestone: M2    Agent: implementer    Depends on: M1 (the kernel's `names`), nothing else

## Goal

After this packet the `host` crate can find the repository a command was started in, create and open the store inside it, run Git on either of the two without the caller's environment leaking in, read and write small files safely, hold the store lock, and write a log line that cannot contain transcript text. Everything above it (`cli`, later packets) talks to a trait, and there is a fake of that trait for their tests. No command exists yet; this packet has no user-visible behaviour except through its tests.

## Requirements

- REQ-STORE-001: all data in `<git common dir>/register/`; the code repository gets no refs, objects, branches or notes.
- REQ-STORE-003: SHA-1 and SHA-256 repositories, linked worktrees (one store), bare repositories.
- REQ-STORE-004: never writes to the working tree, the index, `HEAD` or a ref of the code repository.
- REQ-STORE-007 (the parts that live here): atomic file writes, the lock, a store that is whole or absent.
- REQ-NFR-006: nothing secret in logs or error messages. REQ-NFR-008: sizes checked before reading.
- REQ-PRIV-001 (the part that lives here): no Git command of a hook, drain or query can fetch.

Read: ARCHITECTURE §4.1, §4.5, §5.1 (the lock), §7.1 (the trait and the rules for running Git; changed for this packet), §7.3; DECISIONS D18, D22, D26, D27; FORMATS §6.

## Design

### The trait

`Host`, as ARCHITECTURE §7.1 gives it, with `Repo::{Code, Store}`, `Output { status, stdout, stderr }`, `Locked::{Held, Busy, Unsupported}`, `DirEntry` and `HostError`. Add one method that the architecture does not have yet and that the log needs: `append(&mut self, path: &str, line: &[u8])`, one write at the end of a file, creating it. If you find that the trait needs another change, make it and list it under "Needs a decision"; the architect updates the architecture.

A Git command that exits with a status other than 0 is an `Output`, not an error: plumbing answers with its status (`rev-parse -q --verify` says "no such object" with 1). `HostError` is for what is not an answer: Git not found, too old, killed by a signal, output over the ceiling, a file that cannot be read.

### `RealHost`

**Construction takes the environment as a value.** `std::env::set_var` is unsafe in this edition and the crate forbids unsafe code, so no test can change the process environment. `RealHost::new(cwd, env, self_exe)` takes the working directory, the environment as a list of pairs, and the path of this binary; `RealHost::from_process()` fills them from the process. `env()` answers from that list, and every child process gets its environment built from it, never inherited.

**Finding the repository** (`discover`). At most two Git processes. The result is a `Layout`: the common directory, this worktree's Git directory, the worktree's top if there is one, `register/` and `register/store.git` under the common directory, the object format, whether the repository is bare, and the Git version. This call, and only this call, runs Git with the environment as it was given: inside a hook `GIT_DIR` is how Git names the repository. Cases, each with a test:

| Started in | Result |
|---|---|
| the top or a subdirectory of the main worktree | that repository; worktree top set |
| a linked worktree | the same common directory and store as the main worktree; its own Git directory and top |
| a bare repository | found; no worktree |
| inside `.git` | found; no worktree |
| a submodule | the submodule's own Git directory (under the superproject's `modules/`): it is a repository of its own |
| a SHA-256 repository | object format `sha256` |
| anywhere, with `GIT_DIR` (and `GIT_WORK_TREE`) in the given environment | what they name |
| a directory that is in no repository | `HostError::NotARepository` |
| a repository that Git refuses as owned by somebody else | an error of its own, whose message names `safe.directory` |
| a path that is not valid UTF-8 | an error of its own (FORMATS §6: paths in state files are strings) |
| no `git` on `PATH`; Git older than 2.34 | an error each. Parse `git version 2.56.1`, `2.39.5 (Apple Git-154)`, `2.45.0.windows.1`, `2.47.0-rc1`, and refuse what you cannot parse |

**Running Git** (ARCHITECTURE §7.1, DECISIONS D27). Every call after discovery names its repository with `--git-dir` and runs in an environment built like this:

- Start from the given environment and remove every variable of `git rev-parse --local-env-vars`. Keep the list as a constant; a test compares it with what the Git of the dev shell prints, so that a new Git with a new variable fails the test.
- Always: `GIT_NO_REPLACE_OBJECTS=1`, `GIT_NO_LAZY_FETCH=1`, and `GIT_TERMINAL_PROMPT=0` when the host was built as a background host (a flag of the constructor; hooks and the drain will set it).
- `Repo::Store` also: no system and no user configuration (`GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL` = the null device), and on the command line automatic maintenance and `gc.auto` off, a hooks path that holds no hooks, and the store as a `safe.directory`.
- `Repo::Code` keeps the user's configuration.
- Arguments are a vector, never a shell string. Standard input is written while the output is read: 64 MiB in and 64 MiB out in one call must not block (a thread for the writer is fine in this crate). Standard output over a fixed ceiling (say which) is an error, and the child is ended, not left running.

Tests show each rule by its effect, not by inspecting the argument list: for example a `GIT_DIR`, `GIT_INDEX_FILE` and `GIT_OBJECT_DIRECTORY` that point at a second repository do not make a store command touch that repository; a user configuration with `core.hooksPath`, an alias and `gc.auto=1` changes nothing for a store command and is visible to a code command (`git config --get`); `GIT_NO_LAZY_FETCH` is in the child's environment (`git var` cannot show it, so use a tiny script as the program of `run`, or `GIT_TRACE_SETUP`; say how).

**The store** (`ensure_store`). Creates `register/` (readable by its owner only: transcripts are private) and in it `store.git`: a bare repository with the object format of the code repository, no template files, no refs. Properties, each with a test:

- It is whole or absent. Build it under another name and rename it into place, or show another way to the same end. A `register/` without a store, and leftovers of an interrupted creation, are repaired by the next call and do not pile up.
- Calling it again changes nothing. Eight threads, each with its own `RealHost`, calling it at once end with one store and no error.
- The code repository is untouched, byte for byte: its refs, `HEAD`, index file, `config`, the output of `git status --porcelain`, `git log --all` and `git count-objects -v` are the same before and after (write this comparison once, as a helper that later packets reuse for every command; REQ-STORE-004). `git gc --prune=now` and `git fsck` in the code repository pass and leave `register/` as it was (REQ-STORE-001).
- From a linked worktree it creates the store in the main repository's common directory; from a bare repository inside it.

**Files.** `read_file(path, limit)` fails with its own error when the file is larger than `limit`, checked before reading and again while reading (a file can grow). `write_file_atomic` writes a temporary file in the same directory, syncs it and renames it; after a failure at any point the old content or the new is there, never a part, and no temporary file stays behind on the next successful write. `create_exclusive` gives a file that is complete or not there, and `false` when the name is taken (FORMATS §6 event files; two writers with one name must not both get `true`). `remove_file` on a file that is not there succeeds. `list_dir` gives names in byte order with the kind and size of each, skips and counts names that are not UTF-8, and has a ceiling on the number of entries.

**The lock** (DECISIONS D26). `try_lock` on `register/lock` with the standard library's file lock. Tests: a second host in the same process and one in another process get `Busy` while it is held and `Held` after `unlock`; a child process that takes the lock and is killed leaves a lock that the next caller gets at once (this is the reason for D26: show it). `Unsupported` when the filesystem refuses; say how you tested that or that you could not.

**The log.** `register/log`, one line per failure. The type of a log entry cannot hold free text: its parts are the time, a static name for the operation, a closed set of error kinds, numbers, and IDs that the kernel or core validated. In particular nothing from Git's standard error and nothing from a transcript can be put into one; show that with a compile-fail note in the doc comment or by the absence of any constructor from `&str`. Two files at most, `log` and `log.1`, each bounded (say the bound); rotation is a rename.

**Starting this binary detached** (`spawn_detached`). The child runs `self_exe` with the given arguments, with its three streams closed (the null device), in a process group of its own, with the same environment rules as above, and is not waited for. Test with a small program as `self_exe`.

### `FakeHost`

A public module `fake`, for the tests of the crates above: files, directories, the clock, the environment and the lock in memory; `git` and `run` answer from a list of expected calls that a test sets up, and an unexpected call is an error that the test can ask about afterwards. It runs the same trait-level tests as `RealHost` where both can answer (files, lock, clock, append), from one test body, so the two cannot drift apart.

## Tests and the sandbox

- Tests run real Git in fresh directories under the system temporary directory and remove them afterwards. They pass inside the Nix build sandbox, where there is no home directory and no network: every Git command of a test's own setup gets an explicit environment (no user or system configuration, identity from `GIT_AUTHOR_*` and `GIT_COMMITTER_*`). No test reads or writes the developer's Git configuration or any repository outside its own directory. Check with `nix flake check -L` if nobody else's unfinished files stop it; say if you could not.
- Every test names its requirement.
- Say what `discover` and one store command cost in wall time on your machine (median of 100), because a hook has 20 ms in total (REQ-NFR-004) and M3 will ask.

## Files

May create or change: `crates/host/src/**`, `crates/host/tests/**`, `crates/host/Cargo.toml` (no new dependency).
Must not change: any other crate, the specification, the plan, scripts, the flake.

## Acceptance

1. Every case and property named above has a test that fails when the rule is broken; for the environment rules and the lock, say in the report what you broke to see each fail.
2. No function of the crate can panic on any input or any failure of the operating system (the crate denies `unwrap` and `expect` outside tests); errors carry what a person needs to act (the path, the operation) and nothing that came out of a file's content.
3. `scripts/gate fast` prints `RESULT: PASS`, and the host tests take under 20 seconds.
4. The report lists every Git command the crate runs, with its arguments, and for each why it cannot write to the code repository.

## Known limit to state, not to solve

With Git before 2.38, `safe.directory` on the command line is not honoured. A repository that is owned by another user and trusted through the user's `safe.directory` then works for Git and not for the store. Only the Git of the dev shell is tested here; older versions are a row of the compatibility table in M7.

## Out of scope

Reading or writing ledger and session objects (`fast-import`, `update-ref`, `cat-file`: packet M2-2). Events, hooks and the drain (M3). Transport and its environment (M4). Any command, argument parsing or output (M2-3). Timeouts for commands that use the network (M4).
