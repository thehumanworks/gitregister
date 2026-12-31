# A draft is evidence when a deletion arrives

[D112](../../spec/DECISIONS.md) connects the cleanup in
[Store](../../../verification/models/store/Store.tla) to the first
decision in [Purge](../../../verification/models/purge/Purge.tla)
and [Scrub](../../../verification/models/purge/Scrub.tla). A killed
writer may leave the only name of a session under a temporary ref.
A later writer can remove that ref before fetching the tombstone.
The [command trial](verification-integration.md#an-abandoned-draft-in-a-receiving-clone)
found both the transcript and manifest after a successful fetch.

## Protocol

1. Record the session ID before discarding the abandoned draft. A
   failure leaves the ref in place. Ledger drafts have no session.
2. Look at refs before checking the local marker. Write the removal
   note with `here` before moving the remote ledger copy or the local
   ledger. A clone with no evidence of this session writes no note.
3. Remove the objects and check what remains. Without locks only
   `repair --nothing-running` can finish this step.
4. Remove the session’s marker, then clear `here`. A stop in between
   leaves the note so that a retry can finish.

In the lockless case, checking the marker **first** loses both
observations. The receiving process sees no marker. A concurrent
writer creates it and removes the ref. The receiver then sees no
ref and moves the remote copy with no local removal pending. The
model found this in seven states. Reversing the two reads closes
the gap without assuming that another process waits.

## Checks

`TLA_WORKERS=1 _JAVA_OPTIONS=-Xmx768m scripts/qa/tla.sh one verification/models/purge/Draft.tla Draft.cfg`
finished in four seconds in the integration checkout. TLC generated
7,124 states and found 2,856 distinct states to depth 27. Nothing
remained on the queue. The [configuration](../../../verification/models/purge/Draft.cfg)
keeps deadlock checking enabled. The catalogue requires the same
2,856 states.

The [model header](../../../verification/models/purge/Draft.tla)
lists all eleven changes tried separately in scratch copies. TLC
rejected each. Dropping a ref without a marker failed in two states.
A stop that forgot a written removal note before either ledger moved
failed in five. Assuming a successful collection removed every object
failed in twelve. Removing the retry assumption gave a stuttering
execution.

One receiving clone can start empty, with a ledger draft or with
drafts of either or both sessions. The model permits two failures,
including a stop at any write. It assumes retry and, when needed, a
repair while nobody else is running. It abstracts the local part of
one purge or scrub. It does not exercise the Rust writer, Git object
formats, concurrent new captures, power loss or remote consent.
The [catalogue](../../../verification/models/README.md) maps each
property to the corresponding tests.
