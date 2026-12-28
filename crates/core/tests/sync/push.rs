//! What is written to the ref of a session on a remote.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::SnapshotId;
use register_core::ledger::Ledger;
use register_core::session_tree::MAX_SNAPSHOTS;
use register_core::sync::commits::Standing::Published;
use register_core::sync::{
    Left, Level, Push, Selection, SessionPush, Tree, Visit, session_push, sessions_to_read,
    sessions_to_visit,
};

use crate::support::{Rng, check};
use crate::world::*;

fn push(ledger: &Ledger, tree: Tree, selected: &[usize], not_moved: bool) -> Push {
    session_push(&SessionPush {
        session: &key(ROOT),
        ledger,
        known: ledger,
        tree: &tree,
        selected: &ids(selected),
        not_moved,
    })
}

fn holds(numbers: &[usize]) -> Tree {
    Tree::Holds(ids(numbers))
}

fn write(snapshots: &[usize], new: &[usize]) -> Push {
    Push::Write {
        snapshots: ids(snapshots).into_iter().collect(),
        new: ids(new).into_iter().collect(),
        over_invalid: false,
    }
}

// REQ-SYNC-002, REQ-CAPTURE-005
#[test]
fn a_ref_gets_what_is_current_of_both_sides() {
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let ledger = ledger([
        &entry(ROOT, 1),
        &new,
        &entry(ROOT, 3),
        &entry(ROOT, 4),
        &scrub(ROOT, 4),
    ]);
    let rows = [
        ("nothing at all", Tree::Absent, &[][..], Push::Nothing),
        ("a new ref", Tree::Absent, &[2], write(&[2], &[2])),
        ("a snapshot more", holds(&[3]), &[2], write(&[2, 3], &[2])),
        ("replaced", holds(&[1, 3]), &[2], write(&[2, 3], &[2])),
        (
            "replaced, nothing selected",
            holds(&[1, 3]),
            &[],
            write(&[3], &[]),
        ),
        ("scrubbed", holds(&[3, 4]), &[], write(&[3], &[])),
        ("held already", holds(&[2, 3]), &[2, 3], Push::Nothing),
        (
            "one of two held",
            holds(&[2]),
            &[2, 3],
            write(&[2, 3], &[3]),
        ),
        ("as it should be", holds(&[2, 3]), &[], Push::Nothing),
        ("nothing left", holds(&[1, 4]), &[], Push::Delete),
        ("an empty tree", holds(&[]), &[], Push::Delete),
        (
            "an empty tree and something new",
            holds(&[]),
            &[3],
            write(&[3], &[3]),
        ),
        (
            "selected and not current",
            Tree::Absent,
            &[1, 4],
            Push::Nothing,
        ),
        (
            "selected without an entry",
            Tree::Absent,
            &[9],
            Push::Nothing,
        ),
    ];
    for (name, tree, selected, expected) in rows {
        for not_moved in [false, true] {
            assert_eq!(
                push(&ledger, tree.clone(), selected, not_moved),
                expected,
                "{name}"
            );
        }
    }
}

// ARCHITECTURE section 5.5, step 7.
#[test]
fn a_snapshot_without_an_entry_means_that_the_ledger_has_moved() {
    let ledger = ledger([&entry(ROOT, 1), &entry(ROOT, 2)]);
    for selected in [&[][..], &[2]] {
        let tree = || holds(&[1, 9]);
        assert_eq!(push(&ledger, tree(), selected, false), Push::LookAgain);
        let left: Vec<usize> = [1].into_iter().chain(selected.iter().copied()).collect();
        assert_eq!(
            push(&ledger, tree(), selected, true),
            write(&left, selected)
        );
    }
    let empty = Ledger::new();
    assert_eq!(push(&empty, holds(&[9]), &[], false), Push::LookAgain);
    assert_eq!(push(&empty, holds(&[9]), &[], true), Push::Delete);
}

