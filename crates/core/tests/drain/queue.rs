//! Which events a round takes.

use std::collections::BTreeSet;

use register_core::drain::{
    Batch, Carried, Content, FAILED, File, MAX_EVENTS, MAX_PAIRS, Queued, batch,
};
use register_core::event::{self, Body, Event, EventName, Pairs, Phase, Pushed, RemoteName};
use register_core::record::Rewrite;

use crate::events::{HERE, ONE, bytes, commit, commit_id, file, name, path, session, time};

fn rewrite() -> event::Rewrite {
    let pair = (commit_id('a', 1), commit_id('b', 1));
    event::Rewrite {
        at: time(5),
        worktree: path(HERE),
        how: Rewrite::Amend,
        pairs: Pairs::new(vec![pair]).unwrap(),
    }
}

fn pushed() -> Vec<u8> {
    bytes(Body::Pushed(Pushed {
        updates: None,
        pusher: None,
        at: time(5),
        remote: RemoteName::new("origin").unwrap(),
    }))
}

fn a_session() -> Vec<u8> {
    bytes(Body::Session(session(5, ONE, Phase::Stop)))
}

fn a_commit() -> Vec<u8> {
    bytes(Body::Commit(commit(5, &commit_id('a', 1), &[])))
}

fn names<T>(queued: &[Queued<T>]) -> Vec<EventName> {
    queued.iter().map(|one| one.name).collect()
}

fn of(files: Vec<File>) -> Batch {
    batch(files, &Carried::default())
}

// REQ-CAPTURE-009 (FORMATS section 6): sessions, then commits, then rewrites, each by name.
#[test]
fn the_events_come_by_kind_and_by_name() {
    let files = vec![
        file(name(3), a_session()),
        file(name(6), bytes(Body::Rewrite(rewrite()))),
        file(name(2), bytes(Body::Rewrite(rewrite()))),
        file(name(5), a_commit()),
        file(name(1), a_commit()),
        file(name(4), a_session()),
    ];
    let batch = of(files);
    assert_eq!(names(&batch.sessions), [name(3), name(4)]);
    assert_eq!(names(&batch.commits), [name(1), name(5)]);
    assert_eq!(names(&batch.rewrites), [name(2), name(6)]);
    assert_eq!(batch.sessions[0].event, session(5, ONE, Phase::Stop));
    assert_eq!(batch.commits[0].event, commit(5, &commit_id('a', 1), &[]));
    assert_eq!(batch.rewrites[0].event, rewrite());
    assert!(!batch.more && batch.left.is_empty() && batch.damaged.is_empty());
}

// REQ-CAPTURE-008, REQ-NFR-007: what is no event is set aside, and what a newer version wrote is not.
#[test]
fn damaged_files_are_told_from_those_that_are_left() {
    let newer = a_session();
    let newer = String::from_utf8(newer)
        .unwrap()
        .replace("\"v\":1", "\"v\":3");
    let unreadable = File {
        name: name(4).to_string(),
        content: Content::Unreadable,
    };
    let cases = [
        // A name that is no name of an event, whatever is in the file.
        (file("notes.txt", a_session()), "damaged"),
        (file("1-2-3", a_session()), "damaged"),
        (file(name(1), b"{}".to_vec()), "damaged"),
        (file(name(2), Vec::new()), "damaged"),
        (file(name(3), vec![0xff]), "damaged"),
        (unreadable, "damaged"),
        (file(name(5), newer.into_bytes()), "left"),
        (file(name(6), pushed()), "left"),
        (file(name(7), a_session()), "taken"),
        // The directory of the events that were set aside.
        (
            File {
                name: FAILED.to_string(),
                content: Content::Unreadable,
            },
            "nothing",
        ),
    ];
    for (file, expected) in cases {
        let name = file.name.clone();
        let batch = of(vec![file]);
        let found = match (batch.damaged.len(), batch.left.len(), batch.sessions.len()) {
            (1, 0, 0) => "damaged",
            (0, 1, 0) => "left",
            (0, 0, 1) => "taken",
            (0, 0, 0) => "nothing",
            _ => "several",
        };
        assert_eq!(found, expected, "{name}");
        assert!(
            batch
                .damaged
                .iter()
                .chain(&batch.left)
                .all(|one| *one == name)
        );
    }
}

