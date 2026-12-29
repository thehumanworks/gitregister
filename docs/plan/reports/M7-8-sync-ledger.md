PACKET: M7-8
STATUS: partial
REQS: REQ-LEDGER-001, REQ-STORE-007, REQ-PRIV-002, REQ-PRIV-003, REQ-SYNC-007. REQ-NFR-005 supplies the workload.

## What changed

- `sync/publish.rs` passes the base of the successful push back to step 4. It already has the complete local ledger. The outgoing selection may omit private records.
- `sync/receive.rs` still reads the local ref on every attempt after taking the lock. Only a matching commit ID allows borrowing that ledger. A different commit takes the normal read path. No ledger is retained beyond its original lifetime. Trust, recovery, merge and transaction checks stay in place.
- `sync/unfinished.rs` and the receiving half pass no such value. Dry runs, deletions and stores without locks also retain their previous checks.

## Evidence

The small command trial uses a new code repository, one empty commit, a local bare origin and `git register init --no-agents`. After `git register share origin ledger`, link HEAD to `perf-agent:initial`, sync, then link HEAD to `perf-agent:sync-1`. Count the Git calls made by `git register sync origin --json`. A full read begins with `ls-tree -r -z -l <tree>` and requests the records. The two `ls-tree -r -z <commit>` calls only compare paths to find a cut merge and remain necessary for recovery.

Before the change, the integrated preview made 42 Git calls on 2.56.1 and 45 on 2.34.8. Both read three full ledgers. Step 4 read the previous remote tree and the new local tree. After Git accepted the push, step 4 read the same local tree a second time. Both commands exited 0, sent one link in one try, left the local ledger commit alone, retained the exact published remote ref and passed `git register verify --full` with two records.

A second preview trial on Git 2.56.1 interposed a local `git register link` just before the push. A variant let another clone win the first push and changed the local ledger on the retry. In both, the changed tree was read once on return, the next sync sent just the late record and full verification passed (three and four records respectively).

`tests/cli/sync/ledger.rs` checks the new read count and the unchanged ref checks, the full read without locks and both local writers, including the lost first push. Restoring the old read should fail `a_one_link_sync_reads_the_same_local_ledger_once`. Reusing a mismatching commit should fail `a_link_added_during_a_push_requires_another_read_even_on_retry`.

## Not done / known gaps

The above measurements are the initial trace. Candidate counts and integrated gate results are pending. The small trial checks process counts and results. It does not measure the 100,000-link fixture or establish a timing bound.

## Needs a decision

None.

## Out-of-scope observations

None.