// REQ-NFR-007
#[test]
fn a_session_with_a_record_of_unknown_format_is_left_alone() {
    let known = ledger([&entry(ROOT, 1), &Entry::new(ROOT, 2).replacing(1).record()]);
    for newer in [newer_entry(ROOT), newer_tombstone(ROOT)] {
        let ledger = with_newer(&known, [&newer]);
        let left = Push::Leave(Left::UnknownFormat);
        for tree in [
            holds(&[1]),
            holds(&[1, 9]),
            holds(&[]),
            Tree::Invalid,
            Tree::Newer,
        ] {
            assert_eq!(push(&ledger, tree, &[2], false), left);
        }
        assert_eq!(push(&ledger, Tree::Absent, &[2], false), left);
        assert_eq!(push(&ledger, Tree::Absent, &[], false), Push::Nothing);
    }
    // Of another session.
    let ledger = with_newer(&known, [&newer_entry(OTHER), &newer_link('a')]);
    assert_eq!(push(&ledger, holds(&[1]), &[2], false), write(&[2], &[2]));
}

// REQ-NFR-007
#[test]
fn a_tree_of_a_newer_format_is_left_alone() {
    let ledger = ledger([&entry(ROOT, 1)]);
    let left = Push::Leave(Left::NewerTree);
    assert_eq!(push(&ledger, Tree::Newer, &[], false), left);
    assert_eq!(push(&ledger, Tree::Newer, &[1], true), left);
}

// REQ-PRIV-002
#[test]
fn a_purge_deletes_the_ref_whatever_it_holds() {
    let purged = ledger([&entry(ROOT, 1), &purge(ROOT)]);
    for ledger in [purged.clone(), with_newer(&purged, [&newer_entry(ROOT)])] {
        for tree in [
            Tree::Newer,
            Tree::Invalid,
            holds(&[1]),
            holds(&[]),
            holds(&[9]),
        ] {
            assert_eq!(push(&ledger, tree, &[1], false), Push::Delete);
        }
        assert_eq!(push(&ledger, Tree::Absent, &[1], false), Push::Nothing);
    }
}

// REQ-CAPTURE-005
#[test]
fn a_snapshot_with_conflicting_entries_stays_where_it_is_and_goes_nowhere() {
    let mut false_entry = Entry::new(ROOT, 1);
    false_entry.bytes = 7;
    let ledger = ledger([&entry(ROOT, 1), &false_entry.record(), &entry(ROOT, 2)]);
    let left = Push::Leave(Left::Conflict);
    assert_eq!(push(&ledger, Tree::Absent, &[1], false), left);
    assert_eq!(push(&ledger, holds(&[2]), &[1], false), left);
    assert_eq!(push(&ledger, holds(&[2]), &[1, 2], false), left);
    assert_eq!(
        push(&ledger, Tree::Absent, &[1, 2], false),
        write(&[2], &[2])
    );
    assert_eq!(push(&ledger, holds(&[1]), &[1], false), Push::Nothing);
    assert_eq!(
        push(&ledger, holds(&[1]), &[2], false),
        write(&[1, 2], &[2])
    );
}

// ARCHITECTURE section 5.5, step 7.
#[test]
fn an_invalid_tree_is_replaced_only_by_something() {
    let ledger = ledger([&entry(ROOT, 1)]);
    assert_eq!(
        push(&ledger, Tree::Invalid, &[], false),
        Push::Leave(Left::InvalidTree)
    );
    let replaced = Push::Write {
        snapshots: vec![snapshot(1)],
        new: vec![snapshot(1)],
        over_invalid: true,
    };
    assert_eq!(push(&ledger, Tree::Invalid, &[1], false), replaced);
}

// REQ-CAPTURE-005
#[test]
fn a_ref_never_gets_more_snapshots_than_a_tree_holds() {
    let entries: Vec<_> = (0..=MAX_SNAPSHOTS).map(|n| entry(ROOT, n)).collect();
    let ledger = ledger(&entries);
    let all_but = |out: usize| {
        (0..=MAX_SNAPSHOTS)
            .filter(|n| *n != out)
            .collect::<Vec<_>>()
    };
    let last = MAX_SNAPSHOTS;
    // The smallest IDs stay, as in a merge of two trees.
    assert_eq!(
        push(&ledger, holds(&all_but(last)), &[last], false),
        Push::Nothing
    );
    assert_eq!(
        push(&ledger, holds(&all_but(0)), &[0], false),
        write(&all_but(last), &[0])
    );
}

