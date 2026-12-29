PACKET: M4-5b-auto-status
STATUS: partial
REQS: REQ-SYNC-008, REQ-SYNC-005, REQ-QUERY-009, REQ-LEDGER-004, REQ-NFR-003, REQ-CAPTURE-008, REQ-PRIV-001, REQ-INST-003

## What changed

- D83 and D103 rules 1–4. The pre-push hook reads the configuration once for commit followers and auto. It queues one event per follower and starts at most one detached process. The optional positive pusher PID is part of the event. Linux reads procfs. The macOS path asks ps. A later round begins with fresh markers and a drain.
- Rules 5–9 and 14. The sync reads errors before the first remote look and checks again in the store lock before signing. Signing runs name the remote only when part of a sync. A held directory lock and matching remote identify another waiter. Answer recording and directory removal share one hold, with the lock-timeout exception for a refusal by a key. Failure precedence and success by kind and ref replace unconditional end-of-command clearing. D103 supersedes the old assertion about a successful standalone purge. The test now checks that the refusal stays until manual sync.
- Rules 10–13. A successful sync revisits pushes that ended during it. Automatic rounds suppress prompts and signer's progress and log counts without names. Status compares the local and kept ledgers by record path, reports pending pushes, consent changes, fetch time, errors and deletions. Doctor checks configuration, state and hooks locally.
- Tests cover generated signing orders, refusal and recovery, new pushes between drain and look, a follower remote, an in-flight push, marker age, a drain that never obtained the lock, signing directory locks, a real Git process behind a hook manager, and both diagnostics.

## Evidence

- First checkpoint only. The pinned runner is compiling the tests and workspace checks. Verification and measurements are still pending.
- The already checked model is AutoSync. The mapped tests are in verification/models/README.md. No model changed here.

## Not done / known gaps

macOS ps has not been tried. Linux tests, timing and mutation evidence are in progress.

## Needs a decision

None.

## Out-of-scope observations

None.

GATE-BLOCKED: Integrated gate is reserved for the lead. No pass claimed at this checkpoint.
