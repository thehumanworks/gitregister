# M4-4a / M4-6b: abandoned draft evidence, 2 January 2027

D112, REQ-PRIV-002, REQ-PRIV-003, REQ-STORE-007, REQ-SYNC-006.

The [December reproduction](verification-integration.md#an-abandoned-draft-in-a-receiving-clone)
failed again on `8fd58ca`. The two tests in `tests/e2e/tests/deletion.rs`
check the object store itself immediately after fetch, not just what a
reader shows. Both passed with the correction on macOS ARM using Git
2.56.1 and 2.34.8. One draft was loose. The other was packed and an
unrelated import had already dropped its temporary ref.

The store writes an empty, synced marker per affected session before
retiring abandoned draft refs, including on failed local writes. A
successful capture or replay needs no new marker. The receiving clone
looks at refs before markers. Purge and scrub retire the marker after
checking object removal, before closing the local removal note. With no
locks that last step belongs to `repair --nothing-running`. This does not
reconstruct evidence already lost by an older build.

## Focused checks

- [Draft.tla](../../../verification/models/purge/Draft.tla): 2,856 distinct
  states, depth 27, no errors. See [model limits](MODEL-draft.md).
- `register-host` store tests: successful and failed transactions,
  interrupted cleanup (all 29 calls), blocked marker writes, broken,
  packed and loose refs, unrelated refs, and retry. Omitting the marker
  write in a scratch copy failed `only_abandoned_session_refs_leave_markers`
  and `a_failed_marker_write_leaves_the_draft_for_a_retry`.
- CLI tests: interrupted fetch and retry, an unrelated session, a drain
  interrupted at the durable write, purge and scrub with and without
  locks, a marker that could not be removed and the original
  `what_a_killed_writer_left_alone_is_something` regression.
- Formatting and Clippy on the changed crates passed. These are focused
  checks, not a full milestone gate or a release certification.
