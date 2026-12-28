PACKET: M7-5b-resolve-forge-tests
STATUS: partial (step 1, point 0 alone; the other points were not started)
REQS: REQ-FORGE-005, REQ-NFR-006

## What changed (point 0, item 65)

A token no longer goes to a host because a setting without a host says so. `register.<remote>.forge` says the forge of one remote. `register.forge` as `github` or `gitlab` holds only while the remotes name one host that is not public.

- `crates/core/src/forge.rs`: the new function `Project::of_remote` takes the whole decision, from the URL, what the configuration says (`Said`), the servers of the pipeline and the fetch URLs of all remotes. It asks for those URLs only when `register.forge` would decide. `Project::find` now takes the server of the pipeline before the setting; until now the setting came first.
- `crates/cli/src/config.rs`: one read gives both keys. The key of the remote comes first; both count from the same places. `ConfigError::Unusable` has its key as a `String` now, because the name of the remote is in it.
- `crates/cli/src/forge.rs`: it reads the fetch URLs of all remotes, and has the new refusal. The rewriting by `insteadOf` is the function that the transport uses. Remotes with a name that gitregister does not take (`a/b`) are read too.
- `crates/cli/src/forge/ask.rs`: the sentence about an answer that is not understood names the new key, because that one always decides for another host.
- `crates/cli/src/table.rs`: one sentence of the help page of `forge`.
- `crates/core/tests/forge.rs`, `tests/e2e/tests/forge.rs`, `tests/e2e/src/forge.rs`: the tests, and two small helpers of the stand-in.

One expectation of an existing test changed, because the packet says so: in `the_server_of_a_pipeline_is_known` a setting no longer changes the host that a pipeline names.

## Sentences for the specification

ARCHITECTURE section 4.5, the table of the configuration, in place of the line of `register.forge`:

> | `register.<remote>.forge` | detected | `github`, `gitlab`, `none`: the forge of that remote's host. It comes before `register.forge` (REQ-FORGE-005) |
> | `register.forge` | detected | The same for every remote. `github` and `gitlab` hold only while the remotes name one host that is not public |

ARCHITECTURE section 5.11, "Which forge". In place of the text from "The host of the remote's fetch URL decides first" up to and including "status 2, also when a later value follows that does not count; only a later value that counts covers it. Among the values that count the last one in Git's order holds, so the repository's own `github` comes after a user's `none`.":

> The host of the remote's fetch URL decides first: `github.com` is GitHub and `gitlab.com` is GitLab (without a port or with the usual one), and a host that the pipeline names as its server is that server's product (below). No setting changes these, so that the token of one forge is never sent to the other; only `none` switches the forge commands off there too. For any other host the configuration decides, by two keys with the values `github`, `gitlab` and `none`. `register.<remote>.forge` is about the host of that remote and comes first: when it says something that counts, `register.forge` is not looked at, neither its `none` nor a value that is wrong. For both, `github` and `gitlab` count only from the repository's own configuration: a value in the user's or the system's configuration would hold for every clone and send a token to the host of each, so from there only `none` counts, and a `github` or `gitlab` from there changes nothing: it does not take away a `none` that was read before it. A value that is none of the three words is an error wherever it stands, status 2, also when a later value of the same key follows that does not count; only a later value that counts covers it. The key of another remote is not looked at. Among the values of one key that count the last one in Git's order holds, so the repository's own `github` comes after a user's `none`.

In place of the sentence that begins "The setting names no host: it holds for every remote of the clone":

> `register.forge` names no host. So as `github` or `gitlab` it holds only while the fetch URLs of all remotes, as Git resolves them (after `insteadOf`), name one host that is not public. With more than one, a run that would use it ends with status 2 before anything is asked, and the message names the hosts and the command that sets `register.<remote>.forge` (DECISIONS D100). A run for a public host or for the server of the pipeline does not use it and is not refused. All URLs of a remote count, also those of a remote that has a key of its own, and the server of a pipeline counts as a host that is not public. A URL without a host that can be asked (a path, `file://`, a remote helper) does not count. Two ports of one host of the web are two servers; an address of ssh says nothing of a port and stands for the host with the usual one. The name that an ssh configuration gives a host is a host of its own here. The invariant: a token goes to a host only if that host is public, is the pipeline's, or is named by a setting that holds.

"Another host is taken for a forge without `register.forge` only when the pipeline's own environment names it": "without `register.forge`" becomes "without a setting". For a host that both variables name the setting decides, as before. "The command then ends with status 2 and names `register.forge`" becomes "and names the key to set: `register.forge` when there is one remote, else `register.<remote>.forge`".

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`). The first run failed on `table::every_help_fits_on_a_screen`, because my sentence made the help of `forge` one line too long; I shortened the sentence, and the second run is the one that passed.
- tests added: `a_setting_without_a_host_holds_for_one_host` and `a_token_goes_only_to_a_host_that_somebody_named` (the invariant as a property, 20,000 cases) in `crates/core/tests/forge.rs`; `the_key_of_the_remote_comes_first` in `crates/cli/src/config.rs`; `one_setting_does_not_hold_for_two_hosts`, `one_setting_holds_while_there_is_one_host_of_ones_own`, `the_setting_of_a_remote_comes_first` and `no_setting_changes_a_host_that_is_known` in `tests/e2e/tests/forge.rs`, with `gh`, `glab` and `curl` as stand-ins.
- red first: before the change three of the four end-to-end tests failed. `one_setting_does_not_hold_for_two_hosts` failed because the command ended with status 0 after it had asked. `one_setting_holds_while_there_is_one_host_of_ones_own` passed before and after: it guards against refusing too much. The tests in core and in `config.rs` use the new interface, so they were never run against the old code.
- end-to-end targets `forge` (32 tests) and `forge_comment` (43 tests) pass, run after the last change.
- mutation check, each put back afterwards:
  - `hosts.len() > 1` as `> 2` in `Project::of_remote`: both new core tests fail.
  - the setting before the pipeline in `Project::find`: the same two and `the_server_of_a_pipeline_is_known` fail.
  - the `url.` entries left out in `fetch_urls` of `crates/cli/src/forge.rs`: `one_setting_does_not_hold_for_two_hosts` fails.
- by hand: the built binary with a stand-in `glab` and two remotes on `code.test` and `else.test`. It asked neither host while `register.forge` alone was set, and only `else.test` after `register.mirror.forge` was set for that remote.

## Not done / known gaps
- Points 1 to 9 of the packet are not started.
- `register.<remote>.forge` stays when the URL of that remote is changed to another host, and then holds for the new host. The decision has it so.
- `git remote rename` does not move the key, as with the other keys of a remote.

## Needs a decision
None. Two readings that I took are in the sentences above: a remote with a key of its own still counts for `register.forge` ("all remotes" in the packet), and so does the server of the pipeline.

## Out-of-scope observations
- Two sentences in `crates/host/src/forge.rs` (an answer or headers that are too large) say "Check with register.forge that this host is the forge it is taken for". They should name `register.<remote>.forge` too. The packet does not allow that crate.
- A clone with a company forge and an ssh alias for a public one (`github.com-work`) now needs `register.<remote>.forge`, because the alias is a host that is not public. This can be common; the message says what to run.
