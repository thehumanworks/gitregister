# M4-5c. Check that a push updated the code remote

Milestone M4. Depends on M4-5b and D110.

## Goal

A dry run or a rejected push must send no register data. An earlier
commit can be reachable yet still have a private local copy of a
transcript waiting for the next sync.

## Requirements

REQ-SYNC-008 governs automatic sync, REQ-SYNC-002 and REQ-SYNC-004
the chosen destination and published commits, and REQ-INST-001 and
REQ-CAPTURE-008 the user's hooks and push.

## Design

Follow ARCHITECTURE §5.5, FORMATS §6 and D110. Keep the D103 waiting
and clearing rules. The hook passes bounded digests privately and
checks no network state. Observation happens in the detached worker.
It must precede any automatic remote effect, including deletion.
Ordinary foreground sync remains available. No extra dependencies,
public flags or shared record types.

## Model

[PushWitness](../../../verification/models/sharing/PushWitness.tla)
checks admission to the existing `AutoSync` rounds. Carry
`OnlyAWitnessStartsAuto`, `AbstentionKeepsTheReminder`,
`ARealMatchGetsATurn` and `ByHandNeedsNoWitness` into tests of
generated proposals, waiting, marker sets and advertisements.
Cover the initial worker and a D103 follow-up after both kinds of sync.

## Files

The Git hook installer, event codec, hook, sync and their existing
tests. Extend the transport's reading of advertisements if necessary.
Add cases to the real Git `reach` suite.

## Acceptance

1. Publish linked code without its register. Dry-run and reject
   the next push. Check every remote ref, then complete a real
   push and retrieve the session. Use both supported Git versions.
2. Test unchanged destinations, split endpoints, a different ref at
   the proposed ID, an annotated tag, malformed and oversized input,
   and the older hook forms. Preserve stdin and the existing hook's
   decision. Keep the v1 vectors and accept the v2 vectors.
3. A fresh manual sync can send without a push. A stale, unreadable
   or combined reminder cannot authorize another round. A matching
   update can. Retain the consent, failure and signing controls.
