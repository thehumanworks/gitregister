PACKET: M4-0-transport-spike
STATUS: done
REQS: none counted. The tests carry the tags REQ-SYNC-005, REQ-SYNC-006, REQ-SYNC-008, REQ-SYNC-009, REQ-NFR-009 and REQ-STORE-004 inside their bodies, where `req-trace.sh` does not count them: they test Git, not gitregister.

The design of D18 works on Git 2.56.1: objects can be fetched into the store and pushed from it, and a session ref is a compare-and-swap, with SHA-1 and SHA-256. But the commands exactly as ARCHITECTURE 5.5 writes them go wrong in the ten situations below. Three of them damage a repository or lose data without an error. Git 2.34.8 does the same in all of them but one, the hooks from the configuration, which it does not have (section "On Git 2.34.8", round 2).

## Surprises

Ordered by how much harm they do. "Test" is the end of the test's name in `tests/e2e/tests/transport_spike.rs`.

1. **A push can break the code repository.** If a `remote.<name>.fetch` covers `refs/register/*` (for example `+refs/register/*:refs/remotes/origin/register/*`, or `+refs/*:refs/all/*`), Git updates the tracking ref in the code repository after the push. The ref names a commit that only the store has. `git log --all` and `git gc` then end with status 128.
   - `push` has no `--refmap=`. Neither `-c remote.origin.fetch=` nor `-c 'remote.origin.fetch=^refs/register/*'` prevents it. The fetch is safe: `--refmap=` works.
   - Test: `fact_02_a_push_writes_a_ref_into_the_code_repository_when_a_fetch_mapping_covers_the_register`.
2. **A push to an `ext::` remote reports success and leaves the remote damaged.** Git passes `GIT_ALTERNATE_OBJECT_DIRECTORIES` on to the program of an `ext::` remote. The remote's Git finds the objects in our store, does not write them, and sets the ref to a commit that it does not have. A fetch from `ext::` fails with status 128, "not our ref".
   - Paths and `file://` are not affected. ARCHITECTURE 9.1 names `ext::` as the stand-in for ssh; it cannot be that.
   - Test: `fact_02_an_ext_remote_gets_the_object_variables_and_breaks`.
3. **In a partial clone the store gets a ledger without its records.** The fetch uses the clone's `blob:none` filter, ends with status 0, and the blobs are missing. The next push fetches the missing parent's blob, and writes it into the code repository.
   - `--no-filter` on the fetch cures both.
   - Tests: `fact_09_in_a_partial_clone_the_filter_applies_to_the_register`, `fact_09_with_no_filter_a_partial_clone_works`.
4. **A fetch leaves out of the store what the code repository already has**, with status 0. Seen with a register file that has the same bytes as a file of the project, and with a ledger that the user had fetched by hand (then the store gets nothing at all).
   - What fills the gap depends on what is shared. The answers are the same on both Gits:

   | The code repository has | `-c fetch.unpackLimit=1` alone | What works |
   |---|---|---|
   | the same file or directory, full clone | **enough** | – |
   | the same file or directory in a commit that the remote knows, **shallow** clone | **not enough**: the remote does not send it | add `-c fetch.negotiationAlgorithm=noop` (offers nothing, so everything is downloaded) |
   | an earlier ledger commit, under one of its refs | not enough: the earlier history is missing | the same |
   | the wanted commit itself | not enough: nothing is asked for | pack it from this machine (below), or `--refetch` with `fetch.unpackLimit=1` from Git 2.36 |

   - For later fetches, `-c fetch.unpackLimit=1 -c core.alternateRefsCommand=true … --negotiation-tip=<the store's last complete ledger commit>` gets the new objects only, also in a shallow clone. Without `core.alternateRefsCommand=true` Git also offers the refs of the code repository, and in a shallow clone the gap is back.
   - Packing from this machine: `GIT_ALTERNATE_OBJECT_DIRECTORIES=<common dir>/objects git --git-dir=<store> pack-objects --revs --stdout`, with the commit on standard input, into `git --git-dir=<store> index-pack --stdin`.
   - Tests: `fact_01_a_fetch_leaves_out_of_the_store_what_the_code_repository_has`, `fact_01_what_fills_the_store_when_the_code_has_the_same_file_or_directory`, `fact_01_what_fills_the_store_when_the_code_has_a_commit_of_the_register`.
