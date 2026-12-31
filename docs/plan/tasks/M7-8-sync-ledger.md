# M7-8. Avoid reading the same ledger again after a push

Milestone M7. Depends on M4-5b, M4-7, M4-8 and M7-7.

## Goal

Reduce the cost of syncing one new link on the local-disk reference
fixture. The [first measurement](../reports/M7-1-performance.md) counted
five full reads and the [subsequent work](../STATUS.md) still measured
about seven seconds for this command. REQ-NFR-005 defines the fixture.
It gives no time bound for sync.

## Requirements

Preserve REQ-LEDGER-001, REQ-STORE-007, REQ-PRIV-002, REQ-PRIV-003 and
REQ-SYNC-007. Preserve the results for a changed, refused, incomplete or
missing ledger, including under a concurrent local write.

## Design

Count full ledger reads on a one-link sync. Trace which commits had
already been read and validated. In particular, step 4 can run again
after the push, when the initial look in `cut_short::Before` has already
given up the local ledger.

Reuse a complete local ledger within this command only if the object ID
read under the lock is exactly the ID of the available, validated ledger.
Read again on a mismatch. Do not use a partial ledger, a draft, an
unapplied merge, a projection for a dry run or a candidate that has not
passed the required checks. Preserve reads of refs, recovery steps,
destination and trust checks, the transactions and every check around
an unlocked operation. Avoid another long-lived copy.

## Model

No change to which refs are observed or to the protocol. If that is
necessary, stop at the measurement and bring the change back for
modelling before implementation.

## Files

The sync command, its tests and `docs/plan/reports/M7-8-sync-ledger.md`.

## Acceptance

1. A real local one-link sync reads the unchanged ledger fewer times,
   with the same records, published refs, status and final verification.
   Report the command, counts and workload.
2. A local write during the push keeps its record and forces a fresh
   read. Cover a changed ref on retry. Preserve the existing checks on
   purge, scrub, restore and dry run.
3. Run the integrated checks. Report a remaining duplicate read and its
   reason if one cannot safely be removed.

## Out of scope

A persistent cache, new commands, a new performance target, changes to
the transport protocol or changes to validation.
