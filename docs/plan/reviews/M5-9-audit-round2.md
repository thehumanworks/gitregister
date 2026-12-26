# Audit: M5-9-forge-sync, round 2 (delta on round 1)

Date: 2026-12-26. Auditor: `spec-auditor` (the same as round 1, with its context). What was audited: the delta of round 2 on round 1 in `.work/audit-m59` (18 files, about 1,700 lines added; patch `.work/_architect/m59-r2-full.patch`), against ARCHITECTURE §5.11, DECISIONS D67 and D68 as of that day. Saved by the architect from the auditor's report; the architect's decisions are at the end.

VERDICT: FIX

All seven findings of round 1 are closed and there is no major fault. FIX is for finding 1, where the off switch `none` can be cancelled by a value that is not supposed to count, against §5.11 and the command's own help.

## Findings

**1. MINOR, code against §5.11. A value that does not count cancels `none`, and the forge is asked.** `crates/cli/src/config.rs`, `forge()`, the arm `(Some(_), _) => Ok(None)`; the test table expects it at line 268.
- Steps: the system configuration has `register.forge=none`, the user's has `register.forge=github`, and the remote is on github.com.
- What happened: `api.github.com` was asked with the token.
- What should happen: §5.11 says that from the user's or the system's configuration "only `none` counts". A `github` there should therefore change nothing.
- The help says "With 'none', wherever it is set, no forge is asked" (`table.rs:943`). That is also untrue for a user's `none` with a repository's `github`. The test table has that case on purpose, and the auditor thinks it is right.
- Fix: let a user or system value of `github` or `gitlab` leave what was found before, as the `command` arm already does. Then correct the help sentence.

**2. MINOR, for a decision. In a GitHub Enterprise pipeline that server's token can go to github.com.** `crates/host/src/forge.rs:180-194`
- Steps: `GITHUB_SERVER_URL=https://code.example.com`, only `GITHUB_TOKEN` set, and a remote on github.com.
- What happened: the company server's token was sent to `api.github.com`.
- The code does what §5.11 said, and `crates/host/tests/host/forge.rs:219-224` expects it. D67's own reason ("the environment that brings the token also says whose it is") argues against it.
- Recommendation: use `GITHUB_TOKEN` for github.com only when `GITHUB_SERVER_URL` is unset or names github.com.

**3. MINOR. No test proves that the second look at the ledger is inside the lock.** `crates/cli/src/forge/sync.rs:84-95`
- The code is right: `transaction` takes the lock, reads the ledger head, and calls the closure with it. That is the same hold and function that `resolve --write` uses.
- The auditor changed the closure to use a head read after the questions but before the lock. Both `…while_the_forge_is_asked…` tests stayed green. They prove "after the questions", not "under the lock".

**4. MINOR. `GITHUB_SERVER_URL` is read more loosely than an address.** `crates/core/src/forge.rs:59,192`
- `code.example.com:8443` is read as the ssh short form, so it names `code.example.com` and the port is lost. `git@code.example.com:x` is accepted too.
- A token then goes to that host at port 443. The variable did name the host, so this is only a wrong port. Accept `https://` and `http://` only.

**5. MINOR. The question about the project looks only at the status.** `crates/cli/src/forge/ask.rs:154-165`
- If the program prints no status line for that question and ends with 0, any body counts as "the project is there", even `{"message":"404 Not Found"}`. The commit is then said to be "not on github.com".
- It also needs a printed 404 for the question before, so one program would have to behave in two ways. Checking that the body has an `id` would close it.

## 1. The seven findings of round 1

Each line was broken by hand and the named test went red.

| Round 1 finding | Closed | Test that went red |
|---|---|---|
| 1 parent not known | Yes | `what_github_cannot_say_of_a_merge_is_not_guessed` |
| 2 commit of the request itself | Yes | `a_commit_of_the_request_itself_gets_nothing_from_the_others`; `a_request_that_has_the_commit_itself` |
| 3 several requests | Yes | `every_request_that_names_the_commit_counts` |
| 4 linked meanwhile | Yes | `a_commit_that_is_linked_while_the_forge_is_asked_is_left_as_it_is` |
| 5 hosts and tokens | Yes, as decided | `the_setting_counts_only_where_it_sends_no_token_astray`; `the_forge_of_a_host_is_set_in_the_repository`; `the_setting_does_not_change_a_public_host` |
| 6 untested behaviour | Yes | `a_commit_with_too_many_requests_is_refused`, `…_from_gitlab`, `it_says_what_it_may_lack` |
| 7 JSON | Yes | `it_says_what_it_may_lack` |

For finding 1 the binary was also run with `curl` and with `gh` stand-ins, on a rebase of three commits:

| Answer about the parent | Result |
|---|---|
| 404, 409, 422 | nothing recorded, note `way of merging is not known`, status 0 |
| 403, 500, or a body that is no list | status 2, nothing written |
| `[]` | taken for a squash (the known limit) |
| lists the request | last commit's session only |

One leftover of finding 4: when nothing new was found, there is no second look. A commit linked meanwhile is then shown as unlinked in that one answer. Nothing wrong is written.

