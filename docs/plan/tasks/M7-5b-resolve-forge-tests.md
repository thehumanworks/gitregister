# M7-5b-resolve-forge-tests: the hardening list, second group
Milestone: M7    Agent: implementer    Depends on: M7-5 (its list and `docs/plan/reports/M7-5-hardening.md`)

## Goal
Items 65 (first, see point 0), 35, 36, 37, 45, 61 (in part), 80, 95 b, 96, 98, 119 and 131 of `docs/plan/tasks/M7-5-hardening.md` are closed, each with a test that fails first or a guard that is shown to be held. The text of an item is there; below is only what is fixed on top of it.

## Requirements
- REQ-LINEAGE-004, REQ-LINEAGE-003: `resolve` finds what a rewrite left, and says when it could not look.
- REQ-FORGE-005: which forge a remote is on. REQ-FORGE-001, REQ-FORGE-002: one comment of its own on a request.
- REQ-NFR-006, REQ-INST-005.

## Design
0. **65, first and by itself** (DECISIONS D100 point 4, REQ-FORGE-005 as changed). Today `register.forge = gitlab` holds for every remote of the clone whose host is not public, so `forge sync --remote <other>` sends the enterprise token to that host. `register.<remote>.forge` (`github`, `gitlab`, `none`) says the forge of that remote's host; it wins over `register.forge`, and it counts from the same places as that one does (`none` from everywhere, the other two from the repository's own configuration alone). `register.forge` as `github` or `gitlab` holds only while the fetch URLs of all remotes, as Git resolves them, name one host that is not public; with more than one, a run that would use it is refused with status 2 before anything is asked, and the message names the hosts and the command that sets the new key. Remotes without a host (a path) do not count. A public host is never changed by either key, and neither is the host that a pipeline names. Two ports of one host are two servers. The invariant for a property test: a token goes to a host only if that host is public, is the pipeline's, or a setting that holds names it. Give the sentences for ARCHITECTURE §5.11 and the table of the configuration (line 132). `crates/cli/src/config.rs` and `crates/cli/src/table.rs` (the help page) may change for this point, as little as possible: two other threads add lines there.
1. **36.** Ask `is_refused` after the first failure and not after 500; "no patch was ever made" gives `candidatesNotSearched` true and, with `--write --accept-candidates`, status 2, as FORMATS §8 and ARCHITECTURE §5.7 say. One damaged commit among good ones must not stop the search. The expectation of `the_search_ends_when_git_fails_too_often` changes for this reason only.
2. **37.** A linked commit gets no patch when every commit asked about with the same paths has failed, and the linked commits have a limit of their own. The text says how many commits the limit stands for when directories are lost.
3. **35.** One line after the write, only when `trailer` links were written and `--accept-candidates` was given. At the limit of failures the answer names a refused setting as a possible cause. Leave `diff-tree --always` alone.
4. **131.** A run of `forge comment` that created its comment and then cannot list the comments ends with status 2 as today, and says that it created the comment, with its ID, and that the next run finds it. The same for any other stop after a write that is known to have landed (replaced, deleted): look at each and say in the report. `--json` stays as it is.
5. **95 b.** The port of the pipeline's server counts where the pipeline gives one (`CI_SERVER_PORT`, `CI_SERVER_URL`): see which of them GitLab documents and what they hold for the usual port. A remote with ssh has no web port: then the host alone decides, as today.
6. **61, two parts.** `forge sync -- --output=x` and `forge comment` with such an argument go into the table test of option-like names. The JSON functions that `forge/page.rs` copies from `resolve/page.rs` stand once.
7. **98.** `History::new` in `tests/e2e/tests/forge.rs`: no test can reach a real host by it, also when a later helper runs `fetch` or `sync` there. The product is still told by its host name where the test is about that.
8. **80 and 96.** No test of these four judges by a clock alone that a loaded machine can break: `a_connection_that_says_nothing_is_closed_after_half_a_second`, `a_client_that_never_reads_is_given_up_and_delays_no_command` (`tests/e2e/tests/viewer.rs`), `a_long_range_of_one_session_is_resolved_again_…` (`crates/core/tests/resolve.rs`), `those_that_a_session_started_are_counted_in_one_pass` (`crates/core/src/query/tests.rs`). Count where the code gives a count through a seam that the tests own. What the test guards must still turn it red: put the slow way in once and show it.
9. **45 and 119.** Take the guard out, see which test turns red. When none does, make the test stricter. 119 may be held by `crates/cli/tests/cli/sync/shared_with.rs` since M5-10a.

## Model
none for `resolve` and the tests: no protocol. `forge comment` (point 4): the model `comment`; no step of it changes, only what a stopped run says.

## Files
May create or change: `crates/cli/src/resolve.rs`, `crates/cli/src/resolve/**`, `crates/cli/src/forge.rs`, `crates/cli/src/forge/**`, for point 0 `crates/cli/src/{config,table}.rs`, `crates/core/src/forge.rs`, `crates/core/src/forge/**`, `crates/core/src/query/**` and `crates/core/src/resolve/**` for a seam of a test, their tests, `crates/cli/tests/cli/{resolve,forge}*`, `crates/cli/tests/cli/went/sharing.rs`, `crates/cli/tests/cli/sync/shared_with.rs`, `tests/e2e/**`.
Must not change: `crates/cli/src/{code,table,sync,serve,scan,drain,purge,fetch}*`, `crates/host/src/**`, `crates/adapters/**`, everything of packet M7-5a.

## Acceptance
1. One test each that failed before, or the guard that was broken and the test that it turned red, by name in the report.
2. A trial by hand with the built binary for 36 and 131, against a stand-in forge.
3. `scripts/gate fast` passes, and the e2e targets `forge`, `forge_comment`, `viewer` and those of `resolve`.

## Out of scope
Every other item. New commands, flags or formats.
