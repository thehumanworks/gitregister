PACKET: M7-5d-hook-lookups
STATUS: done
REQS: REQ-CAPTURE-008, REQ-NFR-004, REQ-PRIV-004 (scope `mixed`), REQ-CAPTURE-009

A workspace path that Git never answers for now costs an agent's hook about 2 s, and the other repositories of the conversation get their events, with `outside`. This also holds for a directory where no signal reaches the process: I tried it with a real file system that never answers (below).

One thing remains open, outside this packet: when the transcript itself names a file on the dead place, the drain that the hook starts hangs there and keeps the lock of the store (see "Out-of-scope observations", 1).

## How it works

- **Nothing is started in the directory.** `Command::spawn` waits until the child is in its directory, so a dead mount hung the hook before any limit could count. A lookup is now `git -C <directory> rev-parse ...`, started in `/`. Git goes to the directory itself, after `spawn` has returned. This needs no thread, so the rule of ARCHITECTURE §7.1 that one thread starts all programs still holds.
- **All lookups run at the same time**, at most 8 (the limit on workspace paths that exists). The hook reads one answer after the other. When a slow one has used up the 2 s, the others have long ended, and their answers are still taken.
- **The output is a socket pair and no pipe**, because std can read a socket with a time limit. It is asked with `try_wait` whether a child has ended, never with `wait`.
- **What is late is killed with its process group** (each lookup has a group of its own; std has no stable call for a group, so `/bin/sh` runs `kill`). Then the hook looks for up to 100 ms whether the killed ones have ended, and takes their status. One that cannot end is left; the system ends it when the mount answers or goes.

### Each step of an agent's hook, for a path that never answers

| Step | What it does with the path |
|---|---|
| Read the input, make `AbsolutePath` | text only |
| `RealHost::from_process` | `getcwd` and the path of the program; not the path from the input |
| Find `git` | looks at the entries of `PATH` only |
| Start the lookup | starts in `/`; the path is an argument |
| The lookup | Git hangs, for at most 2 s of the hook's time |
| Stop it | the kill returns at once; at most 100 ms for all of them together |
| `return_to` | a look into a map; false for this path, so nothing more is done with it |
| Write the events | only in the registers of repositories that answered |
| Start the drain | started in a directory that answered. All open files of the hook are close-on-exec, and the child that hangs has only `/dev/null` and its end of the socket |
| End of the process | there is no thread, and dropping a `Child` does not wait |

No step asks for a canonical name or `metadata` of the path.

### What was shared

`capture_each` in `process.rs` is new. `forge::capture_within` could not be used: it is for one program, needs two threads for each, and waits without a limit after its kill. The reading of the exit status is one function now (`number_of`), used by `converse` and `capture_each`. `crates/host/src/forge.rs` is not in the packet's list; see "Out-of-scope observations", 2.

## What changed

- `crates/host/src/process.rs`: `capture_each`, with the socket, the time limit and the end of a group.
- `crates/host/src/discover.rs`: `discover_for_hook` takes several directories; the constant `TIME_TO_LOOK` (2 s).
- `crates/host/src/real.rs`: `discover_each_for_hook`; `discover_for_hook` is the same with one directory; `with_time_to_look` for tests.
- `crates/cli/src/machine.rs`, `crates/cli/src/hook/agent.rs`: the hook asks for all directories in one call.
- `crates/host/tests/host/looking.rs` (new, three tests), and its line in `main.rs`.
- `crates/host/tests/host/process.rs`: the shells of the signal test are started through `env --default-signal`. A shell cannot take back a signal that was ignored when it started, so `trap` does not help.
- `tests/e2e/tests/hooks.rs`: two tests.
- `crates/cli/tests/cli/{machines,disturbed}.rs`: the new method of the trait.
- **Three existing tests expect other arguments** (`discover.rs` in host, `hook/git.rs` and `hook/antigravity.rs` in cli): each run of Git that finds a repository for a hook has `-C <directory>` in front now. They still compare the exact arguments and the number of runs. The one of Antigravity sorts the runs first, because they run at the same time.

