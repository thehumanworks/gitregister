//! Whole rounds: what is asked, what is written, and what becomes of the events.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{
    Directory, Found, LookAt, LookedAt, Opening, Searched, States, Written, begin,
};
use register_core::drain::{
    About, Carried, Fault, History, Kind, MAX_EVENTS, Operation, Parsed, Replacements,
    SessionState, Standing, Tried,
};
use register_core::event::{self, Body, Phase};
use register_core::ids::CommitId;
use register_core::ledger::Ledger;
use register_core::record::Scope;

use crate::events::{
    DAY, HERE, ONE, TWO, bytes, commit, commit_id, file, key, name, path, session, time,
    transcript_of,
};
use crate::format::{call, edit, header, moment};
use crate::world::World;

pub fn id() -> CommitId {
    commit_id('a', 1)
}

pub fn stopped(at: u64, one: &str) -> Body {
    Body::Session(session(at, one, Phase::Stop))
}

/// A session whose transcript is whole, and that has ended.
pub fn a_session() -> World {
    let mut world = World::new(200);
    world.write(
        ONE,
        &(header(ONE, None) + &edit(90, "src/a.rs") + &moment(150)),
    );
    world.add(1, Body::Session(session(160, ONE, Phase::End)));
    world
}

/// The same with a commit at 101 of the file that it edited.
pub fn with_commit(markers: &[&str]) -> World {
    let mut world = a_session();
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), markers)));
    world
}

pub fn kinds(world: &World) -> Vec<(Operation, Kind, u64, u64)> {
    let lines = world.log.iter();
    lines
        .map(|line| (line.operation, line.kind, line.events, line.tries))
        .collect()
}

// REQ-CAPTURE-009: one round with a commit whose marker names a session of which nothing is known, answered by hand. No
// file is found, and the day of the commit is over, so the event is settled without a link.
#[test]
fn a_round_goes_from_question_to_answer() {
    let event = commit(100, &id(), &[ONE]);
    let begun = begin(Opening {
        files: vec![file(name(1), bytes(Body::Commit(event.clone())))],
        carried: Carried::default(),
        others: BTreeSet::new(),
        replaced: Replacements::default(),
        news: BTreeSet::new(),
        tried: Ok(Parsed::Known(Tried::new())),
        now: time(101 + DAY),
        is_paused: false,
        worktrees: vec![path(HERE)],
    });
    assert_eq!(begun.states(), States::All);

    let folded = begun.answer(BTreeMap::new());
    assert!(folded.sessions().is_empty());

    let captured = folded.answer(BTreeMap::new());
    assert_eq!(captured.commits(), BTreeSet::from([&id()]));

    let ledger = Ledger::new();
    let sorted = captured.answer(&ledger);
    assert!(sorted.commits().eq([(name(1), &event)]));

    let matched = sorted.answer(
        &[(name(1), Standing::Here)].into(),
        BTreeSet::new(),
        &BTreeMap::new(),
    );
    assert!(matched.sessions().is_empty());
    let searches = matched.searches();
    assert_eq!(searches.len(), 1);
    assert_eq!(
        (searches[0].session, searches[0].at),
        (&key(ONE), time(100))
    );
    assert_eq!(searches[0].worktree, &path(HERE));

    let searched = [(key(ONE), Searched::NotFound)].into();
    let looked = LookedAt {
        searched,
        ..LookedAt::default()
    };
    let weighed = matched.answer(Ok(looked));
    let asks = weighed.commits();
    assert_eq!((asks.len(), asks[0].commit), (1, &id()));
    assert!(asks[0].paths.is_empty());

    let history = History {
        time: time(100),
        changed: BTreeMap::new(),
    };
    let drafted = weighed.answer(&[(name(1), Ok(history))].into());
    assert_eq!((drafted.links().count(), drafted.captures().len()), (0, 0));
    let (planned, plan) = drafted.plan(None, &BTreeMap::new());
    assert!(plan.is_empty());

    let applied = planned.answer(Written::Whole);
    assert!(applied.files().is_empty());
    let ended = applied.answer(&BTreeSet::new());
    assert_eq!(ended.settled, [name(1)]);
    assert!(ended.kept.is_empty() && ended.log.is_empty() && !ended.more);
    assert_eq!(ended.tried, None);
}