// REQ-SYNC-002, REQ-PRIV-002
#[test]
fn a_write_has_only_current_snapshots_and_what_the_remote_had_of_them() {
    #[derive(Debug)]
    struct Case {
        ledger: Ledger,
        tree: Tree,
        selected: BTreeSet<SnapshotId>,
        not_moved: bool,
    }
    let numbers = |rng: &mut Rng| ids(&(0..rng.below(4)).map(|_| rng.below(6)).collect::<Vec<_>>());
    let generate = |rng: &mut Rng, size: usize| {
        let records: Vec<_> = (0..rng.below(size + 1))
            .map(|_| match rng.below(8) {
                0 => scrub(ROOT, rng.below(6)),
                1 if rng.below(4) == 0 => purge(ROOT),
                _ => {
                    let number = rng.below(6);
                    let mut entry = Entry::new(ROOT, number);
                    entry.bytes = rng.below(2) as u64;
                    let old = rng.below(12);
                    if old < 6 && old != number {
                        entry = entry.replacing(old);
                    }
                    entry.record()
                }
            })
            .collect();
        Case {
            ledger: ledger(&records),
            tree: match rng.below(8) {
                0 => Tree::Absent,
                1 => Tree::Invalid,
                2 => Tree::Newer,
                _ => Tree::Holds(numbers(rng)),
            },
            selected: numbers(rng),
            not_moved: rng.below(2) == 0,
        }
    };
    check(4_000, 10, generate, |case| {
        let push = session_push(&SessionPush {
            session: &key(ROOT),
            ledger: &case.ledger,
            known: &case.ledger,
            tree: &case.tree,
            selected: &case.selected,
            not_moved: case.not_moved,
        });
        let Push::Write { snapshots, new, .. } = push else {
            return true;
        };
        let state = case.ledger.session(&key(ROOT)).unwrap();
        let held = match &case.tree {
            Tree::Holds(held) => held.clone(),
            _ => BTreeSet::new(),
        };
        let kept = |id: &&SnapshotId| held.contains(*id);
        let current = |id: &SnapshotId| state.current().contains(id);
        !state.purged()
            && !snapshots.is_empty()
            && snapshots.iter().all(current)
            // What the remote holds and still calls current is never taken away.
            && held.iter().filter(|id| current(id)).all(|id| snapshots.contains(id))
            && snapshots.iter().filter(|id| !kept(id)).eq(new.iter())
            && new.iter().all(|id| case.selected.contains(id) && state.entries(id).len() == 1)
    });
}

// REQ-PRIV-002
#[test]
fn only_refs_that_something_can_happen_to_are_visited() {
    let (old, new) = (entry(ROOT, 1), Entry::new(ROOT, 2).replacing(1).record());
    let visited = |ledger: &Ledger, selection: &Selection, held: Option<Option<&[usize]>>| {
        let refs = held.map(|held| (key(ROOT).id().clone(), held.map(ids)));
        let refs: BTreeMap<_, _> = refs.into_iter().collect();
        let visit = Visit {
            ledger,
            known: ledger,
            selection,
            refs: &refs,
        };
        let sessions = sessions_to_visit(&visit);
        assert!(sessions.iter().all(|session| *session == key(ROOT)));
        assert!(sessions.len() < 2);
        !sessions.is_empty()
    };
    let nothing = Selection::default();
    let current = ledger([&old]);
    let replaced = ledger([&old, &new]);
    let scrubbed = ledger([&old, &scrub(ROOT, 1)]);
    let only_scrubbed = ledger([&scrub(ROOT, 1)]);
    let purged = ledger([&old, &purge(ROOT)]);
    let unknown = with_newer(&replaced, [&newer_entry(ROOT)]);
    let unknown_purged = with_newer(&purged, [&newer_entry(ROOT)]);
    let rows = [
        ("no ref", &replaced, None, false),
        ("current", &current, Some(Some(&[1][..])), false),
        ("current, not known", &current, Some(None), false),
        ("replaced", &replaced, Some(Some(&[1, 2])), true),
        (
            "replaced and gone from there",
            &replaced,
            Some(Some(&[2])),
            false,
        ),
        ("replaced, not known", &replaced, Some(None), true),
        ("scrubbed", &scrubbed, Some(Some(&[1])), true),
        ("scrubbed, not known", &scrubbed, Some(None), true),
        (
            "scrubbed without an entry",
            &only_scrubbed,
            Some(Some(&[1])),
            true,
        ),
        (
            "scrubbed without an entry, not known",
            &only_scrubbed,
            Some(None),
            true,
        ),
        ("purged", &purged, Some(Some(&[1])), true),
        ("purged, not known", &purged, Some(None), true),
        (
            "purged, holds something else",
            &purged,
            Some(Some(&[9])),
            true,
        ),
        ("purged and gone from there", &purged, None, false),
        ("an empty tree", &current, Some(Some(&[])), false),
        (
            "only one without an entry",
            &current,
            Some(Some(&[9])),
            false,
        ),
        ("without an entry", &current, Some(Some(&[1, 9])), false),
        ("unknown format", &unknown, Some(Some(&[1])), false),
        ("unknown format, not known", &unknown, Some(None), false),
        (
            "unknown format and purged",
            &unknown_purged,
            Some(None),
            true,
        ),
    ];
    for (name, ledger, held, expected) in rows {
        assert_eq!(visited(ledger, &nothing, held), expected, "{name}");
    }
    // Something selected is always a reason, also with nothing on the remote.
    let world = World::new()
        .local([&link('a', ROOT), &old])
        .here(ROOT, &[1])
        .answer('a', Published);
    let selection = world.select();
    assert_eq!(selection.snapshots.len(), 1);
    for held in [None, Some(None), Some(Some(&[][..]))] {
        assert!(visited(&current, &selection, held));
        assert!(visited(&unknown, &selection, held));
    }
}