5. **`pre-push` is not told about the deletions of `git push --mirror`.** ARCHITECTURE 5.5 says that it "sees the deletions in its input". The hook runs, also for `--dry-run`, but its input has no line for them; when nothing else changes the input is empty. Deletions from `git push <remote> :<ref>` and `--prune` are in it. The warning of REQ-SYNC-006 cannot be built as described.
   - Test: `fact_11_a_mirror_push_deletes_the_register_and_pre_push_is_not_told`.
6. **An empty `core.hooksPath` does not turn off hooks from the configuration** (`hook.<name>.command`, new in Git 2.54). `init` writes such hooks (5.9), so gitregister's own `pre-push` would run for its own ledger push. A configured `reference-transaction` hook also runs during the fetch.
   - `-c hook.pre-push.enabled=false -c hook.reference-transaction.enabled=false` turns them off on 2.56.1. The release notes do not say which version brought these switches.
   - By name, both `-c hook.<name>.enabled=false` and `-c hook.<name>.event=` work on 2.56.1: the named hook does not run, another one for the same event does. I recommend `enabled=false`, which says what it means.
   - Tests: `fact_07_hooks_of_the_configuration_run_all_the_same`, `fact_07_a_hook_of_the_configuration_is_turned_off_by_its_name`.
7. **"The remote moved" has more than one wording.** If the ref changes after the pusher looked, the answer is `[remote rejected] (…)`, the same summary as a hook's refusal. The 50-round race met it without any help. The words are in the table under fact 5.
   - Tests: both of fact 5.
8. **`push.recurseSubmodules=only` makes the push do nothing, with status 0 and the output `Done`.** So status 0 alone does not mean that the ref was pushed. `push.gpgSign=true` and `push.pushOption` stop the push with status 128 when the remote does not offer them.
   - `--no-recurse-submodules`, `--no-signed` and `-c push.pushOption=` take them away.
   - Test: `fact_06_settings_for_pushing_and_fetching_apply_too`.
9. **`ls-remote --exit-code` ends with 0 when the ledger is missing**, if any branch or tag matches. A pattern also matches the end of a name, so a branch called `refs/register/ledger` is listed as `refs/heads/refs/register/ledger`.
   - Test: `fact_10_one_look_shows_the_ledger_the_branches_and_the_tags`.
10. **`fetch.writeCommitGraph=true` writes a commit-graph into the store** that covers commits of the code repository. `git commit-graph verify` in the store then fails. `-c fetch.writeCommitGraph=false` prevents it on both Gits (seen in a script, not in a test).
    - Test: `fact_06_settings_for_pushing_and_fetching_apply_too`.
11. **Without `maintenance.auto=false`, a fetch can remove objects from the store** (round 2, Git 2.56.1). 5.5 turns maintenance off, and that must stay. I left the setting out by mistake in a script: after a few fetches `git maintenance run --auto` ran `repack -d -l` on the store, which drops what the code repository also has. Git 2.34.8 did not do this in the same script.
    - Seen in a script, not in a test: when it starts depends on the number of packs.

## The facts

Every command starts with the same words, written `git …` in the table:

```
GIT_NO_REPLACE_OBJECTS=1 GIT_TERMINAL_PROMPT=0 git --git-dir=<git dir of this worktree> \
  -c core.hooksPath=<empty directory> -c maintenance.auto=false -c gc.auto=0
```

- FETCH is `GIT_OBJECT_DIRECTORY=<store>/objects GIT_ALTERNATE_OBJECT_DIRECTORIES=<common dir>/objects git … fetch --no-write-fetch-head --no-tags --no-recurse-submodules --refmap=`
- PUSH is `GIT_ALTERNATE_OBJECT_DIRECTORIES=<store>/objects git … push --porcelain`
- L is `refs/register/ledger`, S is `refs/register/sessions/<ss>/<id>`. `⇥` is a tab.

