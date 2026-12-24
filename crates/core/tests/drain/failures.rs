//! What a round does when something goes wrong: failures, refusals, and files that cannot be used.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Directory, Found, Opening, Written, begin};
use register_core::drain::{
    Carried, Fault, Kind, Looked, Operation, Parsed, Refused, SessionState, Standing, StateError,
    Tried,
};
use register_core::event::{Body, Phase};
use register_core::ledger::Ledger;

use crate::events::{
    HERE, ONE, TWO, bytes, commit, file, key, name, path, session, time, transcript_of,
};
use crate::format::{call, edit, header, moment};
use crate::round::{a_session, id, kinds, stopped, with_commit};
use crate::world::World;

// REQ-CAPTURE-008: a search that fails is tried again.
#[test]
fn a_search_that_fails_is_a_failure() {
    let mut world = with_commit(&["claude-code:three"]);
    world.search_fails = true;
    world.drain();
    assert!(world.has_event(5) && world.links().is_empty());
    assert_eq!(kinds(&world), [(Operation::Link, Kind::Unreadable, 1, 1)]);
    world.search_fails = false;
    world.drain();
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    assert!(world.queue.is_empty());
}

/// A way to make a round fail, and the line that it gives.
type Plant = (fn(&mut World), Operation, Kind);

// REQ-CAPTURE-008: each failure is counted, logged without text, and the third sets the event aside.
#[test]
fn a_failed_capture_is_tried_three_times() {
    let cases: [Plant; 4] = [
        (
            |world| world.transcripts.clear(),
            Operation::Capture,
            Kind::Missing,
        ),
        (
            |world| {
                world.unreadable.insert(transcript_of(ONE));
            },
            Operation::Capture,
            Kind::Unreadable,
        ),
        (
            |world| world.store_fails = true,
            Operation::Write,
            Kind::Git,
        ),
        (
            |world| world.states_fail = true,
            Operation::Write,
            Kind::State,
        ),
    ];
    for (plant, operation, kind) in cases {
        let mut world = a_session();
        plant(&mut world);
        for tries in 1..=3 {
            assert!(world.has_event(1), "{kind:?}");
            world.log.clear();
            world.drain();
            assert_eq!(kinds(&world), [(operation, kind, 1, tries)]);
        }
        assert_eq!(world.set_aside, [name(1).to_string()], "{kind:?}");
        assert!(world.queue.is_empty());
        // Its count went with it.
        assert_eq!(Tried::parse(&world.tried), Ok(Parsed::Known(Tried::new())));
    }
}

