PACKET: M6-1-viewer-pure
STATUS: done
REQS: REQ-SERVE-001 and REQ-SERVE-003 (the pure half: no socket is opened here), REQ-NFR-008. Also named where a test shows them: REQ-NFR-006, REQ-NFR-007, REQ-NFR-009, REQ-LINK-006

*Round 1 stands as it was reported, but for one corrected line under "Not done". "Round 2" at the end says what changed since, and wins where the two differ.*

## What changed

Core (request, route, answer headers):
- `crates/core/src/lib.rs`: `pub mod http`.
- `crates/core/src/http/mod.rs`: what the module offers.
- `crates/core/src/http/read.rs`: `read_request` over the bytes received so far, with the limits of §5.12. Answers `Incomplete`, the request, or the status that refuses it.
- `crates/core/src/http/route.rs`: the three refusals, then the methods, then the table of paths. `Route::Lookup` says how many IDs it takes (500).
- `crates/core/src/http/query.rs`: the filter, search and page of a session, the list of commits, and the queries that lead to their neighbours.
- `crates/core/src/http/answer.rs`: `response_head` with the fixed headers, the same for every answer.

Render (pages):
- `crates/render/src/html.rs`: `pub mod viewer`. `write_entry` now takes how a text is written, so that the viewer can mark matches. `transcript --format html` passes the plain way.
- `crates/render/src/html/viewer.rs`, `viewer/start.html`, `viewer/viewer.css`: what the three pages share, and the style sheet (`STYLE`).
- `crates/render/src/html/viewer/commit.rs`: `commits_page` and `commit_page`.
- `crates/render/src/html/viewer/session.rs`: `session_page`.
- `crates/render/src/html/viewer/search.rs`: count, marks, active match and page.
- `crates/render/src/html/viewer/shown.rs`: whether a transcript is here, and the words for evidence.

Tests: `crates/core/tests/http_request.rs`, `crates/core/tests/http_route.rs`, `crates/render/tests/viewer/` (one test binary, seven files).

## Evidence

- gate: `RESULT: PASS`, in the second of two runs over the same code. The first ended `RESULT: FAIL`, and its tests stopped there: `pause::a_pause_waits_for_the_drain_that_runs` (`crates/cli/tests/cli/pause.rs:85`) found the lock `Busy` where it expects `Held`, on a machine with a load of about 50. Alone it then passed 5 times of 5. See "Out-of-scope observations".
- tests added: 9 for reading a request and the headers, 11 for routes and queries, 38 for the pages. Those that carry the acceptance list:

| Acceptance | Tests |
|---|---|
| 2, requests | `a_request_that_is_not_well_formed_is_refused`, `each_limit_holds_at_its_edge`, `a_request_is_incomplete_until_its_last_byte`, `a_flood_is_refused` |
| 3, routes | `every_row_of_the_table_is_a_route`, `a_request_from_elsewhere_is_refused`, `a_path_that_is_not_in_the_table_is_not_found`, `other_methods_are_refused` |
| 4, inert text | `the_bytes_of_a_hostile_text`, `a_hostile_session_is_inert` (1,500 generated sessions, read by Python's HTML parser against a list of allowed elements and attributes), `a_hostile_commit_is_text`, `a_page_that_is_not_inert_is_found` (the check itself finds 13 kinds of bad page) |
| 4, search | `a_text_is_found_as_it_is_shown`, `the_page_holds_the_active_match`, `a_search_leads_to_its_first_match`, `the_kinds_and_the_search_go_together`, `the_count_stops`, `the_marks_are_the_matches_and_change_nothing_else` (1,500 generated searches against a second way of counting) |
| 4, nothing to show | `a_session_that_is_not_here_has_a_summary`, `a_session_that_was_removed_shows_nothing_of_it`, `a_list_without_commits_says_so` |

- `transcript --format html` is unchanged: its existing tests, with the stored pages, pass unedited, and `a_page_has_the_entries_of_the_transcript` finds the viewer's entries equal to its entries byte for byte (300 generated sessions).
- mutation check by hand: `viewer.rs`, `page.ours("&quot;")` in `attribute` changed to `"&amp;"`. `the_field_holds_the_text` and `the_marks_are_the_matches_and_change_nothing_else` failed. Changed back.
- mutation run (`scripts/qa/mutants.sh`), all new files and `html.rs`:

| Files | Mutants | Caught | Do not compile | Survived |
|---|---|---|---|---|
| `core/src/http/*.rs`, first run | 175 | 161 | 9 | 5 |
| `render/src/html.rs`, `viewer.rs`, `viewer/*.rs`, first run | 147 | 132 | 9 | 6 |
| `query.rs`, `route.rs` again, after the fixes | 114 | 107 | 7 | 0 |
| `viewer/search.rs` again, after the fixes | 47 | 45 | 1 | 1 |

  The 11 survivors: 7 were gaps in tests, now closed (a refusal of `at` could name `page`; the two `Debug` texts; a search whose first match is not on page 1, or that finds nothing while a page is chosen). 3 were code without effect, now simpler or gone. 1 is equivalent, see "Needs a decision".
  Each mutant was tested only against the test files of this packet plus `html` and `pages`, without debug information, because a run of all tests took minutes for each mutant on this machine. That can miss a catch but not invent one.
- looked at: a commits page, a session page and a search in headless Chrome, with made-up text. The search in the light and the dark setting, the other two in the dark one only.

Not verified:
- Tests were not seen to fail before the code existed. The core tests were written first but first run with the code in place, and the page tests were written after the pages. The mutation runs stand in for that.
- No real browser request was made: there is no server yet. The jump to `#match` was not seen in a browser (the headless screenshot of a page opened at a fragment came out empty).
- `scripts/gate full` was not run.

## Not done / known gaps

- There is no page for an error. `Refusal` has a status and a sentence, but M6-2 needs an answer in text or its own page for, say, an unknown `?rev=`.
- Entries are not cut. §5.12 says they are cut "as `transcript --format html` cuts" them, and that command cuts nothing. A page of 200 huge entries is as large as they are.
- When the log is here, each request reads its entries three times: for the facts, to count the matches and divide the log into pages, and to show one page (corrected after the audit; this said twice). The time for a very large transcript was not measured.

## Needs a decision

1. **Accept one equivalent mutant**, because the list is the architect's: `crates/render/src/html/viewer/search.rs:249:9: replace <impl Write for Nowhere>::write_str -> fmt::Result with Ok(Default::default())`. `Nowhere` forgets what is written and returns `Ok(())`, which is that value. Recommendation: accept.
2. **`serve --port 80`**: a browser leaves `:80` out of `Host` and `Origin`, so §5.12 as written refuses every request there with 403. Recommendation: M6-2 refuses port 80 with a sentence, or §5.12 allows the names without a port for 80.
3. **405 without `Allow`**: RFC 9110 asks for that header, and §5.12 gives a fixed list of headers for every answer. I followed §5.12. Recommendation: leave it.
4. **Entries that are cut** (see above). Recommendation: correct the sentence in §5.12, or give a limit for one entry in both commands.

How I read what §5.12 leaves open; please object if one is wrong:
- A bad value of a known key (`at=0`, an unknown kind, `find` over 200 bytes, a repeated key other than `kind`) is 400 and the sentence names the key. An unknown key is ignored, and an empty value counts as absent.
- `Host`, `Origin` and `Sec-Fetch-Site` are compared byte for byte, so `LOCALHOST:7788` is refused. A request without `Host` is refused with 403.
- `at` or `page` past the end shows the last one. `at` wins over `page`. With `find` and `page` alone, that page is shown and its first match is active, so that the pages can be turned during a search.
- Text is searched as it is shown: a right-to-left override is found as `\u{202e}`. Names of tools, IDs, paths, summaries, arguments and results are searched too, and a folded part with a match is open.
- A line end must be CR LF; a bare LF is 400. Too many header lines are 431.

## Out-of-scope observations

- Words that now stand twice, because their owners were outside the file list: those for evidence and the start of a prompt (`crates/cli/src/view.rs`, `show.rs`), and the sentences for links that were not read (`crates/render/src/session.rs`). Tests here fix the words, but nothing compares the two places. Recommendation: M6-2 makes the command line use those of `render`.
- The session page tells people to run `git register transcript --fetch`, which must exist before the viewer ships.
- `pause::a_pause_waits_for_the_drain_that_runs` can fail when the machine is busy. It takes the lock again at once, after the `pause` before has ended. A likely cause, not proven: a child process that another test starts at that moment holds a copy of the lock's file handle until it runs its program. This packet changes nothing in `cli` or `host`. The test could try for a while, as `QA-1-cost-tests-under-load` did for others.

# Round 2

Done from ARCHITECTURE §5.12 of the main tree (`c7ddcd7`): the four decisions, and the six points of the audit of round 1.

## What changed

- `crates/core/src/http/answer.rs`: a 405 carries the methods of its path in its type (`Status::MethodNotAllowed(Methods)`), so its `Allow` cannot be forgotten and no other answer can have one. New: `refusing_answer(status, sentence, has_body)`, the whole `text/plain` answer.
- `crates/core/src/http/route.rs`: port 80 without a port in `Host` and `Origin`. The path is looked up before the method, and both before the values of the query. `Refusal::answer(has_body)` gives the whole answer. `MOST_LOOKED_UP` is private.
- `crates/core/src/http/read.rs`: `Parsed::Refused` holds a `Refusal` and no bare status, so that the refusals of the reader (400, 413, 431) have a sentence too.
- `crates/core/src/http/query.rs`: `find` takes 200 characters, and refuses a character that the page shows as an escape. `KINDS` and `percent_encoded` are private.
- `crates/render/src/html/viewer/bound.rs` (new): what is shown of an entry, and the line about what is left out.
- `crates/render/src/html/viewer/search.rs`, `session.rs`: pages of 200 entries or 2 MiB. Only the first 10,000 matches are counted and marked. A folded part is open only when a mark can be in it.
- `crates/render/src/html.rs`: `write_entry` gets the arguments of a tool call as text. What `transcript --format html` writes is the same.
- `crates/render/src/html/page.rs`: only the comment at its top, as the audit asked. The file is not in the packet's list.

For M6-2: `Refusal::answer(has_body)` serves every refusal of `read_request` and `route`. Pass `false` for `HEAD`. `refusing_answer` is for its own: 408, 503, and 404 for an unknown `?rev=`.

## Evidence

- gate: `RESULT: PASS` (one run, over the final code of this round)
- tests added or made stricter:

| Point | Tests |
|---|---|
| Port 80 | `on_port_80_the_names_count_without_a_port` (also ports 0, 443, 7788 and 8080, where they do not) |
| 405, `Allow`, refusals as text | `other_methods_are_refused`, `every_answer_has_the_same_headers`, `a_refusal_is_a_sentence` |
| Path before method | `a_path_that_is_not_in_the_table_is_not_found`, now with 12 methods for each path |
| Bounds in bytes | `a_page_is_full_with_2_mib_of_text`, `the_search_follows_pages_that_the_bytes_end` (300 entries of 100 KiB, 15 pages), `a_long_entry_is_cut_at_a_character`, `the_parts_of_an_entry_share_the_room`, `arguments_are_not_cut_within_an_escape`, `a_long_list_of_paths_is_cut_between_two` |
| Search in a cut entry | `a_search_does_not_look_at_what_is_left_out` (an entry of 5 MiB with a match on each side of the cut) |
| Audit, major: only 10,000 matches | `the_count_stops` (the input of the audit is its last row; every page of every log is looked at), `a_part_without_marks_stays_folded` |
| Audit 1: inertness checker | `a_page_that_is_not_inert_is_found` with three more bad pages, `a_hostile_session_is_inert` with two more searches |
| Audit 2: `find` | `a_value_that_the_viewer_does_not_take_is_refused`, `a_text_with_a_character_that_is_shown_as_an_escape_is_refused`, `what_cannot_be_found_is_refused` (every character of Unicode) |

- The tests of the bounds (7) and of the audit's points in `render` (4) were run before the code and failed for the behaviour that was missing. Those of `core` were not run before.
- mutation check by hand: `page.ours("&quot;")` in `attribute` changed to a raw `"`. `a_hostile_session_is_inert` failed, as the audit asked, and so did `the_field_holds_the_text` and `the_marks_are_the_matches_and_change_nothing_else`. Changed back.
- mutation run, with the same choice of test files as in round 1:

| Files | Mutants | Caught | Do not compile | Survived |
|---|---|---|---|---|
| `core/src/http/*.rs` | 182 | 173 | 9 | 0 |
| `render/src/html.rs`, `html/page.rs`, `viewer/bound.rs`, `viewer/search.rs`, `viewer/session.rs` | 143 | 137 | 5 | 1 |

  The one that survived is the equivalent mutant that you accepted. Its line is now 283: `crates/render/src/html/viewer/search.rs:283:9: replace <impl Write for Nowhere>::write_str -> fmt::Result with Ok(Default::default())`.
  Two of the 173 (`refusing_answer`) first ran into the time limit: the test program had been started and had printed nothing, on a machine with a load of about 45. Run again alone, both were caught within seconds.

## Not done / known gaps

- The bound is on the text and not on the bytes of the page. The worst text, all control characters or `&`, is written as about five times as many bytes, so a page can come to about 10 MiB.
- `scripts/gate full` was not run, and the pages were not looked at in a browser again.

## Needs a decision

Only my reading, please object if one is wrong:
- Bytes are counted as the transcript has them, and for arguments as the JSON that is shown. All texts of an entry share its 1 MiB: first its text, then name, ID, summary, paths, arguments and result. A part with no room left is not there, and is not shown as empty.
- A path is shown whole or not at all, because the start of a path is another path. Each path also takes 40 bytes of the room for its markup. Without that, an entry with half a million paths of one letter would make a page of 18 MB.
- The line with the count also says how many entries are cut and were searched in part, on every page of the search. Otherwise "no match" would claim more than was looked at.

## Out-of-scope observations

- The list of characters that are shown as an escape now stands in `core` (`http/query.rs`) and in `render` (`visible.rs`). `what_cannot_be_found_is_refused` keeps the two equal. One list in `core`, used by `render`, would be better, but `visible.rs` is not in this packet.
- §5.12 has a slip: "`POST` for the one lookup; After the three refusals".
