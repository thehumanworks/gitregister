//! What may go back to a remote that lost its ledger.

use register_core::record::Record;
use register_core::sync::commits::Standing;
use register_core::sync::receive::Last;
use register_core::sync::{Back, Barred, State, Tree, Trees, barred, put_back, whole};

use crate::world::*;

/// What keeps the ledger of the remote here.
fn bars(world: &World) -> (Vec<String>, usize) {
    let Barred {
        sessions,
        unknown,
        possible,
    } = barred(&world.remote, &world.local, &world.states);
    assert_eq!(unknown == 0, possible.is_empty());
    let is_empty = barred(&world.remote, &world.local, &world.states).is_empty();
    assert_eq!(is_empty, sessions.is_empty() && unknown == 0);
    let names = sessions.iter().map(|one| one.as_str().to_string());
    (names.collect(), unknown)
}

fn named(names: &[&str]) -> (Vec<String>, usize) {
    (names.iter().map(|name| name.to_string()).collect(), 0)
}

// REQ-PRIV-004: one record of a session that is private now keeps the whole commit here, of whatever kind it is. That another
// session is private changes nothing.
#[test]
fn any_record_of_a_private_session_bars_the_ledger() {
    let records: [Record; 5] = [
        entry(ROOT, 1),
        link('a', ROOT),
        void('a', ROOT),
        purge(ROOT),
        scrub(ROOT, 1),
    ];
    for record in &records {
        let world = World::new().both([record]);
        assert_eq!(bars(&world), named(&[]));
        assert_eq!(bars(&world.clone().state(OTHER, State::Never)), named(&[]));
        assert_eq!(bars(&world.clone().state(ROOT, State::Allow)), named(&[]));
        assert_eq!(bars(&world.state(ROOT, State::Never)), named(&[ROOT]));
        // The remote never had it.
        let world = World::new().local([record]).state(ROOT, State::Never);
        assert_eq!(bars(&world), named(&[]));
    }
}

// REQ-PRIV-004, REQ-NFR-007: this version cannot know whom a record of a newer version is about. So nothing in it is trusted, not the
// session and not the parent that it names: it is counted while there is any session of which nothing may be sent.
#[test]
fn a_record_of_a_newer_version_bars_the_ledger_whatever_it_names() {
    let newer = [
        newer_entry(SUB),
        newer_entry_under(SUB, ROOT),
        newer_tombstone(SUB),
        newer_link('a'),
    ];
    for one in &newer {
        let world = World::new().both([&link('a', DEEP)]).newer_both(one);
        assert_eq!(bars(&world), named(&[]));
        // Its own session, the one that it names as the parent, and one that it says nothing of.
        for private in [SUB, ROOT, OTHER] {
            let world = world.clone().state(private, State::Never);
            assert_eq!(bars(&world), (vec![], 1), "{private}");
            // That all the others are allowed changes nothing.
            let others = [SUB, ROOT, DEEP].into_iter().filter(|one| *one != private);
            let world = others.fold(world, |world, one| world.state(one, State::Allow));
            assert_eq!(bars(&world), (vec![], 1), "{private}");
        }
        let private = world.clone().state(DEEP, State::Never);
        assert_eq!(bars(&private), (vec![DEEP.to_string()], 1));
        let mixed = world
            .clone()
            .local([&Entry::new(OTHER, 4).mixed().record()]);
        assert_eq!(bars(&mixed), (vec![], 1));
        let held = barred(&mixed.remote, &mixed.local, &mixed.states);
        assert_eq!(held.possible, [OTHER]);
        assert_eq!(bars(&mixed.state(OTHER, State::Allow)), named(&[]));
        // One that the remote never had is not on its way there.
        let world = World::new().newer_local(one).state(SUB, State::Never);
        assert_eq!(bars(&world), named(&[]));
    }
    let all = newer.iter().fold(World::new(), World::newer_both);
    assert_eq!(bars(&all.state(OTHER, State::Never)), (vec![], 4));
}

