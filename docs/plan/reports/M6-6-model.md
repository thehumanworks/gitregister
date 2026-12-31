PACKET: M6-6-model
STATUS: done
REQS: REQ-VER-007, REQ-MCP-001, REQ-MCP-002, REQ-MCP-003

## What changed

- `verification/models/mcp/McpRead.tla` and `McpRead.cfg` model §5.13 admission, classification, visibility, transcript selection, final checks and disposal.
- `verification/models/mcp/McpQueue.tla` and `McpQueue.cfg` model bounded FIFO service, token lifetime, cancellation, duplicate and reused IDs, EOF and output failure.
- `verification/models/README.md` links each promise to the generated test assigned in M6-6.

## Evidence

- Gate coordinated by architect after integration. Before implementation, both final configurations passed `scripts/qa/tla.sh one` in the pinned dev shell with deadlock checking enabled.
- `McpRead.cfg` reached 147 distinct states at depth 7 in 1 s. `McpQueue.cfg` reached 1,874 distinct states at depth 14 in 3 s, including the temporal property.
- The architect has added the following entries to `verification/models.txt`.

```
fast verification/models/mcp/McpRead.tla McpRead.cfg 147 TypeOK OnlyAdmittedCallsRead OnlyEligibleData RecheckBeforeRelease NoReplyForNotifications
fast verification/models/mcp/McpQueue.tla McpQueue.cfg 1874 TypeOK BoundedInOrder OneReplyPerFrame CancellationIsLocal EveryFrameEnds
```

Each mutation ran on a separate scratch copy. TLC found a counterexample in all 15 cases. Trace lengths include the initial state.

| Model | Mutation | Property that failed | States |
|---|---|---|---|
| McpRead | Invalid initial input | TypeOK | 1 |
| McpRead | Skip HTTP admission | OnlyAdmittedCallsRead | 4 |
| McpRead | Execute a rate-limited call | OnlyAdmittedCallsRead | 4 |
| McpRead | Ignore effective privacy | OnlyEligibleData | 6 |
| McpRead | Accept a stale snapshot | OnlyEligibleData | 6 |
| McpRead | Ignore changed or unreadable marks | RecheckBeforeRelease | 7 |
| McpRead | Return an RPC error on a notification | NoReplyForNotifications | 4 |
| McpQueue | Invalid initial reply ID | TypeOK | 1 |
| McpQueue | Enqueue even when full | BoundedInOrder | 4 |
| McpQueue | Always reply with ID 1 | OneReplyPerFrame | 4 |
| McpQueue | Admit a duplicate pending ID | OneReplyPerFrame | 3 |
| McpQueue | Cancel all live tokens | CancellationIsLocal | 3 |
| McpQueue | Begin work on a cancelled queued frame | CancellationIsLocal | 4 |
| McpQueue | Claim a reply despite cancellation during work | CancellationIsLocal | 5 |
| McpQueue | Remove weak fairness of the worker | EveryFrameEnds | 7 then stutter |

## Not done / known gaps

These bounded checks cover the design. The implementation packet carries the properties into code tests. McpRead follows one arbitrary session, abstracts wire validation, clock and rate decisions, sharing policy and manifest validation, and allows every combination of failed rechecks. It cannot detect changes reversed between observations or made after the checks. McpQueue covers three ordinary frames, two IDs, two waiting slots and one worker. Progress requires the worker to run and synchronous reads and output to return. No fairness is assumed of the client or the ledger.

## Needs a decision

None. TLC found no counterexample to D113 within these bounds.

## Out-of-scope observations

None.
