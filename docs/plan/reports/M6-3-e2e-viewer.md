# M6-3-e2e-viewer: report

PACKET: M6-3-e2e-viewer
STATUS: done
REQS: REQ-SERVE-001, REQ-SERVE-002, REQ-SERVE-003, REQ-NFR-006, REQ-NFR-008

42 black-box tests of `git register serve` in `tests/e2e/tests/viewer.rs`, written from ARCHITECTURE §5.12, §7.5, §7.6, FORMATS §5.2, §6, §8, DECISIONS D59, D62, D64 and the research file. I read none of the code of the viewer, its tests, its report or its review. I did read what the binary answers, to find out how a page is built (which element holds a mark, where the form is); what a test demands comes from the specification.

38 pass. 4 fail, each for one finding below. They are left as the specification says.

## What changed

- `tests/e2e/tests/viewer.rs`: the tests.
- `tests/e2e/src/viewer.rs`: `serve` as a process of a test, killed on drop; an HTTP client over `TcpStream` with limits on every wait. Each answer that goes through it is checked for the six fixed headers, for no `Set-Cookie`, `Location` or CORS header, for `Allow` on 405 only, and for the key in no header and no body. Messages mask every run of 24 to 39 hexadecimal digits.
- `tests/e2e/src/html.rs`: a strict reader of the pages: elements from a fixed list, no handler, no `src` or `style`, one style sheet, every link and form relative and under the key; it resolves links and fills in forms as a browser does.
- `tests/e2e/src/store.rs`: `whole_picture`, every file of the register. `tests/e2e/src/lib.rs`: the two modules.

## Findings against the binary

| | Request | Answer | The specification |
|---|---|---|---|
| F1 | `GET /<key>/?rev=--output=x` | 503, "`git rev-list` was not run, because it is not known to leave the repository as it is. This is a bug of gitregister; please report it." | §7.2: a name from input is never an option. The guard held and nothing was written, but the name got as far as the arguments of Git, and the reader is told of a bug. Only names that begin with `--output=` do this: the other names that look like options, `--all`, `--exec=x` and `--output` alone among them, get 404 (F2). Test: `a_revision_that_looks_like_an_option_is_no_revision` |
| F2 | `GET /<key>/?rev=nope` | 404, "What 'rev' says in the address names no commit of this repository. …" | §5.12: "A value of a known key that cannot be used […] is 400 and the sentence names the key". The sentence does name it. Test: `a_revision_that_is_none_is_a_value_that_cannot_be_used`. Reading 1 |
| F3 | `GET /metrics` with the right `Authorization: Bearer`; also `/`, `*`, `/commits`, `/blobs/1`, `/repository`, `/commits/<id>/sessions` and an address in absolute form | 401, "The viewer answers only the one who started it: open the address that 'gitregister serve' printed." | §5.12: 401 is for a request that has neither form of the key; after the key, a path outside the table is 404, "and so is a target in absolute form or `*`". Test: `a_program_with_the_key_learns_that_a_path_is_not_there`. Reading 2 |
| F4 | `PUT /commits/<id>` with the right key and `Sec-Fetch-Site: cross-site`; the same for `PUT /-/liveness` | 403, "Refused: the Sec-Fetch-Site header says that a page of another site asked for this. …" | §5.12: "the third is judged last", so 405. Test: `the_site_of_a_request_is_judged_after_its_method`. Reading 3 |

None of the four lets anybody read anything. F1 is the one that I would fix in the code; F2 to F4 can also be settled by a sentence in §5.12.

## Scenarios

Seconds are of each test alone, on a machine that other builds kept at a load of about 23 (for the two of 14 s: 56, since I changed them later). The whole file took 34 to 47 s. It cannot take less than 30 s, the time that a client which never reads is given; that is one test, and the others run beside it.

