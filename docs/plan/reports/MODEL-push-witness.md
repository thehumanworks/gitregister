# PushWitness, 30 December 2026

D110, ARCHITECTURE §5.5 Auto, REQ-SYNC-008, REQ-QUERY-009 and REQ-VER-007.
This is the design check for the first finding in the
[second integration review](../reviews/integration-2026-12-30.md).

## A rejected push with work already waiting

The remote already has the commit. The clone still has its unpublished
record and an outstanding deletion. Let the worker start as soon as Git
exits. In five states TLC reaches `recover` despite an unchanged branch
and tag. A later check in ledger selection would be too late for recovery.

The [model](../../../verification/models/sharing/PushWitness.tla) puts
the check at the entry to the round. One changed destination at its
requested full OID suffices, even when the other update failed. The
currently followed code remote and endpoint must match too. An identical
transition made by another pusher is observable in exactly the same way.
A ref that changes back before observation leaves no proof.

| Round | Evidence the round can use |
|---|---|
| First worker | The private arguments of this invocation after its wait |
| D103 further round, even after a manual command | Only markers that newly qualify as ended since the preceding snapshot |
| Fresh manual sync | No push evidence needed |

An old marker can still match perfectly. A failed previous read can hide its
name. A fresh name made by repair can make an old push look new. The model
therefore abstains on an incomplete previous snapshot and treats a repair
replacement as a reminder without proposals. Failure to qualify leaves the
reminder for a later explicit sync. Existing permission, signing and
reachability requirements still apply.

## Reproduce

```sh
m=verification/models/sharing/PushWitness
sed -n '/^EXTENDS/,$p' "$m.tla" | sha256sum
sha256sum "$m.cfg"
TLA_WORKERS=2 _JAVA_OPTIONS=-Xmx768m scripts/qa/tla.sh one "$m.tla" PushWitness.cfg
```

The executable body hash and counterexamples from separate faulty copies
are in the model header. The configuration SHA-256 is
`77b75e0ecb4c6d0159213b65da426e6e4748b22682d88c5f6866ad37cac5af3e`.

The two-worker run generated 11,850 states and found 7,134 distinct
states at depth 10 in 76 seconds on the loaded host. Deadlock checking
was on. The five checks caught all nine faults in separate copies.

The [index](../../../verification/models/README.md) names the tests for
each promise. This check covers a single admission decision, including a
further round after a manual command. The other sharing models retain
their bounds. The byte parser, actual Git advertisements and delivery by
the built program require separate verification.

The lead repeated the final configuration in the integration tree
with the small gate's 180-second limit, two workers and the same
heap limit. TLC generated 11,850 states, found 7,134 distinct states
at depth 10 and reported no error in 57 seconds. The gate floor is
7,100. This individual result adds no pass for the older models.