A line of `--porcelain` is `<flag>⇥<from>:<to>⇥<summary> (<reason>)`, after a line `To <url>` and before a line `Done`.

| Fact | Holds? | Command | Status and output to recognise |
|---|---|---|---|
| 1. Fetch writes only to the store | Yes for the code repository: files, sizes, times, refs, object count and configuration are the same, and there is no `FETCH_HEAD`. **No** for the store: surprises 3 and 4 | `FETCH origin L` | 0, no output. The remote lacks the ref: 128, `fatal: couldn't find remote ref <name>` |
| 2. Push through an alternate | Yes. **No** with a fetch mapping over the register (surprise 1) or an `ext::` remote (surprise 2) | `PUSH origin <id>:L` | 0. `*` … `[new reference]`; ` ` (a space) … `<old>..<new>`; `=` … `[up to date]` |
| 3. Session ref: create | Yes | `PUSH --force-with-lease=S: origin <id>:S` | 0 `*`. Refused: 1, `!⇥<id>:S⇥[rejected] (stale info)` |
| 3. Session ref: replace | Yes. `receive.denyNonFastForwards` does not stop it | `PUSH --force-with-lease=S:<old> origin <id>:S` | 0 `+` … `(forced update)`. Stale: 1, `[rejected] (stale info)`. Stale, but the remote already has `<id>`: 0 `=` |
| 3. Session ref: delete | Yes. `receive.denyDeletes` does not stop it either: both settings are about branches only | `PUSH --force-with-lease=S:<old> origin :S` | 0, `-⇥:S⇥[deleted]`. Stale, or already gone: 1, `!⇥(delete):S⇥[rejected] (stale info)`. Already gone with an empty lease: 0, `-⇥:S⇥[deleted]` and a warning: `warning: deleting a non-existent ref` from 2.56.1, `warning: Deleting a non-existent ref.` from 2.34.8 |
| 4. Ledger push, remote moved | Yes | `PUSH origin <id>:L` | 1, `[rejected] (fetch first)` when the pusher lacks the remote's commit, `[rejected] (non-fast-forward)` when it has it. With a lease: `[rejected] (stale info)` |
| 4. Ledger push, a hook refuses | Yes | the same | 1, `[remote rejected] (pre-receive hook declined)`, or `(hook declined)` from `update`. Hidden refs: `(deny updating a hidden ref)` |
| 4. The remote does not exist | Yes | the same, also FETCH and `ls-remote` | 128, nothing on standard output, `fatal: … does not appear to be a git repository` |
| 5. Two clones race | Yes: 50 rounds, one winner each, and the loser's merge wins next. **More words** than expected (surprise 7) | two PUSH at once | Loser: 1, as in fact 4, or `[remote rejected]` with `(incorrect old value provided)`, `(reference already exists)` on create, `(reference does not exist)` after a deletion |
| 6. URL rewrites, conditional include | Yes | `PUSH origin <id>:L` | `To <url>` names the URL in use. `git remote get-url --all` and `--push --all` show the same URLs |
| 6. Two push URLs | Yes, both receive. One refuses: the other still has the commit. One does not exist: those after it are not tried | the same | One `To` block for each URL. 1 when one refuses, 128 when one does not exist, even if an earlier one was updated |
| 6. Per-worktree configuration | Yes. `pushurl` replaces. `url` **adds**: with a second `remote.origin.url` in the worktree, `get-url` lists both, the shared one first | the same, in the linked worktree | as above |
| 7. Hooks are off | Yes for hook files. **No** for hooks from the configuration (surprise 6). On the remote all run: `pre-receive`, `update`, `reference-transaction`, `post-receive`, `post-update` | FETCH, PUSH | – |
| 8. Linked worktree | Yes | the same, `--git-dir` is the worktree's | as in facts 1 to 3 |
| 9. Partial clone | **Only with `--no-filter`** (surprise 3). Then there is no lazy fetch | `FETCH --no-filter origin L` | 0, no output |
| 9. Shallow clone | Yes: `shallow` is unchanged, the store gets the whole ledger history and no `shallow` file. **No** for a file that the code has too (surprise 4) | `FETCH origin L` | 0, no output |
| 10. `ls-remote` | Yes, with the two traps of surprise 9 | `git … ls-remote --exit-code origin L 'refs/heads/*' 'refs/tags/*'` | 0, `<id>⇥<ref>` sorted by name, and `<id>⇥refs/tags/v1^{}` after an annotated tag. 2 and no output when nothing at all matches |
| 11. Mirror push | The refs are listed for deletion. **`pre-push` is not told** (surprise 5) | `git push --mirror --dry-run --porcelain origin` | 0, `-⇥:L⇥[deleted]`. `pre-push` gets its arguments and no line for the deletions |
| 12. SHA-256 | Yes, facts 1 to 3 | as in facts 1 to 3 | the same |
| 13. Old Git | Yes: every fact was run on 2.34.8 too. The differences are in the section "On Git 2.34.8" | `GITREGISTER_TEST_OLD_GIT=<absolute path>` | – |