// REQ-CAPTURE-008: nothing is lost by a failure that ends, also for a commit.
#[test]
fn what_failed_is_done_by_the_next_drain() {
    let plants: [fn(&mut World, bool); 3] = [
        |world, fails| world.store_fails = fails,
        |world, fails| world.states_fail = fails,
        |world, fails| {
            if fails {
                world.unreadable.insert(transcript_of(ONE));
            } else {
                world.unreadable.clear();
            }
        },
    ];
    for plant in plants {
        let mut world = with_commit(&[]);
        plant(&mut world, true);
        world.drain();
        assert!(world.has_event(1));
        plant(&mut world, false);
        world.drain();
        assert!(!world.has_event(1));
        assert_eq!(world.trees[&key(ONE)].len(), 1);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008: a session that ended is not waited for, but while its own event is tried again the commit is
// not decided without it. Also when only a session that it started cannot be read, or the file that says where it works.
#[test]
fn a_commit_is_not_decided_without_a_session_that_is_tried_again() {
    let sub = |world: &mut World| {
        let text = header(TWO, Some(ONE)) + &edit(90, "src/a.rs") + &moment(150);
        world.write(TWO, &text);
    };
    let main: fn(&mut World) = |_| {};
    let one = "claude-code:one assisted files:1".to_string();
    let two = format!("{TWO} assisted files:1");
    let state = |world: &mut World| {
        let place = (Directory::Sessions, key(ONE).id().clone());
        world.states.insert(place, Vec::new());
    };
    for (plant, unread, session, kind, expected) in [
        (
            main,
            transcript_of(ONE),
            Kind::Unreadable,
            Kind::Unreadable,
            vec![one.clone()],
        ),
        (
            sub,
            transcript_of(TWO),
            Kind::Unreadable,
            Kind::Unreadable,
            vec![one.clone(), two],
        ),
        (
            state,
            key(ONE).id().as_str().to_string(),
            Kind::State,
            Kind::State,
            vec![one],
        ),
    ] {
        // The commit's event is the first or the last.
        for number in [0, 5] {
            let mut world = a_session();
            plant(&mut world);
            world.made(&id(), 101, &["src/a.rs"]);
            world.add(number, Body::Commit(commit(101, &id(), &[])));
            world.unreadable.insert(unread.clone());
            world.drain();
            assert!(world.has_event(1) && world.has_event(number));
            let lines = [
                (Operation::Capture, session, 1, 1),
                (Operation::Link, kind, 1, 1),
            ];
            assert_eq!(kinds(&world), lines);
            world.unreadable.clear();
            world.drain();
            assert!(world.queue.is_empty());
            assert_eq!(world.links(), expected);
        }
    }
}

// REQ-CAPTURE-008, REQ-LINK-008: a session without an event of its own holds up no commit, because it may never be readable
// again. While capture is paused no event of a session is tried, so none of these does.
#[test]
fn an_old_session_that_cannot_be_read_holds_up_no_commit() {
    let mut world = a_session();
    world.drain();
    let text = world.transcripts[&transcript_of(ONE)].clone();
    world.write(ONE, &(text + &moment(155)));
    world.unreadable.insert(transcript_of(ONE));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    assert!(world.queue.is_empty() && world.links().is_empty());

    let mut world = with_commit(&[]);
    world.is_paused = true;
    let place = (Directory::Sessions, key(ONE).id().clone());
    world.states.insert(place, Vec::new());
    world.unreadable.insert(key(ONE).id().as_str().to_string());
    world.drain();
    assert!(world.has_event(1) && !world.has_event(5) && world.log.is_empty());
}

// REQ-CAPTURE-009: a session tree holds 511 snapshots. One more is refused, and so another try is of no use.
#[test]
fn a_full_session_tree_takes_no_more() {
    let text = |n: u64| header(ONE, None) + &edit(100 + n, &"x".repeat(n as usize));
    let mut world = World::new(200);
    for n in 0..512 {
        // Each time the file is another one, which continues nothing.
        world.write(ONE, &text(n));
        world.add(n, stopped(150, ONE));
        world.drain();
        assert!(world.queue.is_empty());
    }
    assert_eq!(world.trees[&key(ONE)].len(), 511);
    assert_eq!(kinds(&world), [(Operation::Capture, Kind::Limit, 0, 0)]);
}

// REQ-CAPTURE-008: a commit stays until its links and the capture of the linked session are in the store.
#[test]
fn a_commit_is_not_settled_by_a_store_that_failed() {
    let mut world = with_commit(&[]);
    world.store_fails = true;
    world.drain();
    assert!(world.has_event(1) && world.has_event(5));
    assert!(world.links().is_empty());
    // One line for both.
    assert_eq!(kinds(&world), [(Operation::Write, Kind::Git, 2, 1)]);
    world.store_fails = false;
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.links().len(), 1);
    // The link is there and the capture is not: that is not enough either.
    let mut world = with_commit(&[]);
    world.drain();
    world.trees.clear();
    world
        .states
        .retain(|(directory, _), _| *directory == Directory::Sessions);
    world.add(7, Body::Commit(commit(101, &id(), &[])));
    world.store_fails = true;
    world.drain();
    assert!(world.has_event(7));
    world.store_fails = false;
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.trees[&key(ONE)].len(), 1);
}

