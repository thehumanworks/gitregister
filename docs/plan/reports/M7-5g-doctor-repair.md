PACKET: M7-5g-doctor-repair
STATUS: partial (item 5 is left; everything else is closed)
REQS: REQ-INST-003, REQ-INST-005, REQ-INST-006 (new tests); REQ-PRIV-002 (item 81, a test that was there)

## The items

| Item | Result |
|---|---|
| 8, one function for shell quoting | Was done already (D101): `doctor` and `repair` both quote with `shell::quoted`. Nothing changed |
| 6, a ref file without an object ID | Was done already (D101). Tried again with a ref of others, the ledger, a session and a temporary ref: each line says what to do, or the ref is removed |
| 135, the pieces of a deleted register | Done |
| 118, "sessions all valid" beside refs that cannot be read | Done, and the same for "captures none was half done" |
| 54, the fixes of `doctor` and the options of the installation | It was so, and is changed |
| 52, `lock.wait` and `enabled = false` elsewhere | Done |
| 81, a test for step 6 | Was there already, from M4-4a: `purge::arrived::records_that_the_own_sync_brought_name_their_remote`. Shown to turn red |
| 5, the `.keep` file of a killed fetch | Left. It needs a change of the specification and of `crates/host` (below) |

**135.** Over the pieces `doctor` said "is not a Git repository" and "move … to another place". It now says "what is left of a deleted register is in the way, in …", with the fix "'gitregister uninstall --delete-data' removes it; then run 'gitregister init'". It asks `place::in_the_way`, the function that stops `init` and `share`. The words are written a second time in `doctor/checks.rs`, because `place.rs` gives one sentence with "so nothing was changed" in it; the test compares both with what `init` prints.

**118.** With a `HEAD` of garbage in the store both steps now say "not looked at, because the refs of the store cannot be read". What remains, and status 2, are as before.

**54.** Tried with the binary from before: after `init --no-agents`, with one hook file gone, the fix `gitregister init` created the hooks of Claude Code and Codex. After `init --hooks config` it moved all hooks into files. Now:

- `--no-agents`, or `--agent <name>` for each agent that has our hooks, is added when a plain `init` would install for others. The line of an agent without hooks has a fix that adds that agent and no other.
- `--hooks config` is added when our hooks are in the configuration and a plain `init` would move them to files. `--hooks files` is added in the opposite case, and only when `init` can put all four right there.
- Where the repository has nothing of our Git hooks, somebody installs for the first time, and the fix stays `gitregister init`.
- The fixes for a store that has to be replaced and for a program that is gone carry the same options.
- The second half of the item (a path with an invisible character) was done already: `shell::quoted` prints such a path in a form that a shell turns back into the same bytes.

**52.** The line `lock` is a warning when `register/lock.wait` is a link, a directory or anything else that is no regular file. It is not said on a file system without locks, where nobody gives that sign. A hook that is whole in the repository's configuration and that another file switches off is now "not in effect", with the key and the file. The fix is `git config --file '<file>' --unset-all <key>`, because `init` does not change that file. Before, `doctor` said "all 4 in …" while a commit left no event.

**5.** `git fetch` writes "fetch-pack <pid> on <host>" into its `.keep` file. `doctor`, `repair` and the writers count only one with the content "fast-import" (`KEPT_BY_IMPORT` in `crates/host/src/store_io/leftovers.rs`). Tried: `doctor` says "none" and the file stays. ARCHITECTURE section 5.1 says so on purpose: "a `.keep` file of anybody else stays until a removal". A purge removes every `.keep` file first (section 5.6). The `index-pack` of a killed fetch can also still be at work (D51), so taking its file away is a new step of the model `store`.

## What changed

- `crates/cli/src/doctor/checks.rs`, `facts.rs`, `doctor.rs`: the pieces, the place of the sign, the options in the fixes of the line `store`.
- `crates/cli/src/doctor/hooks.rs`, `hooks/fix.rs` (new), `hooks/switch.rs` (new): the command with its options, and the key that switches a hook off.
- `crates/cli/src/repair/captures.rs`: the two steps without refs.
- Tests: `crates/cli/tests/cli/doctor.rs`, `install/doctor.rs`, `repair/reading.rs`.
- Tests whose expected fix changed with item 54, each to the command with the options of that installation: `install/doctor.rs` (`doctor_names_each_hook_that_is_not_in_effect`), `install/by_hand.rs` (three tests), `install/sections.rs` (`doctor_names_an_event_without_its_command`), `install/shared.rs` (`a_hook_that_the_shared_directory_lacks_goes_into_the_configuration`). No other assertion of them changed.

The two new files are not tracked yet, so `nix build` does not see them until they are staged.

## Evidence

