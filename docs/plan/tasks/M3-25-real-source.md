# M3-25. Keep a rebase source until the dependent amend is settled

M3 follows M3-21 and D105. The [drain trial](../reports/M7-5-drain.md)
on `968ac68` found a difference in the origins recorded by two schedules.

## Goal

A missing intermediate commit can still be a real source. In seed 45264
an identity pair proves this. A fresh turn loses the proof if the file
containing that pair goes away before the dependent amend settles.

## Requirements

REQ-LINEAGE-001 and REQ-CAPTURE-009. Preserve links, origins and progress
after a turn gives way or a process stops. Keep retry charges per actual
failed attempt under ARCHITECTURE §5.1.

## Design

Follow D109 and §5.4. Keep the existing durable input. A pair with the
same source and destination supplies evidence without propagating links.
Keep the witness through late write failures. Retire the dependent amend
first, including on the third failure when the chain goes to `failed/`.

## Model

`drain/RealSource.tla` checks a quiet worktree, a missing source, one
interruption and one failed file operation. Check `AmendHasWitness`,
`OnlyAmendOrigin` and `EveryAmendDecided` before implementation. Demonstrate
the original fault by allowing the witness to retire too early.

`drain/SourceBatches.tla` adds a rebase with other work, two prior
failures and an amend on the other side of the round limit. Check both
orders and the case where the pair is now together but other files
are still waiting for room.

## Files

Core and CLI drain code and tests, the companion model, its registry and
the associated decisions and reports. No new on-disk format.

## Acceptance

1. The cyclic example must fail first. A turn change must preserve the
   actual commit/session pairs, direct authority and rewritten origins.
2. A failed write, deletion or move must leave a live amend with its
   witness. Exercise a complete retry and unrelated progress.
3. Check the recovered state for the other four seeds in the trial.
   A failed plan charges attempted writes at most once in a drain. Work
   held for later is free. Retain the existing generated property.
4. With 10,000 pairs admitted, a third failure on one side of the cut
   must never remove the proof before the other side can join the
   decision. Exercise both orders and check that unrelated work settles.

## Out of scope

Atomic restoration of multiple files by `repair`, corrupt events and
power loss. Keep these boundaries explicit in the evidence.