// REQ-STORE-005, REQ-PRIV-004: refusals that another try cannot change settle an event, with a line for a refusal.
#[test]
fn a_refused_transcript_settles_its_event() {
    let long = header(ONE, None) + &moment(5).repeat(500);
    let cases = [
        (long, Some(Kind::TooLarge)),
        (header(TWO, None), Some(Kind::OtherSession)),
        (header(ONE, None), None),
    ];
    for (text, kind) in cases {
        let mut world = a_session();
        world.write(ONE, &text);
        world.drain();
        assert!(world.queue.is_empty(), "{kind:?}");
        let expected: Vec<_> = kind
            .map(|kind| (Operation::Capture, kind, 0, 0))
            .into_iter()
            .collect();
        assert_eq!(kinds(&world), expected);
        assert_eq!(world.trees.is_empty(), kind.is_some());
    }
    let mut newer = a_session();
    newer.newer_trees.insert(key(ONE));
    newer.drain();
    assert!(newer.queue.is_empty() && newer.trees.is_empty() && newer.set_aside.is_empty());
    assert_eq!(kinds(&newer), [(Operation::Capture, Kind::Newer, 0, 0)]);
    let mut excluded = a_session();
    excluded.excluded.insert(key(ONE));
    let mut purged = a_session();
    purged.purge(&key(ONE));
    for mut world in [excluded, purged] {
        world.drain();
        assert!(world.queue.is_empty() && world.trees.is_empty() && world.log.is_empty());
    }
}

// REQ-NFR-007: the state files of a newer version are left as they are, and so are the events that need them.
#[test]
fn a_newer_state_bars_its_session() {
    let mut world = with_commit(&[ONE]);
    world.drain();
    let place = (Directory::Sessions, key(ONE).id().clone());
    let state = String::from_utf8(world.states[&place].clone()).unwrap();
    let newer = state.replace("\"v\":1", "\"v\":2").into_bytes();
    let mut world = with_commit(&[ONE]);
    world.states.insert(place.clone(), newer.clone());
    for _ in 0..4 {
        world.drain();
    }
    assert!(world.has_event(1) && world.log.is_empty() && world.set_aside.is_empty());
    assert_eq!(world.states[&place], newer);
    assert!(world.reads.is_empty());
    // The commit is decided without the session.
    assert!(!world.has_event(5) && world.links().is_empty());
}

// REQ-CAPTURE-008: a damaged state is written again, and one that cannot be read is a failure.
#[test]
fn a_damaged_state_is_made_again() {
    let place = (Directory::Sessions, key(ONE).id().clone());
    let other = SessionState::fold(None, [&session(5, TWO, Phase::Stop)]).unwrap();
    for bytes in [b"{}".to_vec(), Vec::new(), other.encode().unwrap()] {
        let mut world = a_session();
        world.states.insert(place.clone(), bytes);
        world.drain();
        assert!(world.queue.is_empty());
        assert_eq!(world.state(&key(ONE)).unwrap().last(), time(160));
    }
    let mut world = a_session();
    world.states.insert(place, Vec::new());
    world.unreadable.insert(key(ONE).id().as_str().to_string());
    world.drain();
    assert!(world.has_event(1) && world.reads.is_empty());
    assert_eq!(kinds(&world), [(Operation::Capture, Kind::State, 1, 1)]);
}

// REQ-CAPTURE-008, REQ-NFR-007: the counts of a damaged file begin again. One of a newer version is not written over.
#[test]
fn the_file_of_the_counts_can_be_damaged_or_newer() {
    for (bytes, is_written) in [
        (&b"?"[..], true),
        (br#"{"events":{},"t":"tried","v":2}"#, false),
    ] {
        let mut world = a_session();
        world.transcripts.clear();
        world.tried = bytes.to_vec();
        for _ in 0..2 {
            world.drain();
        }
        assert!(world.has_event(1));
        assert_eq!(world.tried != bytes, is_written);
        if is_written {
            let Ok(Parsed::Known(tried)) = Tried::parse(&world.tried) else {
                panic!("{:?}", Tried::parse(&world.tried));
            };
            assert_eq!(tried.count(&name(1)), 2);
        }
    }
    assert!(matches!(
        Tried::parse(b"?"),
        Err(StateError::NotCanonical(_))
    ));
}

// REQ-CAPTURE-008: damaged files are moved, and one line says how many there were.
#[test]
fn damaged_files_are_set_aside_at_once() {
    let mut world = a_session();
    world.queue.insert("notes".to_string(), b"text".to_vec());
    world.queue.insert(name(3).to_string(), b"text".to_vec());
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.set_aside, [name(3).to_string(), "notes".to_string()]);
    assert_eq!(kinds(&world), [(Operation::Queue, Kind::Damaged, 2, 0)]);
}