Also for the product:
- `extensions.partialClone` must stay unset in the store. With it, a read of a missing object tries to fetch from a remote that the store does not know. The transport commands do not read the store's configuration.
- A lease replaces the fast-forward check. With the right old value, Git accepts a ledger that drops the history.

## On Git 2.34.8

Run with `/nix/store/7qg5a4lb86f22gn0aan6fbdbxc6z3g5w-git-old-2.34.8/bin/git` on both ends. The assertions are the same for both Gits, except in the rows with a difference.

| Fact | On 2.34.8 |
|---|---|
| 1, 2, 4, 6, 8, 9, 10, 11 | The same status, porcelain lines and effects, the surprises included |
| 1. `--refetch` | Unknown: status 129, `unknown option`. Nothing is fetched. The other ways of surprise 4 work |
| 3, 12. Compare-and-swap, facts 1 to 3 with SHA-256 | The same, `--force-with-lease=S:` with an empty expected value included. Only the warning for deleting a ref that is gone has a capital letter |
| 5. The remote moves during the push | **Seen: `[remote rejected] (failed to update ref)`**, for creating, replacing and deleting alike. The three newer wordings did not appear. A push that comes late reads `(fetch first)`, as on 2.56.1 |
| 7. Hook files | The same: off here, all run on the remote |
| 7. Hooks from the configuration | They do not exist: `git hook` is not a command, and `hook.*` settings do nothing. `-c hook.<name>.enabled=false`, `-c hook.<name>.event=` and the two `hook.<event>.enabled=false` do no harm: status 0, no message, the ref is pushed |

These options behave the same on both: `--no-filter`, `-c fetch.unpackLimit=1`, `-c fetch.negotiationAlgorithm=noop`, `-c core.alternateRefsCommand=true`, `--negotiation-tip`, `--no-recurse-submodules` and `--no-signed` on the push, `-c push.pushOption=`.
## What changed

- `tests/e2e/tests/transport_spike.rs` (new): 27 tests, named after the facts. Three are from round 2: two for fact 1, one for fact 7.
- `tests/e2e/src/transport.rs` (new): the commands of 5.5, two clones with stores, the reader of `--porcelain`, the old-Git switch.
- `tests/e2e/src/sandbox.rs`: `Sandbox::plain`, a sandbox without `gitregister`, so the packet's command works before anything is built. `Sandbox::new` does the same as before.
- `tests/e2e/src/lib.rs`: names the new module.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final test files). It leaves out `tests/e2e`, so also:
  - `nix develop -c cargo test -p e2e --test transport_spike` on the final test files: 27 passed, three times in a row (69 to 99 s).
  - The same with `GITREGISTER_TEST_OLD_GIT` naming Git 2.34.8, so with both Gits: 27 passed, three times in a row (146 to 165 s).
  - The packet's command needs no built `gitregister`: runs of round 1 used a build directory without it.
  - The whole `e2e` package passed in round 1. In round 2 I ran only the spike; no file that other tests use changed, except that `transport.rs` now also exports `LEDGER_FORMAT`.