// REQ-PRIV-004: what a session started is private with it, unless the user allowed that one. The local ledger says what is above it
// also when the lost one does not.
#[test]
fn a_session_below_a_private_one_bars_the_ledger() {
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    let deep = Entry::new(DEEP, 3).under(SUB).record();
    let root = link('a', ROOT);
    let world = World::new()
        .both([&root, &sub, &deep])
        .state(ROOT, State::Never);
    assert_eq!(bars(&world), named(&[DEEP, ROOT, SUB]));
    let allowed = world.clone().state(SUB, State::Allow);
    assert_eq!(bars(&allowed), named(&[ROOT]));
    let known_here = World::new()
        .both([&link('a', SUB)])
        .local([&sub])
        .state(ROOT, State::Never);
    assert_eq!(bars(&known_here), named(&[SUB]));
}

// REQ-PRIV-004, REQ-PRIV-005: a session that worked elsewhere too is not shared until the user allows it, and what it started is
// not either. One entry that says so is enough, also one that the remote never had.
#[test]
fn a_session_of_mixed_scope_bars_the_ledger_until_it_is_allowed() {
    let mixed = Entry::new(ROOT, 1).mixed().record();
    let later = entry(ROOT, 2);
    let sub = Entry::new(SUB, 3).under(ROOT).record();
    let link = link('a', ROOT);
    let worlds = [
        World::new().both([&mixed, &sub]),
        World::new().both([&mixed, &later, &sub]),
        World::new().both([&later, &link, &sub]).local([&mixed]),
    ];
    for world in worlds {
        assert_eq!(bars(&world), named(&[ROOT, SUB]));
        let of_sub = world.clone().state(SUB, State::Allow);
        assert_eq!(bars(&of_sub), named(&[ROOT]));
        let private = world.clone().state(ROOT, State::Never);
        assert_eq!(bars(&private), named(&[ROOT, SUB]));
        // The state covers what is below it.
        assert_eq!(bars(&world.state(ROOT, State::Allow)), named(&[]));
    }
    // One that the remote never had anything of bars nothing.
    let world = World::new().both([&entry(OTHER, 4)]).local([&mixed]);
    assert_eq!(bars(&world), named(&[]));
}

// REQ-PRIV-004, REQ-NFR-007: a link of a newer version says no session. It can be about any one that is not
// shared: one that the user keeps private, or one of mixed scope that nobody allowed.
#[test]
fn a_record_that_names_no_session_bars_the_ledger_while_one_is_not_shared() {
    let world = World::new()
        .both([&link('a', ROOT)])
        .newer_both(&newer_link('a'))
        .newer_both(&newer_link('b'));
    assert_eq!(bars(&world), named(&[]));
    assert_eq!(bars(&world.clone().state(OTHER, State::Allow)), named(&[]));
    let private = world.clone().state(OTHER, State::Never);
    assert_eq!(bars(&private), (vec![], 2));
    let both = private.state(ROOT, State::Never);
    assert_eq!(bars(&both), (vec![ROOT.to_string()], 2));
    // The remote never had the session of mixed scope.
    let mixed = world.local([&Entry::new(OTHER, 4).mixed().record()]);
    assert_eq!(bars(&mixed), (vec![], 2));
    assert_eq!(bars(&mixed.state(OTHER, State::Allow)), named(&[]));
}

/// The sessions whose lost refs, which are `here` in this world, may go back as they were.
fn goes_back(world: &World) -> Vec<&'static str> {
    let trees: Trees = world
        .here
        .iter()
        .map(|(id, held)| (id.clone(), Tree::Holds(held.clone())))
        .collect();
    let back = whole(&trees, &world.remote, &world.select());
    let all = [ROOT, SUB, DEEP, OTHER].into_iter();
    all.filter(|session| back.contains(key(session).id()))
        .collect()
}

