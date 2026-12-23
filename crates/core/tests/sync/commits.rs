//! Which commits Git is asked about.

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_core::sync::State;
use register_core::sync::commits::commits_to_ask;

use crate::world::*;

#[track_caller]
fn asks(world: &World, digits: &str) {
    let expected: BTreeSet<CommitId> = digits.chars().map(commit).collect();
    let asked = commits_to_ask(&world.local, &world.remote, &world.states);
    assert_eq!(asked, expected);
}

// REQ-SYNC-004
#[test]
fn only_commits_that_make_a_difference_are_asked_about() {
    let world = World::new().local([&link('a', ROOT), &void('b', ROOT), &link('c', OTHER)]);
    asks(&world, "abc");
    // REQ-PRIV-004
    asks(&world.clone().state(ROOT, State::Never), "c");
    asks(&world.clone().state(ROOT, State::Allow), "abc");
    asks(&world.clone().local([&purge(ROOT)]), "c");
    let mixed = Entry::new(ROOT, 1).mixed().record();
    asks(&world.clone().local([&mixed]), "c");
    asks(&world.local([&mixed]).state(ROOT, State::Allow), "abc");
    // The commit of a newer link is not a question that this version can use.
    asks(&World::new().newer_local(&newer_link('a')), "");
}

// REQ-SYNC-004
#[test]
fn a_link_on_the_remote_is_asked_about_while_it_can_hold_back_a_session() {
    let links = [link('a', ROOT), link('b', ROOT), void('b', ROOT)];
    let known = World::new().both(&links);
    asks(&known, "");
    let known = known.local([&entry(ROOT, 1)]);
    asks(&known, "a");
    asks(&known.clone().state(ROOT, State::Allow), "");
    asks(&known.state(ROOT, State::Never), "");
}

// REQ-SYNC-004
#[test]
fn the_links_above_a_sub_session_are_asked_about() {
    let sub = Entry::new(SUB, 2).under(ROOT).record();
    // The root has no entry, so nothing but the sub-session depends on its link.
    let world = World::new().both([&link('a', ROOT)]).local([&sub]);
    asks(&world, "a");
    asks(&world.clone().state(SUB, State::Allow), "");
    asks(&world.state(SUB, State::Never), "");
}
