PACKET: M3-16-tests-stay-inside
STATUS: done
REQS: REQ-CAPTURE-008

## What changed
Only test code. Every child process of the three harnesses gets `GIT_CEILING_DIRECTORIES`.

- `crates/host/tests/support/mod.rs`: `ceiling()` is the one place for `crates/host/tests` and `crates/cli/tests` (all six test programs include this file). `plain_env` and `git` use it, so every `RealHost` has it too.
- `tests/e2e/src/sandbox.rs`, exported in `lib.rs`: `ceiling()` is the one place for `tests/e2e`; `Env::command` uses it.
- `crates/host/tests/support/outer.rs` (new, `git add -N`): makes a repository, runs one test of the same program again with `TMPDIR` inside it, and compares `.git` byte for byte.
- `crates/cli/tests/cli/apart.rs`, `crates/host/tests/host/apart.rs`, `tests/e2e/tests/apart.rs` (new, `git add -N`): the tests of acceptance 1.
- `crates/cli/tests/cli/hook/mod.rs`: also, `call` and `command` are `pub` for the new test.
- 40 more test files: `.envs([ceiling()])` where a child is started, or the `mod` lines. `running.rs` says in its head that it now uses `support`.
- No `set_var`. No test set the variable for its own purpose before, so there is none to name.

**The value is the parent of the test's directory, in every case.** Git ignores a ceiling that is the very directory it starts in, and several tests work in the root of their `TempDir` (for example `without_a_store_or_a_queue_nothing_happens`). With the root itself as the value Git still walks up from there; I tried it, and the host test fails. The parent is the canonical temporary directory, which the harness computed already. The place of the directories did not move.

**One expectation changed, and one filter** (acceptance 4 asks for this):
- `crates/host/tests/host/process.rs`, `another_program_gets_the_given_environment_without_the_repository`: it compares the exact names of the variables that a program gets. The environment that the harness gives has one more name, so the list has it too.
- `crates/host/tests/transport/environment.rs`, `of_git`: it leaves out "those that every test has" by name; the new variable is one of these. The expected lists of `only_transport_commands_reach_the_objects_of_both` are as before.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, on the final code). The first gate failed on the test in `process.rs` above.
- tests added: `apart::a_repository_around_the_tests_stays_as_it_is` in `cli` and in `host`, `a_repository_around_the_tests_stays_as_it_is` in `e2e`. Each has a companion `inner`, the body of the second process, which does nothing when it is run by itself (it counts as passed).
- acceptance 1: all three failed on the old harness code. `host`: a `store.git` and a new `config` in the outer repository. `cli`: also the four hook files, events, a log and state. `e2e`: a register (there the failure ended the run before the turn of 2.34.8). Each inner run uses both Gits, in the root of the test's directory and in a directory below it. `cli` and `e2e` run `init`, `show HEAD`, `status`, `drain`, hooks of Git and of an agent, and `git config`. The host crate has no commands, so there it is `discover`, `ensure_store`, `discover_for_hook` in both forms, `run`, and `git config`.
- acceptance 2, with `TMPDIR` = `tmp/` in a scratch repository under `/private/tmp`, Git 2.56.1 and 2.34.8:

  | Suite | Test programs | Passed | Failed | Ignored |
  |---|---|---|---|---|
  | fast (`--workspace --exclude e2e`) | 97 | 2428 | 0 | 0 |
  | `-p e2e` | 17 | 236 | 0 | 0 |

  Afterwards `.git` of the scratch repository was byte for byte as before: no register, no hook. "Both Gits" means that the tests which use the second Git had it (`GITREGISTER_OLD_GIT`, `GITREGISTER_TEST_OLD_GIT`); the others know only the one on `PATH`. A first run had one failure, the filter in `environment.rs` above; the numbers are of the whole run after that.
- acceptance 3: `scripts/qa/own-repo.sh` printed nothing before, between and after the runs.
- mutation check, each broken alone and put back; the new test failed each time: the variable out of `plain_env` (host and cli), `support::git` (host and cli), `World::command`, `hook::command`, `binary::shell`, e2e `Env::command`; and the test's own directory in place of its parent (host). `hook::command` survived at first, so the test now runs the four commands through it as well.

## Every place where a child is started (acceptance 5)
"own line" is `.envs([ceiling()])` at the place itself, after `env_clear()` where there is one. All 69 places have it.

**`crates/host/tests`**