// REQ-CAPTURE-009: without a commit only the states of the sessions that said something are read.
#[test]
fn the_states_to_read_are_those_of_the_batch() {
    let states = |files| {
        let begun = begin(Opening {
            files,
            carried: Carried::default(),
            others: BTreeSet::new(),
            replaced: Replacements::default(),
            news: BTreeSet::new(),
            tried: Ok(Parsed::Known(Tried::new())),
            now: time(101),
            is_paused: false,
            worktrees: vec![path(HERE)],
        });
        begun.states()
    };
    let ids = |keys: &[&str]| States::Of(keys.iter().map(|one| key(one).id().clone()).collect());
    let one = || file(name(1), bytes(stopped(5, ONE)));
    let two = || file(name(2), bytes(stopped(5, TWO)));
    assert_eq!(states(vec![]), ids(&[]));
    assert_eq!(states(vec![one(), two()]), ids(&[ONE, TWO]));
    let commit = file(name(3), bytes(Body::Commit(commit(5, &id(), &[]))));
    assert_eq!(states(vec![one(), commit]), States::All);
}

// REQ-CAPTURE-009: a shell with little room takes what the first commit needs, so that comes first.
#[test]
fn what_the_first_commit_needs_is_required() {
    // Each commit has a session of its own: the first one the session that is last by its key.
    let events = [
        (name(5), 'a', TWO, HERE),
        (name(6), 'b', ONE, "/work/other"),
    ];
    let files = events.map(|(name, digit, marker, worktree)| {
        let event = event::Commit {
            worktree: path(worktree),
            ..commit(100, &commit_id(digit, 1), &[marker])
        };
        file(name, bytes(Body::Commit(event)))
    });
    let begun = begin(Opening {
        files: files.to_vec(),
        carried: Carried::default(),
        others: BTreeSet::new(),
        replaced: Replacements::default(),
        news: BTreeSet::new(),
        tried: Ok(Parsed::Known(Tried::new())),
        now: time(101),
        is_paused: false,
        worktrees: vec![path(HERE)],
    });
    let states = [ONE, TWO].map(|one| {
        let mut event = session(90, one, Phase::Start);
        event.cwd = path("/other");
        let state = SessionState::fold(None, [&event]).unwrap();
        (
            key(one).id().clone(),
            Found::Bytes(Ok(Parsed::Known(state))),
        )
    });
    let standing = [(name(5), Standing::Here), (name(6), Standing::Here)].into();
    let expected = [(key(TWO), true), (key(ONE), false)];
    let ledger = Ledger::new();
    let sorted = |states| {
        let folded = begun.clone().answer(states);
        folded.answer(BTreeMap::new()).answer(&ledger)
    };

    let matched = sorted(states.into()).answer(&standing, BTreeSet::new(), &BTreeMap::new());
    let asked = matched.sessions().into_iter();
    let asked = asked.map(|one| (one.session.clone(), one.is_required));
    assert!(asked.eq(expected.clone()));
    // The same without states, when their files are looked for. The second commit was made elsewhere, so what its marker finds has nothing
    // to do with the first one.
    let matched = sorted(BTreeMap::new()).answer(&standing, BTreeSet::new(), &BTreeMap::new());
    let asked = matched.searches().into_iter();
    let asked = asked.map(|one| (one.session.clone(), one.is_required));
    assert!(asked.eq(expected));
}

// REQ-CAPTURE-009, REQ-NFR-004: a stop is captured once, and its files let the next drain read nothing.
#[test]
fn a_captured_session_is_not_read_again() {
    let mut world = a_session();
    world.drain();
    assert!(world.queue.is_empty() && world.log.is_empty());
    let directories: Vec<&str> = world.states.keys().map(|(one, _)| one.as_str()).collect();
    assert_eq!(directories, ["sessions", "captured", "facts"]);
    assert_eq!(world.reads, [key(ONE)]);
    // A commit of it later needs no transcript.
    world.reads.clear();
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    assert_eq!(world.reads, []);
    // Facts that were lost are read again, and kept again.
    let facts = (Directory::Facts, key(ONE).id().clone());
    let before = world.states.remove(&facts);
    world.add(6, stopped(170, ONE));
    world.drain();
    assert_eq!(
        (world.reads.len(), world.states.get(&facts)),
        (1, before.as_ref())
    );
    assert_eq!(world.trees[&key(ONE)].len(), 1);
}

