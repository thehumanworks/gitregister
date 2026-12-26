//! A commit whose marker names a session (DECISIONS D42): when it waits for that session, and when it does not.

use register_core::drain::{Kind, Operation};
use register_core::event::{Body, Phase};

use crate::events::{DAY, ONE, TWO, commit, commit_id, key, name, session, transcript_of};
use crate::format::{edit, header, moment};
use crate::round::{id, kinds, stopped};
use crate::world::World;

const LINK: &str = "claude-code:one agent env:claude-code files:1";

/// A commit whose marker names a session of which nothing is here.
fn waiting() -> World {
    let mut world = World::new(102);
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
    world.drain();
    world
}

fn transcript() -> String {
    header(ONE, None) + &edit(90, "src/a.rs") + &moment(150)
}

// REQ-LINK-008, REQ-NFR-004: nothing is decided, and until there is news nothing is asked.
#[test]
fn a_commit_waits_for_the_session_that_its_marker_names() {
    let mut world = waiting();
    assert!(world.has_event(5) && world.links().is_empty() && world.log.is_empty());
    assert!(world.tried().is_decided(&name(5)));
    world.git = 0;
    // Another session is news for others.
    world.write(TWO, &(header(TWO, None) + &moment(100)));
    world.add(6, Body::Session(session(103, TWO, Phase::Start)));
    for _ in 0..3 {
        assert!(world.drain().iter().all(|round| !round.is_unread));
    }
    assert!(world.has_event(5) && world.links().is_empty());
    assert_eq!((world.git, world.reads.len()), (0, 0));
}

// REQ-LINK-008, REQ-CAPTURE-001: the session is captured for an event of its own, or was imported. Then the commit is decided.
#[test]
fn a_commit_is_decided_when_its_session_arrives() {
    let mut world = waiting();
    world.write(ONE, &transcript());
    // It began: nothing was captured, so there is nothing to decide with yet.
    world.now = 160;
    world.add(6, Body::Session(session(100, ONE, Phase::Start)));
    world.drain();
    assert!(world.has_event(5) && world.links().is_empty());
    world.add(7, stopped(160, ONE));
    world.drain();
    assert_eq!(world.links(), [LINK]);
    assert!(world.queue.is_empty());

    // What `import` leaves: the snapshot and `captured/`, and no state. The file is one that no drain looks at.
    let mut world = waiting();
    let mut other = World::new(160);
    other.write(ONE, &transcript());
    other.add(1, stopped(160, ONE));
    other.drain();
    world.ledger = other.ledger;
    world.trees = other.trees;
    let mut states = other.states;
    states.retain(|(directory, _), _| directory.as_str() != "sessions");
    world.states = states;
    world.drain();
    assert_eq!(world.links(), [LINK]);
    assert!(world.queue.is_empty() && world.log.is_empty());
    // Nothing more comes from it, so no later commit waits for it.
    let state = world.state(&key(ONE)).unwrap();
    assert_eq!(state.phase(), Phase::End);
    assert_eq!(state.transcript().as_str(), transcript_of(ONE));
}