| Place | Child | How |
|---|---|---|
| `support/mod.rs:76` `git` | Git | own line |
| `support/outer.rs:27` | this test program | own line; the second process computes its own value from its `TMPDIR` |
| `support/running.rs:59` `signal` | shell, `kill` | own line |
| `host/main.rs:36` `host_with`, `host/git.rs:365`, `store/main.rs:109`, `store/reader.rs:123`, `transport/main.rs:148` | `RealHost`: what the product starts | `plain_env` |
| `host/main.rs:74` | shell, writes a script | own line |
| `host/child.rs:20`, `store/killed.rs:83`, `store/reader.rs:553`, `store/writers.rs:320` | this test program | own line |
| `host/child.rs:49`, `store/reader.rs:140`, `:443` | `kill` | own line |
| `store/crash.rs:55` | `cp`, `rm` | own line |
| `store/killed.rs:168`, `store/reader.rs:66`, `:395`, `:481`, `store/writers.rs:310`, `transport/main.rs:411` | shell, writes a script | own line |
| `store/leftovers.rs:614`, `:649`, `store/names.rs:26`, `store/plant.rs:44`, `store/reader.rs:149` | Git | own line |
| `store/writers.rs:129` | shell, runs Git | own line |
| `transport/cleanup.rs:57`, `transport/hooks.rs:48`, `transport/main.rs:357`, `transport/remotes.rs:9` | Git | own line |

**`crates/cli/tests`**

| Place | Child | How |
|---|---|---|
| `cli/main.rs:131` `real`, `cli/scope.rs:21` `with`, `cli/doctor.rs:105`, `:787`, `cli/fetch/held_back.rs:62`, `cli/hook/inside.rs:335`, `cli/processes.rs:86`, `cli/secrets.rs:187` | `RealHost`: what the product starts | `plain_env` |
| `cli/install/mod.rs:185` `World::command`, `cli/hook/mod.rs:200` `command` | the program, Git, others | own line |
| `cli/binary.rs:13` `shell`, `cli/hook/agent.rs:113` | shell, runs the program | own line |
| `cli/drain/together.rs:17`, `cli/processes.rs:525`, `speed/main.rs:59`, `speed/installed.rs:76` | the program; in `installed.rs` also Git and hooks | own line |
| `install/main.rs:235` `bare` | shells and Git | own line |
| `cli/drain/quiet.rs:168`, `cli/hook/failing.rs:373` | this test program | own line |
| `cli/drain/commits.rs:37`, `cli/install/squashed.rs:166`, `cli/interrupted.rs:120`, `cli/log.rs:149`, `cli/repair.rs:884`, `:928`, `cli/secrets.rs:135`, `:241` | Git | own line |
| `cli/verify.rs:1304` | shell, runs Git | own line |
| `cli/doctor.rs:393`, `cli/repair.rs:278` | shell, runs the fix that the product printed | own line |
| `cli/doctor.rs:754`, `cli/hook/mod.rs:191`, `cli/install/mod.rs:263`, `cli/processes.rs:66`, `install/main.rs:39` | shell, writes a file | own line |
| `cli/main.rs:261`, `cli/drain/refused.rs:197`, `cli/install/antigravity.rs:485`, `:570`, `cli/install/mod.rs:138` | `cp` | own line |
| `cli/held.rs:143` | shell, waits | own line |
| `cli/processes.rs:575`, `cli/repair.rs:858`, `install/main.rs:101` | `kill` | own line |
| `cli/measure.rs:138` | `uptime` | own line |

**`tests/e2e`**

| Place | Child | How |
|---|---|---|
| `src/sandbox.rs:39` `Env::command` | everything that a sandbox runs: the program, Git, shells, agents' hooks, the second process of `apart.rs` | own line |
| `tests/concurrency.rs:193` | `kill` | own line |
| `tests/transport_spike.rs:1406` | `git --version` | own line |
| `tests/version.rs:8` | `gitregister --version` | own line |

Two kinds of grandchild do not have it, and need none, because they are told the repository with `--git-dir`: the product's Git on its store (`for_store` takes out every `GIT_*` variable), and the `env -i` Git in a script of `tests/e2e/tests/log.rs`. The unit tests under `crates/host/src` that make a directory start no child, so nothing changed there.

## Not done / known gaps
- Not checked: Linux, `nix build`, `scripts/gate full`, and the strict times of the speed test.
- `GIT_CEILING_DIRECTORIES` is a list separated by `:`. With a `:` in the path of the temporary directory it would not work. I did not test that.
- Nothing makes the next new `Command::new` in a test carry the variable (see below).

## Needs a decision
none

## Out-of-scope observations
- A rule in `scripts/qa/forbidden.sh` could ask that each `Command::new` in the three harnesses has `ceiling()`.
- In the last run one directory `gitregister-test-<pid>-0` stayed in `TMPDIR`, with only `register/log` and `register/state/tried` in it. My guess is a background drain that wrote after its test had removed the directory. It is not new: `/private/tmp/nix-shell.*` has the same remains from 15:33 today, before this packet. It is inside the test's own directory.
