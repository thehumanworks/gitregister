//! The findings of the review of M4-1 (`docs/plan/reviews/M4-1-sync-plan.md`), and that the selection and the pushes
//! after it agree.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::SnapshotId;
use register_core::sync::commits::Standing::{Other, Published};
use register_core::sync::{
    Item, Left, Level, Push, SessionPush, State, Tree, Visit, Why, after, session_push,
    sessions_to_visit,
};

use crate::properties::{CASES, MAX_SIZE, a_world};
use crate::support::check;
use crate::world::*;

// REQ-SYNC-004, REQ-LINK-009: a correction arrives where the link did, wherever the commit is now, and shares the session there.
#[test]
fn a_link_of_a_person_that_is_made_again_shares_the_session_where_the_withdrawn_one_was() {
    let (first, void, entry) = (by_hand('a', ROOT), void('a', ROOT), entry(ROOT, 1));
    let again = manual('a', ROOT, &void);
    let world = World::new()
        .both([&first, &void])
        .local([&again, &entry])
        .here(ROOT, &[1]);
    for standing in [Other, Published] {
        world.clone().answer('a', standing).gives(Expected {
            records: vec![&again, &entry],
            snapshots: vec![(ROOT, 1, 100, 1)],
            held: vec![],
        });
    }
}

// REQ-SYNC-004, REQ-LINK-009, REQ-PRIV-004: a link that stays here because its session is private shares nothing below it, though
// the remote has a link of the pair: that one is withdrawn there, or is another one than the one that counts here.
#[test]
fn a_link_of_a_private_session_counts_only_when_the_same_one_counts_on_the_remote() {
    let void = void('a', ROOT);
    let again = manual('a', ROOT, &void);
    let sub = Entry::new(SUB, 1).under(ROOT).record();
    let agent = link('a', ROOT);
    let person = by_hand('a', ROOT);
    let below = |there: &[&register_core::record::Record]| {
        World::new()
            .both(there.iter().copied())
            .local([&void, &again, &sub, &entry(ROOT, 9)])
            .state(ROOT, State::Never)
            .state(SUB, State::Allow)
            .answer('a', Other)
    };
    let why = |world: World| {
        let held = world.select().held.into_iter();
        let mut of_sub = held.filter(|held| held.what == Item::Session(key(SUB)));
        of_sub.next().map(|held| held.why)
    };
    let not_shared = Some(Why::NoLinkShared);
    assert_eq!(why(below(&[&agent, &void])), not_shared);
    assert_eq!(why(below(&[&person, &void])), not_shared);
    assert_eq!(why(below(&[&agent])), not_shared);
    assert_eq!(why(below(&[&agent, &void, &again])), None);
}

