# M6-6 — MCP protocol models

Agent: modeler. Depends on D113.

## Goal and requirements
Check ARCHITECTURE §5.13 before implementation (REQ-VER-007, REQ-MCP-001 to 003).

## Design
Model the admission and fresh read through recheck and release, and the bounded stdio queue with cancellation, correlation and output failure. Separate models if that makes the exploration smaller. Describe the abstraction of bytes, rate, queue size, clients and read failures. A nonzero transcript offset needs the same shown snapshot. No fairness on a client or a changing ledger.

## Files
Only verification/models/mcp/, the models index and docs/plan/reports/M6-6-model.md.

## Acceptance
Run each small configuration with TLC, deadlocks enabled, and show a mutation for each property. Give the architect the gate lines and test names linking the actions and invariants to code. No product code or implementation assumptions beyond the documented flows.
