PACKET: M5-9-forge-sync (round 3)
STATUS: done
REQS: REQ-FORGE-005, REQ-LINEAGE-004, REQ-PRIV-001, REQ-NFR-006, REQ-NFR-008, REQ-STORE-007, REQ-STORE-004, REQ-INST-005

All five points are built and tested against stand-ins. Nothing was tried on a real forge. Rounds 2 and 1 are below; where they differ, the later one counts.

## What changed

1. **`register.forge` of the user or the system** (`crates/cli/src/config.rs`): a `github` or `gitlab` there leaves what was found before it, so a `none` stays. The repository's own later value still wins.
   - The help now says: "The value 'none' switches the forge commands off, also from your own configuration; the setting of the repository itself comes last."
   - I also changed the refusal for `none`. It advised setting the value to `github`, which does nothing in the user's configuration. It now says to remove it there, or to use `git config --local`.
   - One consequence: a later value that does not count no longer covers an unusable one either. System `nonsense`, user `github` is an error; before, it was ignored.
2. **`GITHUB_TOKEN`** (`crates/host/src/forge.rs`) goes to github.com only when `GITHUB_SERVER_URL` is unset or names github.com. Otherwise the refusal names `GH_TOKEN` alone. An empty variable counts as unset. A value that names no server is not github.com, so the token stays here.
3. **`GITHUB_SERVER_URL`** (`crates/core/src/forge.rs`) is read only as `https://` or `http://` with a host, both for which forge a host is and for the token. An unusual port stays part of the host.
4. **Whether the project is there** (`read_project` in `crates/core/src/forge/question.rs`, `crates/cli/src/forge/ask.rs`): the body must be an object with a number as `id`, else status 2. Two details differ from your text:
   - It is checked for every answer, not only for one without a printed status. A page of HTML with status 200 shows no project either.
   - The words are "gave an answer that gitregister does not understand", because the program did end well. "Gave no answer" stays for a program that failed.
5. **The look under the lock**: the harness reaches it, and no product code changed. The new `crates/cli/tests/cli/forge.rs` takes the real lock at the last question. While `forge sync` waits for it, the holder writes the link and lets go. The commit then counts in `alreadyLinked`. For this the test machine in `disturbed.rs` can now answer for a forge.

## Changed expectations

| Test | Before | Now |
|---|---|---|
| `the_forge_of_a_host_is_set_in_the_repository` (`config.rs`), system `none`, user `github` | nothing set | `none` |
| `curl_gets_the_token_on_its_standard_input` (host), github.com with only `GITHUB_TOKEN` and another server | the token is sent | that case is a refusal in `it_says_which_program_or_token_is_missing`; in its place stand `GH_TOKEN` with another server, and `GITHUB_TOKEN` with github.com as the server |
| three e2e tests whose stand-in answered `{}` for the project | accepted | the stand-in gives an `id` |

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, no skip), run on the final code. Only this report changed afterwards.
- end-to-end file `forge` on the final code: 28 passed, none failed. I did not run the rest of the end-to-end package in this round.
- tests first: the new tests for 1 to 4 were red before the code. The one for 5 was green at once, as the behaviour was there; the break below shows that it tests it.
- mutation check, each put back (checksums equal afterwards):

| Broken | Caught by |
|---|---|
| 1: a value that does not count takes a `none` back | `the_forge_of_a_host_is_set_in_the_repository`, `the_forge_is_one_of_three_words`; e2e `the_setting_counts_only_where_it_sends_no_token_astray` |
| 2: `GITHUB_TOKEN` to github.com whatever the server is | `it_says_which_program_or_token_is_missing` (host); e2e `the_token_of_another_server_does_not_go_to_the_public_host` |
| 3: an address without a protocol names a server | `the_server_of_a_pipeline_is_known` (core); e2e `a_server_is_named_by_an_address_of_the_web` and the one of 2 |
| 4: any body shows the project | e2e `an_answer_that_is_no_project_shows_none` |
| 5: the ledger looked at after the questions and before the lock | `a_commit_that_is_linked_while_the_lock_is_waited_for_is_left_as_it_is`. All 28 e2e tests stayed green, as the auditor found |