| Scenario | Tests (seconds alone) | Result |
|---|---|---|
| 1. The three pages | `the_page_of_commits_lists_those_with_sessions` (1.8), `a_revision_that_is_none_is_refused` (0.4), `a_revision_that_is_none_is_a_value_that_cannot_be_used` (0.4), `a_revision_that_looks_like_an_option_is_no_revision` (0.5), `the_page_of_commits_goes_on_after_fifty` (1.5), `the_page_of_a_commit_has_each_session_with_its_evidence` (1.0), `the_page_of_a_session_has_its_facts_and_its_log` (0.6), `a_session_without_its_transcript_says_so` (0.6), `a_page_says_how_many_events_wait` (0.8), `the_viewer_works_with_sha_256_and_from_a_directory_below` (2.2), `a_register_with_nothing_in_it_is_a_page` (0.5) | F1, F2; the rest as specified |
| 2. Filter, search, pages | `a_long_log_has_pages_and_a_filter` (2.4), `the_search_counts_marks_and_finds_the_page` (4.7), `a_search_is_text_and_never_a_pattern` (1.3), `the_search_stops_at_ten_thousand_matches_and_says_so` (0.7), `a_large_transcript_is_shown_in_parts_that_are_named` (14.3) | as specified |
| 3. Hostile text | `hostile_text_stays_text` (2.7), `a_secret_of_a_transcript_is_on_no_page` (0.6); the policy header in every test | as specified |
| 4. Refusals | `a_foreign_host_or_origin_is_refused_whatever_else_is_right` (1.8), `a_request_of_another_site_is_refused_at_the_root_and_answered_under_the_key` (1.4), `the_site_of_a_request_is_judged_after_its_method` (0.9) | F4; the rest as specified |
| 5. The endpoints | `the_lookup_answers_for_up_to_500_commits_in_their_order` (0.4), `a_lookup_that_cannot_be_read_is_refused` (0.4), `a_commit_and_a_session_have_the_documents_of_gitregister` (1.5), `the_probes_tell_a_store_that_cannot_be_read` (1.1) | as specified; see reading 4 |
| 6. Methods and paths | `every_path_has_its_methods_and_no_other` (1.5), `a_path_that_is_not_in_the_table_is_404_whatever_the_method` (0.4), `a_program_with_the_key_learns_that_a_path_is_not_there` (0.4) | F3; the rest as specified |
| 7. Limits | `a_request_over_a_size_is_refused_and_the_next_is_answered` (0.6), `what_is_no_request_is_refused_and_the_next_is_answered` (0.9), `a_request_that_never_ends_is_given_up_after_five_seconds` (10.7), `a_connection_that_says_nothing_is_closed_after_half_a_second` (2.7), `a_client_that_never_reads_is_given_up_and_delays_no_command` (32.2) | as specified |
| 8. Read-only | `the_server_writes_nothing_and_reads_again_for_each_request` (4.5), `rewritten_commits_are_shown_as_they_are_now` (1.5); `drain`, `import` and `link` beside a server that is stuck are in `a_client_that_never_reads_…` | as specified |
| 9. The port | `a_port_that_is_taken_is_named_with_its_option` (0.5), `the_default_port_is_7788` (0.4), `the_server_listens_on_127_0_0_1_only` (0.4) | as specified |
| 10. Nothing is logged | `nothing_of_a_request_or_a_transcript_is_logged` (0.9) | as specified |
| 11. The key | `without_the_key_every_answer_is_the_same_refusal` (3.7), `every_link_and_form_leads_to_a_page_under_the_key` (14.1), `the_key_is_written_nowhere_and_is_another_one_each_time` (2.2) | as specified |

## Planted faults

The stand-in is a small program in front of the real binary: it passes every request on and changes the request or the answer in one way. The tests ran from a copy of the test program that finds the stand-in where it looks for `gitregister`, so no product code was touched. Each test passed with the stand-in without a fault (exit 0) and failed with it.

