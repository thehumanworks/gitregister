PACKET: M7-5b-resolve-forge-tests
STATUS: done (second pass on points 1 to 4 and item 133; the report on the first pass is below)
REQS: REQ-LINEAGE-003, REQ-NFR-005, REQ-NFR-006, REQ-NFR-009, REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001

# Second pass

## Found and fixed

1. **A partial clone gave the wrong reason for a refused setting.** With `diff.renameLimit=bad` and a remote with `promisor`, `resolve` said "this partial clone lacks directories of the history". The first pass left partial clones out of the question whether Git refuses the setting. The question is now asked there too, and the answer is "Git makes no patch of the commits that would be compared. 'git show' of one of them says why". A partial clone that lacks directories pays one more start of Git. Failed before: `a_refused_setting_is_told_from_damaged_commits`, which now goes through each setting with and without a partial clone.
2. **"On 250 commits or more" was not true.** Where commits that change nothing (merges, empty ones) stand among those without directories, Git can fail three times or more on one commit. In the test the limit was reached after 227 commits. Now only the first failure and the one that finds the commit count, so a commit counts twice at most and the sentence holds. Failed before: `the_search_ends_when_git_fails_too_often`, with the lower bound that the sentence promises.

One expectation changed for point 1: `a_search_that_ended_is_not_begun_again` expects two starts in a partial clone and not one. The second is the question about the setting.

## Made simpler

- `Ask::looks_for_refusal` is gone. The question is asked whenever the first failure comes without a word. For patches Git prints the ID of the commit first, so there it costs nothing.
- `Ask::each` had a count of commits at the end that are not asked about, and took it off in four places. It now cuts the list once.
- Whether Git failed on both groups is noted while the answers come in. It was worked out afterwards from the obstacles.

I kept the two rounds. Two separate calls from the start would need less code, but would start Git twice for every search that goes well, where ARCHITECTURE section 5.7 promises one `diff-tree` over all commits.

## Looked at and found right

- **Each commit exactly once.** The new test `whatever_git_fails_on_nothing_else_is_missed` makes damage at random on both sides, with answers that are too large, and compares every member of the answer with what has to come out. It passed 3,000 cases on the code with both fixes and again 3,000 after the simplification; 120 stay in the test. A mutation of `failed.len() < 2` was caught by nothing, so `one_damaged_commit_is_no_refusal` has a new last part for it.
- **`candidatesNotSearched`.** It is false when only the commit asked about is damaged; that commit then says so itself. It is true when Git fails on a commit and on every one that it would be compared with. See "Still open" for the one case that can surprise.
- **How often Git is started.** At most about 500 times for the files and 500 for the patches, for each of the two groups, and `patch-id` up to once for each failure on a patch: about 3,000 in the worst case. Measured with 1,000 commits and 1,000 originals (unoptimised build, small repository): 0.3 s and 15 starts when all is well; 2.2 s and 766 starts when Git refuses half of the patches; 2.3 s and 1,015 starts when half of the directories are lost. With an index of 100,000 files one start took 6 ms, so the worst case there is about 20 s (calculated, not measured).
- **What a stopped `forge comment` says.** I went through each stop and found no false sentence. The stops that had no test have one now, `a_run_says_what_it_did_whatever_stops_it`: the commits cannot be read again, the ledger cannot be read again, and a replacement or a deletion gets no answer after a write that landed. It passes on the code of the first pass. No product code changed here.
- **URLs with a login (item 133).** No shape was found that Git or curl takes and that shows a login. I tried about 55 URLs with Git 2.56.1, 21 of them with 2.34.8 too, against a proxy on this machine that writes down the login that it gets. Tried were capital letters, helpers, `ftp` and `ftps`, one to four slashes, backslashes, and empty hosts. Every URL with which Git logged in is shown without the login. What is still shown whole is refused by Git before it asks anybody: `http::token@host/x` and `http::/ada:pw@host/x` ("url has no scheme"), and `http://:/ada:pw@host/x` ("No host present"). The first is the known limit of ARCHITECTURE section 5.5. Four rows were added to `a_url_is_shown_without_what_is_private`. No product code changed here.

## Evidence

