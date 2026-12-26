# Audit: M6-2-serve (security)

2026-12-26, read-only, by a fresh auditor, `.work/m62b` `75ac56a` against `2253de6`, own clone `.work/audit-m62`, scratch in `.work/_scratch/audit-m62/`. macOS. "Ran" means the built binary asked over raw sockets, in a repository made with hostile text. No real browser.

**ACCEPT of the packet against the specification as it was; one MAJOR against the specification itself.** REQ-SERVE-001 and -002 met and tested; REQ-SERVE-003 met as written.

## Findings and what was decided

1. **MAJOR, specification (ARCHITECTURE 5.12, D62): the browser gives the key to any other server on 127.0.0.1.** Cookies do not tell ports apart; `HttpOnly` and `SameSite=Strict` do not stop it. Ran: entered the viewer with Python's cookie jar, asked a second server on another port, which received `gitregister-<port>=<key>`; that value as a Bearer token read a session. Decided: D64, the key is in the path of the pages and in no cookie.
2. MINOR: no test notices when `GET /view/commit/<id>` or `GET /commits/<id>` loses the key check. Round 3.
3. MINOR: no test asks `HEAD` of the enter path with a wrong key (a broken version answers with a `Set-Cookie` that holds the key). The path goes with D64; the tests of round 3 ask every path with every method.
4. MINOR: after answers from a 29.5 MiB transcript the footprint stayed between 1.0 and 1.5 GB on macOS (no leak). M7-5 item 55, for M7-1.
5. MINOR: `/?rev=--output=/tmp/x` answers 503 with "This is a bug of gitregister" (shared code from before the packet; nothing written). M7-5 item 55.
6. MINOR, tests: bound to every address, `what_keeps_it_from_starting` hangs instead of failing; the address also printed to standard error fails nothing. Round 3.

## What was tried

- Without the key: 34 odd or real targets with 10 methods gave the same 401 (489 bytes; 390 for `HEAD`), `%2e%2e`, `//`, `%00`, a 9,000-byte path, absolute-form targets and `OPTIONS *` among them. 13 wrong forms of the key gave 401. Two `Cookie` or two `Authorization` headers gave 400. A foreign, missing or altered `Host`, a foreign or `null` `Origin`, `cross-site` and `same-site` gave 403 even with the key. Order by reading: form and size, `Host`, `Origin`, `Sec-Fetch-Site`, the key, the path; without the key the store is not touched.
- The key was in no body of 948 crawled pages, in no process argument and in no file; `Referrer-Policy: no-referrer` on all.
- Hostile text (scripts, `onerror`, `javascript:`, a meta refresh, quotes, direction controls) in every transcript field, the commit subject and the author: no script, image, style, comment or event attribute and no link that leaves the viewer in 948 parsed pages. The six fixed headers on every answer.
- Never writes: 201 files and directories with the same content, times and inodes after 959 requests.
- Slow clients: a silent connection held the next request 0.50 s; one byte then nothing 5.00 s (408); an endless header was dropped after 1.0 s; 1,000 held connections 70 s; a key holder that never reads a 32 MB answer about 30 s. One thread: one client blocks the others.
- Listening: `lsof` shows one listener on `127.0.0.1`; a taken port gives status 2; the address goes to standard output only; with `/dev/urandom` denied the binary ended with status 2 and printed no address.
- Purity and rules: `core/src/http`, `render` and `serve/src/key.rs` do no I/O; no new dependency, `unsafe` or `allow`; the qa scripts, `cargo fmt --check` and clippy pass.
- Help (D63): the short list has exactly the 18 commands on 32 lines, the full list the six headings on 50 lines, no line over 79 characters.
- 21 hand breaks: 15 caught, 5 not (findings 2, 3 and 6, and a comparison that ends early), 1 hung.

## Not verified by the audit

Any real browser (the architect looked at the pages in Chrome the same day: `docs/plan/STATUS.md`); Linux; the whole gate and the end-to-end tests; the implementer's `cargo mutants` numbers.

## Round 3, second look (2026-12-26)

The same auditor, `b201f40` against `ced5e58`, own clone `.work/audit-m62r3`, scratch `.work/_scratch/audit-m62r3/`. **ACCEPT: finding 1 is closed, no BLOCK or MAJOR, nothing new opened.**

- Finding 1 (ran): after three pages the cookie jar was empty and the second server on another port received nothing of the key. No answer (the crawl and 200, 400, 401, 403, 404, 405, 408, 413, 431) had `Set-Cookie`, `Location`, `Refresh`, `Link` or a CORS header; all had the six fixed headers. No error body repeats the path.
- Without the key (ran): 2,336 requests (8 methods, 15 kinds of first segment with 14 paths each, 15 odd targets) gave the same 401 bytes. A commit or session that exists and one that does not took the same time (median 0.09 ms, against 12 ms for a real answer).
- Links (ran): 963 addresses crawled, 177,498 links and forms resolved, none outside `/<key>/`. Dots in a session key and a list of more than 50 commits only read in `links.rs`.
- The comparison (read): always its own 32 digits, the length in the same result.
- Tests (ran): 13 hand breaks, 13 caught, none hung.

MINOR, both for the specification and written into 5.12:
1. `localhost` can lead to somebody else's server on `::1`, and the key is in every path (not new: the enter path had it). On the Mac `localhost` gave `127.0.0.1` first. → a sentence in 5.12 and `help serve`; M7-5 item 56.
2. Two sentences of 5.12 no longer fitted the order as built. → corrected.

Not verified: a real browser, Linux, the whole gate and the end-to-end tests, the `cargo mutants` numbers.