// REQ-CAPTURE-008: a question that the shell leaves without an answer is a failure, and loses nothing.
#[test]
fn a_missing_answer_is_a_failure() {
    let begun = begin(Opening {
        files: vec![
            file(name(1), bytes(stopped(100, ONE))),
            file(name(2), bytes(Body::Commit(commit(100, &id(), &[])))),
        ],
        carried: Carried::default(),
        tried: Ok(Parsed::Known(Tried::new())),
        now: time(101),
        is_paused: false,
        worktrees: vec![path(HERE)],
    });
    let nothing: BTreeMap<_, Found> = BTreeMap::new();
    let ledger = Ledger::new();
    let sorted = begun
        .answer(nothing)
        .answer(BTreeMap::new())
        .answer(&ledger);
    let weighed = sorted
        .answer(&BTreeMap::new())
        .answer(BTreeMap::new(), BTreeMap::new());
    let (planned, plan) = weighed
        .answer(&BTreeMap::new())
        .plan(None, &BTreeMap::new());
    assert!(plan.is_empty());
    let ended = planned.answer(Written::Whole).answer(&BTreeSet::new());
    assert_eq!(ended.kept, [name(1), name(2)]);
    assert!(ended.settled.is_empty());
    let kinds: Vec<_> = ended
        .log
        .iter()
        .map(|line| (line.operation, line.kind))
        .collect();
    let expected = [
        (Operation::Capture, Kind::Unreadable),
        (Operation::Link, Kind::Git),
    ];
    assert_eq!(kinds, expected);
    let tried = ended.tried.unwrap();
    assert_eq!((tried.count(&name(1)), tried.count(&name(2))), (1, 1));
}

// REQ-NFR-006 (ARCHITECTURE section 4.5): every word of a line is written in the source code.
#[test]
fn the_words_of_the_log_are_a_closed_set() {
    let operations = [
        (Operation::Queue, "drain-queue"),
        (Operation::Capture, "drain-capture"),
        (Operation::Link, "drain-link"),
        (Operation::Write, "drain-write"),
    ];
    for (operation, word) in operations {
        assert_eq!(operation.as_str(), word);
    }
    let kinds = [
        (Kind::Damaged, "damaged"),
        (Kind::Missing, "missing"),
        (Kind::Unreadable, "unreadable"),
        (Kind::Git, "git"),
        (Kind::State, "state"),
        (Kind::TooLarge, "too-large"),
        (Kind::OtherSession, "other-session"),
        (Kind::Limit, "limit"),
        (Kind::LeftOut, "left-out"),
        (Kind::Newer, "newer"),
    ];
    for (kind, word) in kinds {
        assert_eq!(kind.as_str(), word);
    }
}

// REQ-CAPTURE-008: the file that a search found cannot be read. The commit is tried again, and no state is made.
#[test]
fn a_found_file_that_cannot_be_read_is_a_failure() {
    let mut world = with_commit(&[ONE]);
    world.queue.remove(&name(1).to_string());
    world.unreadable.insert(transcript_of(ONE));
    world.drain();
    assert!(world.has_event(5) && world.links().is_empty());
    assert_eq!(world.state(&key(ONE)), None);
    assert_eq!(kinds(&world), [(Operation::Link, Kind::Unreadable, 1, 1)]);
}

// REQ-CAPTURE-008: a transcript that is gone fails no commit, and a line of the log says so.
#[test]
fn a_candidate_without_a_transcript_gives_a_line() {
    let mut world = with_commit(&[]);
    world.queue.remove(&name(1).to_string());
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.transcripts.clear();
    world.drain();
    assert!(world.queue.is_empty() && world.links().is_empty());
    assert_eq!(kinds(&world), [(Operation::Capture, Kind::Missing, 0, 0)]);
}

