PACKET: M7-8
STATUS: partial
REQS: REQ-LEDGER-001, REQ-STORE-007, REQ-PRIV-002, REQ-PRIV-003, REQ-SYNC-007. REQ-NFR-005 supplies the workload.

## What changed

- `sync/publish.rs` passes the base of the successful push back to step 4. It already has the complete local ledger. The outgoing selection may omit private records.
- `sync/receive.rs` still reads the local ref on every attempt after taking the lock. Only a matching commit ID allows borrowing that ledger. A different commit takes the normal read path. No ledger is retained beyond its original lifetime. Trust, recovery, merge and transaction checks stay in place.
- `sync/unfinished.rs` and the receiving half pass no such value. Dry runs, deletions and stores without locks also retain their previous checks.

## Evidence

### Producing the reference fixture

The full SHA-1 fixture uses `perf fixture <dir> --format sha1 --program <gitregister>`
without `--part`, Git 2.56.1 and rustc 1.99.1. The same `perf` process
(SHA-256 `92ef2904a8ef6f4af28860191d361b808999b97ecf2311b81207cb4dbb9611c8`)
owns the batch order, exchanges and final consistency checks throughout.

The initial producer was the preview
`e547e331d83fed0950793076057108d5853b82d306461c05b3e8983f5f4c7c25`.
The first 231 batches used that copy. At 23:52:24 UTC on 29 December
2026, during the same running process for batch 231, the private path for
future invocations switched to a copy of the workspace's `target/debug/gitregister`
(opt-level 1, a mixed working tree, version 0.1.0, SHA-256
`1c9d73eb89bbd16ab7f1cc9984d1b6d1ad8eeb253f1be033ff0182d89d660732`).
The first invocation using that copy was batch 232. The original
generator and the repositories remained in place.

Before the switch, both producers resolved 200 trailer links in one
20-commit batch on separate copies of the smaller fixture. Each actual
record ID matched its canonical bytes and path. The records agreed after
excluding creation time. Both published just those links and verified
1,202 records, 12 ledger commits and two transcripts. In the one-link
trial on identical inputs, both changed the same record path, retained
the new remote ref and published the same tree
`42d91b9e3f30cbe028e77ce1f802a3efd8836b0a`. Both verified 1,003 records
and both transcripts. The second executable needed one full local
ledger read, down from two. These checks establish compatibility of the
tested operations. They do not measure release speed.

The newer producer also passed both command races on Git 2.56.1 and
2.34.8. On each Git, a write during the successful push forced one
full read of the changed local tree after the push. With another
clone winning the first push, this also held on retry. The following
sync sent just the late record. `verify --full` checked structure and
history for all three records in the first case and four in the second.
These races used no transcripts and did not require signatures.

Batch 317 was the first to use the offline release build of
`git-register` at `2d1ddc2` (SHA-256
`e74041217f65013cdb085e9ab376845a924013d8abf38eba88306c4f8eb9a104`).
The generator and the original preview were unchanged. The same
200-link comparison passed in both orders on fresh copies. Both
producers published the 200 paths and verified 1,202 records, 12
commits and two transcripts. The command that resolved the 200 links
took 0.911 and 0.813 CPU seconds with optimisation level one, 0.624
and 0.726 with the release, including child processes. The wall
times did not give a consistent winner.

In the one-link comparison both programs made 40 Git calls, read each
ledger once, and published tree `1cc3282e4c82286f2dc1484204e1e759e20a9bba`
in one try. Both verified 1,003 records, 12 commits and two transcripts.
These checks used Git 2.56.1 without required signatures.

### Completed SHA-1 fixture

The generator exited 0 at 12:02 UTC on 30 December 2026. The fixture
occupied 179 MiB. It took 18 h 32 min 20 s to build on the shared host.
The generator logged 55.7 s for the Git history, 62,933.7 s for 500
batches with 20 exchanges and the final sync, 1,845.3 s to import
the transcripts, 1,587.4 s for `repair` and `git gc`, and 271.4 s
for the first `verify`. These times describe fixture preparation.
The generator did not require signatures or run `verify --full`.

The generator checked that `status --json` reported 100,000 links
and 200 sessions with content. Git counted 10,000 commits on `main`
and 520 ledger commits, 20 of them merges.

A separate check with Git 2.56.1 read the original commit messages
with `git log -z --format=%H%x0a%B main`. There were ten different
`Agent-Session` trailers per commit and 20,000 distinct session keys.
Each key appeared five times. In the private store, `git ls-tree -r`
listed 100,000 different blobs below `links` at the ledger tip.
`git cat-file --batch` read them all. Each version-one link matched
one unique pair of commit ID and session key from those trailers,
with no missing or additional pairs. The ledger stayed at
`5cae75b18b0db42a73a0cf404731a48bcaf07b6d` during the check.

### Initial command trial

The small command trial uses a new code repository, one empty commit, a local bare origin and `git register init --no-agents`. After `git register share origin ledger`, link HEAD to `perf-agent:initial`, sync, then link HEAD to `perf-agent:sync-1`. Count the Git calls made by `git register sync origin --json`. A full read begins with `ls-tree -r -z -l <tree>` and requests the records. The two `ls-tree -r -z <commit>` calls only compare paths to find a cut merge and remain necessary for recovery.