## Not done / known gaps
- When nothing new was found there is no second look. A commit that was linked meanwhile is then shown as unlinked in that one answer. Nothing wrong is written.
- The setting holds for every remote of the clone that is not on a public host.
- Not verified: real `gh`, `glab` and `curl`, and that both forges give the project a number as `id`, which I took from your message.
- The gaps of round 2 stay.

## Needs a decision
None.

## Out-of-scope observations
- `crates/cli/tests/cli/forge.rs` is new and not tracked yet; `nix build` and `nix flake check` do not see it until it is staged.

---

# Round 2

PACKET: M5-9-forge-sync (round 2)
STATUS: done
REQS: REQ-FORGE-005, REQ-LINEAGE-004, REQ-PRIV-001, REQ-NFR-006, REQ-NFR-008, REQ-STORE-007, REQ-STORE-004, REQ-INST-005

"Done" means: built and tested against stand-ins. Nothing was tried on a real forge. The API facts are those you read in the forges' documentation (links below); I read no page myself.

Where this report and that of round 1 below differ, this one counts.

## What changed: the audit's points 1 to 7

"Broke" is the line I broke by hand; the test named was red with it, and the line was put back. Tests are in `tests/e2e/tests/forge.rs` unless another file is named.

**1. The parent is not known.** 404, 409 or 422 for the parent: no origin is taken, nothing is recorded for that commit, the other commits go on, status 0. The JSON note is `way of merging is not known`; the text says why and to run the command again later. `[]` still means squash; any other status ends the command.
- Test: `what_github_cannot_say_of_a_merge_is_not_guessed` (each of the three statuses and `[]`, for a three-commit rebase and a three-commit squash).
- Broke: `is_unclear = true` made `false` (`ask.rs`).
- Known limit, as you decided: a rebase that leaves one copy, because the target had the other commit's change already, looks like a squash.