// REQ-CAPTURE-009: a start is settled by its state alone. While capture is paused a stop is remembered and waits, however
// many drains there are, and is captured by the first one after the pause. So does the commit that it is a candidate for.
#[test]
fn a_start_and_a_pause_capture_nothing() {
    let mut started = a_session();
    started.queue.clear();
    started.add(1, Body::Session(session(80, ONE, Phase::Start)));
    let mut paused = with_commit(&[ONE]);
    paused.is_paused = true;
    for (mut world, phase) in [(started, Phase::Start), (paused, Phase::End)] {
        let mut waiting = world.queue.clone();
        waiting.retain(|_, _| world.is_paused);
        assert_eq!(waiting.len(), if phase == Phase::End { 2 } else { 0 });
        for _ in 0..4 {
            world.drain();
            assert_eq!(world.queue, waiting, "{phase:?}");
            assert!(world.reads.is_empty());
            assert!(world.trees.is_empty() && world.log.is_empty());
        }
        assert_eq!(world.state(&key(ONE)).unwrap().phase(), phase);
        assert!(world.links().is_empty());
        world.is_paused = false;
        world.drain();
        assert!(world.queue.is_empty());
        let expected: &[&str] = match phase {
            Phase::Start => &[],
            _ => &["claude-code:one agent env:claude-code files:1"],
        };
        assert_eq!(world.links(), expected);
        assert_eq!(world.trees.len(), usize::from(phase == Phase::End));
    }
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: what cannot be read or written while capture is paused counts no try, so that nothing
// is set aside for it.
#[test]
fn a_pause_sets_no_event_aside() {
    for is_written in [true, false] {
        let mut world = a_session();
        world.is_paused = true;
        world.fail_states(&[ONE], true);
        if is_written {
            world.drain();
            world.fail_states(&[ONE], false);
        }
        let queue = world.queue.clone();
        for _ in 0..4 {
            world.drain();
        }
        assert_eq!((&world.queue, world.set_aside.len()), (&queue, 0));
        assert!(world.log.is_empty());
    }
}

// REQ-CAPTURE-010, REQ-LINK-008: a session is captured with those that it started, also when a commit asks for it.
#[test]
fn sub_sessions_are_captured_and_linked() {
    const SUB: &str = "claude-code:one.1";
    const SUB_SUB: &str = "claude-code:one.1.1";
    let mut world = World::new(200);
    world.write(ONE, &(header(ONE, None) + &moment(150)));
    world.write(SUB, &(header(SUB, Some(ONE)) + &moment(140)));
    world.write(
        SUB_SUB,
        &(header(SUB_SUB, Some(SUB)) + &edit(90, "src/a.rs")),
    );
    // Only a start: nothing but the link has them captured.
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    let trees: Vec<&str> = world.trees.keys().map(|key| key.as_str()).collect();
    assert_eq!(trees, [ONE, SUB, SUB_SUB]);
    assert_eq!(world.links().len(), 1);
    assert!(world.links()[0].ends_with("assisted files:1"));
    // The sub-session has no state and is not waited for.
    assert!(world.queue.is_empty());
    assert_eq!(world.state(&key(SUB)), None);
}

// REQ-CAPTURE-010: 1,000 sub-sessions and 16 levels. The rest is counted.
#[test]
fn sub_sessions_over_the_limits_are_counted() {
    let sub = |n: usize| format!("claude-code:s{n:04}");
    let mut wide = a_session();
    for n in 0..1002 {
        wide.write(&sub(n), &(header(&sub(n), Some(ONE)) + &moment(5)));
    }
    let mut deep = a_session();
    for n in 0..18 {
        let parent = if n == 0 { ONE.to_string() } else { sub(n - 1) };
        deep.write(&sub(n), &(header(&sub(n), Some(&parent)) + &moment(5)));
    }
    for (mut world, kept, left_out) in [(wide, 1000, 2), (deep, 16, 2)] {
        world.drain();
        assert_eq!(world.trees.len(), kept + 1);
        assert!(world.queue.is_empty());
        let [line] = world.log.as_slice() else {
            panic!("{:?}", world.log);
        };
        assert_eq!(
            (line.kind, line.left_out, line.events),
            (Kind::LeftOut, left_out, 0)
        );
        assert_eq!(line.about, Some(About::Session(key(ONE).id().clone())));
    }
}

// REQ-LINK-008 (ARCHITECTURE section 5.3): a marker names a session without a state, and its file is found.
#[test]
fn a_session_that_only_a_marker_names_is_found() {
    let mut world = with_commit(&[ONE]);
    world.queue.remove(&name(1).to_string());
    world.drain();
    let link = "claude-code:one agent env:claude-code files:1";
    assert_eq!(world.links(), [link]);
    assert_eq!(world.trees[&key(ONE)].len(), 1);
    // The file counts as if an event had named it.
    let state = world.state(&key(ONE)).unwrap();
    assert_eq!((state.phase(), state.last()), (Phase::Start, time(101)));
    assert_eq!(state.transcript().as_str(), transcript_of(ONE));
    assert!(state.directories().eq([&path(HERE)]));
    assert!(world.queue.is_empty());
}

// REQ-LINK-008: when it is not found and the commit's day is over, the decision goes on without it. A file of another
// session is not it.
#[test]
fn a_named_session_that_is_not_found_is_left_out() {
    for text in [None, Some(header(TWO, None) + &moment(100))] {
        let mut world = with_commit(&["claude-code:three"]);
        if let Some(text) = text {
            world.write("claude-code:three", &text);
        }
        world.drain();
        assert!(world.has_event(5) && world.links().is_empty());
        world.now += DAY;
        world.drain();
        // The other session has edited the file, and nothing says that it made the commit.
        assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
        assert!(world.queue.is_empty() && world.log.is_empty());
        assert_eq!(world.state(&key("claude-code:three")), None);
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: a commit during a rebase waits, and one that nothing reaches is dropped.
#[test]
fn how_a_commit_stands_decides_what_becomes_of_it() {
    let cases = [
        (Standing::Here, 1, false, &[][..]),
        (Standing::Busy, 0, true, &[]),
        (Standing::Gone, 0, false, &[]),
        (
            Standing::Failed(Fault::Git),
            0,
            true,
            &[(Operation::Link, Kind::Git, 1, 1)],
        ),
    ];
    for (standing, links, stays, log) in cases {
        let mut world = with_commit(&[]);
        world.commits.get_mut(&id()).unwrap().standing = standing;
        world.drain();
        assert_eq!(world.links().len(), links, "{standing:?}");
        assert_eq!(world.has_event(5), stays, "{standing:?}");
        assert_eq!(kinds(&world), log, "{standing:?}");
    }
    // The rebase is over.
    let mut world = with_commit(&[]);
    world.commits.get_mut(&id()).unwrap().standing = Standing::Busy;
    for _ in 0..5 {
        world.drain();
    }
    assert!(world.has_event(5) && world.set_aside.is_empty());
    world.commits.get_mut(&id()).unwrap().standing = Standing::Here;
    world.drain();
    assert_eq!(world.links().len(), 1);
    assert!(world.queue.is_empty());
}

// REQ-CAPTURE-009: more than one batch takes more rounds, and an event that stays does not come twice. The commits come
// when every event of a session was read.
#[test]
fn a_long_queue_takes_several_rounds() {
    let mut world = a_session();
    world.made(&id(), 170, &[]);
    world.commits.get_mut(&id()).unwrap().standing = Standing::Busy;
    let most = MAX_EVENTS as u64;
    for n in 0..5 {
        world.add(10 + n, Body::Commit(commit(170, &id(), &[])));
    }
    for n in 0..most {
        world.add(100 + n, Body::Session(session(5, TWO, Phase::Start)));
    }
    let rounds = world.drain();
    assert_eq!(rounds.len(), 2);
    assert_eq!((rounds[0].kept.len(), rounds[1].kept.len()), (0, 5));
    assert_eq!(
        rounds[0].settled.len() + rounds[1].settled.len(),
        MAX_EVENTS + 1
    );
    assert_eq!(world.queue.len(), 5);
    assert_eq!(world.git, 5);
}

/// An event of a session that made no commit here.
fn elsewhere() -> Body {
    Body::Session(event::Session {
        cwd: path("/work/other"),
        ..session(5, TWO, Phase::Start)
    })
}

// REQ-CAPTURE-009, REQ-LINK-008: the session that made the commit is the last one of more than a round takes. The commit is
// decided when it was read.
#[test]
fn a_commit_is_decided_after_every_event_of_a_session() {
    for number in [0, 1_000_000] {
        let mut world = World::new(200);
        let most = MAX_EVENTS as u64;
        for n in 1..=most {
            world.add(n, elsewhere());
        }
        world.write(
            ONE,
            &(header(ONE, None) + &edit(90, "src/a.rs") + &moment(150)),
        );
        world.add(most + 1, stopped(160, ONE));
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(number, Body::Commit(commit(101, &id(), &[])));
        assert_eq!(world.drain().len(), 2);
        assert!(world.queue.is_empty());
        assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    }
}

// REQ-CAPTURE-009, REQ-LINK-008: a commit was decided and waits. The round that captures what it waits for has no place for
// it, and in the next round the session has nothing new. The commit is decided all the same.
#[test]
fn news_of_a_full_round_counts_for_the_commits_after_it() {
    let mut world = World::new(200);
    let before = header(ONE, None) + &moment(90);
    world.write(ONE, &before);
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(2, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    assert!(world.tried().is_decided(&name(2)) && world.links().is_empty());
    world.write(ONE, &(before + &edit(95, "src/a.rs") + &moment(150)));
    world.add(3, stopped(160, ONE));
    for n in 0..MAX_EVENTS as u64 {
        world.add(10 + n, elsewhere());
    }
    assert_eq!(world.drain().len(), 2);
    assert!(world.queue.is_empty());
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
}

// REQ-CAPTURE-009: commits that wait come along in every round and take no room from the events that nobody has seen.
#[test]
fn a_full_batch_of_waiting_commits_does_not_hold_up_the_rest() {
    let mut world = World::new(102);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.drain();
    world.made(&id(), 101, &[]);
    for n in 0..=MAX_EVENTS as u64 {
        world.add(10 + n, Body::Commit(commit(101, &id(), &[])));
    }
    let rounds = world.drain();
    assert_eq!(rounds.len(), 2);
    assert_eq!(world.queue.len(), MAX_EVENTS + 1);
    assert_eq!(rounds[1].kept.len(), MAX_EVENTS + 1);
    // The file names 10,000 of them. The one that has no place is decided in each drain.
    world.git = 0;
    world.drain();
    assert_eq!(world.git, 2);
    let last = 10 + MAX_EVENTS as u64;
    assert!(world.tried().is_decided(&name(last - 1)) && !world.tried().is_decided(&name(last)));
}

// REQ-CAPTURE-009: a shell that holds only some transcripts at a time gets to the same store.
#[test]
fn little_room_takes_more_rounds() {
    let mut world = World::new(200);
    for (n, one) in [(1, ONE), (2, TWO), (3, "claude-code:three")] {
        world.write(
            one,
            &(header(one, None) + &edit(90, "src/a.rs") + &moment(150)),
        );
        world.add(n, Body::Session(session(160, one, Phase::Start)));
    }
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    let mut whole = world.clone();
    assert_eq!(whole.drain().len(), 1);
    for n in [1, 2, 3] {
        world.add(
            10 + n,
            stopped(170, [ONE, TWO, "claude-code:three"][n as usize - 1]),
        );
    }
    world.room = Some(1);
    let rounds = world.drain();
    assert_eq!(rounds.len(), 3);
    assert!(world.queue.is_empty() && world.log.is_empty());
    assert_eq!(world.links(), whole.links());
    assert_eq!(world.trees, whole.trees);
}

// REQ-NFR-004, REQ-CAPTURE-010: a session with many others is captured over several rounds, one transcript in each when
// there is no room for more. Its event stays until all of them are there, and so does a commit.
#[test]
fn a_family_is_captured_in_parts() {
    let sub = |n: usize| format!("claude-code:one.{n}");
    let mut world = with_commit(&[]);
    for n in 0..4 {
        world.write(&sub(n), &(header(&sub(n), Some(ONE)) + &moment(140)));
    }
    let mut whole = world.clone();
    whole.drain();
    world.room = Some(1);
    let mut carried = Carried::default();
    for taken in 1..=5 {
        assert!(world.has_event(1) && world.has_event(5));
        let ended = world.round(carried);
        assert_eq!(world.reads.len(), 1);
        world.reads.clear();
        assert_eq!((world.trees.len(), ended.more), (taken, taken < 5));
        carried = ended.carried;
    }
    assert!(world.queue.is_empty() && world.log.is_empty());
    assert_eq!((world.links(), &world.trees), (whole.links(), &whole.trees));
}

// REQ-CAPTURE-009: the transcripts that a decision reads and that no commit is linked to are not captured, so the next
// round would read them again. A round that takes only one of them must still come to an end.
#[test]
fn little_room_ends_also_when_nothing_is_captured() {
    const MONTH: u64 = 30 * DAY;
    let mut world = World::new(90 + MONTH);
    for (n, one, last) in [(1, ONE, 90), (2, TWO, 80)] {
        world.write(one, &(header(one, None) + &moment(last)));
        world.add(n, Body::Session(session(last, one, Phase::Start)));
    }
    // A sub-session of the first one, whose transcript has no room either.
    let sub = "claude-code:one.1";
    world.write(sub, &(header(sub, Some(ONE)) + &moment(90)));
    // For the first commit the second session is too old. The other commit needs both.
    for (n, digit, at) in [(5, 'a', 85 + MONTH), (6, 'b', 80 + MONTH)] {
        world.made(&commit_id(digit, 1), at, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(at, &commit_id(digit, 1), &[])));
    }
    let mut newer = world.clone();
    newer.tried = br#"{"decided":[],"events":{},"t":"tried","v":3}"#.to_vec();
    // The first commit is decided and waits, and is not decided in each round again, also when no file can say so.
    for mut world in [world, newer] {
        world.room = Some(1);
        assert_eq!(world.drain().len(), 2);
        assert!(world.links().is_empty() && world.trees.is_empty());
        assert!(world.has_event(5) && world.has_event(6));
    }
}

// REQ-LINK-008: the session with the news is captured in one round, and the decision has no room before the next one, in
// which that session has nothing new.
#[test]
fn a_decision_without_room_keeps_its_news() {
    const MONTH: u64 = 30 * DAY;
    let mut world = World::new(90 + MONTH);
    let before = header(ONE, None) + &moment(90);
    world.write(ONE, &before);
    world.write(TWO, &(header(TWO, None) + &moment(80)));
    world.add(1, Body::Session(session(90, ONE, Phase::Start)));
    world.add(2, Body::Session(session(80, TWO, Phase::Start)));
    // The first commit needs one session, the other commit both.
    let other = commit_id('b', 1);
    for (n, id, at) in [(5, &id(), 85 + MONTH), (6, &other, 80 + MONTH)] {
        world.made(id, at, &[]);
        world.add(n, Body::Commit(commit(at, id, &[])));
    }
    assert_eq!(world.drain().len(), 1);
    assert!(world.links().is_empty());
    let shown = format!("[main {}] x", &other.as_str()[..7]);
    let made = call(79 + MONTH, Some((81 + MONTH, &shown)), "make");
    world.write(ONE, &(before + &made));
    world.add(7, stopped(82 + MONTH, ONE));
    world.room = Some(1);
    assert_eq!(world.drain().len(), 2);
    assert_eq!(world.links(), ["claude-code:one agent tool-commit"]);
}

// REQ-CAPTURE-009 (DECISIONS D104): two commits in two worktrees, each with a marker that names a session, and the first round has room
// for one transcript. The next one reads the other, and each commit is decided once in a drain. So it is also when the state files
// cannot be written: the next round knows what the first one found.
#[test]
fn a_commit_that_waits_is_decided_once_in_a_drain() {
    for fails in [false, true] {
        let mut world = World::new(200);
        world.write(ONE, &(header(ONE, None) + &moment(90)));
        world.write(TWO, &(header(TWO, None) + &moment(90)));
        world.worktrees.push("/work/other".to_string());
        for (n, digit, marker, worktree) in [(5, 'a', ONE, HERE), (6, 'b', TWO, "/work/other")] {
            world.made(&commit_id(digit, 1), 101, &[]);
            let made = event::Commit {
                worktree: path(worktree),
                ..commit(101, &commit_id(digit, 1), &[marker])
            };
            world.add(n, Body::Commit(made));
        }
        if fails {
            world.fail_states(&[ONE, TWO], true);
        }
        world.cache_fails = fails;
        world.room = Some(1);
        assert_eq!(world.drain().len(), 2, "{fails}");
        assert_eq!(world.links().len(), 2, "{fails}");
        assert!(world.has_event(5) && world.has_event(6), "{fails}");
    }
}

// REQ-LINK-004: two events of one commit give its links once.
#[test]
fn two_events_of_one_commit_are_one_link() {
    let mut world = with_commit(&[]);
    world.add(6, Body::Commit(commit(102, &id(), &[])));
    world.drain();
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    assert!(world.queue.is_empty());
}

// REQ-CAPTURE-004, REQ-PRIV-004: the question about a transcript has every directory of the events, for `register.exclude`. For
// a transcript that says none it is the first of two, which has the other in it, whichever came first.
#[test]
fn a_question_has_the_directories_of_the_events() {
    let inner = path(&format!("{HERE}/sub"));
    for order in [[1, 2], [2, 1]] {
        let mut world = a_session();
        world.queue.clear();
        for (number, cwd) in order.into_iter().zip([path(HERE), inner.clone()]) {
            let said = event::Session {
                cwd,
                ..session(160, ONE, Phase::Stop)
            };
            world.add(number, Body::Session(said));
        }
        world.drain();
        assert!(!world.directories.is_empty());
        let both = [path(HERE), inner.clone()];
        assert!(world.directories.iter().all(|asked| *asked == both));
        let key = key(ONE);
        let asked = LookAt {
            session: &key,
            transcript: &inner,
            directories: both.iter().collect(),
            workspaces_missing: false,
            is_outside: false,
            last: time(1),
            is_required: false,
        };
        assert_eq!(asked.directory(), Some(&both[0]));
    }
}

// REQ-PRIV-004, REQ-CAPTURE-004: that a conversation was outside is known for as long as its state is there. Here the start
// says it, which captures nothing, and a later drain looks at the transcript for a commit.
#[test]
fn a_question_says_what_an_earlier_event_said_of_a_place_outside() {
    for is_outside in [false, true] {
        let mut world = with_commit(&[]);
        let commit = std::mem::take(&mut world.queue);
        let started = event::Session {
            is_outside,
            ..session(80, ONE, Phase::Start)
        };
        world.add(1, Body::Session(started));
        world.drain();
        assert_eq!((world.queue.len(), world.are_outside.len()), (0, 0));
        world.queue = commit
            .into_iter()
            .filter(|(_, bytes)| is_commit(bytes))
            .collect();
        world.drain();
        assert!(!world.are_outside.is_empty());
        assert!(world.are_outside.iter().all(|said| *said == is_outside));
    }
}

fn is_commit(bytes: &[u8]) -> bool {
    match event::parse(bytes) {
        Ok(event::Parsed::Known(event)) => matches!(event.body(), Body::Commit(_)),
        other => panic!("{other:?}"),
    }
}

const TALK: &str = "antigravity:one";

/// What a hook says of the conversation: when, at which phase, and whether it was outside.
fn told(at: u64, phase: Phase, is_outside: bool) -> Body {
    Body::Session(event::Session {
        is_outside,
        ..session(at, TALK, phase)
    })
}

/// A world with the conversation, which nothing in its transcript shows outside.
fn a_talk() -> World {
    let mut world = World::new(300);
    world.write(TALK, &(header(TALK, None) + &edit(90, "src/a.rs")));
    world
}

/// The scopes of the current snapshots of the conversation.
fn current(world: &World, session: &str) -> Vec<Scope> {
    let state = world.ledger.session(&key(session)).unwrap();
    let entries = state.current().iter().flat_map(|id| state.entries(id));
    entries.map(|entry| entry.body().scope()).collect()
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3, step 3): the first event that says so is enough, also a start, and the transcript
// has not grown. Then there is nothing new, whatever a later event says.
#[test]
fn a_captured_session_becomes_mixed_once() {
    for phase in [Phase::Start, Phase::Stop, Phase::End] {
        let mut world = a_talk();
        world.add(1, told(150, Phase::Stop, false));
        world.drain();
        assert_eq!(current(&world, TALK), [Scope::Repo]);
        world.add(2, told(160, phase, true));
        world.drain();
        assert_eq!(current(&world, TALK), [Scope::Mixed], "{phase:?}");
        let (scopes, reads) = (world.scopes(), world.reads.len());
        assert_eq!(scopes.len(), 2);
        for (n, phase, is_outside) in [
            (3, Phase::Stop, true),
            (4, Phase::Start, false),
            (5, Phase::Stop, false),
        ] {
            world.add(n, told(160 + n, phase, is_outside));
            world.drain();
        }
        assert_eq!((world.scopes(), world.reads.len()), (scopes, reads));
        assert!(world.queue.is_empty() && world.log.is_empty());
    }
}

// REQ-CAPTURE-008, REQ-PRIV-004: a start that brings a new snapshot is not done before that is written.
#[test]
fn a_start_waits_for_its_snapshot() {
    let mut world = a_talk();
    world.add(1, told(150, Phase::Stop, false));
    world.drain();
    let before = world.clone();

    world.add(2, told(160, Phase::Start, true));
    world.store_fails = true;
    world.drain();
    assert!(world.has_event(2));
    world.store_fails = false;
    world.drain();
    assert!(!world.has_event(2));
    assert_eq!(current(&world, TALK), [Scope::Mixed]);

    // Another session takes the room of a round, and both are captured in the end.
    let mut world = before;
    world.room = Some(1);
    world.write(ONE, &(header(ONE, None) + &edit(90, "src/a.rs")));
    world.add(2, told(160, Phase::Start, true));
    world.add(3, Body::Session(session(160, ONE, Phase::Stop)));
    world.drain();
    assert_eq!(current(&world, TALK), [Scope::Mixed]);
    assert_eq!(current(&world, ONE), [Scope::Repo]);

    // A conversation of which nothing is known has no transcript yet when it starts.
    let mut world = World::new(300);
    world.add(1, told(150, Phase::Start, true));
    world.drain();
    assert!(world.queue.is_empty() && world.are_outside.is_empty() && world.log.is_empty());
}

// REQ-PRIV-004, REQ-CAPTURE-008. A pause during a Start must not retire
// the only queued request to correct the scope of a captured conversation.
// model: Drain.NoEventIsLost
#[test]
fn a_start_keeps_its_scope_change_through_a_pause() {
    for meanwhile in [false, true] {
        let mut world = a_talk();
        world.add(1, told(150, Phase::Stop, false));
        world.drain();
        assert_eq!(current(&world, TALK), [Scope::Repo]);
        world.reads.clear();
        world.add(2, told(160, Phase::Start, true));
        world.is_paused = !meanwhile;
        world.is_paused_meanwhile = meanwhile;
        let round = world.round(Carried::default());
        assert!(world.has_event(2) && world.reads.is_empty(), "{meanwhile}");
        assert!(!round.is_unread && !round.more);
        assert_eq!(world.tries(&name(2)), 0);
        world.is_paused = false;
        world.is_paused_meanwhile = false;
        world.drain();
        assert!(world.queue.is_empty());
        assert_eq!(current(&world, TALK), [Scope::Mixed]);
    }

    // An ordinary first Start asks for no capture, even if a transcript exists.
    let mut world = a_talk();
    world.add(1, told(150, Phase::Start, true));
    world.is_paused_meanwhile = true;
    world.drain();
    assert!(world.queue.is_empty() && world.are_outside.is_empty());
    assert!(world.reads.is_empty() && world.scopes().is_empty());
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3, step 3): what a damaged state said is not known, so it counts as one that said
// `outside`, for an agent whose hook can say that.
#[test]
fn a_damaged_state_can_have_said_that_the_session_was_outside() {
    let other = SessionState::fold(None, [&session(5, TWO, Phase::Stop)]).unwrap();
    for bytes in [Vec::new(), b"{}".to_vec(), other.encode().unwrap()] {
        for phase in [Phase::Start, Phase::Stop] {
            for (talk, scope) in [(TALK, Scope::Mixed), (ONE, Scope::Repo)] {
                let mut world = World::new(300);
                world.write(talk, &(header(talk, None) + &edit(90, "src/a.rs")));
                world.add(1, Body::Session(session(150, talk, Phase::Stop)));
                world.drain();
                assert_eq!(current(&world, talk), [Scope::Repo]);
                let place = (Directory::Sessions, key(talk).id().clone());
                world.states.insert(place, bytes.clone());
                world.add(2, Body::Session(session(160, talk, phase)));
                world.drain();
                assert_eq!(current(&world, talk), [scope], "{phase:?}");
                let state = world.state(&key(talk)).unwrap();
                assert_eq!(state.is_outside(), scope == Scope::Mixed);
            }
        }
    }
}
