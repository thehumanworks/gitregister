PACKET: M6-2-serve (follow-up after M6-3)
STATUS: done
REQS: REQ-SERVE-001, REQ-SERVE-002, REQ-SERVE-003, REQ-NFR-008, REQ-QUERY-001, REQ-QUERY-005, REQ-INST-005

Worked in `.work/m62c` (`5527dff`, with the tester's changed `tests/e2e/tests/viewer.rs` and `tests/e2e/src/viewer.rs`, which I did not touch).

## What changed

- **F1.** One rule in one place, `is_never_asked` in `crates/cli/src/code.rs`: a name or range that begins with `-` (or holds a NUL) is never given to Git. `find`, `range` and `walk` ask it, and every command and page that takes a revision goes through one of these three: `show`, `log`, `blame`, `sessions`, `resolve` with `--from`, `link`, `unlink`, and `rev` of the viewer. The commands answer status 2 with "'...' names no commit of this repository", the viewer 404. A dash behind `..` (`HEAD..--output=x`) is not at the start of the argument and stands after `--end-of-options`, so Git still gets it and finds nothing.
- **A control character in `rev`.** `rev=a%00b` was 400 and is now 404, by the sharper sentence of 5.12. `rev=%` stays 400: it is no percent encoding, so there is no name to look for.
- **F3.** At the root, with the right Bearer key, a path outside the table, `*` and the absolute form are 404. Without the key everything but the two probes stays 401.
- **F4.** The order was different in one case: `/commits/HEAD`, `/agent_sessions/` and other paths whose name has no valid form were 403 for another site, before the 404. Now the order is key, path, `Sec-Fetch-Site`, method, value of the query.
- **F2.** Nothing to change: the sentence names `rev`.
- **Summary document.** `GET /agent_sessions/<id>` of a session without a transcript to print answers the summary of FORMATS 5.2 from the ledger. `write_summary` in `crates/adapters/src/view.rs` shares the writer with the whole document. What `transcript --json` prints is unchanged.
- **Refusals of the endpoints.** No change was needed: 401, 403, 405 and the limits are `text/plain`, the handlers' 400, 404 and 503 are JSON. A name without the form of an ID (`/commits/HEAD`) is a path outside the table, so 404 `text/plain`.

## Evidence

- Gate: `RESULT: PASS`
- `cargo test -p e2e --test viewer`: 43 passed, 0 failed. This is the only end-to-end program I ran.
- New tests: `ranges::a_name_that_looks_like_an_option_names_nothing` (21 names, 12 command forms, nothing written, and Git is not given a `--output=x` in front), `serve::endpoints::a_session_without_a_transcript_has_a_summary` (not here, damaged, newer, scrubbed, purged, never captured; by key and by ID), `the_ledger_alone_gives_a_summary` (adapters).
- Tests that held the old sentences and were changed to the new ones: `http_route.rs` (401 to 404 after the key; site before method; NUL in `rev`), `crates/serve/tests/key.rs` `a_page_is_below_the_key` (401 to 404 with the Bearer key), `serve::endpoints::the_document_of_a_session` (its cases without a transcript moved to the new test). Extended: `serving.rs`, `serve::pages::a_revision_that_there_is_not`.
- The code and most tests of this follow-up were written in one go, so I did not see the new tests fail before the code. The breaks below stand in for that.
- Mutation check by hand, each break restored and the diff compared afterwards:

| Line broken | Test that failed |
|---|---|
| dash rule off | `a_name_that_looks_like_an_option_names_nothing`, `a_revision_that_there_is_not` |
| NUL rule off | `a_revision_that_there_is_not` |
| rule not asked in `walk`; in `range` | `a_name_that_looks_like_an_option_names_nothing` (both) |
| unknown path after the key 401 | `a_path_that_is_not_in_the_table_is_not_found`, `the_key_has_one_place_for_each_path` |
| site judged below the key too | `a_request_from_elsewhere_is_refused`, `other_methods_are_refused` |
| site judged before the path | `a_path_that_is_not_in_the_table_is_not_found` |
| summary ignores the ledger entry; summary not used | `a_session_without_a_transcript_has_a_summary` (both) |
| provider from the key left out | `the_ledger_alone_gives_a_summary` |

## Not done / known gaps

- `cargo mutants` and the other end-to-end programs were not run, and there was no trial by hand. No `serve` was left running.

## Needs a decision

- The summary has one word for every reason: a purged, scrubbed, damaged or never captured session also says `not-local`, because FORMATS 5.2 has no other. A client cannot tell them apart; the page and the command can.
- Without an entry in the ledger (never captured, purged, scrubbed) `startedAt`, `endedAt` and `metrics.steps` are `null`, and `provider.kind` and `label` come from the key. FORMATS 5.2 does not say this. I chose `null` over a made-up 0.
- `title` is `null` in every summary, because the ledger has no title.

## Out-of-scope observations

- The text of ARCHITECTURE 5.12 in this copy is older than the two sentences I followed; the main repository has them.
- New file to stage: this report. The change of `docs/plan/reports/M6-3-e2e-viewer.md` in the copy is not mine.