Before the change, the integrated preview made 42 Git calls on 2.56.1 and 45 on 2.34.8. Both read three full ledgers. Step 4 read the previous remote tree and the new local tree. After Git accepted the push, step 4 read the same local tree a second time. Both commands exited 0, sent one link in one try, left the local ledger commit alone, retained the exact published remote ref and passed `git register verify --full` with two records.

A copy of `perf fixture --format sha1 --part 100` on Git 2.56.1 had 100 commits, 1,000 links of 200 sessions, two transcripts and 11 ledger commits, two of them merges. After a sync, linking one new session to the oldest commit and syncing again also took three full reads, two path comparisons and 11 `for-each-ref` calls in 42 Git calls. The local and published trees differed. The remote changed by exactly the requested link, its previous ledger was the parent, and the local ledger commit stayed put. Full verification passed with 1,003 records and both transcripts.

A second preview trial on Git 2.56.1 interposed a local `git register link` just before the push. A variant let another clone win the first push and changed the local ledger on the retry. In both, the changed tree was read once on return, the next sync sent just the late record and full verification passed (three and four records respectively).

`tests/cli/sync/ledger.rs` checks the new read count and the unchanged ref checks, the full read without locks and both local writers, including the lost first push. Restoring the old read should fail `a_one_link_sync_reads_the_same_local_ledger_once`. Reusing a mismatching commit should fail `a_link_added_during_a_push_requires_another_read_even_on_retry`.

### Integrated command trial

The executable built from `dd33fbf` includes the change in `7d419cd`.
Each comparison starts with copies of the same local store and bare
remote. In the one-commit case, both programs gave the same JSON for
each Git after excluding the new ledger commit ID. Both kept the local
commit, advanced the expected remote parent, published the same two
records and passed the structure and history checks in `verify --full`.

| Workload | Git | Git calls before → after | Full local reads | Full remote reads |
|---|---|---:|---:|---:|
| One commit | 2.56.1 | 42 → 40 | 2 → 1 | 1 → 1 |
| One commit | 2.34.8 | 45 → 42 | 2 → 1 | 1 → 1 |
| 1,000 links plus one | 2.56.1 | 42 → 40 | 2 → 1 | 1 → 1 |

In the larger case both programs published the same tree and changed
exactly the path returned in `records.paths`. The two path comparisons
and eleven ref listings remained. Both verified 1,003 records, twelve
ledger commits and two transcripts. Signing was off. The workload is
deliberately one where publishing the whole local tree would be wrong.

The before binary is the integrated preview (SHA-256
`e547e331d83fed0950793076057108d5853b82d306461c05b3e8983f5f4c7c25`).
The after binary is `87afff4b2f2464035a689f4fa95f6b6b292ae79a3c8d2bd53438304180698a4d`.
There are other changes between them. Count the full reads separately
from total calls to isolate this effect.

### One new link on the full fixture

On 30 December the trial used Git 2.56.1 and a disposable copy of
the [full SHA-1 fixture](#completed-sha-1-fixture). The remote was
the bare repository on disk. After removing the producer's hooks
from the copy, the driver prepared the stores with

```sh
git register init --no-agents
git register sync origin --json
first=$(git rev-list --reverse main | sed -n '1p')
git register link "$first" perf-agent:sync-1
```

The driver saved both stores and restored them before the second
program. The input ledger commits were `473aa5f` locally and
`e4264a9` on the remote. It counted only the Git calls made by
`git register sync origin --json`, then ran `git register verify --full`.
The [installed release](verification-integration.md#installed-release-binaries)
ran first. The preview is the one identified above.

| Binary | Git calls | Local full reads | Remote full reads | Path comparisons | Ref listings | Sync seconds |
|---|---:|---:|---:|---:|---:|---:|
| Release at `b26d14d` | 40 | 1 | 1 | 2 | 11 | 505.757 |
| Earlier preview | 42 | 2 | 1 | 2 | 11 | 1,233.835 |

Each run published exactly one link on the first attempt. The only
changed path on the remote matched the path in the response. The
remote ledger's parent was its original tip and the local ledger
did not change. The local tracking ref matched the new remote tip.
The responses agreed after excluding the newly created commit ID.
Both published tree `47e816faec440bf53f5da4758d1ac535002d4416`,
which differed from the full local tree.

Both full checks passed structure for 100,201 records, history for
521 local ledger commits and content for 200 transcripts. Signatures
were not required. The two binaries used different optimisation
levels and ran under load. Only the read counts and results support
the comparison.

### Quiet run on 31 December

With the installed release from `1a52120`, the same size fixture
and Git 2.56.1, `perf ledger` took three timed samples of a one-link
sync. The median was 6.496 s and p95 was 7.306 s. One separate run
counted 40 Git calls and measured 767 MiB for the program. The load
average was 0.12 at the start of the ledger suite and 1.49 at its end.
The [ledger trial](verification-integration.md#quiet-hook-and-ledger-trials)
gives the driver and commands.

## Not done / known gaps

The quiet run used a local remote. REQ-NFR-005 sets bounds on other
commands. See the [integration checklist](../COMPLETION.md) for gate
results.

## Needs a decision

None.

## Out-of-scope observations

None.
