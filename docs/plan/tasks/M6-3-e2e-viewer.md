# M6-3-e2e-viewer: end-to-end tests of the viewer, from the specification
Milestone: M6    Agent: acceptance-tester    Depends on: M6-2 (landed, `5540efd`)

## Goal
Black-box tests of `git register serve` against the built binary and real Git, written from PRODUCT and ARCHITECTURE §5.12 without reading the implementation.

## Requirements
REQ-SERVE-001, REQ-SERVE-002, REQ-SERVE-003, REQ-NFR-006, REQ-NFR-008 (read each in `docs/spec/PRODUCT.md` and name it in the tests that cover it).

## Scenarios
Start the binary with `serve --port 0`, read the URL from its first line, speak HTTP through `std::net::TcpStream` (no `curl`), stop the process at the end of each test whatever happens. The printed URL is `http://127.0.0.1:<port>/<key>/` (DECISIONS D64): the pages and the style sheet are under `/<key>/`, the JSON endpoints are at the root and take `Authorization: Bearer <key>`, the two probes take nothing. Where a scenario below says "a page route" it means one under the key, and "an API route" one with the Bearer key, unless it says otherwise.

1. The three pages for a repository with imported sessions and links: the commits page lists exactly the commits with sessions, `?all=1` all, paging with `?after=`; the commit page has each session with its evidence words; the session page has the metadata block and the log.
2. Kind filter, search and paging on a transcript with several hundred entries: counts, the active match, the page that holds it, kinds combined with search, a search that matches nothing.
3. A transcript with hostile text (`<script>`, an `<img onerror>`, `</style>`, a `javascript:` link, control characters): no page holds a script, a handler or an external reference outside escaped text; the policy header is on every answer, also on errors.
4. Each refusal: `Host` of another name, of another port, no `Host`; a foreign `Origin` on GET and on POST. Each alone gives 403 on a page route and on an API route, also with the key. `Sec-Fetch-Site: cross-site` gives 403 on an API route with the key and on a probe, and is answered on a page route under the key (5.12 says why).
5. The API: the lookup with 1, 500 and 501 IDs, with an ID that has no link, with a body that is not JSON; `/commits/<id>`; `/agent_sessions/<id>` by ID and by key, for a session with and without a transcript here, and an unknown one; both probes, and readiness with a store that cannot be opened. Compare the shapes with `docs/research/gitlab-gitregister.md` §5 and the AgentSession document with what `transcript --json` prints.
6. Methods: PUT, DELETE, PATCH, OPTIONS on every route are 405; a path outside the table is 404; `..` and an encoded slash do not reach a file.
7. Limits: a header block over 16 KiB, a body over 64 KiB, a request that never ends, a client that never reads. The server answers the next request after each.
8. Read-only: after all of the above the store, its state and the code repository are byte for byte as before; a commit made meanwhile shows at the next request; a `drain` and an `import` beside the server are not delayed.
9. The port: taken gives status 2 and names `--port`; the server listens on 127.0.0.1 only (a connection to another address of the machine, where the test can find one, is not accepted; say so if it cannot).
10. Nothing of a request (path, query, header values) or of a transcript appears on the server's standard error or in `log`.
11. The key (REQ-SERVE-003, ARCHITECTURE 5.12 "The key of a run"). Two servers run on two repositories. Every row of the table of paths in 5.12, with every method, asked without the key, under the other server's key, under a prefix of the key, under the key in upper case, under the key with one more digit, with the key in the query instead, with the key as a `Cookie` header only, and for the API routes with a missing, a wrong and a `Basic` header: all get 401 with `WWW-Authenticate: Bearer` and the same body, whether the commit or session asked for exists or not. No answer of any status has `Set-Cookie` or `Location`. `/<key>` without the slash is 404. No body and no header of any answer holds the key: crawl from the printed address by every link and form (commits, `?all=1`, a commit page, session pages by ID and by key, the filter and the search), and check that every link resolves under `/<key>/` and that none is absolute. The key is in no file under the register and the repository after the run, and the second start of `serve` prints another key.

## Files
May create or change: `tests/e2e/tests/viewer.rs`, `tests/e2e/src/**` (helpers), `docs/plan/reports/M6-3-e2e-viewer.md`.

## Report
The scenario table, your stand-in and planted faults as for M4-6, and a numbered list of every place where the specification allowed two readings.
