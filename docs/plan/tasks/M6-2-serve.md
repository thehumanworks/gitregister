# M6-2-serve: `git register serve`
Milestone: M6    Agent: implementer    Depends on: M6-1-viewer-pure, M5-2-log-named (the commits of a revision with their sessions), M2-5c-host-reads

## Goal
The command: a loop on `127.0.0.1` that answers one request at a time with the pages of M6-1 and the five read endpoints of GitRegister, and writes nothing anywhere.

## Requirements
- REQ-SERVE-001: `git register serve` starts a local, read-only web viewer bound to 127.0.0.1.
- REQ-SERVE-002: `POST /commits/sessions/lookup` (up to 500 SHAs), `GET /commits/<sha>`, `GET /agent_sessions/<id>`, `/-/liveness`, `/-/readiness`, in the known shapes. No write endpoints.
- REQ-SERVE-003: request size and time limits; the refusals and the policy of M6-1 on every answer.
- REQ-NFR-006: nothing of a request or a transcript goes to a log or an error message.

## Design
Fixed: ARCHITECTURE §5.12, DECISIONS D59; `docs/research/gitlab-gitregister.md` §5 for the shapes.

1. `crates/serve`: `serve(listener, port, handler)`: accept, read with a 5 s deadline for the whole request (not for each read), call `core::http::read_request` and `route`, answer, close. 30 s to take the answer. An error on one connection never ends the loop and prints nothing of the request. `std::net` only, bound to `127.0.0.1` by the caller. `HEAD` gets the head of the `GET` answer.
2. `crates/cli`: the command `serve [--port <n>]` in the argument table and the help; port 7788 by default, `0` for a free one; one line on standard output with the URL and "read-only", flushed before the first accept; status 2 with the option's name when the port is taken, and when there is no store.
3. The handler reads as `show`, `sessions` and `transcript` read when they could not drain: no drain, no lock, no fetch, no Git that writes. Every request reads anew. The pages get the number of waiting events as `show` gets it.
4. API bodies are built with the JSON writer the commands use: the lookup (at most 500 IDs, each a full commit ID; more, or a body that is not that document, is 400 with `{"error": ...}`; unknown IDs are left out), `/commits/<id>` (`sessionIds`, empty array for a commit without links), `/agent_sessions/<id or key>` (the document of `transcript --json`; 404 for an unknown session; a session without a transcript here gives what `transcript --json` gives then), the two probes.
5. A request whose answer needs a revision (`?rev=`) resolves it as every revision from input (§7.2); one that Git does not know is 404 with a page that says so.

Added on 2026-12-24 (report of M6-1): `serve` with port 80 works (ARCHITECTURE §5.12, the names without a port); an answer that refuses is `text/plain` with the sentence of the `Refusal`; the words for evidence, for the start of a prompt (`crates/cli/src/view.rs`, `show.rs`) and for links that were not read (`crates/render/src/session.rs`) exist twice since M6-1, and so do the types `Known`, `Content` and `Shown` of `render` beside those of `crates/cli/src/code.rs`, `content.rs` and `view.rs` with the same decision about a transcript's state (the log is read three times a request when it is here: active time, count, show): the command line uses those of `render`, so that one place holds them; measure a search over a transcript of 30 MiB (the log is read once to count and once to show) and say the time; the session page names `git register transcript --fetch`, which M4-5a brings.

## Files
May create or change: `crates/serve/**`, `crates/cli/src/serve.rs`, `crates/cli/src/serve/**`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/cli/tests/**` (new files for this command), `docs/plan/reports/M6-2-serve.md`. If `core::http` or the pages lack something, change them and say so in the report.
Must not change: what `show`, `sessions`, `transcript` print.

## Acceptance
1. Tests name REQ-SERVE-001, -002, -003. They start the server in the test process on port 0 and speak to it through `std::net::TcpStream`.
2. Each route of §5.12 answers with its status, content type and the fixed headers; the three refusals; 405; 404; `HEAD`.
3. Limits: a request that stops half-way is answered 408 after the deadline and the next request is served; a body over 64 KiB is 413; a client that reads nothing does not hold the server beyond 30 s (use short limits in the test through a parameter, not sleeps of 30 s).
4. Read-only: after a run over every route, the store, `state/`, `events/` and the code repository are byte for byte as before, and a `drain` that runs at the same time is not delayed (the server holds no lock).
5. A commit made while the server runs is on `/` at the next request.
6. A hand trial in a scratch repository with the built binary and a browser-like client: say in the report what you looked at.
7. `scripts/gate fast` passes; mutation run over the new files.

## Out of scope
More agents (M6-4, M6-5). Any option but `--port`. Threads. TLS. A token.

Added on 2026-12-25 (report of M2-5c round 4): a process with several threads that starts programs hands a copy of every file it has open to a child for a moment, when the start is a fork (Rust's `Command` forks when the program is named without a path and `PATH` is set; with a path it uses `posix_spawn`, and files are opened close-on-exec). A lock's file that one thread has open can so stay held for a moment after that thread gave the lock back. The other commands start their programs one after the other and by path; the viewer is the first with several threads. So: the viewer takes no lock (ARCHITECTURE §5.12 says it only reads; hold a test to that), and it starts every program by its path. Say in the report which threads start programs.