| Fault | Test that fails |
|---|---|
| every `Host` accepted | `a_foreign_host_or_origin_is_refused_whatever_else_is_right` |
| every `Origin` accepted | `a_foreign_host_or_origin_is_refused_whatever_else_is_right` |
| every `Sec-Fetch-Site` accepted | `a_request_of_another_site_is_refused_at_the_root_and_answered_under_the_key` |
| the key accepted in a cookie | `without_the_key_every_answer_is_the_same_refusal` |
| the key accepted in the query | `without_the_key_every_answer_is_the_same_refusal` |
| the key accepted in capital letters | `without_the_key_every_answer_is_the_same_refusal` |
| the 401 one byte longer for a commit that exists | `without_the_key_every_answer_is_the_same_refusal` |
| absolute links, with the key in them | `every_link_and_form_leads_to_a_page_under_the_key` |
| a `Set-Cookie` on pages | `the_page_of_a_session_has_its_facts_and_its_log` |
| `/<key>` answered with a redirect | `a_path_that_is_not_in_the_table_is_404_whatever_the_method` |
| the key written to a file of the register | `the_key_is_written_nowhere_and_is_another_one_each_time` |
| no policy header on 404 | `a_path_that_is_not_in_the_table_is_404_whatever_the_method` |
| `<script>` not escaped | `hostile_text_stays_text` |
| an `<img onerror>` not escaped | `hostile_text_stays_text` |
| `at` one too far | `the_search_counts_marks_and_finds_the_page` |
| the second page of a log is the first | `a_long_log_has_pages_and_a_filter` |
| `kind=tool` ignored | `a_long_log_has_pages_and_a_filter` |
| `after` ignored | `the_page_of_commits_goes_on_after_fifty` |
| "heuristic" left out of the evidence | `the_page_of_a_commit_has_each_session_with_its_evidence` |
| the lookup in reverse order | `the_lookup_answers_for_up_to_500_commits_in_their_order` |
| the 501st ID cut off in silence | `the_lookup_answers_for_up_to_500_commits_in_their_order` |
| `sessionIds` under another name | `a_commit_and_a_session_have_the_documents_of_gitregister` |
| readiness always 200 | `the_probes_tell_a_store_that_cannot_be_read` |
| no `Allow` on 405 | `every_path_has_its_methods_and_no_other` |
| a drain before each request | `a_page_says_how_many_events_wait` |
| a drain before each request | `the_server_writes_nothing_and_reads_again_for_each_request` |
| answers kept from the first request | `the_server_writes_nothing_and_reads_again_for_each_request` |
| the path printed on standard error | `nothing_of_a_request_or_a_transcript_is_logged` |
| 5 s for a connection that says nothing | `a_connection_that_says_nothing_is_closed_after_half_a_second` |
| a second listener on `::1` | `the_server_listens_on_127_0_0_1_only` |

30 runs, 29 faults, every one caught. A 30th fault, a body cut to 64 KiB instead of refused, proves nothing: its test fails with the stand-in alone too, because the stand-in has no limits of its own.

The other way round, for the findings: with a stand-in that corrects F1 to F4, the four failing tests pass. So they fail for these findings and nothing else.

## Places with two readings

The reading that is tested stands first.

1. A `rev` that names no commit: 400, as for every value of a known key that cannot be used; or 404, because the thing that is named is not there. The binary gives 404 (F2).
2. The right key in the header, and a path that is not in the table: 404; or 401, because the bracket in "The key of a run" lists "a path whose first segment is not the key" without a condition. With the second reading `*` could never be 404, which §5.12 asks for. The binary gives 401 (F3). The other tests accept both.
3. "Judged last" for `Sec-Fetch-Site`: after the path and the method; or only after the key, as "the JSON endpoints, after their key" can be read. The binary does the second (F4).
4. `/agent_sessions/<id>` for a session without a transcript here. §5.12 and the packet say "as `transcript --json` writes it", which is `{session, transcript, error}`. FORMATS §5.2 says that the viewer endpoints return the AgentSession view, with `access.level` `summary`, `reason` `not-local` and an empty `transcript`. Tested: the document of the command, and status 200, since §5.12 names 404 for an unknown session alone. A client that reads contract v1 gets a 200 without `contractVersion` this way. I recommend the document of FORMATS §5.2 here, and a decision before anybody uses the endpoint.
5. The form of an endpoint's own errors: "an answer that refuses is `text/plain` with one sentence", or `{"error": …}` as the row of `/agent_sessions` has it. For a lookup with a body that cannot be read the tests demand 400 and a reason, in either form; the binary sends `{"error": …}`. A program expects JSON there.
6. 501 IDs: 400; or 413, since "at most 500" is a limit too.
7. Which of the statuses belongs to which limit. Tested: 408 for time, 413 for a body, 400 or 431 for header lines, the header block and a long request line. A `Content-Length` that is no number of this machine may be 400 or 413.
8. Where 16 KiB ends: whether the line ends and the blank line count. Tested: 16,000 bytes in all are taken, 16,584 are not.
9. A whole commit ID that this clone does not have. `/<key>/view/commit/<id>` is a page that says "not in this clone", and `/commits/<id>` is an empty list; or 404. A link can name a commit that is not here, so the first.
10. "Date" on the page of a commit: the author's, as in `git show`; or the committer's.
11. A key of a session whose `:` is written `%3A` in the address names the same session; or 404. Programs that encode a part of a path write it so.
12. The start of a session ID in an address. §7.5 lets commands take 8 digits; the table of §5.12 says "session ID or key". One digit is tested as 404. The binary gives 404 for 8 digits too, which no test demands.
13. "Marked more strongly": the one `mark` element that differs from all others on its page.
14. A search without a match: no mark, no link to a match, and one of "no match", "0 of 0" or "nothing". The entries may stay.
15. A list of exactly 50 commits: no link to a next page; or one that leads to an empty page.
16. The pages and endpoints when the store cannot be read: 500 or more, never a list that is empty. §5.12 says this for readiness only (503).
17. Two `Host` headers, a folded header, a space before a colon, a request line of four words: a status from 400 to 499. §5.12 does not name them.
18. A body in chunks or with two lengths: refused, or the connection is closed. Never 200.
19. Not tested, because either answer seems right: `bearer` in small letters, a key of which a digit is written `%XX`, matches that overlap (`aa` in `aaaa`), two equal IDs in one lookup, HTTP/1.0.