// REQ-SYNC-004, REQ-LINK-009
#[test]
fn a_link_that_counts_on_the_remote_and_is_withdrawn_here_shares_no_session() {
    let (first, void, entry) = (by_hand('a', ROOT), void('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .both([&first])
        .local([&void, &entry])
        .here(ROOT, &[1])
        .answer('a', Other);
    world.gives(Expected {
        records: vec![&void],
        held: vec![(What::Session(ROOT), Why::NoLinkShared)],
        ..Expected::default()
    });
}

// REQ-SYNC-004, REQ-LINK-009
#[test]
fn a_link_of_another_kind_that_is_made_again_shares_the_session_too() {
    // The link of the agent counts there. Here it was withdrawn, and a person linked again.
    let (first, void, entry) = (link('a', ROOT), void('a', ROOT), entry(ROOT, 1));
    let again = manual('a', ROOT, &void);
    let world = World::new()
        .both([&first])
        .local([&void, &again, &entry])
        .here(ROOT, &[1])
        .answer('a', Other);
    world.gives(Expected {
        records: vec![&void, &again, &entry],
        snapshots: vec![(ROOT, 1, 100, 1)],
        held: vec![],
    });
}

// REQ-NFR-007
#[test]
fn a_record_of_unknown_format_that_only_the_remote_has_leaves_its_ref_alone() {
    let replaced = [entry(ROOT, 1), Entry::new(ROOT, 2).replacing(1).record()];
    let known = ledger(&replaced);
    let there = World::new()
        .both(&replaced)
        .newer_both(&newer_entry(ROOT))
        .remote;
    // The remote's ledger moved after the merge.
    let refs = BTreeMap::from([(key(ROOT).id().clone(), Some(ids(&[1])))]);
    let visited = sessions_to_visit(&Visit {
        ledger: &there,
        known: &known,
        selection: &Default::default(),
        refs: &refs,
    });
    assert_eq!(visited, []);
    let push = session_push(&SessionPush {
        session: &key(ROOT),
        ledger: &there,
        known: &known,
        tree: &Tree::Holds(ids(&[1])),
        selected: &BTreeSet::new(),
        not_moved: false,
    });
    assert_eq!(push, Push::Leave(Left::UnknownFormat));
}

// REQ-NFR-007
#[test]
fn a_record_of_unknown_format_that_only_this_clone_has_leaves_the_ref_on_the_remote_alone() {
    let (link, old) = (link('a', ROOT), entry(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    for newer in [newer_entry(ROOT), newer_tombstone(ROOT)] {
        let world = World::new()
            .both([&link, &old, &new])
            .newer_local(&newer)
            .here(ROOT, &[2])
            .there(ROOT, &[1])
            .answer('a', Published);
        let record = (What::Record(newer.0.clone()), Why::UnknownFormat);
        world.gives(Expected {
            held: vec![record, (What::Session(ROOT), Why::UnknownFormat)],
            ..Expected::default()
        });
        for is_unknown in [false, true] {
            assert_eq!(world.pushes(is_unknown), BTreeMap::new());
        }
        // Also for a caller that visits it all the same.
        let push = session_push(&SessionPush {
            session: &key(ROOT),
            ledger: &world.remote,
            known: &world.local,
            tree: &Tree::Holds(ids(&[1])),
            selected: &BTreeSet::new(),
            not_moved: false,
        });
        assert_eq!(push, Push::Leave(Left::UnknownFormat));
        // REQ-PRIV-002: a purge that this version can read is the exception.
        let purged = world.local([&purge(ROOT)]);
        let deleted = BTreeMap::from([(key(ROOT), Push::Delete)]);
        for is_unknown in [false, true] {
            assert_eq!(purged.pushes(is_unknown), deleted);
        }
    }
}

// REQ-SYNC-003, REQ-NFR-007
#[test]
fn content_for_a_ref_of_a_newer_format_is_not_announced() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let world = World::new()
        .local([&link, &entry])
        .here(ROOT, &[1])
        .tree(ROOT, Tree::Newer)
        .answer('a', Published);
    world.gives(Expected {
        records: vec![&link, &entry],
        held: vec![(What::Snapshot(ROOT, 1), Why::NewerTree)],
        ..Expected::default()
    });
    // The content is not asked for at this level.
    world.clone().level(Level::Ledger).gives(Expected {
        records: vec![&link, &entry],
        ..Expected::default()
    });
    // A purge deletes the ref.
    let purge = purge(ROOT);
    world.local([&purge]).both([&link]).gives(Expected {
        records: vec![&purge],
        held: vec![(What::Session(ROOT), Why::Purged)],
        ..Expected::default()
    });
}

// REQ-SYNC-003, REQ-PRIV-002
#[test]
fn a_removal_from_a_ref_that_cannot_be_read_is_held_back() {
    let (link, old) = (link('a', ROOT), entry(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let rows = [
        (Tree::Newer, Why::NewerTree, Why::NewerTree, Left::NewerTree),
        (
            Tree::Invalid,
            Why::NoContentHere,
            Why::InvalidTree,
            Left::InvalidTree,
        ),
    ];
    for (tree, of_content, of_ref, left) in rows {
        let world = World::new()
            .both([&link, &old, &new])
            .tree(ROOT, tree.clone())
            .answer('a', Published);
        let held = |of_content: Option<(What, Why)>| Expected {
            held: of_content
                .into_iter()
                .chain([(What::Ref(ROOT), of_ref)])
                .collect(),
            ..Expected::default()
        };
        world.gives(held(Some((What::Snapshot(ROOT, 2), of_content))));
        world.clone().level(Level::Ledger).gives(held(None));
        let private = world.clone().state(ROOT, State::Never);
        private.gives(held(Some((What::Session(ROOT), Why::Private))));
        let push = BTreeMap::from([(key(ROOT), Push::Leave(left))]);
        assert_eq!(world.pushes(false), push);
        assert_eq!(private.pushes(false), push);
    }
}

// REQ-SYNC-003
#[test]
fn content_takes_the_place_of_an_invalid_tree() {
    let (link, old) = (link('a', ROOT), entry(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    let world = World::new()
        .both([&link, &old, &new])
        .here(ROOT, &[2])
        .tree(ROOT, Tree::Invalid)
        .answer('a', Published);
    world.gives(Expected {
        snapshots: vec![(ROOT, 2, 200, 2)],
        ..Expected::default()
    });
}

// REQ-NFR-007
#[test]
fn a_record_of_unknown_format_is_the_reason_before_the_tree() {
    let (link, entry) = (link('a', ROOT), entry(ROOT, 1));
    let new = Entry::new(ROOT, 2).replacing(1).record();
    for tree in [Tree::Newer, Tree::Invalid] {
        let world = World::new()
            .both([&link, &entry, &new])
            .newer_both(&newer_entry(ROOT))
            .tree(ROOT, tree)
            .answer('a', Published);
        world.gives(Expected {
            held: vec![(What::Session(ROOT), Why::UnknownFormat)],
            ..Expected::default()
        });
    }
}

// REQ-SYNC-003, REQ-NFR-007
#[test]
fn the_pushes_are_what_the_selection_announced() {
    check(CASES, MAX_SIZE, a_world, |world| {
        if world.level == Level::None {
            // Then there is no push at all.
            return true;
        }
        let selection = world.select();
        let announced = |session| -> Vec<SnapshotId> {
            let of_session = selection
                .snapshots
                .iter()
                .filter(|one| one.session == session);
            of_session.map(|one| one.snapshot.clone()).collect()
        };
        [false, true].into_iter().all(|is_unknown| {
            let pushes = world.pushes(is_unknown);
            selection
                .snapshots
                .iter()
                .all(|one| pushes.contains_key(&one.session))
                && pushes.iter().all(|(session, push)| {
                    let announced = announced(session.clone());
                    let has_reason = |why| {
                        let item = Item::Ref(session.clone());
                        selection
                            .held
                            .iter()
                            .any(|held| held.what == item && held.why == why)
                    };
                    match push {
                        Push::Write { new, .. } => *new == announced,
                        Push::Nothing | Push::Delete => announced.is_empty(),
                        Push::Leave(Left::NewerTree) => {
                            announced.is_empty() && has_reason(Why::NewerTree)
                        }
                        Push::Leave(Left::InvalidTree) => {
                            announced.is_empty() && has_reason(Why::InvalidTree)
                        }
                        // Such a session is not visited, and such a snapshot not selected.
                        Push::Leave(Left::UnknownFormat | Left::Conflict) => false,
                        Push::LookAgain => false,
                    }
                })
        })
    });
}

// REQ-NFR-007
#[test]
fn there_is_nothing_to_do_for_a_session_that_is_not_visited() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let selection = world.select();
        let known = world.local.merge(&world.remote).unwrap();
        let ledger = after(&world.remote, &world.local, &selection).unwrap();
        known.sessions().iter().all(|state| {
            let session = state.session();
            // What the remote has, without what its ledger does not describe or no longer calls current.
            let current = ledger.session(session);
            let current = current
                .map(|state| state.current().to_vec())
                .unwrap_or_default();
            let held = world.held_there(session);
            let some: BTreeSet<SnapshotId> =
                current.into_iter().filter(|id| held.contains(id)).collect();
            let (tree, refs) = match some.is_empty() {
                true => (Tree::Absent, vec![]),
                false => (Tree::Holds(some.clone()), vec![Some(some), None]),
            };
            let refs: Vec<BTreeMap<_, _>> = match refs.is_empty() {
                true => vec![BTreeMap::new()],
                false => {
                    let one = |held| BTreeMap::from([(session.id().clone(), held)]);
                    refs.into_iter().map(one).collect()
                }
            };
            refs.iter().all(|refs| {
                let visited = sessions_to_visit(&Visit {
                    ledger: &ledger,
                    known: &known,
                    selection: &selection,
                    refs,
                });
                let push = session_push(&SessionPush {
                    session,
                    ledger: &ledger,
                    known: &known,
                    tree: &tree,
                    selected: &BTreeSet::new(),
                    not_moved: false,
                });
                let is_unknown = known.records_under("").any(|(path, stored)| {
                    stored.known().is_none() && path.contains(session.id().as_str())
                });
                visited.contains(session)
                    || push == Push::Nothing
                    || (is_unknown && push == Push::Leave(Left::UnknownFormat))
            })
        })
    });
}

// REQ-SYNC-003, REQ-NFR-008. With no local content to replace an invalid remote
// tree, the person needs both facts, also when there is nothing to remove.
#[test]
fn a_missing_snapshot_does_not_hide_an_invalid_remote_tree() {
    World::new()
        .both([&link('a', ROOT), &entry(ROOT, 1)])
        .tree(ROOT, Tree::Invalid)
        .answer('a', Published)
        .gives(Expected {
            held: vec![
                (What::Snapshot(ROOT, 1), Why::NoContentHere),
                (What::Ref(ROOT), Why::InvalidTree),
            ],
            ..Expected::default()
        });
}
