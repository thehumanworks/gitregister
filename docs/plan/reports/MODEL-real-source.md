# RealSource — the origin of an amend across turns

REQ-LINEAGE-001, REQ-CAPTURE-009 and REQ-VER-007. This extends the
settlement rule of D105 and ARCHITECTURE §§5.1 and 5.4 after the second
look covered by `Squash`.

In drain seed 45264, size 25, B1 is gone. A rebase reported B1 → B1.
It copies nothing, but establishes that B1 was a real input. With the
amend B1 → A0 postponed, deleting that rebase loses the evidence across
a turn. The next drain follows A2 → B1 and gives A0 an A2 rebase origin.
The uninterrupted drain gives it the B1 amend origin.

| Check | Product obligation |
|---|---|
| `AmendHasWitness` | Keep the rebase while its dependent amend is live. Check again after store failure. Delete or move the amend first and retain the witness if that operation fails. |
| `OnlyAmendOrigin` | Retrying with no carried information must never add the A2 origin for this session on A0. |
| `EveryAmendDecided` | With room and recurring drains, wake both together. Eventually the queue empties with the B1 origin recorded or the amend set aside. |

`TLA_WORKERS=1 scripts/qa/tla.sh one verification/models/drain/RealSource.tla RealSource.cfg`
passed with 631 states generated, 378 distinct, depth 33 in 20 seconds.
The model header lists the negative controls. Omitting the first hold
reproduced the wrong origin in six states.

TLC checked two files, one session and fixed background pairs, with
one crash and one file operation failure. It includes a complete retry
after both moves to `failed/`. A later repair of a split chain and an
interrupted repair are outside this result. The generated Rust tests
must check the full graph and actual round decisions.