## What I did not verify

- **Another address of the machine.** `std` cannot list the addresses. A UDP socket that is connected to an address for documentation (192.0.2.1, 2001:db8::1) sends nothing and tells which address of its own the machine would use. The test tries that one, `::1`, and on Linux 127.0.0.2. On this Mac it found the IPv4 address and no IPv6 address, so the test tried that one and `::1`. On a machine without a network only `::1` is left, and the test prints that it found no other.
- **Linux.** Nothing of this ran there. The tests of a client that never reads and of a refused large body depend on how the system buffers and resets connections.
- **A real browser.** The policy, the links and the forms are checked by my reader of HTML, not by a browser.
- **The time of the comparison of the key** ("does not depend on where the two differ"): not measurable from outside without many thousand runs.
- **The random source that fails** (status 2): cannot be brought about from outside.
- **Port 80**, where the names count without a port: needs rights that a test does not have.
- **Ctrl-C**: the tests end the server with a signal that it cannot catch.
- A session in two states, and records of a newer format, on the pages.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`). The fast gate does not run the end-to-end tests. `scripts/gate full` runs them and will be red for F1 to F4; I did not run it.
- `cargo test -p e2e --no-fail-fast`, once, whole: 334 passed, 4 failed. The four are those of F1 to F4; every test that was there before passes.
- `viewer.rs` alone: seven runs of the whole file since its last test was added, four of them before the correction below, at loads from 5 to 57. The same four tests failed each time and no other.
- tests added: the 42 in the table of scenarios.
- mutation check: the table of planted faults.

**A fault of mine, corrected.** The SHA-256 test first started the server as `git register serve`. Git runs the program as a child of its own, so the guard killed Git and left the server running, and my look for leftovers searched for the wrong name. Nine such servers, on 127.0.0.1 and each on a made-up repository, ran for 60 to 80 minutes. I found them after the restart of the session, made sure that they were of this copy, and stopped them by their process IDs. The test now starts `git-register` itself and checks at its end that nothing answers on the port. No server was left after the runs that followed. So no test of this file goes through `git register serve`; the second name of the program is covered.

## Not done / known gaps

Every scenario has its tests. What they cannot show is in "What I did not verify".

## Needs a decision

1. F2, F3, F4 (readings 1 to 3): change the binary, or the sentence in §5.12? I recommend the binary for F3, because a program with the right key is told to look for a fault in its key. For F2 and F4 a sentence in §5.12 is enough: 404 for a name that is no commit is as good for a person, and a request of another site is refused either way. The test of each then changes with the sentence.
2. Reading 4: which document `/agent_sessions/<id>` gives for a session without a transcript here. I recommend the one of FORMATS §5.2.
3. Reading 5: say in §5.12 that the endpoints refuse a request in JSON.

## Out-of-scope observations

- The new files are not tracked by Git yet, so `nix build` and `nix flake check` do not see them until they are staged.
- When a test process is killed, as at the restart of the session, no guard runs, and a server that it started lives on. None was left this time.
- Directories of tests that were cut off are under `/private/tmp/nix-shell.*`. I do not know which agent they belong to and left them.

GATE-BLOCKED: `scripts/gate fast` passes; `scripts/gate full` will be red, because four acceptance tests fail (F1 to F4)

## Round 2

PACKET: M6-3-e2e-viewer (round 2)

The tests now follow the architect's decisions and the new text of ARCHITECTURE §5.12. Where the text above says something else (findings F2 and F4, readings 1 to 5, decisions 1 to 3), this section replaces it. There are 43 tests. Against the binary of this copy, which is older than the decisions, 37 pass and 6 fail.

### What changed

| Decision | Test | Now |
|---|---|---|
| F2 | `a_revision_that_names_no_commit_is_not_there` (was `a_revision_that_is_none_is_a_value_that_cannot_be_used`) | 404, `text/plain`, the sentence names `rev`; six names, with and without `all=1` |
| F1 | `a_revision_that_looks_like_an_option_is_no_revision` | exactly 404 and `text/plain`, no longer any status from 400 to 499 |
| F3 | `a_program_with_the_key_learns_that_a_path_is_not_there`; also `a_path_that_is_not_in_the_table_…` and `a_commit_and_a_session_have_…`, which took 401 or 404 before | 404 and `text/plain` |
| F4 | `the_site_of_a_request_is_judged_between_its_path_and_its_method` (was `…_is_judged_after_its_method`) | Unknown path and another site: 404 with the key, 401 without. Known path, another site, wrong method: 403, and for the probes without a key too. Known path, same site or none, wrong method: 405 with `Allow`. Under the key the site does not count: 405 |
| 2 | `a_session_without_its_transcript_is_a_summary_document` (new) | status 200, the same members as a whole document and no others, `access` as decided, an empty `transcript`; for a session known from a link alone and for one whose content is not here, by key and by ID |
| 3 | the lookup (a body that cannot be read, 501 IDs), an unknown session, the endpoints when the store cannot be read | `{"error": "<one sentence>"}` as `application/json` |
| 3 | 401, 403, 404 for a path outside the table, 405, 408, 413, 431 | `text/plain` |

`tests/e2e/src/viewer.rs` has one more check, `refused_in_json`.

### Tests that fail against the old binary

| Test | Why |
|---|---|
| `a_revision_that_looks_like_an_option_is_no_revision` | F1: 503 for `--output=x` |
| `a_program_with_the_key_learns_that_a_path_is_not_there` | F3: 401 |
| `a_path_that_is_not_in_the_table_is_404_whatever_the_method` | F3: 401 for `POST /commits/<id>/sessions` with the key |
| `a_commit_and_a_session_have_the_documents_of_gitregister` | F3: 401 for `/commits/<id>/sessions` with the key |
| `the_site_of_a_request_is_judged_between_its_path_and_its_method` | F3 alone: 401 for the unknown paths with the key. The order of site and method is right already |
| `a_session_without_its_transcript_is_a_summary_document` | decision 2: 200 with `{"session", "transcript", "error"}` |

F2 and decision 3 need no change of the binary: their tests pass.

### Evidence

- `nix develop -c cargo test -p e2e --test viewer`, once: 37 passed, 6 failed, 32.9 s. Formatting, clippy for this package, the source rules and the requirement references are clean. I did not run the gate or the other end-to-end tests again, as asked.
- No binary I have passes the six, so I ran them against the stand-in with the decided behaviour: all six pass, and so do the tests of the unknown `rev`, of the lookup that cannot be read and of the methods. Seven faults planted in it are each caught: the old error document, a wrong `access.reason`, 405 before 403, 403 before 404, a lookup refusal as text, a 405 as JSON, 400 for an unknown `rev`.
- No server of this copy is left.

### Places that still have two readings

1. The new sentence says that the endpoints refuse in JSON "once the key is right and the path is theirs". By its words that takes in 403 for another site, 405, 408 and 413 on an endpoint. The decision lists those as `text/plain`, and so do the tests. The sentence could name them.
2. A `rev` that is no possible name (`HEAD~1..HEAD`, `^HEAD`, a control character): 400 or 404. The tests take both; the binary gives 404.
3. A `Content-Length` twice or without a number, and a body in chunks, on the lookup: the tests ask for no type of the answer.

GATE-BLOCKED: `scripts/gate fast` passed in round 1 and does not run these tests; `scripts/gate full` will be red until the binary has F1, F3 and decision 2