// REQ-CAPTURE-009: the files that save work say nothing about a capture that the store does not have.
#[test]
fn a_store_that_failed_leaves_only_the_states() {
    let mut world = a_session();
    world.store_fails = true;
    world.drain();
    let directories: Vec<&str> = world.states.keys().map(|(one, _)| one.as_str()).collect();
    assert_eq!(directories, ["sessions"]);
}

// REQ-CAPTURE-008: an event that is settled after a failure is no longer counted.
#[test]
fn a_settled_event_has_no_count() {
    let mut world = with_commit(&[]);
    world.store_fails = true;
    world.drain();
    let count = |world: &World, n| world.tried().count(&name(n));
    assert_eq!((count(&world, 1), count(&world, 5)), (1, 1));
    // The session is captured, and the commit is in a rebase: it did not fail, so its count stays.
    world.store_fails = false;
    world.commits.get_mut(&id()).unwrap().standing = Standing::Busy;
    world.drain();
    assert_eq!((count(&world, 1), count(&world, 5)), (0, 1));
}

// REQ-CAPTURE-008, REQ-NFR-008 (FORMATS section 6): the file has room for 10,000 events that failed and as many commits
// that wait.
#[test]
fn the_most_counts_and_the_most_names_fit_in_the_file() {
    const MOST: u64 = 10_000;
    let mut world = World::new(102);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.made(&id(), 101, &[]);
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    // The transcript of the other session is not there.
    for n in 0..MOST {
        world.add(10 + n, Body::Commit(commit(101, &id(), &[])));
        world.add(20_000 + n, stopped(95, TWO));
    }
    world.drain();
    let tried = world.tried();
    assert!((0..MOST).all(|n| tried.is_decided(&name(10 + n))));
    assert!((0..MOST).all(|n| tried.count(&name(20_000 + n)) == 1));
}

// REQ-NFR-008: a state in the file of another session is nobody's state.
#[test]
fn a_state_under_another_name_is_damage() {
    let mut world = with_commit(&[]);
    world.queue.remove(&name(1).to_string());
    let state = SessionState::fold(None, [&session(100, ONE, Phase::Stop)]).unwrap();
    let place = (Directory::Sessions, key(TWO).id().clone());
    world.states.insert(place, state.encode().unwrap());
    world.drain();
    assert!(world.queue.is_empty() && world.links().is_empty() && world.reads.is_empty());
}

// REQ-NFR-006: the title and the prompt of a session are text of its transcript. The store gets it, and no debug text of a step, no
// state file and no line of the log does.
#[test]
fn no_text_of_a_transcript_is_shown() {
    let mut world = with_commit(&[]);
    let prompt = "{\"at\":91,\"prompt\":\"sentinel words\"}\n";
    let command = call(95, Some((110, "sentinel output")), "git commit -m sentinel");
    let text = world.transcripts[&transcript_of(ONE)].clone() + prompt + &command;
    world.write(ONE, &text);
    world.shown = Some(Vec::new());
    world.drain();
    let tree: Vec<_> = world.trees[&key(ONE)].values().collect();
    assert_eq!(tree[0].0.title(), Some("sentinel words"));
    let start = tree[0].0.prompt().map(|prompt| prompt.start());
    assert_eq!(start, Some("sentinel words"));
    let shown = world.shown.as_ref().unwrap();
    assert_eq!(shown.len(), 5);
    assert!(shown[0].contains("Read(Write)"), "{}", shown[0]);
    for text in shown.iter().chain([&format!("{:?}", world.log)]) {
        assert!(!text.contains("sentinel"), "{text}");
    }
    for bytes in world.states.values() {
        assert!(!String::from_utf8_lossy(bytes).contains("sentinel"));
    }
}

// REQ-NFR-006: what is shown of an answer is its case.
#[test]
fn an_answer_is_shown_as_its_case() {
    let cases = [
        (Looked::Purged, "Purged"),
        (Looked::Skipped, "Skipped"),
        (Looked::NoRoom, "NoRoom"),
        (Looked::Refused(Refused::TooLarge), "Refused(TooLarge)"),
        (Looked::Failed(Fault::Git), "Failed(Git)"),
    ];
    for (looked, shown) in cases {
        assert_eq!(format!("{looked:?}"), shown);
    }
}
