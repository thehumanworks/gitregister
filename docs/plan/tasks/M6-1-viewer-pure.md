# M6-1-viewer-pure: the viewer's requests and pages, as pure functions
Milestone: M6    Agent: implementer    Depends on: none (works on `dev` as it is)

## Goal
Everything of the viewer that needs no socket and no Git: reading an HTTP request from bytes under limits, deciding what is refused and which route it is, the fixed answer headers, and the HTML of the three pages with the kind filter, the search and the paging done from the query. After this packet a server is a loop that calls these functions.

## Requirements
- REQ-SERVE-001: commits with sessions, a session page with the metadata block, a kind filter and find-in-log.
- REQ-SERVE-003: refuses requests whose `Host` or `Origin` is not local, has request size limits, and sends a content security policy that allows no script or resource from elsewhere.
- REQ-NFR-008: everything read from a network request or a transcript is untrusted; limits before use; text escaped for the place it is printed.

## Design
Fixed: ARCHITECTURE §5.12 (all of it), §7.2 (the rows on HTTP requests and on text shown to people), DECISIONS D59. Read `verifiable-rust` first: both crates are pure and deny panicking constructs.

1. `crates/core/src/http.rs` (or `http/`): `read_request(bytes, limits) -> Parsed` where `Parsed` is `Incomplete` (ask for more bytes), `Request {method, target, host, origin, sec_fetch_site, content_length, body}` or `Refused(status)` with the status of §5.12 (400, 413, 431; 408 is the server's). HTTP/1.0 and 1.1 request lines, header names without case, no folding (400), no `Transfer-Encoding` (400), `Content-Length` once and decimal (400 otherwise), at most 100 header lines. The function never looks past the limits and is linear in the bytes it is given.
2. `route(&Request, port) -> Result<Route, Refusal>`: first the three refusals of §5.12 (403), then the method (405), then the path table (404). `Route` is a closed enum, one variant for each row of the table, carrying validated values only: commit IDs and session IDs through the kernel's validators, a session key through its grammar, `rev` as bytes for the shell to resolve, `after`, `all`, and for a session `View {kinds, find, at, page}`. Percent-decoding of the path and the query happens once, here; a decoded `/`, NUL or control character in a path segment is 404; a query key that is not known is ignored; a value over its limit (`find` 200 bytes) is 400.
3. `response_head(status, content_type, length) -> bytes` with the fixed headers of §5.12, the same for every answer, and `Connection: close`.
4. `crates/render/src/html/viewer/`: `commits_page`, `commit_page`, `session_page`, and `STYLE` (the style sheet, one constant). They take the values that `show`, `sessions` and `transcript` already render from (find them in `render` and `core::query`; do not make parallel types) plus what waits in the queue. `session_page` does the filter, the search and the paging of §5.12: the match count (stopping at 10,000 and saying so), the active match, the page that holds it, `<n> of <m>`, the links before and after. Matching is on the text as shown, without case for ASCII, never a pattern; a match never crosses two entries. Light and dark by `prefers-color-scheme`; no script, no inline style attribute, no external reference of any kind (a test searches every page for `<script`, ` on` handlers, `style=`, `http://` and `https://` outside escaped text).
5. The words of the pages follow §7.5 where `show` has words for the same thing (evidence, link kinds, "not here").

Your choice: module split, the look of the pages (plain, readable, one column; a reviewer reads long logs in it), how `View` is represented.

## Files
May create or change: `crates/core/src/http.rs`, `crates/core/src/http/**`, `crates/core/src/lib.rs` (the module line), `crates/core/tests/http*`, `crates/render/src/html/viewer.rs`, `crates/render/src/html/viewer/**`, `crates/render/src/html.rs` (the module line and what must be shared), `crates/render/tests/viewer*`, `docs/plan/reports/M6-1-viewer-pure.md`.
Must not change: `crates/serve`, `crates/cli`, `crates/host`, the existing output of `transcript --format html`.

## Acceptance
1. Tests name REQ-SERVE-001, REQ-SERVE-003 and REQ-NFR-008.
2. `read_request`: a table of good and bad requests, each limit at its edge and one past it, a request delivered one byte at a time gives `Incomplete` until it is whole, and hostile input (a megabyte without a line end, 10,000 header lines, bytes that are not UTF-8) ends in a refusal in linear time.
3. `route`: every row of the table; each of the three refusals alone and against each route; `Host` with another port, with a user part, in capitals, with a trailing dot; an encoded slash, `..`, a doubled slash, a NUL; a commit ID of the wrong length; 501 IDs is the server's to refuse but the route says how many it will take.
4. Pages: a transcript whose text holds `<script>`, `</style>`, quotes, control characters and a right-to-left override comes out inert (compare the bytes); the search finds text that had to be escaped (`<`, `&`); `find` with pattern characters is plain text; counts, the active match and the page that holds it for matches on several pages; kinds combined with find; a session without a transcript; an empty repository.
5. `scripts/gate fast` passes; mutation run over the new files with no unreviewed survivor.

## Out of scope
The socket, the loop, timeouts, the `serve` command and its help, the JSON bodies of the API routes (M6-2). End-to-end tests (M6-3).