**2. A commit of the request itself** (in the request's list, or its last commit where the list is cut) gets nothing from the others, and the parent is not asked about. `leftOut` has one entry, `is the commit itself`.
- Tests: `a_commit_of_the_request_itself_gets_nothing_from_the_others` (both forges, both cases); `a_request_that_has_the_commit_itself` (`crates/core/tests/resolve.rs`). **The second one's expectation is changed**: it expected one written link, now none.
- Broke: the whole condition, and only its half about the last commit (`question.rs`), both caught by the first test; the rule in `resolve.rs`, caught by the second.

**3. Several requests that name one commit** each give their own evidence, in order of their numbers. **The JSON's `commits` then has one element for each commit and request**, so an `id` can come twice. The counts are of commits.
- Tests: `every_request_that_names_the_commit_counts`; the core test of `merged_by`, whose expectation changed from the smallest number to all.
- Broke: only the first request kept (`question.rs`).

**4. A link made while the forge is asked.** "Has no link that counts" is decided again under the lock. Such a commit gets nothing, is not in `commits`, and counts in `alreadyLinked`. The text says "1 commit has a link already and stays as it is."
- Test: `a_commit_that_is_linked_while_the_forge_is_asked_is_left_as_it_is` (the stand-in runs `gitregister link` during the question; the ledger grows by that link alone).
- Broke: the check in `decide` (`sync.rs`).

**5. Hosts.**

| Rule | Test | Broke |
|---|---|---|
| `github.com` and `gitlab.com` are what they are; there only `register.forge=none` counts. With the other forge's name set and both tokens present, only the right token is sent | `the_setting_counts_only_where_it_sends_no_token_astray`; core: `the_setting_does_not_change_a_public_host` | the setting before the public host |
| For another host the setting counts only from the repository (`local`, `worktree`). From the user or the system only `none` counts | the same e2e test; `the_forge_of_a_host_is_set_in_the_repository` (`config.rs`) | the scope `global` accepted |
| Another port is another host (`github.com:8443`) | `a_host_that_is_only_called_like_a_forge_is_not_asked` | the port dropped |
| `github` and `github.com-work` are other hosts: refused without the setting; with it they are asked at that name, and "no answer" says that a name only the ssh configuration knows cannot be asked | the same test; `a_name_of_the_ssh_configuration_cannot_be_asked` | not broken by hand; the second test was red before the code |

- Where no question may be asked, the tests check that no stand-in was started.
- The scope comes from `git config --get-regexp --show-scope -z`. Both Gits (2.56.1 and `$GITREGISTER_OLD_GIT`, 2.34.8) print it alike. Later values win; a later one that does not count takes an earlier `none` away. A value that is none of the three words stays an error, wherever it is set, unless a later one replaces it.
- A remote with `http://` is asked by https only. Port 80 is dropped; another port is kept, so an instance that speaks only http gives "no answer".
- `CI_SERVER_HOST` has no port, so it does not match a remote with an unusual one. Such a repository needs `register.forge`.

**6. Tests that were missing, and `--dry-run`.**

| What | Test | Broke |
|---|---|---|
| 100 pages | `the_commits_of_merged_requests_get_their_sessions_from_gitlab`, `a_commit_with_too_many_requests_is_refused` (exactly 100 questions) | `MAX_PAGES` 101 |
| more than 10,000 requests of a commit | `a_commit_with_too_many_requests_is_refused` | the refusal |
| shallow range | `it_says_what_it_may_lack` | the check |
| newer records | `it_says_what_it_may_lack` | the sentence |
| `--dry-run` and a failed question write nothing | they now compare the whole register directory: store, state, log, queue | in round 1: `--dry-run` writes |
| events waiting in the queue | `a_dry_run_handles_what_the_hooks_left_waiting` | not broken by hand; its texts were red before the code |

- **`--dry-run` handles the queue first**, so it can write the hooks' own links. The test shows that it does, and that no link of a request is written.
- **`resolve` without `--write` does the same** (same test). It has no `--dry-run`. I did not change it or check its texts for this.
- So the texts no longer say that nothing was written: "None of these links was recorded.", "No link of a request was recorded." after a failed question, and the help. `forge` has its own summary for `--dry-run`.

**7. The JSON.** `rangeIsCut` and `mayBeIncomplete` have the names that `resolve` uses. All new members are in the table under G.

## What changed: your points A to H
- **A, which host is a forge** (`crates/core/src/forge.rs`, `crates/cli/src/forge.rs`): the guess by the first label is gone. `github.com` and `gitlab.com` are known. Another host needs `register.forge`, or the pipeline must name it: `CI_SERVER_HOST`, or the host of `GITHUB_SERVER_URL`. This is decided before any program starts, so it holds for `gh`, `glab` and `curl`. If both variables name the same host, it counts as unknown. Point 5 narrows this further.
- **B, tokens with `curl`** (`crates/host/src/forge.rs`): `github.com`: `GH_TOKEN`, else `GITHUB_TOKEN`. Another GitHub host: `GH_ENTERPRISE_TOKEN`, else `GITHUB_ENTERPRISE_TOKEN`, else `GITHUB_TOKEN` when `GITHUB_SERVER_URL` names that host. GitLab: `GITLAB_TOKEN`. The refusal names the variables for the host in question.
- **C, no job token**: `CI_JOB_TOKEN` is never sent. When it is all there is, the command ends with status 2: "a job token (CI_JOB_TOKEN) cannot do this: GitLab does not let it read the commits of a merge request. Set GITLAB_TOKEN in the environment, for example to a project access token".
- **D, which commit counts** (`crates/core/src/forge/question.rs`, `crates/cli/src/forge/ask.rs`): from GitHub's list only `number` is read. Each request is then asked for by its number, once a run. From there come `merged`, `merged_at`, `merge_commit_sha`, `commits` and `head.sha`. When `merged` and `merged_at` disagree, the answer is refused. A commit that the request does not name as its own gets nothing and is counted as left to `resolve`. The first commit of a rebased request gets nothing (own test, both forges).
- **E**: 404, 409 and 422 all mean "the forge does not have this commit", after the project was seen to be there. For the commits of a request only 404 means "gone"; 409 and 422 end the command.
- **F, the status with `gh` and `glab`**, the same for both:

| The program printed | It ended with 0 | It failed |
|---|---|---|
| a first line `HTTP/… <status>` | that status | that status when it is 300 or more, else "no answer", status 2 |
| headers and a body, or a JSON body alone | taken for 200; the body must then have the shape of the answer | "no answer", status 2, nothing written; never "not there" |
| anything else | not understood, status 2 | "no answer", status 2 |

- **H**: the JSON functions copied from `resolve/page.rs` stay, as you said.
- **G, the JSON**, new members for FORMATS §8:

| Member | Where | Meaning |
|---|---|---|
| `notOnForge` | document | number of commits that the forge does not have |
| `leftToResolve` | document | number of commits that belong to a merged request which names another commit |
| `alreadyLinked` | document | number of commits with a link that counts, also one that came while the forge was asked |
| `rangeIsCut` | document | as in `show` and `resolve` |
| `mayBeIncomplete` | document and each commit | records of a newer format may be missing from the answer |
| `notes`: `way of merging is not known` | each commit | point 1 |

- Help of `forge` and the stand-ins (`tests/e2e/src/forge.rs`) follow all this. GitHub's stand-in list has no `merge_commit_sha`, `merged` or `merged_at`. The stand-in can leave out the status line, or all headers.

**The model.** Unchanged: all questions come before the one transaction of `resolve --write`.

**The questions** (`GET`), with the pages you read:

| For | GitHub | GitLab |
|---|---|---|
| requests of a commit | `repos/{o}/{r}/commits/{sha}/pulls` (https://docs.github.com/en/rest/commits/commits): `number` | `projects/{path}/repository/commits/{sha}/merge_requests` (https://docs.gitlab.com/api/commits/): `iid`, `state`, `merge_commit_sha`, `squash_commit_sha`, `sha` |
| one request | `repos/{o}/{r}/pulls/{n}` (https://docs.github.com/en/rest/pulls/pulls): `number`, `merged`, `merged_at`, `merge_commit_sha`, `commits`, `head.sha` | not asked |
| commits of a request | `repos/{o}/{r}/pulls/{n}/commits` (same page; at most 250): `sha` | `projects/{path}/merge_requests/{iid}/commits` (https://docs.gitlab.com/api/merge_requests/): `id` |
| the project, only after a first 404, 409 or 422 | `repos/{o}/{r}`: the status | `projects/{path}`, `/` as `%2F` (https://docs.gitlab.com/api/rest/): the status |

Lists are asked with `per_page=100&page=N` until a page has fewer than 100. Programs: https://cli.github.com/manual/gh_api , https://cli.github.com/manual/gh_help_environment , https://docs.gitlab.com/cli/api/ . Job token: https://docs.gitlab.com/ci/jobs/ci_job_token/ .

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, no skip), run on the final code. Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`: 320 passed, none failed, status 0
- tests first: the e2e tests of this round were written before the code. For A to H, 13 of the 16 tests in `tests/e2e/tests/forge.rs` failed against the binary of round 1. For the audit's points, 13 of 25 failed before the code. Three of these 13 stopped at a mistake in the test itself, which I corrected: `a_commit_with_too_many_requests_is_refused` and `a_commit_that_the_forge_does_not_have_is_named` compared the queue before the hooks' events were handled, and `a_host_that_is_only_called_like_a_forge_is_not_asked` took the wrong part of a URL for the host. `it_says_what_it_may_lack` and the count of pages were green at once, because the behaviour was there; the hand breaks show that they test it. The tests of `core` and `host` were changed together with the code.
- tests added for A to H, e2e: `a_host_that_is_only_called_like_a_forge_is_not_asked`, `the_server_of_the_pipeline_is_asked_without_a_setting`, `a_job_token_is_not_used`, `the_first_commit_of_a_rebased_request_gets_nothing`, `a_program_that_prints_no_status_is_understood_or_refused`. Core: `the_server_of_a_pipeline_is_known`. Host: `a_status_that_is_not_printed_is_not_made_up`. The tests of the token order, the refusals, the readers and the JSON were extended.
- mutation check: 19 breaks, one at a time, all caught, each put back (checksums equal afterwards). Those of points 1 to 6 are named there. Those of A to F, run again on the final code:

| Broken | Caught by |
|---|---|
| A: a host guessed by its first label again | `a_host_that_is_only_called_like_a_forge_is_not_asked` (its proof is that no stand-in was started) |
| B: `GITHUB_TOKEN` for any GitHub host | `the_server_of_the_pipeline_is_asked_without_a_setting` |
| C: `CI_JOB_TOKEN` used as a token | `a_job_token_is_not_used` |
| D: any commit of a merged request taken for the one it made | `the_first_commit_of_a_rebased_request_gets_nothing` (both forges) and three more |
| E: 409 not known | `a_commit_that_the_forge_does_not_have_is_named`, `what_github_cannot_say_of_a_merge_is_not_guessed` |
| F: a failure without a status taken for 404 | `a_program_that_prints_no_status_is_understood_or_refused` |

## Not done / known gaps
- **If `glab` prints no status line**, one commit that was not pushed ends the whole command with status 2, because its 404 cannot be told from another failure. The message says to check that the commits are pushed. A trial with a real `glab` settles whether this happens.
- That `gh` and `glab` end with a failure for every refusal is an assumption. If one ended with 0 and printed no status line, the shape of the body still stops it for lists and requests.
- `gh` and `glab` may follow a redirect themselves; `curl` follows none.
- Still not supported: `ssh.github.com`, `altssh.gitlab.com`, names that only the ssh configuration knows, a GitLab under a path of its host.
- That `gh` and `glab` accept a host with a port is not tried.
- `crates/host/src/forge.rs` has 534 lines, over the guide of about 400. The packet gives this crate one file.

## Needs a decision
None that stops the packet.
- **FORMATS §8**: the members under G, the new note, and that an `id` can come twice in `commits` (point 3).
- **M5-10a**: when `ask` gives 200 without a printed status, a `POST` that was refused could look like a success if the program also ended with 0. `forge comment` should check that the answer has the new comment's `id`.

## Out-of-scope observations
- For subdomains of `ghe.com`, `gh` uses `GH_TOKEN` and not the enterprise variables, as far as I remember its manual. `curl` follows D67 as written, so such a host needs `GH_ENTERPRISE_TOKEN`; its API may also be at another address than `/api/v3`.
- New files that need staging for `nix build` are those named in round 1; round 2 adds none.
- My copy's `docs/spec` is older than D67 and D68; I followed your text and read the new §5.11 in the main repository.

---

# Round 1

PACKET: M5-9-forge-sync
STATUS: done
REQS: REQ-FORGE-005, REQ-LINEAGE-004, REQ-PRIV-001, REQ-NFR-006, REQ-NFR-008, REQ-STORE-007, REQ-STORE-004, REQ-INST-005

"Done" means: built and tested against stand-ins. **The questions to the forges are written from memory.** I had no network, so no API path, field or status below was compared with documentation, and nothing was tried on a real forge. See "Needs a decision", 1.

## What changed
- `crates/core/src/forge.rs` (new): which forge and project a URL and `register.forge` give, and the API's address. Pure.
- `crates/core/src/forge/question.rs` (new): the questions, the readers of the answers, which request made a commit, and whether it was a rebase. Only IDs, numbers and "merged" are read; one value of a wrong shape makes the whole answer unusable.
- `crates/core/src/resolve.rs`: one more statement, `Request {forge, number, commits}`, and the reason `no link for the origin`. `lib.rs`: the module.
- `crates/host/src/forge.rs` (new): `ask`, the one place that starts `gh`, `glab` or `curl`. 493 lines, over the guide of about 400: the packet gives this crate one file.
- `crates/host/src/{host,real,fake,lib}.rs`: `Host::run_within`, a run with a bound on bytes and time. The program gets the user's environment without the three variables that gitregister sets for its own Git.
- `crates/cli/src/forge.rs`, `forge/{ask,sync,page}.rs` (new): the remote, the questions, the one transaction, the text and the JSON.
- `crates/cli/src/{config,table,lib}.rs`: `register.forge`, the row of the table, the wiring.
- Tests: `crates/core/tests/{forge,resolve}.rs`, `crates/host/tests/host/{main,forge}.rs`, `crates/cli/tests/cli/table.rs`, `tests/e2e/src/{lib,forge}.rs` (the stand-ins), `tests/e2e/tests/forge.rs`. The test hosts in `watched.rs`, `machines.rs` and `disturbed.rs` got the new method.

**The model.** `forge sync` adds no write of its own. All questions are asked first, without a lock. Then it calls `link::transaction`, the one that `resolve --write` uses, which decides again from the ledger under the lock and asks nothing. No second write and no new retry was needed.

**The questions** (GitHub; GitLab). All are `GET`.

| For | GitHub | GitLab | Fields read |
|---|---|---|---|
| requests of a commit | `repos/{o}/{r}/commits/{sha}/pulls?per_page=100&page=N` | `projects/{path, / as %2F}/repository/commits/{sha}/merge_requests?…` | `number`, `merged_at`, `merge_commit_sha`, `head.sha`; `iid`, `state`, `merge_commit_sha`, `squash_commit_sha`, `sha` |
| commits of a request | `repos/{o}/{r}/pulls/{n}/commits?…` | `projects/…/merge_requests/{iid}/commits?…` | `sha`; `id` |
| whether the list is cut | `repos/{o}/{r}/pulls/{n}` | not asked | `commits` |
| the project, only after a first 404 or 422 | `repos/{o}/{r}` | `projects/…` | the status alone |

**Choices the specification leaves open**
- **Rebase or squash.** The rule of §5.11 (several commits, one parent) also fits every GitHub squash of several commits. For GitHub I ask one more question, the requests of the parent commit: when the same request is among them, it was a rebase. For GitLab `squash_commit_sha` decides.
- **A commit that the forge does not have** (404 or 422, and the project is there) is no error. The text counts such commits and says to push first.
- A range has at most 1,000 commits. A commit that is not in this clone ends the command with status 2.
- `forge` stands under "Sharing" in `help --all`.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, no skip). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`: 306 passed, none failed.
- tests added, by acceptance point:

| Point | Tests |
|---|---|
| 1 | `the_commits_of_merged_requests_get_their_sessions_from_github`, `…_from_gitlab` (own program and `curl` with each of the four variables), `the_same_with_each_git_and_sha_256`, `the_text_says_what_was_recorded` |
| 2 | every run in `tests/e2e/tests/forge.rs`: arguments, `curl`'s input (the token once a request), both outputs, the whole register directory. The stand-ins print the token on standard error, and it does not come through. Also `curl_gets_the_token_on_its_standard_input` (host) |
| 3 | `a_host_that_is_not_known_is_not_asked`, `it_says_what_to_provide`, `a_bad_answer_writes_nothing` |
| 4 | `a_bad_answer_writes_nothing`; every title of the stand-ins holds escape sequences, and every run checks that none is printed |
| 5 | `verify` after the write in `follow`; `what_is_withdrawn_while_the_forge_is_asked_stays_so` (a second writer while the forge is asked) |
| fixed 1 | `the_url_of_the_remote_says_which_forge_it_is`, `a_host_that_does_not_say_it_is_not_guessed`, `an_address_without_a_host_or_a_project_is_refused`, `any_url_gives_a_plain_address_or_none` (core) |

- mutation check: six lines broken one at a time, each caught by the e2e tests, each put back (checksums equal afterwards):

| Broken | Caught by |
|---|---|
| host: the token also as an argument of `curl` | 5 tests, among them both `…_get_their_sessions_…` |
| ask: the answer about the parent ignored (rebase taken for a squash) | `…_from_github` |
| ask: the request's count of commits ignored | `…_from_github` |
| sync: decided by the ledger from before the lock | `what_is_withdrawn_while_the_forge_is_asked_stays_so` |
| ask: status 500 taken for "not there" | `a_bad_answer_writes_nothing` |
| sync: `--dry-run` writes | 4 tests |

- hand trial: the built binary with a stand-in as its whole `PATH` and a scratch home, on a history with all six kinds of request. The text read as intended.

**Tests first: not kept.** I wrote the tests together with the code or after it, and did not see them fail first. The mutation check is what shows that they catch faults.

## Not done / known gaps
- The links to the documentation that the packet asks for: I read none.
- `curl` follows no redirect at all. `gh` and `glab` may follow one themselves; I cannot control that from outside.
- A GitLab fast-forward merge names no merge commit, so nothing is found. Its commits are the request's own and have their links already.
- GitLab gives no field that I know of that says a commit list is cut. It is reported as cut only after 100 full pages.
- `ssh.github.com`, `altssh.gitlab.com`, host names from the ssh configuration, and a GitLab under a path of its host are not supported.
- The JSON has no place for: a commit that the forge does not have, how many commits had a link already, a range that is cut, records that may be incomplete. The text says all four.

## Needs a decision
1. **Check the questions against the documentation before release.** Recommendation: somebody with network access compares the table above, then a trial on a real project (M7). I am least sure of these:
   - GitLab: that the requests of a commit include the one whose *merge* or *squash* commit it is. If not, `forge sync` finds nothing on GitLab.
   - GitHub: that `…/commits/{sha}/pulls` gives `merged_at` and `merge_commit_sha`; that a request's list ends at 250 commits; 422 for a commit it does not have.
   - That `CI_JOB_TOKEN` (header `JOB-TOKEN`) may read these addresses.
   - `gh api`: `--hostname`, `--include` with a first line `HTTP/…`, and a host with a port. For `glab api` I read the flags in the manual of 1.140.0 on this machine, and for `curl` its manual of 8.6.0.
   - Pages to read: GitHub REST "List pull requests associated with a commit", "Get a pull request", "List commits on a pull request"; GitLab "Commits API: merge requests associated with a commit", "Merge requests API: commits, single merge request"; the `gh api` manual.
2. **A token can go to a host that only looks like a forge.** By §5.11 a host whose first label is `github` or `gitlab` is taken for one, so with `curl` a remote at `github.evil.example` gets `GITHUB_TOKEN`. Recommendation: with `curl`, send a token to a host other than the two public ones only when `register.forge` is set. I built what §5.11 says.
3. **§5.11, the rebase rule.** Recommendation: change its last sentence to the rule I built (above), which keeps a squash of several commits whole.
4. **FORMATS §8** should say that `leftOut` has no `session` with `no link for the origin`, and that `commits` has only the commits that were asked about.

## Out-of-scope observations
- The small JSON functions for `written` and `leftOut` are copied from `crates/cli/src/resolve/page.rs`, where they are private and which is not in my list. They could be shared.
- `scripts/qa/forbidden.sh` accepts the new program names; no allowance is needed.
- New files that Git does not track yet, which `nix build` will not see: `crates/cli/src/forge.rs`, `crates/cli/src/forge/`, `crates/core/src/forge.rs`, `crates/core/src/forge/`, `crates/core/tests/forge.rs`, `crates/host/src/forge.rs`, `crates/host/tests/host/forge.rs`, `tests/e2e/src/forge.rs`, `tests/e2e/tests/forge.rs`.