// REQ-PRIV-001, REQ-SYNC-005: a ref goes back when all of it may go: nothing in it is replaced, scrubbed or in dispute, and nothing
// holds back the session.
#[test]
fn a_ref_goes_back_whole_or_not_at_all() {
    let (one, two) = (entry(ROOT, 1), entry(ROOT, 2));
    let root = link('a', ROOT);
    let world = World::new()
        .both([&root, &one, &two])
        .answer('a', Standing::Published)
        .here(ROOT, &[1, 2]);
    assert_eq!(goes_back(&world), [ROOT]);
    assert_eq!(goes_back(&world.clone().here(ROOT, &[2])), [ROOT]);
    let nowhere: [&'static str; 0] = [];
    let with = |record: &Record| world.clone().local([record]);
    let newer = Entry::new(ROOT, 3).replacing(1).record();
    let mut other = Entry::new(ROOT, 1);
    other.bytes = 7;
    let held = [
        ("undescribed", world.clone().here(ROOT, &[1, 2, 4])),
        ("empty", world.clone().here(ROOT, &[])),
        ("replaced", with(&newer)),
        ("scrubbed", with(&scrub(ROOT, 2))),
        ("purged", with(&purge(ROOT))),
        ("disputed", with(&other.record())),
        ("newer", world.clone().newer_local(&newer_tombstone(ROOT))),
        ("private", world.clone().state(ROOT, State::Never)),
        (
            "pending",
            with(&link('c', ROOT)).answer('c', Standing::Local),
        ),
        ("mixed", with(&Entry::new(ROOT, 5).mixed().record())),
    ];
    for (why, world) in &held {
        assert_eq!(goes_back(world), nowhere, "{why}");
    }
    // What is held back of one session does not keep another one.
    let sub = Entry::new(SUB, 6).under(ROOT).record();
    let other = [
        link('b', OTHER),
        entry(OTHER, 7),
        sub.clone(),
        link('a', SUB),
    ];
    let all = held[4].1.clone().both(&other);
    let all = all.answer('b', Standing::Published);
    let all = all.here(OTHER, &[7]).here(SUB, &[6]);
    assert_eq!(goes_back(&all), [OTHER]);
}

// REQ-SYNC-005: a tree that this version cannot read is not put back.
#[test]
fn a_tree_that_cannot_be_read_does_not_go_back() {
    let world = World::new()
        .both([&link('a', ROOT), &entry(ROOT, 1)])
        .answer('a', Standing::Published)
        .here(ROOT, &[1]);
    let selection = world.select();
    assert_eq!(selection.snapshots.len(), 1);
    for tree in [Tree::Absent, Tree::Newer, Tree::Invalid, Tree::Unread] {
        let trees = Trees::from([(key(ROOT).id().clone(), tree)]);
        assert!(whole(&trees, &world.remote, &selection).is_empty());
    }
}

// REQ-SYNC-002, REQ-SYNC-005: a ref goes back only when the ledger that the remote has now describes everything in it and calls it
// current. That this clone could send the entry with the next push is not enough, and neither is what it knows itself.
#[test]
fn a_ref_goes_back_after_its_entry() {
    let one = entry(ROOT, 1);
    let world = World::new()
        .both([&link('a', ROOT)])
        .local([&one])
        .answer('a', Standing::Published)
        .here(ROOT, &[1]);
    assert_eq!(world.select().snapshots.len(), 1);
    let nowhere: [&'static str; 0] = [];
    assert_eq!(goes_back(&world), nowhere);
    assert_eq!(goes_back(&world.clone().both([&one])), [ROOT]);
    // The new start there replaced it.
    let newer = Entry::new(ROOT, 2).replacing(1).record();
    assert_eq!(goes_back(&world.both([&one, &newer])), nowhere);
}

// REQ-SYNC-005, REQ-LEDGER-005
#[test]
fn what_goes_back_depends_on_what_is_there() {
    let (a, c) = (commit('a'), commit('b'));
    let known = Last::Commit(a.clone());
    let joined = Back::Join {
        theirs: c.clone(),
        last: a.clone(),
    };
    let rows = [
        (&Last::Nothing, None, false, Back::Nothing),
        (&Last::Nothing, Some(&c), false, Back::Nothing),
        (&Last::Unreadable, None, false, Back::Unknown),
        (&Last::Unreadable, Some(&c), true, Back::Unknown),
        (&known, None, false, Back::Whole(a.clone())),
        (&known, Some(&a), false, Back::IsThere),
        (&known, Some(&c), true, Back::IsThere),
        (&known, Some(&c), false, joined),
    ];
    for (last, seen, continues, expected) in rows {
        assert_eq!(put_back(last, seen, continues), expected);
    }
}