// REQ-CAPTURE-009: at most 10,000 events, the oldest first, and those of sessions before the others. Files that the drain
// does not handle take no room.
#[test]
fn a_batch_has_a_limit_and_says_whether_more_wait() {
    let most = MAX_EVENTS as u64;
    let files = |count: u64| -> Vec<File> {
        let events = (0..count).rev().map(|n| {
            let kind = if n % 2 == 0 { a_session() } else { a_commit() };
            file(name(100 + n), kind)
        });
        let others = (0..50).map(|n| file(name(n), pushed()));
        others.chain(events).collect()
    };
    let whole = of(files(most));
    assert_eq!(whole.sessions.len() + whole.commits.len(), MAX_EVENTS);
    assert!(!whole.more);
    let batch = of(files(most + 1));
    // The one more is a session, so the last commit has no place.
    assert_eq!(batch.sessions.last().unwrap().name, name(100 + most));
    assert_eq!(batch.sessions.len(), whole.sessions.len() + 1);
    let taken = whole.commits.len() - 1;
    assert_eq!(names(&batch.commits), names(&whole.commits)[..taken]);
    assert!(batch.more);
    assert_eq!(batch.left.len(), 50);

    let sessions = (0..=most).map(|n| file(name(100 + n), a_session()));
    let batch = of(sessions.chain([file(name(1), a_commit())]).collect());
    assert_eq!((batch.sessions.len(), batch.commits.len()), (MAX_EVENTS, 0));
    assert!(batch.more);
}

// REQ-CAPTURE-009, REQ-LINEAGE-001: rewrites come when no session and no commit is left for a later round, because the
// links that these give are copied, and then until there are enough pairs.
#[test]
fn rewrites_come_last_and_have_a_limit_of_their_own() {
    let most = MAX_EVENTS as u64;
    let of_pairs = |count: usize| {
        let pairs = (0..count).map(|n| (commit_id('a', n), commit_id('b', n)));
        let mut event = rewrite();
        event.pairs = Pairs::new(pairs.collect()).unwrap();
        bytes(Body::Rewrite(event))
    };
    let first = || file(name(1), of_pairs(1));
    for other in [a_session as fn() -> Vec<u8>, a_commit] {
        let others = |count: u64| (0..count).map(move |n| file(name(100 + n), other()));
        let batch = of(others(most).chain([first()]).collect());
        assert_eq!((batch.rewrites.len(), batch.more), (1, false));
        let batch = of(others(most + 1).chain([first()]).collect());
        assert_eq!((batch.rewrites.len(), batch.more), (0, true));
    }

    // 40 times 250 pairs are exactly enough.
    assert_eq!(MAX_PAIRS, 40 * 250);
    let whole = |count: u64| (0..count).map(|n| file(name(100 + n), of_pairs(250)));
    let batch = of(whole(40).collect());
    assert_eq!((batch.rewrites.len(), batch.more), (40, false));
    let batch = of(whole(41).collect());
    assert_eq!((batch.rewrites.len(), batch.more), (40, true));
    let batch = of(whole(41).chain([first()]).collect());
    assert_eq!((batch.rewrites.len(), batch.more), (41, true));
    assert_eq!(batch.rewrites[0].name, name(1));
}

// REQ-CAPTURE-009
#[test]
fn an_event_of_a_batch_is_the_one_of_its_file() {
    let event = Event::new(Body::Session(session(5, ONE, Phase::End))).unwrap();
    let batch = of(vec![file(name(1), event.encode().to_vec())]);
    let events: BTreeSet<_> = batch.sessions.iter().map(|one| one.event.phase).collect();
    assert_eq!(events, BTreeSet::from([Phase::End]));
}