// REQ-SYNC-003
#[test]
fn the_sessions_to_visit_are_sorted_by_key() {
    let sessions = [OTHER, SUB, ROOT, DEEP];
    let entries: Vec<_> = sessions
        .iter()
        .flat_map(|one| [entry(one, 1), purge(one)])
        .collect();
    let refs = sessions.map(|one| (key(one).id().clone(), None)).into();
    let ledger = ledger(&entries);
    let visit = Visit {
        ledger: &ledger,
        known: &ledger,
        selection: &Selection::default(),
        refs: &refs,
    };
    assert_eq!(sessions_to_visit(&visit), [DEEP, ROOT, SUB, OTHER].map(key));
}

// REQ-SYNC-007, REQ-SYNC-005: a run looks at the refs of the sessions that this clone captured, and at those of which a scrub
// removed something.
#[test]
fn only_refs_of_captured_and_scrubbed_sessions_are_read() {
    let world = World::new().both([
        &entry(ROOT, 1),
        &entry(SUB, 2),
        &Entry::new(SUB, 3).replacing(2).record(),
        &entry(DEEP, 4),
        &scrub(DEEP, 4),
        &entry(OTHER, 5),
        &Entry::new(OTHER, 6).replacing(5).record(),
        &purge(OTHER),
    ]);
    let all = [ROOT, SUB, DEEP, OTHER];
    let reads = |captured: &[&str], level| {
        let captured = captured.iter().map(|one| key(one).id().clone()).collect();
        let read = sessions_to_read(&world.local, &captured, level);
        let read = all.into_iter().filter(|one| read.contains(key(one).id()));
        read.collect::<Vec<_>>()
    };
    let nothing: [&str; 0] = [];
    for captured in [&all[..], &[]] {
        assert_eq!(reads(captured, Level::None), nothing);
    }
    assert_eq!(reads(&[], Level::All), [DEEP]);
    assert_eq!(reads(&[], Level::Ledger), [DEEP]);
    assert_eq!(reads(&[ROOT], Level::All), [ROOT, DEEP]);
    assert_eq!(reads(&all, Level::All), [ROOT, SUB, DEEP]);
    // At this level only what may have to leave a ref matters.
    assert_eq!(reads(&all, Level::Ledger), [SUB, DEEP]);
    // Nothing is decided over a record of a newer version.
    let newer = world.clone().newer_local(&newer_entry(SUB));
    let captured = [key(SUB).id().clone()].into();
    let read = sessions_to_read(&newer.local, &captured, Level::Ledger);
    assert_eq!(read, [key(DEEP).id().clone()].into());
}

// REQ-SYNC-007, REQ-PRIV-002: nothing is decided about a ref that nobody looked at, but that a purge deletes it.
#[test]
fn a_ref_that_was_not_looked_at_changes_only_by_a_purge() {
    let newer = Entry::new(ROOT, 2).replacing(1).record();
    let world = World::new().both([&entry(ROOT, 1), &newer, &scrub(ROOT, 1)]);
    let push = |world: &World| {
        session_push(&SessionPush {
            session: &key(ROOT),
            ledger: &world.remote,
            known: &world.local,
            tree: &Tree::Unread,
            selected: &ids(&[]),
            not_moved: false,
        })
    };
    assert_eq!(push(&world), Push::Nothing);
    assert_eq!(push(&world.both([&purge(ROOT)])), Push::Delete);
}
