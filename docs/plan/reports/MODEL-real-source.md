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

## SourceBatches — a third failure across the pair limit

The mixed rebase T → T, x → X already failed twice. Its amend T → N
lies beyond the 10,000-pair cut. Moving the rebase alone on a third
failure lets a fresh turn look through T and record a as the origin
of N. Rest the admitted part of the connected chain before attempting
a write, in either order. A waiting file gives up its place even when
the drain yields the lock. A crash can cost that place once more.

| Check | Product obligation |
|---|---|
| `OnlyJointAttempts` | Defer both directions and the admitted neighbors of the affected chain. Leave unrelated work eligible. |
| `KeepTheCount` | Preserve the two prior attempts while waiting. |
| `OnlyRealOrigin` | A fresh look must never turn T into an intermediate and publish a as origin. |
| `EveryBatchDrains` | Recurring drains eventually empty the quiet queue, even when the partners cannot fit without the waiting exemption. |

`TLA_WORKERS=1 scripts/qa/tla.sh one verification/models/drain/SourceBatches.tla SourceBatches.cfg`
passed with 6,680 states generated, 4,286 distinct, depth 25 in 38 seconds.
Without the hold, forcing the third failure moved the rebase alone and
produced the wrong origin in seven states. Charging the waiting events
again looped back to the initial state after three steps.
One or two slots represent a full batch or half a batch per event. The model
covers both file orders, an unrelated event, a connected neighbor, one
crash, the final failed attempt and old replacement information retained
under the lock. It assumes the worktree is free and the events become
due. It abstracts elapsed time, actual pair counts, ordinary copy logic
and subsequent repair.

## Regression mapping

These are the tests for the implementer and architect to verify in the
integrated checkout. The model checkout contains no Rust changes.

- `RealSource.AmendHasWitness` and `OnlyAmendOrigin` map to
  `rewrites::a_rebase_that_left_a_commit_unchanged_stays_with_its_amendment`
  and `properties::a_rebase_pair_that_names_itself_survives_a_restart_in_a_cycle`.
  `properties::recovery_preserves_the_decisions_across_turns` compares
  uninterrupted and interrupted decisions.
- `RealSource.EveryAmendDecided` maps to
  `rewrites::an_unchanged_pair_goes_aside_with_the_amendment_that_needs_it`.
  CLI `queue::tests::a_failed_amend_move_keeps_its_rebase_in_the_queue`
  covers a failed move.
- `SourceBatches` maps to
  `rewrites::the_last_try_waits_for_an_amend_beyond_the_pair_limit`
  and `rewrites::the_last_try_of_a_recent_amend_waits_for_the_rebase_too`.
  `rewrites::a_full_batch_of_rebase_inputs_leaves_room_for_the_amend`
  checks progress after yielding the lock.