## 2. Hosts and tokens, case by case

Run with the built binary and `curl` stand-ins, with five different token values set. Git 2.56.1 and 2.34.8 gave the same results. In no case did a token of one forge go to the other's public host.

| Case | Result |
|---|---|
| User's configuration, or its `includeIf "gitdir:…"` (Git prints scope `global`) | not asked |
| `GIT_CONFIG_GLOBAL`, `_SYSTEM`, `_COUNT`, `_PARAMETERS`, `GIT_CONFIG` | not asked |
| File included by the repository's own configuration (scope `local`), also one in the working tree | counts |
| Worktree configuration | counts in that worktree only |
| `insteadOf` | the rewritten URL is read, which is where Git fetches |
| `pushurl`, `pushInsteadOf` | ignored; a push can go to another host |
| Several URLs | the first in Git's order; a `remote.origin.url` in the user's configuration comes before the repository's |
| Capitals, one trailing dot, user part, `:443`, `:0443`, empty port, `http://github.com`, ssh with any port | github.com |
| `http://github.com:443`, `https://github.com:80`, IP addresses, punycode names | other hosts, not asked |
| Two trailing dots, a non-ASCII name, `%2e` | refused |
| Server variables naming the wrong public host | no effect; a public host stays what it is |
| Both server variables naming one host | not asked |

What the rules leave open, all as §5.11 was written:
- **A shared file in the working tree.** If the repository includes one, whoever commits to that file decides the setting.
- **The setting names no host.** `register.forge=github` holds for every remote of the clone that is not public, and also after a user's `insteadOf` has rewritten the host. A host of the trial received `GH_ENTERPRISE_TOKEN` that way.
- **A shell counts as a pipeline.** `GITHUB_SERVER_URL` or `CI_SERVER_HOST` exported in a normal shell works as it does in a pipeline. Nothing checks for a real one.

## 3. The new claims
- Own commit, and several requests: hold. Two requests on one commit gave two entries in one run, and `verify` passed.
- Decision under the lock: holds in the code; see finding 3 for the test.
- `--dry-run` and the queue: the help says that what the hooks left waiting is handled first, and the e2e test shows it: the queue is empty afterwards, the hook's link is there, and no link of the request is written. §5.11 did not mention it. With an empty queue the whole register directory is unchanged; the tests now compare all of it.

## 4. How the status of `gh` and `glab` is read
- 17 combinations of printed text and exit status, each with `gh` and `glab` stand-ins. The code follows the report's table. No failure without a printed status became "not there" or a success.
- A printed 404 counts whatever the exit status is.
- The only odd path is finding 5.
- The report's note for M5-10a is right. A success without a printed status becomes 200, so `forge comment` must check for the new comment's `id`. It should also not take an unprinted status as proof that a delete or replace worked.

## 5. Changed expectations
- The report names two. These changed as well, each following from a decision: `GH_TOKEN` before `GITHUB_TOKEN`; port 8080 of an `http://` remote is kept; bare JSON with exit 0 is accepted; the `CI_JOB_TOKEN` cases became refusals; "Nothing was recorded" became "No link of a request was recorded" and "None of these links was recorded".
- No weakened assertion found. The bad-ID cases moved to where the ID is now read and gained one, and the dry-run comparison became wider.

## 6. Scope
- No new configuration key, option or dependency. The environment variables are those of §5.11 and D68. The new JSON members are exactly those of the report's table.

## What was run
- Core `forge` and `resolve`, host `forge`, cli `forge` and `table`, and all 25 of `e2e --test forge`: all pass.
- Clippy with `-D warnings`, `forbidden.sh`, `deps.sh`, `perimeter.sh` and `req-trace.sh`: all end with 0.
- 13 hand breaks: 12 caught, the one of finding 3 not.

## Not verified
- `scripts/gate fast`, the whole test suite and the rest of the e2e package.
- The real `gh`, `glab` and `curl`, and which token `gh` and `glab` themselves send to which host.
- What the forges really answer.

## The architect's decisions (2026-12-26)

1. Finding 1: as proposed. A `github` or `gitlab` from the user's or the system's configuration changes nothing and does not take a `none` away; the repository's own value comes last. §5.11 says so; the help is corrected in round 3.
2. Finding 2: as recommended. `GITHUB_TOKEN` goes to github.com only when `GITHUB_SERVER_URL` is not set or names github.com. §5.11.
3. Finding 3: a test that holds the lock while the link is written, if the tests' harness can; no hook in the product for it.
4. Finding 4: `GITHUB_SERVER_URL` is read as a web address only. §5.11.
5. Finding 5: the body of the project question must have the project's `id`. §5.11 has the general rule for an answer without a printed status.
6. The setting names no host: a known limit, said in §5.11; a setting for each remote needs a requirement and is M7-5 item 65. A file that the repository includes counts as the repository's. The server variables count in a shell as in a pipeline.
7. `--dry-run` handles the queue first: §5.11 says so now. FORMATS §8 has the members of `forge sync`.
8. The note for M5-10a is point 8 of that packet's design.
