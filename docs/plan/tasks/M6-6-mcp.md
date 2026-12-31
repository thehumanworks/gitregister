# M6-6 — git register mcp

Milestone M6. Depends on M6-6-model. Each letter below has one owner. No protocol implementation before both models and their mutation checks pass. Use D113 and ARCHITECTURE §5.13 as the contract, including the exact tools and wire rules. Keep a single JSON reader/writer, HTTP framer, policy for the visibility of sessions and set of tool definitions. No new dependencies, schema libraries, store formats, authentication files, routes in the viewer or changes to unrelated commands.

## Goal and requirements

An agent can connect directly, find the work behind HEAD and page through a conversation when the launcher permits it. REQ-MCP-001 (protocol and both transports), REQ-MCP-002 (useful, private reads) and REQ-MCP-003 (limits and independent requests) are due together. REQ-NFR-001, 002, 006 to 009 and REQ-VER-007 apply throughout. No migration. Existing installations and commands continue unchanged. Restarting without --transcripts revokes that permission for subsequent calls to the new process.

## Design and interfaces

These are Rust contracts between owners. Use ordinary values. The letter responsible for each interface defines it. Keep implementation details private.

- **A. Protocol** in `register_core::mcp`. `pub const MAX_BYTES: usize`. `pub struct Mirrors<'a> { pub version: Option<&'a str>, pub method: Option<&'a str>, pub name: Option<&'a str>, pub duplicate: bool }` (Copy, Clone, Default, PartialEq, Eq). `pub fn decode(bytes: &[u8], mirrors: Option<Mirrors<'_>>, transcripts: bool) -> Message`. `None` is stdio. `pub enum Message { Notice { cancel: Option<Json> }, Reply(Reply), Call { id: Json, tool: Tool } }`. `Message::id(&self) -> Option<&Json>` includes readable IDs of ready replies. `pub struct Reply { pub status: crate::http::Status, pub body: Json }`. `pub fn invalid() -> Reply` (-32600 without an ID, also for duplicate pending IDs and oversize lines). `pub fn complete(id: Json, result: Result<Json, &'static str>) -> Reply` wraps a tool result. `pub enum Tool { CommitSessions { commit: Option<CommitId>, page: Page }, ListSessions { page: Page }, ReadTranscript { session_id: SessionId, snapshot: Option<SnapshotId>, page: Page } }` where None commit means HEAD. `pub struct Page { pub offset: usize, pub limit: usize }`. Read-only annotations, actionable descriptions and validated closed schemas. No opaque state between requests. Accept additional extension metadata. Use the package version as server version.
- **B. HTTP** in `register_core::http` and `register_serve`. Reuse the single connection reader, writer, limits, host/origin checks and Key comparison. Keep viewer entry points. Export `register_serve::serve_mcp(listener: &TcpListener, port: u16, key: &Key, handler: impl FnMut(&[u8], register_core::mcp::Mirrors<'_>) -> Option<register_core::mcp::Reply>) -> !` and `Key::mcp_address(&self, port: u16) -> String` (one line per §5.13 without LF). Supply raw mirror fields and duplicate flag to A. B owns admission including JSON media type, A owns mirror comparison and Base64. None means HTTP 202 empty. Malformed or mismatched headers never run a tool. Do not allow path credentials, pages, probes, cookies or CORS. No response logging.
- **C. Stdio** in `crates/cli/src/mcp/stdio.rs`. Export `pub(super) fn serve(input: Box<dyn Read + Send>, out: &mut dyn Write, transcripts: bool, call: impl FnMut(Tool) -> Result<Json, &'static str>) -> std::io::Result<()>`. A's decode, invalid and complete handle all protocol logic. Make Machine::input and the one test reader Send. A bounded sync_channel and per-frame token suffice. Reader never accesses machine or output. Never buffer an unbounded line. Test the actual read/write loop with deterministic cancellation at known boundaries. No clock sleeps as assertions.
- **D. Register reads** in `crates/cli/src/mcp/read.rs`. `pub(super) fn call(machine: &mut impl Machine, program: &str, tool: Tool) -> Result<Json, &'static str>`. Reuse enter_store, Store with default finite limits, marks::states (bad marks mean Never), sync::barred over the entire known ledger, query::session_list and commit_sessions, blame::head with Code for the literal HEAD, read_shown_content, is_described_by and content::read. Full commit IDs are ledger keys, not Git arguments. Reject partial or unknown ledgers. Compare full SessionId directly. Check visibility *before* opening content. A tool entry can have text as well as arguments, copy only name and status. Recheck store, marks and head. Never pass error details from Git or files to a client.
- **E. Launcher and dispatch** in `crates/cli/src/mcp.rs` declaring `mod read; mod stdio;`. Wire table, help and run (with, never with_register, up_to_date or viewer startup). Own CLI flags, listener on loopback, per-run key, flush of startup line, a single sliding-window rate check around D shared by both transports, choosing A's complete/Reply/Notice for B. No-JSON command under reading in full help. Document launch consent, bearer handling, limitations and client forwarding. Follow the existing output failure path without emitting diagnostics to stdout.
- **F. Acceptance** independent, from §5.13 alone. Use the real packaged-style command in temporary repos with synthetic transcript data, no network beyond local loopback. Exercise both transports with and without --transcripts. Keep tests bounded. Fail on the original binary before proving success on the new one.