Point 5 of the packet: the limit holds for the hooks of the other agents and of Git too, since all use the same function.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`)
- end-to-end: `hooks` 28 passed, `capture` 25, `drain_ends` 1, `messages` 4, `monitor` 2; no failure. No end-to-end target of its own exists for Antigravity; its cases are in `hooks` now
- `cargo test -p gitregister --test cli hook::` (all hooks, Antigravity included): 64 passed
- tests added: `a_directory_that_never_answers_costs_no_other_repository_its_event`, `a_git_that_never_answers_holds_up_no_hook_of_git` (e2e); `a_directory_that_never_answers_takes_nothing_from_the_others`, `a_git_that_does_not_end_is_ended_with_its_children`, `no_program_is_started_in_a_directory_that_is_looked_at` (host)
- failed first: both end-to-end tests with the program from before the change. The hook took 60.0 s, the whole time that the stand-in sleeps. The three host tests need the new function, so they were shown to bite by the mutations instead.

Mutations, each taken back:

| What I broke | What turned red |
|---|---|
| Git started in the directory (`current_dir(directory)` in the place of `-C`) | `no_program_is_started_in_a_directory_that_is_looked_at` |
| the group is not killed, only the child | `a_git_that_does_not_end_is_ended_with_its_children` |
| what is there after the end of a child is not read | `a_directory_that_never_answers_takes_nothing_from_the_others` |
| the limit is 70 s later | both of these two |
| the signal test without `env --default-signal`, SIGINT ignored | itself (red); with the change and SIGINT ignored it is green |

### A directory that really never answers

A FUSE server of 25 lines reads each request and says nothing. After that the kernel lets no signal through (state `D`). It ran in a mount namespace of its own; `deadfuse.py` and `dead.sh` are in `.work/_scratch/m75d/`. Two inputs were tried: the dead path first, and two dead paths between two repositories.

| | Before | After |
|---|---|---|
| The hook | hung in `spawn` (state `D`, `kernel_clone`), killed by me after 12 s | status 0 after 2.14 s and 2.13 s |
| Events | none | one in each of the two repositories, with `outside` |
| The child | in state `D` | in state `D`, with no parent; gone as soon as the file system was |

### The cost of a hook without a slow path

Release builds, before and after in turn, one repository, warm cache, other agents at work on the machine. Milliseconds, minimum (median) of 500 runs:

| Hook | Before | After |
|---|---|---|
| Claude Code, start | 2.30 (7.18) | 2.27 (5.09) |
| Antigravity, 1 path | 2.37 (2.51) | 2.38 (2.58) |
| Antigravity, 3 paths | 4.73 (5.09) | 2.97 (3.60) |
| Antigravity, 8 paths | 10.71 (11.59) | 4.98 (5.83) |
| `post-commit`, no register | 2.27 (2.48) | 2.35 (2.56) |

The last row looked like a small rise, so I ran it and the first one again, twice, with 1,200 runs each. `post-commit`: 2.30 before and 2.30 after, then 2.41 and 2.43. Claude Code: 2.34 and 2.30, then 2.54 and 2.56. That is no difference that I can measure.

## Sentences for the specification

ARCHITECTURE §7.1, after "each such path is looked up in that directory and without the variables of that list ...":

> The lookups of one hook have 2 s together, less than the 5 s that `init` gives an agent's hook. They run at the same time, at most eight, each as `git -C <directory> rev-parse ...` that is started in `/`: whoever starts a program in a directory waits until it is there, and on a network that is gone this never ends. A lookup that has not ended after 2 s has failed like one of a directory without a repository: the directory is outside, and the events of the repositories that were found are written with `outside`. It is killed with its process group, and the hook waits at most 100 ms for its end; one that no signal reaches is left to the system. The one lookup of every other hook has the same limit.

ARCHITECTURE §5.9, Antigravity, at the end of the item:

> A path that Git does not answer for within the 2 s of §7.1 counts as outside.

## Not done / known gaps

- Not tried: a dead NFS or SMB mount, and macOS. The FUSE trial shows the same state of a process on Linux.
- Not tried: a hook that is itself started in a dead directory. The shell that runs it may hang before the program starts. The same holds for an entry of `PATH` on a dead mount: finding `git` there has no limit.
- The real dead directory is a trial by hand and no test in the suite, because it needs the right to mount. What the suite checks instead is that no lookup is started in the directory.

## Needs a decision

The limit for Git's own hooks. On a machine so slow that `rev-parse` takes more than 2 s, `post-commit` now records nothing and cannot log it, because it does not know the repository. Before, the commit waited. I recommend to keep the limit: a hook must not hold up a commit, and `scan` finds the commit later.

## Out-of-scope observations

1. **A drain hangs on a dead path that a transcript names, and keeps the lock.** Seen with the same FUSE server: a Claude Code transcript with a `Write` to a file on the dead place. The hook ended with 0, and the drain was still waiting for the dead file system 8 s later. After that `gitregister sessions` in this repository waited 10 s and said that the waiting events could not be handled. So one such session stops all recording in the repository until the mount answers. It is as old as the comparison by real names (`real_paths.rs`). For Antigravity it is the likely next step after this packet, because a conversation with a dead path will often have edited files there. I recommend a packet of its own.
2. `forge::capture_within` calls `child.wait()` without a limit after its kill, and leaves what the child started. It could use the end of `capture_each`.
3. A tool that chooses a version of Git by the working directory (a shim) now sees `/` for the lookups of a hook, and the directory only as `-C`.
