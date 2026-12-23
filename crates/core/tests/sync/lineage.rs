//! Entries that disagree about where a session comes from never make it less private. Anybody who may push to a remote
//! can put such an entry into the ledgers of those who fetch from it.

use register_core::record::Record;
use register_core::sync::commits::Standing::{Local, Published};
use register_core::sync::{Sharing, State, States, Why, effective};

use crate::world::*;

fn states(session: &str, state: State) -> States {
    States::from([(key(session).id().clone(), state)])
}

/// The true entry of a session that `ROOT` started, and a false one that decides, as it has the smaller snapshot ID.
fn sub_with_false_entry(parent: Option<&'static str>) -> [Record; 2] {
    let mut false_entry = Entry::new(SUB, 1);
    false_entry.parent = parent;
    [
        Entry::new(SUB, 2).under(ROOT).record(),
        false_entry.record(),
    ]
}

// REQ-PRIV-004
#[test]
fn a_false_entry_does_not_free_a_session_from_a_private_one() {
    for parent in [None, Some("other")] {
        let parent = parent.map(|_| DEEP);
        let sub = sub_with_false_entry(parent);
        let ledger = ledger([&entry(ROOT, 3), &entry(DEEP, 4), &sub[0], &sub[1]]);
        let states = states(ROOT, State::Never);
        assert_eq!(effective(&key(SUB), &ledger, &states), Sharing::Never);
    }
}

// REQ-PRIV-004
#[test]
fn a_false_entry_does_not_put_a_session_under_an_allowed_one() {
    let mixed = Entry::new(ROOT, 3).mixed().record();
    let sub = sub_with_false_entry(Some(DEEP));
    let records = ledger([&mixed, &entry(DEEP, 4), &sub[0], &sub[1]]);
    let allowed = states(DEEP, State::Allow);
    let not_shared = Sharing::Default { shared: false };
    assert_eq!(effective(&key(SUB), &records, &allowed), not_shared);
    // The true entry states no parent here.
    let own = Entry::new(SUB, 2).mixed().record();
    let records = ledger([&entry(DEEP, 4), &own, &sub[1]]);
    assert_eq!(effective(&key(SUB), &records, &allowed), not_shared);
}

// REQ-PRIV-004
#[test]
fn a_private_session_covers_what_it_started_also_without_an_entry_of_its_own() {
    let ledger = ledger([&Entry::new(SUB, 2).under(ROOT).record()]);
    let of = |state| effective(&key(SUB), &ledger, &states(ROOT, state));
    assert_eq!(of(State::Never), Sharing::Never);
    // Here the ledger has nothing that says that the user meant this session too.
    assert_eq!(of(State::Allow), Sharing::Default { shared: true });
}

// REQ-PRIV-004
#[test]
fn a_cycle_ends_and_a_private_session_in_it_covers_all_of_it() {
    let ledger = ledger([
        &Entry::new(ROOT, 1).under(DEEP).record(),
        &Entry::new(SUB, 2).under(ROOT).record(),
        &Entry::new(DEEP, 3).under(SUB).record(),
    ]);
    for session in [ROOT, SUB, DEEP] {
        let of = |states: &States| effective(&key(session), &ledger, states);
        assert_eq!(of(&States::new()), Sharing::Default { shared: true });
        assert_eq!(of(&states(SUB, State::Never)), Sharing::Never);
    }
}

// REQ-SYNC-004
#[test]
fn a_false_entry_does_not_lend_a_session_the_links_of_another() {
    let (published, sub) = (link('a', DEEP), sub_with_false_entry(Some(DEEP)));
    let world = World::new()
        .both([&published, &entry(DEEP, 4)])
        .local([&entry(ROOT, 3), &sub[0], &sub[1]])
        .there(DEEP, &[4])
        .here(SUB, &[1, 2])
        .answer('a', Published);
    world.gives(Expected {
        held: vec![
            (What::Session(ROOT), Why::NoLinkShared),
            (What::Session(SUB), Why::NoLinkShared),
        ],
        ..Expected::default()
    });
}

// REQ-SYNC-004
#[test]
fn a_false_entry_does_not_hide_the_pending_work_of_the_root() {
    let (own, pending, sub) = (link('a', SUB), link('b', ROOT), sub_with_false_entry(None));
    let world = World::new()
        .both([&own, &pending, &entry(ROOT, 3)])
        .local([&sub[0], &sub[1]])
        .there(ROOT, &[3])
        .here(SUB, &[1, 2])
        .answer('a', Published)
        .answer('b', Local);
    world.gives(Expected {
        held: vec![(What::Session(SUB), Why::PendingWork(1))],
        ..Expected::default()
    });
}