## Model

Read verification/models/mcp/{McpRead,McpQueue}.tla first. Name each generated test with a `// model: Model.Invariant` and a requirement reference. TypeOK is carried by the types and scenario generators. A, B and E exercise `only_admitted_calls_read` and A `no_reply_for_notifications`. D exercises `only_eligible_data` and `recheck_before_release` including failed observations. C exercises `bounded_in_order`, `one_reply_per_frame`, `cancellation_is_local`, `every_frame_ends`, including dropped output. Never assume arbitrary intervening changes are atomic.

## Files

| Owner | May change, including corresponding focused tests |
|---|---|
| A | crates/core/src/lib.rs, crates/core/src/mcp/**, crates/core/tests/mcp* |
| B | crates/core/src/http/**, crates/core/tests/http*, crates/serve/** |
| C | crates/cli/src/mcp/stdio.rs, mcp/stdio/**, crates/cli/src/machine.rs, crates/cli/tests/cli/{machines,hook/inside}.rs |
| D | crates/cli/src/mcp/read.rs, mcp/read/**, crates/cli/tests/mcp_read* |
| E | crates/cli/src/{lib,table,help,mcp}.rs, mcp/tests.rs, crates/cli/tests/cli/table.rs, crates/cli/tests/mcp_launch* |
| F | tests/e2e/tests/mcp.rs, tests/e2e/tests/mcp/** |

## Acceptance and integration

1. A complete, stateless discovery/list/call works before any handshake. Exact version, cache and identity fields, supported versions on mismatch, valid integer and string IDs, duplicate fields, invalid frames followed by valid frames, notifications, unknown RPC vs tool vs bad arguments, and disabled transcript tool.
2. Exercise admission over TCP. Refuse cross-origin, wrong Host, Sec-Fetch-Site, bearer, method, path, size, missing or mismatched mirrors, and accept an encoded matching name. Verify 202, 400 and 404 protocol cases. Keep viewer tests green.
3. Exercise stdin cancellation before dispatch and during a slow read, reuse after completion, bounded lines, EOF, flush, and broken output. Exercise the 21st call and recovery after the window. Neither request nor errors appear as logs.
4. Compare real sessions on both transports. Test a held ID directly and via metadata, no --transcripts, after a private mark or store removal, pagination and stale snapshot, and no writes to register or working tree. Test redaction, UTF-8 clipping and no tool payloads.
5. Run targeted tests and one deliberate break per owner. The architect runs scripts/gate fast, requirement traceability, the e2e package, a real client and packaged build on the joined result. Fresh pass from a checkpoint for the complex change. Record limitations and remaining observations.
