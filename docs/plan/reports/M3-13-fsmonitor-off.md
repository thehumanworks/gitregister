PACKET: M3-13-fsmonitor-off
STATUS: done
REQS: REQ-STORE-004, REQ-CAPTURE-008, REQ-NFR-003

## What changed
- `crates/host/src/environment.rs`: every Git command on a repository (code, transport, store, store with the objects of both, the kept-open reader, the `init` of the store) gets `GIT_CONFIG_COUNT=1`, `GIT_CONFIG_KEY_0=core.fsmonitor`, `GIT_CONFIG_VALUE_0=false`. The caller's `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>` are now removed as well; until now only the count was, which left them without effect. No command form changed.
- `crates/host/tests/transport/environment.rs`: two tests, with both Gits.
- `tests/e2e/tests/monitor.rs` (new, `git add -N`): two tests, with both Gits.

Not every child has the setting:
- Finding the repository (`git version`, `rev-parse`) keeps the caller's environment, as §7.1 says. It loads no index: no monitor ran with either Git, and a test holds that.
- `Host::run` and the detached `gitregister` do not get it. My first version gave it to them, and the existing test `another_program_gets_the_given_environment_without_the_repository` failed. That test is right: `run` is for programs that start a Git of their own. The one Git that goes through `run` is doctor's `git version`, which loads no index.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, once, on the final code)
- e2e package: all tests pass, after `cargo build --workspace`
- tests added, by acceptance point:
  1. `the_monitor_program_of_the_user_runs_for_their_own_git_alone` (e2e). The program notes whether gitregister started the Git that ran it, because the user's own `git commit` runs it too. Looked at after a commit that the background drain handled, and after `show`, `log`, `sessions`, `verify`, `status`, `doctor`, each with events that waited. Seen failing before the change with 2.56.1, on the drain's `diff-tree`, and with 2.34.8 (there my output did not show which command it was; `diff-tree` alone runs the program with that Git too, see the table).
  2. `no_daemon_of_git_is_started` (e2e). Seen failing before the change with 2.56.1 (`fsmonitor--daemon` and `fsmonitor--daemon.ipc` in `.git`). With 2.34.8 it cannot fail, because that Git has no daemon here. A guard stops the daemon also when the test fails.
  3. `every_git_is_told_to_start_no_monitor` (host): the variables of each call, for 13 subcommands, with three settings of the caller. `the_monitor_of_the_user_does_not_run` (host): by effect, for four commands that load the index, and for the search. Both seen failing before the change with 2.56.1; a failure ends the test before the turn of 2.34.8.
  4. Times: see the gaps.
- mutation check, each line broken alone and put back; `every_git_is_told_to_start_no_monitor` failed each time:
  - `.envs(NO_MONITOR)` out of `for_store`
  - `.envs(NO_MONITOR)` out of `for_code` (`the_monitor_of_the_user_does_not_run` failed too)
  - the caller's other pairs kept
  - the value `true` in place of `false`
- processes: only the three old entries of `/opt/homebrew/bin/git` are left; no daemon of mine.

### Design point 2: would the store or the transport have loaded an index?
Tried without the variables, in the forms of today, with the monitor set in the configuration of the repository itself:

| Command | 2.56.1 | 2.34.8 |
|---|---|---|
| transport: look, fetch, push | no | no |
| store: `rev-list`, `ls-tree`, `update-ref`, `count-objects` | no | no |
| store: `gc` | no | **runs it** |
| code: `diff-tree`, `rev-parse :f`, `cat-file -e :f`, `rev-list --indexed-objects` | **runs it** | **runs it** |
| code: `rev-list`, `cat-file --batch-check`, `ls-tree`, `for-each-ref`, `merge-base`, `config`, `log -g` as in §7.1 | no | no |

The `gc` of the store would need the setting in the store's own configuration, because store commands do not read the user's. So the drain's `diff-tree` was the real defect. A plain `git fetch origin` does run the monitor; our form does not.

### Design point 3: what a program of the user's inherits
A program of the user's can run in transport commands only. Local hooks are off there, and no form for the code repository or the store runs a filter, a text conversion or a hook.

| Program | Sees `core.fsmonitor=false`? |
|---|---|
| credential helper (tried with `git credential approve`), remote helper `git-remote-<x>`, `gpg.program` when `push.gpgSign` is set | yes, both Gits |
| program at the other end of a local remote: `uploadpack`, hooks of that remote | no, both Gits: Git drops the count |
| ssh, `core.askPass`, `core.gitProxy` | not tried |

I judged that this does not matter, so I went on. A `git` that such a helper runs in the user's repository gives the same answers without the monitor. The most it changes: `git status` with 2.56.1 took the monitor's data out of the index, and the user's next `git status` put it back and was right (2.34.8 left it there). These programs already inherit our `-c` settings, such as `core.hooksPath=/dev/null`, which weigh more.

## Not done / known gaps
- The 20 ms bound of the hooks was not checked: the load of the machine was about 40, and the speed test asserts times only when told to. Unchanged and changed code, in turns under that load, show no growth beyond the noise (medians, `post-commit` with a marker: 20.4 and 23.2 ms before, 19.1 and 22.2 after; `prepare-commit-msg` without one: 4.3 and 6.8 before, 3.0 and 4.9 after).
- ssh, `core.askPass` and `core.gitProxy`: the guard for network commands refused my trial with a stand-in for ssh, so I left them out. From memory of Git's source, ssh is started on the same path as `uploadpack` and would not see the setting.
- The fake host builds no environment, so there is nothing to check there. Acceptance 3 is tested on the real host.
- The check that a daemon can start at all runs on macOS only.

## Needs a decision
none. For your information: §7.1 says "in every Git command", and also that finding the repository keeps the environment as it is. I followed the second for those two calls.

## Out-of-scope observations
- With `push.gpgSign=true` and a remote that takes signed pushes, our push runs the user's `gpg.program`, and fails when that fails (status 128, both Gits). In a background sync it could wait for a passphrase. `--no-signed` in the push form would stop it; that is a change of the form and needs the specification.
