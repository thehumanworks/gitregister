//! What a merge changes in the store.

use std::collections::{BTreeMap, BTreeSet};

use register_core::sync::{
    Arrived, Cleanup, Tree, arrived, kept_older, local_cleanup, new_conflicts,
    removed_by_tombstones, to_look_at,
};

use crate::world::*;

// REQ-PRIV-002, REQ-PRIV-003, REQ-SYNC-006: only a tombstone removes content here. What a fetched entry replaced stays.
#[test]
fn what_was_purged_or_scrubbed_elsewhere_goes_and_nothing_else() {
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let known = ledger([
        &entry(ROOT, 1),
        &new,
        &entry(ROOT, 3),
        &scrub(ROOT, 3),
        &entry(ROOT, 4),
    ]);
    let purged = ledger([&entry(ROOT, 1), &purge(ROOT)]);
    // A scrub names the replaced snapshots of its session too.
    let both = ledger([&entry(ROOT, 1), &new, &scrub(ROOT, 1)]);
    let holds = |numbers: &[usize]| Tree::Holds(ids(numbers));
    let rewrite = |numbers: &[usize]| Cleanup::Rewrite(ids(numbers).into_iter().collect());
    let rows = [
        ("current", &known, holds(&[2, 4]), Cleanup::Keep),
        ("replaced", &known, holds(&[1, 2]), Cleanup::Keep),
        ("replaced alone", &known, holds(&[1]), Cleanup::Keep),
        ("scrubbed", &known, holds(&[2, 3, 4]), rewrite(&[2, 4])),
        ("scrubbed alone", &known, holds(&[3]), Cleanup::DeleteRef),
        (
            "replaced and scrubbed",
            &known,
            holds(&[1, 3]),
            rewrite(&[1]),
        ),
        (
            "scrubbed beside every other kind",
            &known,
            holds(&[1, 2, 3, 9]),
            rewrite(&[1, 2, 9]),
        ),
        (
            "the replaced one scrubbed",
            &both,
            holds(&[1]),
            Cleanup::DeleteRef,
        ),
        (
            "the replaced one scrubbed, with the new",
            &both,
            holds(&[1, 2]),
            rewrite(&[2]),
        ),
        ("no entry", &known, holds(&[2, 9]), Cleanup::Keep),
        (
            "no entry and a replaced one",
            &known,
            holds(&[1, 2, 9]),
            Cleanup::Keep,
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

// REQ-SYNC-006, REQ-PRIV-002: every record that came is counted once, by its kind.
#[test]
fn what_arrived_is_counted_by_kind() {
    let old = [
        link('a', ROOT),
        void('a', ROOT),
        purge(OTHER),
        entry(ROOT, 1),
    ];
    let new = [
        link('b', ROOT),
        link('c', ROOT),
        entry(ROOT, 2),
        entry(ROOT, 3),
        entry(ROOT, 4),
        void('b', ROOT),
        scrub(ROOT, 1),
        scrub(ROOT, 2),
        scrub(ROOT, 3),
        purge(ROOT),
    ];
    let known = newer_link('a');
    let before = with_newer(&ledger(&old), [&known]);
    let newer = [
        newer_tombstone(ROOT),
        newer_link('b'),
        newer_entry(ROOT),
        known,
        newer_entry(OTHER),
        newer_tombstone(OTHER),
    ];
    let merged = with_newer(&ledger(old.iter().chain(&new)), &newer);
    let expected = Arrived {
        links: 2,
        sessions: 3,
        voids: 1,
        tombstones: 4,
        newer: 5,
    };
    assert_eq!(arrived(&before, &merged), expected);
    assert_eq!(arrived(&merged, &merged), Arrived::default());
}

// REQ-PRIV-002, REQ-PRIV-003, REQ-SYNC-006: a tree is read only where something can have to go, or was replaced just now.
#[test]
fn only_sessions_with_something_to_do_or_say_are_looked_at() {
    let replaced = Entry::new(ROOT, 2).replacing(1).record();
    let before = ledger([&entry(ROOT, 1), &entry(SUB, 3), &scrub(SUB, 3)]);
    let merged = ledger([
        &entry(ROOT, 1),
        &replaced,
        &entry(SUB, 3),
        &scrub(SUB, 3),
        &purge(DEEP),
        &entry(OTHER, 5),
        &link('a', "codex:none"),
    ]);
    let of = |names: &[&str]| -> BTreeSet<_> {
        let ids = names.iter().map(|name| key(name).id().clone());
        ids.collect()
    };
    let all = of(&[ROOT, SUB, DEEP, OTHER, "codex:none", "codex:unknown"]);
    let look = |before, here| to_look_at(before, &merged, &here);
    assert_eq!(look(&before, all.clone()), of(&[ROOT, SUB, DEEP]));
    // Nothing is new about the replaced one now.
    assert_eq!(look(&merged, all), of(&[SUB, DEEP]));
    assert_eq!(look(&before, of(&[SUB, OTHER])), of(&[SUB]));
    assert_eq!(look(&before, of(&[])), of(&[]));
}

// REQ-SYNC-006: the transcripts here that an entry among what arrived replaced, each said once.
#[test]
fn the_snapshots_that_were_replaced_just_now_are_counted() {
    let before = ledger([
        &entry(ROOT, 1),
        &Entry::new(ROOT, 2).replacing(1).record(),
        &entry(ROOT, 3),
        &entry(ROOT, 4),
        &entry(OTHER, 7),
    ]);
    let new = ledger([
        &Entry::new(ROOT, 5).replacing(2).record(),
        &Entry::new(ROOT, 6).replacing(3).record(),
        &scrub(ROOT, 3),
        &Entry::new(OTHER, 8).replacing(7).record(),
        &purge(OTHER),
    ]);
    let merged = before.merge(&new).unwrap();
    let holds = |numbers: &[usize]| Tree::Holds(ids(numbers));
    let rows = [
        // 1 was replaced before, 3 goes, 4 and 6 are current, and nothing is known of 9.
        (holds(&[1, 2, 3, 4, 6, 9]), 1),
        (holds(&[2]), 1),
        (holds(&[1, 3, 4]), 0),
        (holds(&[]), 0),
        (Tree::Absent, 0),
        (Tree::Newer, 0),
        (Tree::Invalid, 0),
    ];
    for (tree, expected) in rows {
        let said = format!("{tree:?}");
        let refs = BTreeMap::from([
            (key(ROOT).id().clone(), tree),
            // What was purged is not kept.
            (key(OTHER).id().clone(), holds(&[7])),
            // The ledger does not know this one.
            (key(SUB).id().clone(), holds(&[2])),
        ]);
        assert_eq!(kept_older(&before, &merged, &refs), expected, "{said}");
        assert_eq!(kept_older(&merged, &merged, &refs), 0, "{said}");
    }
}

// REQ-PRIV-002, REQ-PRIV-003: what an entry replaced is not said to be deleted by somebody.
#[test]
fn the_snapshots_that_a_tombstone_removes_are_counted() {
    let merged = ledger([
        &entry(ROOT, 1),
        &Entry::new(ROOT, 2).replacing(1).record(),
        &entry(ROOT, 3),
        &scrub(ROOT, 3),
        &scrub(ROOT, 4),
        &purge(OTHER),
    ]);
    let holds = |numbers: &[usize]| Tree::Holds(ids(numbers));
    let rows = [
        (holds(&[1, 2]), Tree::Absent, 0),
        (holds(&[1, 2, 3]), Tree::Absent, 1),
        (holds(&[3, 4]), Tree::Absent, 2),
        (Tree::Newer, Tree::Absent, 0),
        (Tree::Invalid, holds(&[7]), 1),
        (Tree::Absent, holds(&[7, 8, 9]), 3),
        (holds(&[3]), holds(&[7, 8]), 3),
        (holds(&[2]), Tree::Newer, 1),
        (holds(&[2]), Tree::Invalid, 1),
    ];
    for (root, other, expected) in rows {
        let said = format!("{root:?} {other:?}");
        let refs = BTreeMap::from([
            (key(ROOT).id().clone(), root),
            (key(OTHER).id().clone(), other),
            // The ledger does not know this one.
            (key(SUB).id().clone(), holds(&[1])),
        ]);
        assert_eq!(removed_by_tombstones(&merged, &refs), expected, "{said}");
    }
    assert_eq!(removed_by_tombstones(&merged, &BTreeMap::new()), 0);
}

// REQ-LEDGER-002: the union never fails, so entries that disagree are told instead.
#[test]
fn entries_that_disagree_are_told_once() {
    let other = |session, number| {
        let mut entry = Entry::new(session, number);
        entry.bytes = 7;
        entry.record()
    };
    let before = ledger([&entry(ROOT, 1), &other(ROOT, 1), &entry(ROOT, 2)]);
    let merged = ledger([
        &entry(ROOT, 1),
        &other(ROOT, 1),
        &entry(ROOT, 2),
        &other(ROOT, 2),
        &entry(OTHER, 3),
        &other(OTHER, 3),
        &entry(SUB, 4),
    ]);
    let expected = [(key(ROOT), snapshot(2)), (key(OTHER), snapshot(3))];
    let mut found = new_conflicts(&before, &merged);
    found.sort();
    let mut expected = expected.to_vec();
    expected.sort();
    assert_eq!(found, expected);
    assert!(new_conflicts(&merged, &merged).is_empty());
    assert_eq!(new_conflicts(&Default::default(), &before).len(), 1);
}
