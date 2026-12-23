//! What a merge changes in the store.

use std::collections::BTreeMap;

use register_core::sync::{Arrived, Cleanup, Tree, arrived, local_cleanup};

use crate::world::*;

// REQ-PRIV-002, REQ-PRIV-003, REQ-CAPTURE-005
#[test]
fn what_was_purged_scrubbed_or_replaced_elsewhere_goes() {
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let known = ledger([
        &entry(ROOT, 1),
        &new,
        &entry(ROOT, 3),
        &scrub(ROOT, 3),
        &entry(ROOT, 4),
    ]);
    let purged = ledger([&entry(ROOT, 1), &purge(ROOT)]);
    let holds = |numbers: &[usize]| Tree::Holds(ids(numbers));
    let rewrite = |numbers: &[usize]| Cleanup::Rewrite(ids(numbers).into_iter().collect());
    let rows = [
        ("current", &known, holds(&[2, 4]), Cleanup::Keep),
        ("replaced", &known, holds(&[1, 2]), rewrite(&[2])),
        ("scrubbed", &known, holds(&[2, 3, 4]), rewrite(&[2, 4])),
        (
            "only what is gone",
            &known,
            holds(&[1, 3]),
            Cleanup::DeleteRef,
        ),
        ("no entry", &known, holds(&[2, 9]), Cleanup::Keep),
        (
            "no entry and a replaced one",
            &known,
            holds(&[1, 2, 9]),
            rewrite(&[2]),
        ),
        ("no snapshot", &known, holds(&[]), Cleanup::Keep),
        ("no ref", &known, Tree::Absent, Cleanup::Keep),
        ("newer", &known, Tree::Newer, Cleanup::Keep),
        ("invalid", &known, Tree::Invalid, Cleanup::Keep),
        ("purged", &purged, holds(&[1]), Cleanup::DeleteRef),
        ("purged, no entry", &purged, holds(&[9]), Cleanup::DeleteRef),
        ("purged, newer", &purged, Tree::Newer, Cleanup::DeleteRef),
        (
            "purged, invalid",
            &purged,
            Tree::Invalid,
            Cleanup::DeleteRef,
        ),
        ("purged, no ref", &purged, Tree::Absent, Cleanup::Keep),
    ];
    for (name, ledger, tree, expected) in rows {
        let id = key(ROOT).id().clone();
        let refs = BTreeMap::from([(id.clone(), tree), (key(OTHER).id().clone(), holds(&[1]))]);
        let expected = BTreeMap::from([
            (id, expected),
            // The ledger does not know this session.
            (key(OTHER).id().clone(), Cleanup::Keep),
        ]);
        assert_eq!(local_cleanup(ledger, &refs), expected, "{name}");
    }
}

// REQ-SYNC-005, REQ-PRIV-002
#[test]
fn the_voids_and_tombstones_that_arrived_are_counted() {
    let old = [void('a', ROOT), purge(OTHER), entry(ROOT, 1)];
    let new = [
        link('b', ROOT),
        entry(ROOT, 2),
        void('b', ROOT),
        void('c', ROOT),
        scrub(ROOT, 1),
        scrub(ROOT, 2),
        purge(ROOT),
    ];
    let before = ledger(&old);
    let merged = with_newer(&ledger(old.iter().chain(&new)), [&newer_tombstone(ROOT)]);
    let expected = Arrived {
        voids: 2,
        tombstones: 3,
    };
    assert_eq!(arrived(&before, &merged), expected);
    assert_eq!(arrived(&merged, &merged), Arrived::default());
}