- `scripts/gate fast`: `RESULT: PASS`, first run, on the final code.
- End-to-end targets on the final code: `resolve` 36, `forge` 32, `forge_comment` 43, `queries` 32, `hooks` 26, `messages` 4: 173 passed, 0 failed. The other targets were not run in this pass.

Broken on purpose, each put back:

| What I broke | Red |
|---|---|
| each failure counts (`ask.rs`) | `the_search_ends_when_git_fails_too_often` |
| the setting is never asked about (`ask.rs`) | `a_refused_setting_is_told_from_damaged_commits`, `a_search_that_ended_is_not_begun_again` |
| the list is cut one commit too short (`ask.rs`) | six tests, `whatever_git_fails_on_nothing_else_is_missed` among them |
| the second round is left out (`compare.rs`) | four tests, that one among them |
| `failed.len() < 2` as `failed.is_empty()` (`compare.rs`) | `one_damaged_commit_is_no_refusal` |
| what was written is forgotten when the text cannot be made (`comment.rs`) | `a_run_says_what_it_did_whatever_stops_it` |
| slashes are taken away for `http`, `https`, `ssh` and `git` alone (`url.rs`) | `a_url_is_shown_without_what_is_private` |

## Still open

- When a range has only one commit with a linked one on the same paths, and Git can make the patch of neither (a lost file that a commit and its cherry-pick share), the whole answer has `candidatesNotSearched`, and `--accept-candidates` ends with status 2 for the other commits too. FORMATS section 8 says so ("Git makes no patch at all"), and it was like that before this packet. A refused `xfuncname` looks the same, so I left it.
- When Git makes no patch of any commit asked about, all linked commits with the same paths are still asked about, although the first good one would settle it. It costs time and changes no answer. An early end would need another way out of `Ask::each`.

## Sentences for the specification

In ARCHITECTURE section 5.7, in place of the first paragraph that the first pass proposes:

> After a first failure of Git without a word, Git is asked the same without any commit, in a partial clone too. If it fails there as well, it refuses a setting: nothing more is asked, no candidate is looked for, and the answer has `candidatesNotSearched`. The same holds when Git makes no patch of any commit, of those asked about and of the linked ones. The commits asked about and the linked ones have a limit of 500 failures each. A commit counts once, or twice when Git says nothing of it (its directories are lost), however often Git is started to find it, so the limit stands for 250 commits or more. When Git failed on a commit asked about and has made a patch of another, a linked commit is asked for its patch only if one asked about with the same paths has one.

The other sentences of the first pass stay as they are.

## Needs a decision

none

---

# First pass

PACKET: M7-5b-resolve-forge-tests
STATUS: done (step 2, points 1 to 9 and the items 132 and 133; the report on step 1 is below)
REQS: REQ-PRIV-001, REQ-NFR-006, REQ-LINEAGE-002, REQ-LINEAGE-003, REQ-LINK-004, REQ-FORGE-001, REQ-FORGE-002, REQ-FORGE-005, REQ-SYNC-002, REQ-SYNC-003, REQ-SYNC-007, REQ-INST-004, REQ-SERVE-003, REQ-CAPTURE-010, REQ-NFR-005, REQ-NFR-008

## What changed (points 1 to 9)

