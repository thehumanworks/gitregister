PACKET: M7-5 item 123, OnDemand without locks
STATUS: partial
REQS: REQ-SYNC-007, REQ-STORE-007, REQ-PRIV-002

## What changed

`verification/models/sharing/OnDemand.tla` admits an unlocked world. The earlier locked worlds keep their original requirements. A purge, a merge or the first half of one can now cross the transfer. A second cut can occur after the first hold and before judgement. This is why the reader ends an unfinished merge again, checks for a tombstone in the resulting ledger, then verifies that ledger when it publishes. The store plan already compares the prior value of the remote ref. Where there is no ref to change, the implementation checks the ledger again.

An unlocked reader cannot discard unreferenced objects. The purge file is the durable evidence for an overtaken purge. A refusal without such a file must be visible to the person, and repair asks the store for unreferenced objects even without a file. `WhatStaysIsNamed` checks the warning and `WhatIsPurgedHereHasNoRef` checks publication. The separate Store model covers final object removal and the individual steps of the ref transaction. The OnDemand projection treats completion of a local purge as the point at which its session ref has gone.

## Evidence

Ran `TLA_WORKERS=1 TLA_TIMEOUT=7200 scripts/qa/tla.sh one verification/models/sharing/OnDemand.tla OnDemand.unlocked.cfg` with the locked TLC 1.7.4 jar (TLC 2.19) and a host JRE. The two-try safety model completed with 4,689,003 generated and 1,120,302 distinct states, depth 29, in 40 min 03 s. The smaller development run completed with 316,904 generated and 81,823 distinct states, depth 19.

The five-try liveness run with the same command and `OnDemand.unlocked.ends.cfg` checked `TypeOK` and `ItEnds`, including the final temporal sweep. TLC found no error in 1,033,721 generated and 203,713 distinct states, depth 52, in 34 min 44 s.

Each injection used a separate copy. The invariant named failed at the trace length shown.

| Change | Invariant | States in trace |
|---|---|---:|
| Publish without the ledger comparison | `WhatIsPurgedHereHasNoRef` | 14 |
| Omit the warning | `WhatStaysIsNamed` | 12 |
| Take the first answer without the second ref check | `WhatIsKeptWasStillThere` | 14 |
| Leave a merge cut between the looks | `NothingPurgedIsKept` | 15 |

## Not done / known gaps

The integrated pinned gate is tracked separately. The checked state space is finite. It assumes the observations and Git behavior stated in the module. It does not prove ref transactions atomic across crashes or make unreferenced bytes inaccessible to somebody reading the store directly.

## Needs a decision

None.

## Out-of-scope observations

The compare against a second reader's earlier publication is M7-5 item 121.