// REQ-LINK-008: a file that the marker leads to and that does not say yet of which session it is counts as none.
#[test]
fn a_named_session_whose_file_is_only_begun_is_not_there_yet() {
    let mut world = World::new(102);
    world.made(&id(), 101, &["src/a.rs"]);
    world.write(ONE, "");
    world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
    world.drain();
    assert!(world.has_event(5) && world.links().is_empty() && world.log.is_empty());
    assert_eq!(world.state(&key(ONE)), None);
    world.now = 160;
    world.write(ONE, &transcript());
    world.add(7, stopped(160, ONE));
    world.drain();
    assert_eq!(world.links(), [LINK]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008: one last time when the day is over. Then a file is found, or the commit goes without the session.
#[test]
fn a_commit_waits_for_a_named_session_for_a_day() {
    for (is_there, links) in [(true, &[LINK][..]), (false, &[])] {
        let mut world = waiting();
        if is_there {
            world.write(ONE, &transcript());
        }
        world.now = 101 + DAY;
        world.drain();
        assert!(world.has_event(5) && world.links().is_empty());
        world.now += 1;
        world.drain();
        assert_eq!(world.links(), links);
        assert!(world.queue.is_empty() && world.log.is_empty());
    }
}

const NAMED: &str = "claude-code:one agent env:claude-code";

/// The transcript of an agent that has no hooks: it edited a file and is about to commit.
fn before() -> String {
    header(ONE, None) + &edit(90, "src/a.rs")
}

// REQ-LINK-008, REQ-CAPTURE-001 (ARCHITECTURE section 5.2, "Decided again"): nobody says that the session grew, so each drain
// asks how its file is. It is read once when it is another one, and then the commit that it reaches past is settled.
#[test]
fn a_session_without_events_is_captured_when_its_file_changed() {
    let mut world = World::new(102);
    world.write(ONE, &before());
    let second = commit_id('b', 2);
    for (n, id, at) in [(5, id(), 101), (6, second, 140)] {
        world.made(&id, at, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(at, &id, &[ONE])));
    }
    world.drain();
    assert_eq!(world.links().len(), 2, "{:?}", world.links());
    assert!(world.has_event(5) && world.has_event(6));
    assert!(world.state(&key(ONE)).unwrap().is_silent());
    let idle = |world: &mut World| {
        (world.git, world.reads) = (0, Vec::new());
        for _ in 0..3 {
            assert_eq!(world.drain().len(), 1);
        }
        assert_eq!((world.git, world.reads.len()), (0, 0));
    };
    idle(&mut world);
    // It reaches past the first commit and not past the second one.
    let mut text = before() + &moment(120);
    for (is_waiting, reached) in [([false, true], 120), ([false, false], 150)] {
        world.now = reached + 1;
        text += &moment(reached);
        world.write(ONE, &text);
        world.drain();
        assert_eq!(world.reads, [key(ONE)]);
        assert_eq!([world.has_event(5), world.has_event(6)], is_waiting);
        idle(&mut world);
    }
    assert_eq!(world.links().len(), 2);
    assert!(world.links()[0].starts_with(NAMED) && world.log.is_empty());
    assert_eq!(world.trees[&key(ONE)].len(), 1);
}

// REQ-LINK-008, REQ-NFR-004: nobody asks for a session whose agent tells when it stops, and a day is the most that a commit
// waits.
#[test]
fn a_session_with_events_is_not_asked_about() {
    for phases in [&[Phase::Stop][..], &[Phase::Start, Phase::Stop]] {
        let mut world = World::new(102);
        world.write(ONE, &before());
        for (n, phase) in (1..).zip(phases) {
            world.add(n, Body::Session(session(90 + n, ONE, *phase)));
        }
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
        world.drain();
        assert!(world.has_event(5) && !world.links().is_empty());
        world.write(ONE, &transcript());
        world.reads.clear();
        world.drain();
        assert!(world.has_event(5) && world.reads.is_empty(), "{phases:?}");
        world.now = 102 + DAY;
        world.drain();
        assert!(world.queue.is_empty());
    }
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3): no link names a session that `register.exclude` keeps from being captured, and its
// marker counts for no other session.
#[test]
fn an_excluded_session_gets_no_link() {
    for has_event in [true, false] {
        let mut world = World::new(200);
        world.write(ONE, &transcript());
        world.excluded.insert(key(ONE));
        // The only one of the provider that is known to work here at that time.
        let other = header(TWO, None) + &edit(90, "src/b.rs") + &moment(150);
        world.write(TWO, &other);
        world.add(1, stopped(160, TWO));
        if has_event {
            world.add(2, stopped(160, ONE));
        }
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
        world.drain();
        assert!(world.links().is_empty(), "{:?}", world.links());
        assert!(world.queue.is_empty() && world.log.is_empty());
        assert!(!world.trees.contains_key(&key(ONE)));
    }
}

// REQ-PRIV-004: a file that the marker leads to is not read while capture is paused, so the commit waits for the end of that.
#[test]
fn a_named_session_waits_for_the_end_of_a_pause() {
    let mut world = World::new(200);
    world.write(ONE, &transcript());
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
    world.is_paused = true;
    world.drain();
    assert!(world.has_event(5) && world.reads.is_empty() && world.links().is_empty());
    world.is_paused = false;
    world.drain();
    assert_eq!(world.links(), [LINK]);
    let expected: [(Operation, Kind, u64, u64); 0] = [];
    assert_eq!(kinds(&world), expected);
}

// REQ-CAPTURE-009: what the rounds say of an event for the next look at the queue. A commit that waits is looked at in every
// round, and an event that failed in none.
#[test]
fn the_rounds_say_what_became_of_an_event() {
    let mut world = waiting();
    // Its transcript is missing.
    world.add(6, stopped(100, ONE));
    let carried = world.drain().pop().unwrap().carried;
    let said = [5, 6, 7].map(|number| {
        let event = name(number);
        (carried.is_waiting(&event), carried.is_done(&event))
    });
    assert_eq!(said, [(true, false), (false, true), (false, false)]);
}
