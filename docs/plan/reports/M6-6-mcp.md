# M6-6 — read-only MCP for gitregister

REQ-MCP-001, REQ-MCP-002, REQ-MCP-003. The [user guide](../../user/mcp.md) includes a working client. See [D113](../../spec/DECISIONS.md#d113-give-agents-a-read-only-mcp-interface-to-the-current-repository) for the two 4/4 votes, [the implementation plan](../tasks/M6-6-mcp.md) for the split and [the model report](M6-6-model.md) for the state spaces and counterexamples.

## What changed

One stateless dispatcher serves the current repository. Stdio works without flags. HTTP uses the viewer's framing and limits, with separate admission and a separate key. Sessions and commit links are available by default. Transcript excerpts need permission when the server starts. No dependency, stored format or migration changed.

## Evidence

- Design first. TLC checked 147 states for admission and release and 1,874 for the queue. Removing worker fairness broke progress. All 15 deliberate model changes produced counterexamples. The [model index](../../../verification/models/README.md) names the corresponding Rust tests.
- All five [black-box cases](../../../tests/e2e/tests/mcp.rs) failed against the original binary at `c90b674`. All five passed after integration. They compare real stdio and loopback replies, including SHA-256 history, opt-in text, redaction, clipping, privacy changes, stale snapshots, HTTP admission, an unread queue and unchanged register files.
- The focused run passed 95 tests across the core protocol, HTTP, viewer, CLI, queue, reads and end-to-end package. Rustfmt, Clippy with warnings denied, the dependency and source checks, shell lint, perimeter and `scripts/qa/req-trace.sh --required docs/plan/required.txt` passed.
- With [the official TypeScript client](https://ts.sdk.modelcontextprotocol.io/v2/protocol-versions.html) 2.6.0 in a separate scratch directory, pinned to 2026-07-28, both transports passed discovery, listing, parallel commit and session queries, transcript paging and private/allow changes on Git 2.56.1 and 2.34.8. Ran the guide's client against a synthetic session. No real transcripts or remote repositories were needed for these tests.
- The five stdio tests passed 50 consecutive runs. In a scratch copy, tests failed on all five deliberate faults below. The unchanged code passed the same assertions.

| Deliberate change | Failing assertion |
|---|---|
| Accept duplicate routing headers | core MCP `only_admitted_calls_read` |
| Ignore Sec-Fetch-Site | HTTP `only_admitted_calls_read` |
| Claim a cancelled reply | `cancellation_is_local`, `one_reply_per_frame` |
| Recheck the ledger head alone | `recheck_before_release` on a new privacy mark |
| Admit the 21st tool call | CLI `only_admitted_calls_read` |

All 521 end-to-end tests passed with `cargo test -p e2e --no-fail-fast`, including the five new cases. The Nix release binary passed the SDK checks. An isolated package build with `cargoTestFlags = [ "-p" "e2e" "--test" "mcp" "--test" "viewer" ]` passed all 48 selected release tests. The installed `git register mcp` answered discovery and the SDK exercised both transports again.

## Build environment

The Linux checkout used the pinned Nix tools in a private user namespace. Nested build sandboxes could not set a domain name. All 38 fast-gate TLC configurations passed. The container's PID 1 did not reap orphaned processes, which failed two existing cleanup tests in the original gate. The first failing test passed unchanged with `tini` as a subreaper. Local CI stopped during the full gate rerun in an isolated PID namespace. The complete fast gate, the default release-mode test suite, the full milestone gate and macOS remain unverified.

## Compatibility

The supplied work branch started at `c90b674`. Applied its changes separately to `2c58b3e`, preserving the newer command list, requirements and verification entries. The patch reproduced that tree in an empty index based on `2c58b3e`. The isolated copy passed 36 checks across the user guide, installed manual and CLI table, tool reads, stdio and the five end-to-end scenarios. Two manual tests initially lacked the newer tree's `mandoc` and `man-db`. Both passed with those tools from its locked nixpkgs. The generated `git-register-mcp.1` lists the three options. The official client also passed on this copy with and without transcript permission on both transports. The integration branch also includes the subsequent Pi merge at `ea3cdeb`. Verification above predates that merge. No local CI was run on the final integration commit.

## What the second pass changed

The first version gave some legacy clients no version guidance, allowed an invalid list cursor and accepted malformed mirror fields that happened to match the body. All three new wire regressions failed on that version and passed after correction. The launcher now handles a zero-byte write and a failed flush directly. A real mixed-scope fixture needs a recorded parent to inherit permission. A fault set before the last store check must leave the earlier Git read possible. The corrected cases assert that the content was opened and the result discarded on a changed store, head or sharing marks.

## Limits

The bounded models check the protocol design. Their liveness claim assumes that synchronous work and output return. The final store checks cannot see a change that was reversed between observations or prevent changes after the check. A list can shift between pages. Clients must support the modern protocol. Local clients can forward data, including eligible metadata about unpushed work. Redaction cannot guarantee that all sensitive text is gone.

GATE-BLOCKED: Two existing cleanup tests failed because PID 1 left orphaned processes behind. The local rerun stopped before the fast gate finished.