- not run: `scripts/gate full`, `nix build`, `nix flake check`.
- tests added: the 27 tests `fact_01_…` to `fact_13_…` in `transport_spike.rs`
- mutation check: there is no implementation, so in round 1 I broke the commands in `transport.rs` one at a time and restored them. Each of these made at least one test fail (fact 5 was left out of these runs):
  - no `GIT_OBJECT_DIRECTORY`; no alternate on the push; `--force` in place of the lease
  - no `--refmap=` (only the fetch-mapping test of fact 2 catches it); no `--no-write-fetch-head`
  - no `core.hooksPath` (`fact_07_hooks_of_the_code_repository_do_not_run`)
  - no `--no-tags`: no test failed at first. I added a new tag on the remote to `fact_06_settings_for_pushing_and_fetching_apply_too`, which now catches it.
- verification: not a V packet.

## Not done / known gaps

- **ssh and http(s) were not run** (out of scope). That Git clears the object variables for ssh is therefore not shown here. The guard also refused a local stand-in for ssh, and I left it out.
- **`--no-verify` for the push was not examined.** The guard refuses the option. My first command was blocked for it; it also held a second spelling, split with quotes, that the check would have missed. I removed both.
- The effect of `--no-recurse-submodules` on the fetch has no test with a real submodule.
- Remotes with the reftable format were not tried.

## Needs a decision

1. **Fetch mappings over `refs/register/*` (surprise 1).** I recommend that `share` and `sync` refuse such a remote, as they refuse a mirror, and name the setting. The other way, deleting the tracking ref after each push, writes to the code repository and leaves it broken if the process dies in between.
2. **The warning for mirror pushes (surprise 5).** REQ-SYNC-006 asks for it, and the hook's input cannot give it. I recommend that `pre-push` warns when `remote.<name>.mirror` is set, or when the command line of the parent process has `--mirror` (the host already runs `ps`), and that the next `sync` reports the missing ledger. I tried neither. Otherwise the requirement has to change.
3. **Objects that the code repository already has (surprise 4).** I recommend for every fetch:
   - `-c fetch.unpackLimit=1 -c core.alternateRefsCommand=true`, with `--negotiation-tip=<the store's last complete ledger commit>`, or `-c fetch.negotiationAlgorithm=noop` when there is none.
   - Then check that the store alone has every object (`rev-list --objects` in the store ends with 128 if not). In what I tried, a gap is then left only when the code repository has the wanted commit itself; fill it by packing from this machine.
   - This works on both Gits and needs no `--refetch`.
4. **How to tell that the remote moved (surprise 7).** I recommend not to rely on the words: after any `!` line, run `ls-remote` and compare with the expected value. Changed means moved, the same means refused. This needs no list of words for each Git version.
5. **Options to add to 5.5.** Fetch: `--no-filter`, `-c fetch.writeCommitGraph=false`. Push: `--no-recurse-submodules`, `--no-signed`, `-c push.pushOption=`. Both: the two `hook.<event>.enabled=false` settings, and `hook.gitregister-<name>.enabled=false` for our own hooks. And: a push counts as done only when its line has the flag ` `, `+`, `*`, `-` or `=`. Clearing `push.pushOption` and the signature departs from "exactly as the user's own pushes", so that part is yours to decide.
6. **`ext::` remotes (surprise 2).** I recommend that `share` refuses them, because a push damages the remote silently, and that 9.1 gets another stand-in for ssh.
7. **Several push URLs.** They can drift apart, and only the fetch URL is ever looked at. I recommend to report the result for each URL and to call a sync incomplete when one failed.

## Out-of-scope observations

- `includeIf "gitdir:<path>/.git/"` does not match the repository itself; `gitdir:<path>/` does. That is relevant only for documentation examples.
- Without the old Git the spike takes from 46 s to about 100 s on this busy machine, most of it the 50 rounds of the race.