- tests that failed first, with the code from before (7 of 7 for the reason of their item):
  - 135: `doctor::over_the_pieces_of_a_deleted_register_it_says_what_init_says`
  - 118: `repair::reading::where_the_refs_cannot_be_read_no_session_is_called_valid`
  - 54: `install::doctor::a_fix_installs_only_what_this_installation_has`, `the_fix_for_an_agent_adds_that_agent_alone`, `a_fix_leaves_lines_beside_somebodys_hook`
  - 52: `doctor::what_is_in_the_place_of_the_sign_of_a_waiting_command_is_named`, `install::doctor::a_hook_that_is_switched_off_elsewhere_is_named`
- a test that passed from the start and guards 52: `install::doctor::the_switch_of_the_configuration_says_nothing_of_a_file`
- gate: `scripts/gate fast` on the final code: `RESULT: PASS`, every step ok, `install::rewritten::a_squash_has_the_links_of_all` among them. That test failed once in an earlier run of my own (the known race of the drain).
- end-to-end, on the final code, all passed: `verify_repair` 18, `purge` 1, `commands` 27, `capture` 25, `repositories` 13, `footprint` 9, `concurrency` 13, `commit_during_uninstall` 2. The other targets were not run.
- by hand with the binary from before and the new one, Git 2.56.1: items 5, 6, 52, 54, 118 and 135, each in a repository of its own.
- mutation check, each line broken and put back:

| Broken | Red |
|---|---|
| `facts.rs`: the pieces are not told apart | `over_the_pieces_…` |
| `facts.rs`: a directory, and in another run a link, is no reason | `what_is_in_the_place_of_the_sign_…` |
| `checks.rs`: `lock.wait` is named without locks too | the same |
| `captures.rs`: the line for sessions, and in another run the one for captures, without `NO_REFS` | `where_the_refs_cannot_be_read_…` |
| `fix.rs`: no `--no-agents`; no `--hooks config` | `a_fix_installs_only_…` |
| `fix.rs`: no `--hooks files`; it is given although files cannot be had | `a_fix_leaves_lines_beside_somebodys_hook` |
| `fix.rs`: the agent of the line is not added | `the_fix_for_an_agent_…` |
| `fix.rs`: a first installation gets options | `doctor_says_which_way_the_hooks_are_installed` |
| `switch.rs`: every value switches off; the path is not quoted for a shell | `a_hook_that_is_switched_off_elsewhere_…` |
| 81, `sync/taken.rs` (for the trial only, the file is unchanged): records that come back write no file | `records_that_the_own_sync_brought_…`, and five others of `purge::arrived` |

One mutation run was stopped at a time limit and left its broken lines in place. They were put back, all sources were compared with a saved copy after the repeated run, and the gate and the end-to-end tests ran after that.

## Sentences for the specification

- §5.9, after "`doctor` has a check for each": "The `init` that `doctor` names as a fix keeps what the installation has: it has `--no-agents`, or `--agent` for each agent with our hooks, where a plain `init` would install for others, and `--hooks config` or `--hooks files` where a plain `init` would move the Git hooks. The fix for an agent without our hooks adds that one. In a repository without any Git hook of ours it is a plain `init`."
- §5.9, the same place: "A hook in the repository's configuration that another configuration file switches off (`hook.gitregister-<name>.enabled` is false) is not in effect. `doctor` names the key, the file and the Git command that removes it; `init` does not change that file."
- §5.9, on the pieces of a deleted register: "`doctor` gives the advice of `init` there."
- §7.2, the row of `lock.wait`: "`doctor` warns of it and says to move it away."
- §5.1, "The order of `repair`": "When the refs cannot be read, the steps for captures and sessions say that they were not looked at."
- For item 5, if it is wanted: a rule in §5.1 for a `.keep` file that `git fetch` wrote, after a round of the model `store`.

## Not done / known gaps

- Item 5, as above.
- The path of `lock.wait` is written a second time in `doctor/facts.rs`, because `place.rs`, which has it, is not in the packet's list.
- A `hook.gitregister-<name>.enabled` that is no boolean is not mentioned. Git 2.56.1 lists the hook as active then (`git hook list`).

## Needs a decision

Item 5: accept that such a file stays until a purge (my recommendation, since `repack.packKeptObjects=true` packs what it keeps, and nothing is lost), or give it to a packet with a round of the model.

## Out-of-scope observations

- `init` itself still says "then run 'gitregister init' again" and `'gitregister init --hooks files --shared-hooks'` without the options for the agents. The words are in `place.rs`, `init.rs` and `install/git_hooks.rs`.
- From reading only: in a bare repository the fix for an agent's damaged hooks is a plain `init`, which installs no hooks there; only `init --agent <name>` does.
- `repair` says "captures none was half done" also when the refs can be read and the ledger cannot, and "1 session not valid" when the sessions cannot be read at all.
- `verify/signatures.rs` has a quoting function of its own (`in_quotes`) beside `shell::quoted`.