1. **Item 36.** `resolve` asks after the first failure of Git whether Git refuses the command for every commit, and no longer after 500 failures. If so, nothing more is asked, `candidatesNotSearched` is true, and `--write --accept-candidates` ends with status 2. The same answer is given when Git listed files but made no patch of the commits asked about or of a linked one. One damaged commit among good ones does not stop the search. `crates/cli/src/resolve/{ask,compare}.rs`.
2. **Item 37.** The commits asked about and the linked ones each have a limit of 500 failures. When Git failed on a commit asked about, a linked commit gets a patch only if one asked about with the same paths has one. Until Git has made any patch the linked ones are still asked about, because only that tells a refused setting from a damaged commit. The text says what the limit stands for: "Git failed 500 times, on 250 commits or more, and no more were looked at; a setting that Git refuses can be the cause".
3. **Item 35.** After `--write --accept-candidates` that recorded a `trailer` link, one line says: "Links were recorded from messages. Another run can now find these commits as candidates for others." It stands in the text only; `--json` is as before. `diff-tree --always` is untouched.
4. **Item 131.** A run of `forge comment` that stops after a write that landed says so, for example: "Before that, this run created comment 8 on pull request 7. The next run finds what is there." The status stays 2 and the document has no new member: its `error` holds the longer sentence. `crates/cli/src/forge/comment.rs`, and `Sending::landed` in `crates/core/src/forge/keeping.rs`.
5. **Item 95 b.** The port of the server of a GitLab pipeline counts, from `CI_SERVER_PORT`. `Servers::new` and `Pipeline` take what the new `server_of_gitlab` makes of the two variables. The usual ports, no port and a value that is no port mean the host alone. A remote with ssh is told by its host alone, as before. The port therefore also counts for the question which forge a host is: a remote on another web port than the pipeline's is no longer known without a setting.
6. **Item 61.** `forge sync -- <name>` and `forge comment -- <name>` are in the table test of option-like names (`crates/cli/tests/cli/ranges.rs`, which the packet's list of files does not have, but its point 6 names the test). `forge/page.rs` uses `list`, `written` and `left_out` of `resolve/page.rs`, and its copies are gone. The bytes of the answers are the same.
7. **Item 98.** I did this for every end-to-end test and not for `History::new` alone: the sandbox sets `GIT_ALLOW_PROTOCOL=file`, so Git refuses `https`, `http`, `ssh` and `git` before it looks for a host. The remotes keep their real names, by which the forge is told. One test of `transport_spike.rs` needs `ext::` and allows it for its own calls.
8. **Items 80 and 96.** See the table below.
9. **Items 45 and 119.** Both guards were held by no test: with both taken out, all 180 tests of `went::`, `fetch::`, `sync::` and `share::` passed. Both are held now.

10. **Item 132.** The two sentences in `crates/host/src/forge.rs` (an answer or its headers are too large) now say: "Check with register.<remote>.forge or register.forge that this host is the forge it is taken for".
11. **Item 133.** `shown_url` takes each `/` too many behind a `://` aside, treats the rest like any address, and puts the slashes back: `https:///ada:pw@host.test/x` is shown as `https:///host.test/x`, so that a person still sees what is wrong with it. The same is done for the URLs in the words of Git. `file` with exactly these letters is left out. `crates/core/src/sync/transport/url.rs`.

### What Git does with such a URL (item 133)

Tried with Git 2.56.1, hosts under `.invalid` and a stand-in for ssh:

| URL | Git | Shown before | Shown now |
|---|---|---|---|
| `https:///ada:pw@host/x` (also `http`) | curl takes the third slash as well and asks `host`, so this URL works and the login in it is a real one | whole | `https:///host/x` |
| `https:////ada:pw@host/x` | curl refuses it: "Unsupported number of slashes following scheme" | whole | `https:////host/x` |
| `https:/ada:pw@host/x` | no `://`, so Git starts ssh with a host named `https` | `https:host/x`, without the login | the same |
| `ssh:///ada:pw@host/x`, `git:///…` | an empty host and the path `/ada:pw@host/x` | whole | `ssh:///host/x` |
| `file:///ada:pw@h/x` | a path on this machine | whole | the same |

The words of Git are held back for a remote with such a URL, as they were. The file `error` of a remote, in which an older version kept such a URL as it was, is no longer read as one, so its login is not shown from there either; the automatic sync to that remote then waits until somebody runs `sync`, as after any refusal. What was agreed for a remote (`consent`) is not touched by this. `without_login` in `crates/cli/src/words.rs` stays right. It could give its slashes to `shown_url` now, but `end_of_url` needs the address without them, so that saves one argument and no step. It also reads `file` like `https`, so it needs its own way there. I would leave it.

### The stops of `forge comment` after a write (point 4)

I looked at each way in which a run can stop once something is written:

- The list of comments fails, or its answer is not understood, after the comment was created or replaced: said.
- The list is too long, or never comes to rest, after a write: said. The sentence of the long list says "nothing more was written" then, and "nothing was written" otherwise.
- The commits, the ledger or the text cannot be read again after a write: said, by the same place in the code. No test of its own.
- The next write is refused or gets no answer after one that landed (created, replaced or deleted): said, and only what landed is named. The write without an answer is not claimed.
- The run created its comment, found another run's and deleted its own again: nothing is said, because nothing of this run is left.
- A stop before any write: the sentence is as before.

### How the four tests of point 8 judge now

| Test | Before | Now |
|---|---|---|
| `a_connection_that_says_nothing_is_closed_after_half_a_second` | under 4 s | Held against a client that sent one byte, which the same server gives up after 5 s. One of up to ten tries has to be quicker than half of that (for the page after three silent clients, and after clients that went away: quicker than that). The server's own timers never run early, so the wrong way is never that quick |
| `a_client_that_never_reads_is_given_up_and_delays_no_command` | the commands under 15 s, the next answer under 45 s | The server is stopped (`kill -STOP`) while the commands run, so it cannot give its client up before they are done. No time is measured for them. That the client is given up at all is told by the next answer, for which the harness waits 60 s |
| `a_long_range_of_one_session_is_resolved_again_…` | under 30 s | Under a quarter of one bare look through all links for each commit, measured in the test. It takes about a fortieth |
| `those_that_a_session_started_are_counted_in_one_pass` | 2,000 sessions, a third of the scans | 12,000 sessions, where the list takes less than a tenth of the scans. The limit is still the scans themselves |

No count was possible without a change to the product: both functions of the core read the ledger directly. I took the ratio, as you asked for something small. `a_long_range_is_resolved_without_a_look_at_each_class_for_each_commit` shares the helper and is judged in the same way.

What is lost: the second test no longer notices a limit between 45 and 60 s in place of the 30 s.

## Evidence

- `scripts/gate fast`: `RESULT: PASS` on the final state. The run before it failed at `a_program_that_lost_its_reader_has_failed_and_was_not_killed` (`crates/host/tests/host/process.rs`), which I did not touch. The cause was how I had started the gate: a shell job started with `&` ignores SIGINT, its children inherit that, and this test has a shell send itself SIGINT. With SIGINT ignored the test fails 3 of 3 times, otherwise it passes.
- All end-to-end targets, on the final state: 485 passed, 0 failed. All of them, because the sandbox of point 7 is under each.
- `cargo clippy --workspace --all-targets -- -D warnings`: no warning.

Tests that failed on the code before this step:

- Points 1 to 3, with the old `resolve/{ask,compare,page}.rs`: `a_refused_setting_is_told_from_damaged_commits`, `the_commits_asked_about_use_up_no_limit_of_the_linked_ones`, `a_second_run_can_find_more_and_that_is_said`, and `the_search_ends_when_git_fails_too_often` with its changed expectation. `one_damaged_commit_is_no_refusal` is a guard and passed before, too.

- Item 132: `headers_have_a_limit` in `crates/host/tests/host/forge.rs`.
- Item 133: `a_url_is_shown_without_what_is_private`, `a_name_leaves_the_words_in_every_shape` and the property `nothing_private_is_ever_shown`, all with new rows or pieces.

Guards that I broke once, and what turned red:

| Point | What I broke | Red |
|---|---|---|
| 4 | nothing is said of earlier writes | `a_run_that_stops_says_what_it_did_before` |
| 5 | `CI_SERVER_PORT` is ignored | `the_port_of_a_pipeline_of_gitlab_counts` (core), `the_number_of_a_pipeline_is_for_its_own_project` (end to end) |
| 6 | `forge sync` takes the dash away; separately, `forge comment` reads the digits out of any name | `a_name_that_looks_like_an_option_names_nothing`, each time in the new row |
| 7 | the sandbox without the variable | `no_remote_of_a_test_reaches_a_host` (new, in `harness.rs`; its hosts end in `.invalid`) |
| 8 | the server waits 5 s for the first byte | `a_connection_that_says_nothing_is_closed_after_half_a_second` |
| 8 | the viewer takes the lock of the store and keeps it | `a_client_that_never_reads_is_given_up_and_delays_no_command` |
| 8 | `resolve` looks at each link for each commit | `a_long_range_of_one_session_is_resolved_again_…`: 181 s against a limit of 24 s |
| 8 | the list does one bare scan for each row, the cheapest wrong way | `those_that_a_session_started_are_counted_in_one_pass`: 529 ms against 439 ms, with 8,000 sessions at that time |
| 9 | `fetch` goes on after the register went | `the_other_remotes_are_not_asked_any_more` in `went/sharing.rs`, by its new last line |
| 9 | "files of another name are no stop" in `may_use_files` | `state_files_of_another_name_stop_a_sync` (new, in `sync/shared_with.rs`) |

The second test of point 9 renames the directory between the two looks of `sync`, because the file system here tells the letters apart. That is the state which a file system that does not would show.

Trials by hand with the built binary, in a directory of `mktemp`:

- **36**: 600 linked commits and a cherry-picked copy of the last. With `diff.renameLimit=bad`, `resolve HEAD` answered in 0.12 s, with "No candidates were looked for: Git makes no patch of the commits that would be compared.", `candidatesNotSearched` true and two starts of `diff-tree`. With `--write --accept-candidates` the status was 2 and nothing was written. Without the setting it found the original.
- **131**: a stand-in `gh` that creates comment 8 and then answers the list with 502. Status 2, and "hub.test answered a question with status 502. Run the command again later. Before that, this run created comment 8 on pull request 7. The next run finds what is there."

- **133**: `share`, `share --json`, `sync` and `status` with four such URLs: no output has the password.

## Not done / known gaps

- What GitLab documents of the variables (point 5) was written from memory. The lead checked it afterwards against docs.gitlab.com/ci/variables/predefined_variables: `CI_SERVER_HOST` is the host "without protocol or port", `CI_SERVER_PORT` the port "without host or protocol", and `CI_SERVER_HOST:CI_SERVER_PORT` is used there as an address. No real pipeline was tried. The code is right for a missing port as well.
- The trial of item 133 let Git ask for `host.invalid`, a name that cannot exist, with an invented login. In this container such a question goes to the proxy, which got the name of the host and refused. Nothing else left the machine.
- The stops after the commits, the ledger or the text could not be read again have no test of their own.

## Sentences for the specification

ARCHITECTURE section 5.7, what `resolve` asks Git, after the sentence on `candidatesNotSearched` in clones that lack something:

> After the first commit on which Git fails without a word, Git is asked the same without any commit. If it fails there too, it refuses a setting: nothing more is asked, no candidate is looked for, and the answer has `candidatesNotSearched`. The same holds when Git makes no patch of any commit, of those asked about and of the linked ones. The commits asked about and the linked ones have a limit of 500 failures each; a commit without its directories costs two, so the limit stands for 250 commits or more. When Git failed on a commit asked about and has made a patch of another, a linked commit is asked for its patch only if one asked about with the same paths has one.

> After `--write --accept-candidates` that recorded a link from a message, the text says that another run can find these commits as candidates for others.

ARCHITECTURE section 5.11, `forge comment`:

> A run that stops after a write that landed says what it did (created, replaced, deleted, with the ID of its comment) and that the next run finds it. A write without an answer is not claimed. The status is 2.

ARCHITECTURE section 5.11, "Which forge", and the sentence on the number of the pipeline, for `CI_SERVER_HOST`:

> `CI_SERVER_HOST` with `CI_SERVER_PORT`; 443, 80 and no port are the usual one. A remote with ssh has no web port, so for it the host alone decides.

ARCHITECTURE section 5.5 or FORMATS section 6, what is shown of a URL:

> A `/` too many behind the `://` changes nothing: the login behind it is left out, and the slashes are shown. curl takes `https:///` for `https://`, so such a URL works. Only behind `file` a path begins there.

## Needs a decision

- None that stops this packet.

## Out-of-scope observations

- The test named under Evidence could set the signals for its own shells, so that it does not depend on how the gate is started.
- `forge` reads the project from `https:///host/group/project` by its own rule; I did not look at that.
- A remote with ssh and a pipeline whose server has another web port are matched by the host alone, as the packet says. The API is then asked on the usual port of that host, as before. The pipeline's port would be the better guess there.

---

# Step 1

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
