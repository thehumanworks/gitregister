//! What a round does when something goes wrong: failures, refusals, and files that cannot be used.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Directory, Found, LookedAt, Opening, Unlisted, Written, begin};
use register_core::drain::{
    About, Carried, Family, Fault, Kind, LogLine, Looked, Operation, Parsed, Refused, Replacements,
    SessionState, Standing, StateError, Tried,
};
use register_core::event::{self, Body, Phase};
use register_core::ids::CommitId;
use register_core::ledger::Ledger;

use crate::events::{
    DAY, HERE, ONE, TWO, bytes, commit, commit_id, file, key, name, path, session, time,
    transcript_of,
};
use crate::format::{call, edit, header, moment};
use crate::round::{a_session, id, kinds, stopped, with_commit};
use crate::world::World;

/// Lets something fail in the world, or no more.
type Switch = fn(&mut World, bool);

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.3, DECISIONS D104): a search that fails is tried again. The session that
// nobody found can have made the other commits of that worktree whose markers name nobody, so they fail with it. One whose marker
// names a session is decided, and so is one of another worktree. It is the same when nobody could say what the store has.
// model: Drain.NoEventIsLost, Drain.NoCommitFailsForAnother (NamedAtOnce)
#[test]
fn a_search_that_fails_is_a_failure() {
    let plants: [(Switch, Kind); 2] = [
        (|world, fails| world.search_fails = fails, Kind::Unreadable),
        (|world, fails| world.is_store_silent = fails, Kind::Git),
    ];
    for (plant, kind) in plants {
        let mut world = World::new(200);
        world.worktrees.push("/work/other".to_string());
        let at = |n: usize, place: &str, markers: &[&str]| event::Commit {
            worktree: path(place),
            ..commit(101, &commit_id('a', n), markers)
        };
        let named = "claude-code:three";
        let mut commits = vec![
            at(5, HERE, &[named]),
            at(6, HERE, &[]),
            at(7, HERE, &["claude-code"]),
            at(8, "/work/other", &[]),
        ];
        // Whoever can have made a commit is not known without the store.
        if kind == Kind::Unreadable {
            world.write(ONE, &(header(ONE, None) + &moment(150)));
            world.add(1, Body::Session(session(160, ONE, Phase::End)));
            commits.push(at(9, HERE, &[ONE]));
        }
        for (n, commit) in (5..).zip(commits) {
            world.made(&commit.commit, 101, &["src/a.rs"]);
            world.add(n, Body::Commit(commit));
        }
        plant(&mut world, true);
        world.drain();
        let left = [5, 6, 7, 8, 9].map(|n| world.has_event(n));
        assert_eq!(left, [true, true, true, false, false], "{kind:?}");
        assert_eq!(kinds(&world), [(Operation::Link, kind, 1, 1); 3]);
        assert_eq!([5, 6, 7].map(|n| world.tries(&name(n))), [1, 1, 1]);
        // Now it is found.
        plant(&mut world, false);
        let text = header(named, None) + &edit(90, "src/a.rs") + &moment(150);
        world.write(named, &text);
        world.drain();
        assert!(world.queue.is_empty(), "{kind:?}");
        for n in [5, 6, 7] {
            let pair = world.ledger.pair(&commit_id('a', n), &key(named));
            assert!(!pair.links().is_empty(), "{kind:?} {n}");
        }
    }
}

// REQ-LINK-008: a search that found nothing holds nobody up but the commit that names the session, and that one for a day.
#[test]
fn what_a_search_did_not_find_is_decided_without_after_a_day() {
    let mut world = with_commit(&["claude-code:three"]);
    world.drain();
    assert!(world.has_event(5) && world.log.is_empty());
    world.now += 2 * DAY;
    world.drain();
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    assert!(world.queue.is_empty());
}

/// A way to make a round fail, and the line that it gives.
type Plant = (fn(&mut World), Operation, Kind);

// REQ-CAPTURE-008: each failure is counted, logged without text, and the third sets the event aside.
#[test]
fn a_failed_capture_is_tried_three_times() {
    let cases: [Plant; 3] = [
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

// REQ-CAPTURE-008, REQ-QUERY-006 (ARCHITECTURE section 5.1, DECISIONS D104): nothing is wrong with the event of a session whose
// state file cannot be written. It stays for as long as that is so, also when the transcript cannot be read, and no try is
// counted. A reader says that it waits.
// model: Drain.OnlyFailuresCount, Drain.NoEventLeavesUnfolded (UnwrittenEver)
#[test]
fn a_state_that_cannot_be_written_counts_no_try() {
    let state = (Operation::Write, Kind::State, 0, 0);
    let transcript = (Operation::Capture, Kind::Unreadable, 0, 0);
    for (phase, is_readable) in [
        (Phase::Start, true),
        (Phase::Stop, true),
        (Phase::End, false),
    ] {
        let mut world = a_session();
        world.queue.clear();
        world.add(1, Body::Session(session(160, ONE, phase)));
        world.fail_states(&[ONE], true);
        if !is_readable {
            world.unreadable.insert(transcript_of(ONE));
        }
        for _ in 0..4 {
            world.log.clear();
            let rounds = world.drain();
            assert!(world.has_event(1) && world.set_aside.is_empty());
            assert_eq!(world.tries(&name(1)), 0, "{phase:?}");
            assert!(rounds.last().unwrap().is_unread, "{phase:?}");
            let lines = [transcript, state];
            assert_eq!(kinds(&world), lines[usize::from(is_readable)..]);
        }
        // What can be done is done.
        let is_stored = phase == Phase::Stop;
        assert_eq!(world.trees.contains_key(&key(ONE)), is_stored);
        world.fail_states(&[ONE], false);
        world.unreadable.clear();
        assert!(!world.drain().last().unwrap().is_unread);
        assert!(world.queue.is_empty() && world.state(&key(ONE)).is_some());
        assert_eq!(world.trees.len(), usize::from(phase != Phase::Start));
    }
}

// REQ-CAPTURE-008 (DECISIONS D104): neither the store nor the state file of a session can be written. The event of the session
// stays, or the commit whose marker alone names it. No try is counted, and the log says both.
#[test]
fn a_state_that_cannot_be_written_hides_no_other_failure() {
    for event in [1, 5] {
        let mut world = with_commit(&[ONE]);
        let left = name(event).to_string();
        world.queue.retain(|file, _| *file == left);
        world.store_fails = true;
        world.fail_states(&[ONE], true);
        world.drain();
        let lines = [Kind::Git, Kind::State].map(|kind| (Operation::Write, kind, 0, 0));
        assert_eq!(kinds(&world), lines, "{event}");
        assert!(world.has_event(event) && world.tries(&name(event)) == 0);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (D104, M7-5 item 128): a later round of the same turn gets a markerless commit.
// Neither the state nor the transcript became usable in between. Its only evidence is still the session event.
// model: Drain.NoEventLeavesUnfolded (Unwritten)
#[test]
fn an_unwritten_session_that_could_not_be_read_still_counts_for_a_later_commit() {
    let mut world = a_session();
    world.unreadable.insert(transcript_of(ONE));
    world.fail_states(&[ONE], true);
    let first = world.round(Carried::default());
    assert!(world.has_event(1) && world.state(&key(ONE)).is_none());
    assert_eq!(world.tries(&name(1)), 0);
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.round(first.carried);
    assert!(world.has_event(1) && world.has_event(5));
    assert!(world.links().is_empty());
    assert_eq!(world.tries(&name(1)), 0);
    world.fail_states(&[ONE], false);
    world.unreadable.clear();
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
}

// REQ-CAPTURE-008 (DECISIONS D104): the log has one line for the session in a drain, however many rounds and turns that has and
// however many events of the session come meanwhile. The next drain says it again.
#[test]
fn a_state_that_cannot_be_written_is_said_once_in_a_drain() {
    let mut world = a_session();
    world.write(TWO, &(header(TWO, None) + &moment(150)));
    world.add(2, stopped(160, TWO));
    world.fail_states(&[ONE, TWO], true);
    let said = |world: &World| {
        let lines = world.log.iter();
        let lines = lines.filter(|line| line.operation == Operation::Write);
        let about = lines.map(|line| line.about.clone());
        about.collect::<Vec<_>>()
    };
    let mut both: Vec<_> = [ONE, TWO]
        .map(|one| Some(About::Session(key(one).id().clone())))
        .into();
    both.sort();
    for drain in 1..=2 {
        let mut carried = Carried::default();
        for round in 0..4 {
            world.add(drain * 10 + round, stopped(161, ONE));
            carried = world.round(carried).carried;
            if round == 1 {
                carried = carried.for_next_turn(|_| true);
            }
        }
        assert_eq!(said(&world), both, "{drain}");
        world.log.clear();
    }
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1, DECISIONS D104): the first round has no room for the second session and cannot write
// its state. The next round of the same turn has the room, and the file can be written. The event of the session says nothing new
// to that round, which knows the session already. It writes the file all the same before the event goes.
// model: Drain.NoEventLeavesUnfolded (Unwritten)
#[test]
fn a_later_round_writes_the_state_that_it_could_not_write() {
    let mut world = a_session();
    world.write(TWO, &(header(TWO, None) + &moment(150)));
    world.add(2, stopped(160, TWO));
    world.room = Some(1);
    world.fail_states(&[ONE, TWO], true);
    let ended = world.round(Carried::default());
    assert!(ended.more && world.has_event(2));
    assert!(world.state(&key(TWO)).is_none() && !world.trees.contains_key(&key(TWO)));
    world.fail_states(&[ONE, TWO], false);
    world.round(ended.carried);
    assert!(world.trees.contains_key(&key(TWO)));
    assert!(!world.has_event(2), "nothing is left to do for it");
    let state = world
        .state(&key(TWO))
        .expect("the state that the event told");
    assert_eq!((state.phase(), state.last()), (Phase::Stop, time(160)));
    // That of the first session as well, whose event stays for the next drain.
    assert!(world.state(&key(ONE)).is_some() && world.has_event(1));
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1, DECISIONS D104): a round could not write the state of a session, and the next one of
// the same turn does, with one more event that is done then. A later round does not bring back what the first one knew.
// model: Drain.NoEventLeavesUnfolded (Unwritten)
#[test]
fn a_state_that_a_later_round_wrote_stays() {
    let mut world = a_session();
    world.fail_states(&[ONE], true);
    let mut carried = world.round(Carried::default()).carried;
    assert!(world.state(&key(ONE)).is_none());
    world.fail_states(&[ONE], false);
    world.add(2, Body::Session(session(170, ONE, Phase::End)));
    carried = world.round(carried).carried;
    assert!(!world.has_event(2));
    let state = world.state(&key(ONE)).unwrap();
    assert_eq!((state.phase(), state.last()), (Phase::End, time(170)));
    world.round(carried);
    assert_eq!(world.state(&key(ONE)), Some(state));
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.2, "Not without its session", DECISIONS D104): the pause kept the event
// of a session, also one that began in the middle of the round, or its state file could not be written. Then capture goes on, or
// the file can be written, before the next round of the same turn, and a commit comes. The event is still tried again, so the
// commit is not decided while the transcript cannot be read.
// model: Drain.NoEventIsLost (PausedFull, UnwrittenFull)
#[test]
fn an_event_that_the_pause_kept_is_tried_again() {
    let ways: [fn(&mut World, bool); 3] = [
        |world, is_so| world.is_paused = is_so,
        |world, is_so| {
            world.is_paused_meanwhile = is_so;
            // The shell sees the pause before it reads the transcript.
            let at = transcript_of(ONE);
            match is_so {
                true => world.unreadable.remove(&at),
                false => world.unreadable.insert(at),
            };
        },
        |world, is_so| world.fail_states(&[ONE], is_so),
    ];
    for (way, keep) in ways.into_iter().enumerate() {
        let mut world = a_session();
        world.unreadable.insert(transcript_of(ONE));
        keep(&mut world, true);
        let mut carried = world.round(Carried::default()).carried;
        keep(&mut world, false);
        // A round that writes the file does not change that.
        carried = world.round(carried).carried;
        assert!(world.state(&key(ONE)).is_some() && world.has_event(1));
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.round(carried);
        assert!(world.has_event(5) && world.links().is_empty(), "{way}");
        let tries = (world.tries(&name(1)), world.tries(&name(5)));
        assert_eq!(tries, (0, 1), "{way}");
        world.unreadable.clear();
        world.drain();
        assert!(world.queue.is_empty());
        assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008, REQ-PRIV-004 (ARCHITECTURE section 5.2, "Not without its session"): the state file of a session with
// an event cannot be read while capture is paused, so nobody knows where the session works. A commit that comes for a later round of
// the same turn is not decided without it, whether the pause goes on or not. Only without the pause that counts as a try.
#[test]
fn a_state_that_nobody_could_read_during_a_pause_holds_up_later_commits() {
    for goes_on in [true, false] {
        let mut world = a_session();
        let state = (Directory::Sessions, key(ONE).id().clone());
        world.unreadable.insert(state.1.as_str().to_string());
        world.states.insert(state, Vec::new());
        world.is_paused = true;
        let carried = world.round(Carried::default()).carried;
        world.is_paused = goes_on;
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.round(carried);
        assert!(world.has_event(1) && world.has_event(5), "{goes_on}");
        assert_eq!(world.tries(&name(5)), u64::from(!goes_on));
        world.is_paused = false;
        world.unreadable.clear();
        world.drain();
        assert!(world.queue.is_empty());
        assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.2, "Not without its session"): a round has left the event of a session in the
// queue, for a pause or for a transcript that cannot be read. In a later round of the same turn that is over, and the state file
// cannot be read. The commit that came is not decided, although no round looks at the event again.
#[test]
fn a_state_that_nobody_can_read_counts_for_an_event_that_stays() {
    for phase in [Phase::Start, Phase::End] {
        let mut world = a_session();
        world.queue.clear();
        world.add(1, Body::Session(session(160, ONE, phase)));
        world.is_paused = phase == Phase::Start;
        world.unreadable.insert(transcript_of(ONE));
        let carried = world.round(Carried::default()).carried;
        assert!(world.has_event(1) && world.state(&key(ONE)).is_some());
        world.is_paused = false;
        world.unreadable.clear();
        world.unreadable.insert(key(ONE).id().as_str().to_string());
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.round(carried);
        assert!(world.has_event(1) && world.has_event(5), "{phase:?}");
        world.unreadable.clear();
        world.drain();
        assert_eq!(world.links().len(), 1, "{phase:?}");
    }
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.2, "Not without its session"): the event of a session fails for the third time and is set
// aside. Nobody tries it again, so a commit that comes for a later round of the same turn does not wait for it.
#[test]
fn an_event_that_was_set_aside_holds_up_no_commit() {
    for is_state in [true, false] {
        let mut world = a_session();
        match is_state {
            true => {
                let state = (Directory::Sessions, key(ONE).id().clone());
                world.unreadable.insert(state.1.as_str().to_string());
                world.states.insert(state, Vec::new());
            }
            false => drop(world.unreadable.insert(transcript_of(ONE))),
        }
        world.drain();
        world.drain();
        assert!(world.has_event(1), "{is_state}");
        let carried = world.round(Carried::default()).carried;
        assert_eq!(world.set_aside, [name(1).to_string()]);
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.round(carried);
        assert!(!world.has_event(5), "{is_state}");
    }
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, "Not without its session", DECISIONS D104): the file of a sub-session is gone, and its
// last capture stops before the commit. While an event of its own is tried again, the commit is not decided without it. That only
// the session that started it has an event is not enough: that event does not fail for it, so nothing would be tried again.
// model: Drain.NoLinkIsOverlooked, Drain.NoCommitFailsForAnother (SubGone)
#[test]
fn a_sub_session_that_is_gone_counts_for_an_event_of_its_own() {
    let sub = "claude-code:one.sub";
    // Whose turn ended, up to when the last capture has the sub-session, and whether the commit is decided.
    for (told, last, is_decided) in [(sub, 95, false), (ONE, 95, true), (sub, 102, true)] {
        let mut world = a_session();
        world.worktrees.push("/work/other".to_string());
        world.write(ONE, &(header(ONE, None) + &moment(150)));
        let text = header(sub, Some(ONE)) + &moment(last);
        world.write(sub, &text);
        world.drain();
        world.transcripts.remove(&transcript_of(sub));
        // The sub-session works elsewhere, so only the family has it for the commit.
        world.add(4, ended_elsewhere(156, told));
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.drain();
        assert_eq!(world.has_event(5), !is_decided, "{told} {last}");
        assert_eq!(world.tries(&name(5)), u64::from(!is_decided));
        if !is_decided {
            assert_eq!(
                kinds(&world),
                [
                    (Operation::Capture, Kind::Missing, 1, 1),
                    (Operation::Link, Kind::Missing, 1, 1)
                ]
            );
            world.write(sub, &(text + &edit(96, "src/a.rs") + &moment(155)));
            world.drain();
            assert!(world.queue.is_empty());
            let expected = "claude-code:one.sub assisted files:1";
            assert_eq!(world.links(), [expected]);
        }
    }
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): the same, and only the turn of the sub-session has ended. More can come
// of it, so the commit waits for it and does not fail.
#[test]
fn a_commit_waits_for_a_gone_sub_session_that_is_open() {
    let sub = "claude-code:one.sub";
    let mut world = a_session();
    world.worktrees.push("/work/other".to_string());
    world.write(ONE, &(header(ONE, None) + &moment(150)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(95)));
    world.drain();
    world.transcripts.remove(&transcript_of(sub));
    world.add(4, elsewhere(156, sub));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    assert!(world.has_event(4) && world.has_event(5));
    assert_eq!((world.tries(&name(4)), world.tries(&name(5))), (1, 0));
}

// The same, and what is gone is the session between the main one and that with the event, whose own file can be read. Nothing is tried
// again there, so no commit fails for it.
#[test]
fn a_sub_session_that_can_be_read_is_not_missing_when_its_parent_is_gone() {
    let (sub, deep) = ("claude-code:one.sub", "claude-code:one.sub.deep");
    let mut world = a_session();
    world.worktrees.push("/work/other".to_string());
    world.write(ONE, &(header(ONE, None) + &moment(150)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(95)));
    world.write(deep, &(header(deep, Some(sub)) + &moment(95)));
    world.drain();
    world.transcripts.remove(&transcript_of(sub));
    world.add(4, ended_elsewhere(156, deep));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    assert!(world.queue.is_empty(), "{:?}", kinds(&world));
}

// REQ-PRIV-002, REQ-CAPTURE-008: the event of a purged session is over, also when its file cannot be read. It is not counted and
// never set aside.
#[test]
fn the_event_of_a_purged_session_is_dropped_whatever_is_wrong() {
    let plants: [fn(&mut World); 3] = [
        |_| {},
        |world| {
            world.unreadable.insert(transcript_of(ONE));
        },
        |world| {
            world.missing.insert(transcript_of(ONE));
        },
    ];
    for plant in plants {
        let mut world = a_session();
        plant(&mut world);
        world.purge(&key(ONE));
        world.drain();
        assert!(!world.has_event(1) && world.set_aside.is_empty());
        assert!(world.tried.is_empty());
        assert!(!world.trees.contains_key(&key(ONE)));
    }
}

// REQ-CAPTURE-008, REQ-PRIV-002: a session that is not purged was started by one that is. The event of the purged one is all
// that brings its capture, so it waits when that fails once, and the failure is said. Of the purged one nothing is stored.
#[test]
fn a_session_that_a_purged_one_started_is_not_lost() {
    let plants: [fn(&mut World, bool); 4] = [
        |_, _| {},
        |world, fails| {
            if fails {
                world.unreadable.insert(transcript_of(TWO));
            } else {
                world.unreadable.clear();
            }
        },
        |world, fails| world.store_fails = fails,
        |world, fails| world.fail_states(&[ONE, TWO], fails),
    ];
    for (number, plant) in plants.into_iter().enumerate() {
        let mut world = a_session();
        let text = header(TWO, Some(ONE)) + &edit(90, "src/a.rs") + &moment(150);
        world.write(TWO, &text);
        world.purge(&key(ONE));
        plant(&mut world, true);
        world.drain();
        assert_eq!(world.has_event(1), number > 0, "{number}");
        assert_eq!(world.log.is_empty(), number == 0, "{number}");
        plant(&mut world, false);
        world.drain();
        assert!(
            !world.has_event(1) && world.set_aside.is_empty(),
            "{number}"
        );
        assert_eq!(world.trees[&key(TWO)].len(), 1, "{number}");
        assert!(!world.trees.contains_key(&key(ONE)), "{number}");
    }
}

// REQ-CAPTURE-008: nothing is lost by a failure that ends, also for a commit.
#[test]
fn what_failed_is_done_by_the_next_drain() {
    let plants: [Switch; 3] = [
        |world, fails| world.store_fails = fails,
        |world, fails| world.fail_states(&[ONE], fails),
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
// not decided without it. Also when only a session that it started cannot be read, or the file that says where it works, and
// also when the file is not there: the event is tried again for that too.
#[test]
fn a_commit_is_not_decided_without_a_session_that_is_tried_again() {
    fn sub(world: &mut World) {
        let text = header(TWO, Some(ONE)) + &edit(90, "src/a.rs") + &moment(150);
        world.write(TWO, &text);
    }
    let main: fn(&mut World) = |world| {
        world.unreadable.insert(transcript_of(ONE));
    };
    let gone = |world: &mut World| {
        world.missing.insert(transcript_of(ONE));
    };
    let sub_gone = |world: &mut World| {
        sub(world);
        world.missing.insert(transcript_of(TWO));
    };
    let sub_unread = |world: &mut World| {
        sub(world);
        world.unreadable.insert(transcript_of(TWO));
    };
    let one = "claude-code:one assisted files:1".to_string();
    let two = format!("{TWO} assisted files:1");
    let state = |world: &mut World| {
        let place = (Directory::Sessions, key(ONE).id().clone());
        world.unreadable.insert(place.1.as_str().to_string());
        world.states.insert(place, Vec::new());
    };
    let both = vec![one.clone(), two];
    for (plant, kind, expected) in [
        (main, Kind::Unreadable, vec![one.clone()]),
        (gone, Kind::Missing, vec![one.clone()]),
        (sub_unread, Kind::Unreadable, both.clone()),
        (sub_gone, Kind::Missing, both),
        (state, Kind::State, vec![one]),
    ] {
        // The commit's event is the first or the last.
        for number in [0, 5] {
            let mut world = a_session();
            plant(&mut world);
            world.made(&id(), 101, &["src/a.rs"]);
            world.add(number, Body::Commit(commit(101, &id(), &[])));
            let rounds = world.drain();
            assert!(rounds[0].is_unread);
            assert!(world.has_event(1) && world.has_event(number));
            let lines = [
                (Operation::Capture, kind, 1, 1),
                (Operation::Link, kind, 1, 1),
            ];
            assert_eq!(kinds(&world), lines);
            world.unreadable.clear();
            world.missing.clear();
            assert!(!world.drain()[0].is_unread);
            assert!(world.queue.is_empty());
            assert_eq!(world.links(), expected);
        }
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (DECISIONS D82): a session without an event of its own holds up no commit, because it may never be
// readable again. What the store has of it decides, and nothing when the store does not have it any more.
#[test]
fn an_old_session_that_cannot_be_read_holds_up_no_commit() {
    for is_stored in [true, false] {
        let mut world = a_session();
        world.drain();
        let text = world.transcripts[&transcript_of(ONE)].clone();
        world.write(ONE, &(text + &moment(155)));
        world.unreadable.insert(transcript_of(ONE));
        if !is_stored {
            world.trees.clear();
            world.ledger = Ledger::new();
        }
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.drain();
        assert!(world.queue.is_empty());
        // What the store has did, so there is nothing to say.
        assert_eq!(world.log.is_empty(), is_stored);
        let expected = is_stored.then(|| "claude-code:one assisted files:1".to_string());
        assert_eq!(world.links(), Vec::from_iter(expected));
    }
}

// REQ-LINK-008 (DECISIONS D82): the event of a session is tried again, and the store has the session as it was. That is enough for a
// commit only when it reaches past the commit: what the agent did in the same second can still be missing.
#[test]
fn a_last_capture_counts_only_when_it_reaches_past_the_commit() {
    for (last, is_decided) in [(101, false), (102, true)] {
        let mut world = a_session();
        let text = header(ONE, None) + &edit(90, "src/a.rs") + &moment(last);
        world.write(ONE, &text);
        world.drain();
        world.unreadable.insert(transcript_of(ONE));
        world.add(2, Body::Session(session(170, ONE, Phase::End)));
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.drain();
        assert!(world.has_event(2));
        assert_eq!(world.has_event(5), !is_decided);
        assert_eq!(world.links().len(), usize::from(is_decided));
    }
}

// REQ-LINK-008 (DECISIONS D82): only a marker names the session, whose state is gone. Its file is found and says nothing, so the last
// capture does.
#[test]
fn a_session_that_is_found_and_cannot_be_read_has_its_last_capture() {
    let unreadable: fn(&mut World) = |world| {
        world.unreadable.insert(transcript_of(ONE));
    };
    let missing: fn(&mut World) = |world| {
        world.missing.insert(transcript_of(ONE));
    };
    for plant in [unreadable, missing] {
        let mut world = a_session();
        world.drain();
        let state = (Directory::Sessions, key(ONE).id().clone());
        assert!(world.states.remove(&state).is_some());
        plant(&mut world);
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
        world.drain();
        assert!(world.queue.is_empty());
        let link = "claude-code:one agent env:claude-code files:1";
        assert_eq!(world.links(), [link]);
    }
}

// REQ-PRIV-004, REQ-LINK-008: the same when the transcript cannot be read either. The session's event is not tried while capture is
// paused, so the commit is not decided without it, and nothing counts as a try.
#[test]
fn a_commit_waits_for_a_paused_session_that_cannot_be_read() {
    let mut world = with_commit(&[]);
    world.unreadable.insert(transcript_of(ONE));
    world.is_paused = true;
    for _ in 0..5 {
        world.drain();
        assert!(world.has_event(1) && world.has_event(5));
        assert_eq!(world.tries(&name(5)), 0);
        world.now += DAY;
    }
    world.is_paused = false;
    world.unreadable.clear();
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
}

/// The first event names a child in another worktree. The second is in the parent's worktree and names nobody.
/// The two events can refer to the same commit.
fn commits_with_a_sub_session(at: u64, phase: Phase, here: &CommitId) -> World {
    let sub = "claude-code:one.sub";
    let mut world = World::new(200);
    world.add(1, Body::Session(session(at, ONE, phase)));
    world.worktrees.push("/work/other".to_string());
    world.write(ONE, &(header(ONE, None) + &moment(at - 5)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(90)));
    world.made(&id(), 100, &[]);
    let elsewhere = event::Commit {
        worktree: path("/work/other"),
        ..commit(100, &id(), &[sub])
    };
    world.add(4, Body::Commit(elsewhere));
    world.drain();
    if here != &id() {
        world.made(here, 100, &[]);
    }
    world.add(5, Body::Commit(commit(100, here, &[])));
    world.drain();
    assert_eq!(world.links(), ["claude-code:one.sub agent env:claude-code"]);
    world
}

// REQ-NFR-004, REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): a commit waits for a sub-session of which only the marker of
// another commit told. That it waits is known, so a drain without news does nothing for it.
#[test]
fn a_commit_that_waits_for_a_sub_session_costs_nothing() {
    // A Stop leaves the parent open but its transcript has reached past both commits.
    // With an earlier End only the child's ancestry tells the second commit to wait.
    for (at, phase) in [(160, Phase::Stop), (95, Phase::End)] {
        for here in [id(), commit_id('a', 2)] {
            let mut world = commits_with_a_sub_session(at, phase, &here);
            assert!(world.state(&key("claude-code:one.sub")).unwrap().is_open());
            assert!(world.has_event(4) && world.has_event(5));
            for _ in 0..2 {
                (world.git, world.reads) = (0, Vec::new());
                world.drain();
                assert_eq!((world.git, world.reads.len()), (0, 0));
                assert!(world.has_event(4) && world.has_event(5));
            }
        }
    }
}

// REQ-LINK-008 (DECISIONS D106): the parent's End is later than the marker that discovered the child.
// model: SessionEvidence.EveryCaseIsDecided
#[test]
fn neither_commit_waits_for_a_child_ended_by_its_parent() {
    for here in [id(), commit_id('a', 2)] {
        let world = commits_with_a_sub_session(160, Phase::End, &here);
        assert!(!world.state(&key("claude-code:one.sub")).unwrap().is_open());
        assert!(world.queue.is_empty());
    }
}

// REQ-NFR-004 (ARCHITECTURE section 5.2, "Decided again"): what the store has of a session is asked only when a commit is to be decided
// that a session can have made, and not because one waits. Who started a session is asked only when a commit would be decided again
// without it, and not for a commit that is new or that waits for a session of its own.
#[test]
fn nothing_is_asked_of_the_store_without_need() {
    let mut world = World::new(200);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.drain();
    assert!(!world.has_event(1) && world.asked_stored == 0);
    // Nobody works in this worktree.
    world.worktrees.push("/work/other".to_string());
    world.made(&id(), 100, &[]);
    let alone = event::Commit {
        worktree: path("/work/other"),
        ..commit(100, &id(), &[])
    };
    world.add(4, Body::Commit(alone));
    world.drain();
    assert!(!world.has_event(4) && world.asked_stored == 0);
    world.add(5, Body::Commit(commit(100, &id(), &[])));
    // Turns end while the commit waits, and none of them says more of its session.
    for n in 6..9 {
        world.write(TWO, &(header(TWO, None) + &moment(90 + n)));
        world.add(n, elsewhere(95, TWO));
        world.add(10 + n, stopped(80, ONE));
        world.drain();
        assert!(world.has_event(5) && !world.has_event(n) && !world.has_event(10 + n));
        assert_eq!((world.asked_stored, world.asked_above.len()), (1, 0), "{n}");
    }
}

/// The end of a turn of a session that works in another worktree.
fn elsewhere(at: u64, session: &str) -> Body {
    let Body::Session(stop) = stopped(at, session) else {
        unreachable!()
    };
    Body::Session(event::Session {
        cwd: path("/work/other"),
        ..stop
    })
}

/// The same for the end of the session, after which no commit waits for it.
fn ended_elsewhere(at: u64, one: &str) -> Body {
    Body::Session(event::Session {
        cwd: path("/work/other"),
        ..session(at, one, Phase::End)
    })
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, "Not without its session"): the turn of a session ends and a commit comes, both in one round. The
// file of a sub-session is gone, or cannot be read. The round has looked at the family for the turn, and what the store has of it
// counts for the commit all the same.
#[test]
fn the_store_is_asked_about_a_family_that_was_captured_in_the_same_round() {
    let sub = "claude-code:one.sub";
    for is_gone in [true, false] {
        let mut world = a_session();
        world.write(ONE, &(header(ONE, None) + &moment(155)));
        let wrote = edit(95, "src/a.rs") + &moment(155);
        world.write(sub, &(header(sub, Some(ONE)) + &wrote));
        world.drain();
        assert_eq!(world.trees.len(), 2);

        match is_gone {
            true => drop(world.transcripts.remove(&transcript_of(sub))),
            false => drop(world.unreadable.insert(transcript_of(sub))),
        }
        world.add(4, stopped(156, ONE));
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.drain();
        assert!(!world.has_event(5) && world.has_event(4) != is_gone);
        let expected = "claude-code:one.sub assisted files:1";
        assert_eq!(world.links(), [expected], "{is_gone}");
    }
}

// REQ-CAPTURE-009, REQ-LINK-008 (ARCHITECTURE section 5.2, "Not without its session"): the store cannot be asked which sessions it has, so
// nobody knows what a decision would lack. The commit fails and is counted, and gets its link when the store answers. One that no
// session can have made needs no answer.
#[test]
fn a_commit_fails_when_the_store_cannot_be_asked() {
    for by_turn in [false, true] {
        let mut world = a_session();
        if !by_turn {
            world.drain();
        }
        world.worktrees.push("/work/other".to_string());
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        let alone = event::Commit {
            worktree: path("/work/other"),
            ..commit(101, &id(), &[])
        };
        world.add(6, Body::Commit(alone));
        world.is_store_silent = true;
        for tries in 1..3 {
            world.drain();
            assert!(world.has_event(5) && !world.has_event(6) && !world.has_event(1));
            assert_eq!((world.tries(&name(5)), world.links().len()), (tries, 0));
        }
        let of_link = |line: &&LogLine| line.operation == Operation::Link;
        let last = world.log.iter().rfind(of_link).unwrap();
        assert_eq!(last.kind, Kind::Git);
        world.is_store_silent = false;
        world.drain();
        assert!(world.queue.is_empty());
        assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
    }
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Decided again"): a commit waits for the second session of a line of four. The
// turn of the first one ends, and the last one is new. The transcript of the third cannot be used, so only the ledger says who
// started it. What is new is news for the commit all the same.
#[test]
fn news_goes_up_past_a_session_whose_file_cannot_be_read() {
    let line = [
        ONE,
        "claude-code:one.a",
        "claude-code:one.a.b",
        "claude-code:one.a.b.c",
    ];
    let mut world = World::new(200);
    world.worktrees.push("/work/other".to_string());
    for (n, one) in line.iter().enumerate() {
        let parent = n.checked_sub(1).map(|n| line[n]);
        let last = if n == 3 { 90 } else { 185 };
        world.write(one, &(header(one, parent) + &moment(last)));
    }
    world.add(1, elsewhere(185, ONE));
    // It has ended, so nothing but the last one is waited for.
    world.add(2, elsewhere(90, line[3]));
    world.made(&id(), 120, &[]);
    world.add(3, Body::Commit(commit(120, &id(), &[line[1]])));
    world.drain();
    assert!(world.has_event(3) && world.trees.len() == 4);

    world.unreadable.insert(transcript_of(line[2]));
    let text = world.transcripts[&transcript_of(line[3])].clone();
    world.write(line[3], &(text + &moment(155)));
    world.add(4, elsewhere(186, ONE));
    world.drain();
    // The turn waits for the file, and the commit has what it waited for.
    assert!(world.has_event(4) && !world.has_event(3));
}

// REQ-LINK-008 (ARCHITECTURE section 5.2, DECISIONS D82): the file of a sub-session is gone, and so is the one of the sub-session
// that started it. The store knows whom it belongs to and what it wrote, so the commit gets its link.
#[test]
fn a_sub_session_whose_file_is_gone_gets_its_link() {
    let (sub, deep) = ("claude-code:one.sub", "claude-code:one.sub.deep");
    let mut world = a_session();
    world.write(ONE, &(header(ONE, None) + &moment(155)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(155)));
    let wrote = edit(95, "src/a.rs") + &moment(155);
    world.write(deep, &(header(deep, Some(sub)) + &wrote));
    world.drain();
    assert_eq!(world.trees.len(), 3);

    for gone in [sub, deep] {
        world.transcripts.remove(&transcript_of(gone));
    }
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    let expected = "claude-code:one.sub.deep assisted files:1";
    assert_eq!(world.links(), [expected]);
}

// REQ-LINK-008 (DECISIONS D82, D88): the last capture is for what cannot be read. A sub-session is gone for the family of `ONE`, because
// the file of the one between them is gone, and it tells of itself. What it says now counts, and not what the store has from before.
#[test]
fn what_the_store_has_is_not_taken_for_what_a_file_says() {
    let (sub, deep) = ("claude-code:one.sub", "claude-code:one.sub.deep");
    let mut world = a_session();
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(90)));
    world.write(deep, &(header(deep, Some(sub)) + &moment(90)));
    world.drain();
    assert_eq!(world.trees.len(), 3);

    world.transcripts.remove(&transcript_of(sub));
    let text = world.transcripts[&transcript_of(deep)].clone();
    world.write(deep, &(text + &edit(95, "src/a.rs") + &moment(155)));
    world.add(4, stopped(156, deep));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.drain();
    let expected = "claude-code:one.sub.deep assisted files:1";
    assert_eq!(world.links(), [expected]);
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Decided again"): the same family, and the commit waits for the last one of
// it. The round that decides the commit from what the store has reads the file for another commit. That is news for the first.
#[test]
fn what_another_commit_reads_is_news_for_one_that_has_the_last_capture() {
    let (sub, deep) = ("claude-code:one.sub", "claude-code:one.sub.deep");
    let mut world = World::new(200);
    world.worktrees.push("/work/other".to_string());
    world.write(ONE, &(header(ONE, None) + &moment(185)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(185)));
    world.write(deep, &(header(deep, Some(sub)) + &moment(90)));
    world.add(1, Body::Session(session(185, ONE, Phase::End)));
    world.made(&id(), 120, &[]);
    let elsewhere = |at: u64| event::Commit {
        worktree: path("/work/other"),
        ..commit(at, &id(), &[deep])
    };
    world.add(2, Body::Commit(elsewhere(120)));
    world.drain();
    assert!(world.has_event(2) && world.trees.len() == 3);

    world.transcripts.remove(&transcript_of(sub));
    let text = world.transcripts[&transcript_of(deep)].clone();
    world.write(deep, &(text + &moment(155)));
    world.add(3, Body::Commit(commit(120, &id(), &[])));
    world.drain();
    assert_eq!(world.queue.len(), 0);
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Decided again"): the marker of a commit names a sub-session, and the commit
// waits for the one that this started, whose turn ended. The event of the main session has all three captured. What the last one says
// is news for the commit, which knows only the one in the middle.
#[test]
fn what_the_event_of_the_main_session_reads_is_news_for_those_in_the_middle() {
    let (sub, deep) = ("claude-code:one.sub", "claude-code:one.sub.deep");
    let mut world = World::new(200);
    world.worktrees.push("/work/other".to_string());
    world.write(ONE, &(header(ONE, None) + &moment(185)));
    world.write(sub, &(header(sub, Some(ONE)) + &moment(155)));
    world.write(deep, &(header(deep, Some(sub)) + &moment(90)));
    world.add(1, stopped(95, deep));
    world.made(&id(), 120, &[]);
    let elsewhere = event::Commit {
        worktree: path("/work/other"),
        ..commit(120, &id(), &[sub])
    };
    world.add(2, Body::Commit(elsewhere));
    world.drain();
    assert!(world.has_event(2));

    let text = world.transcripts[&transcript_of(deep)].clone();
    world.write(deep, &(text + &moment(155)));
    world.add(3, Body::Session(session(185, ONE, Phase::End)));
    world.drain();
    assert_eq!(world.queue.len(), 0);
}

// REQ-LINK-008 (ARCHITECTURE section 5.2): a commit was decided for the time being, and what it waited for is not known any more. No
// news can come of it, so the next drain decides the commit for good.
#[test]
fn a_commit_that_waits_for_nothing_is_decided() {
    let mut world = World::new(200);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.made(&id(), 100, &[]);
    world.add(5, Body::Commit(commit(100, &id(), &[])));
    world.drain();
    world.drain();
    assert!(world.has_event(5));

    world.states.clear();
    world.drain();
    assert!(world.queue.is_empty());
}

// REQ-PRIV-004, REQ-LINK-008: while capture is paused no event is tried, so nothing fails, and a commit waits with the session
// that the pause keeps from being read.
#[test]
fn a_commit_waits_for_what_the_pause_holds_back() {
    let one = "claude-code:one assisted files:1";
    let unread = |world: &mut World| {
        let place = (Directory::Sessions, key(ONE).id().clone());
        world.states.insert(place, Vec::new());
        world.unreadable.insert(key(ONE).id().as_str().to_string());
    };
    let nothing: fn(&mut World) = |_| {};
    for plant in [nothing, unread] {
        let mut world = with_commit(&[]);
        plant(&mut world);
        world.is_paused = true;
        for _ in 0..4 {
            let rounds = world.drain();
            assert!(world.has_event(1) && world.has_event(5) && world.log.is_empty());
            // It waits on purpose.
            assert!(rounds.iter().all(|round| !round.is_unread));
            assert!(world.links().is_empty() && world.reads.is_empty());
        }
        // Also when that takes longer than a commit waits.
        world.now += 2 * DAY;
        world.drain();
        assert!(world.has_event(5));
        world.is_paused = false;
        world.unreadable.clear();
        world.drain();
        assert!(world.queue.is_empty());
        assert_eq!(world.links(), [one]);
    }
    // What the pause does not hold back is decided.
    let mut world = a_session();
    world.drain();
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world.is_paused = true;
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.links(), [one]);
}

// REQ-CAPTURE-008, REQ-LINK-008: a session failed in the first round, and another one had no room there. The commit is
// decided in the second round, in which nobody looks at the first event any more.
#[test]
fn a_failure_of_an_earlier_round_holds_up_a_commit() {
    let mut world = with_commit(&[]);
    for (n, session) in [(2, TWO), (3, "claude-code:three")] {
        world.write(session, &(header(session, None) + &moment(150)));
        world.add(n, stopped(160, session));
    }
    world.missing.insert(transcript_of(ONE));
    world.room = Some(1);
    assert_eq!(world.drain().len(), 2);
    assert!(world.has_event(1) && world.has_event(5) && world.links().is_empty());
    assert!(!world.has_event(2) && !world.has_event(3));
    world.missing.clear();
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.links(), ["claude-code:one assisted files:1"]);
}

// REQ-NFR-008, REQ-LINK-008: when not all sessions are known, no commit is settled, however often it is tried, and the
// sessions with an event are captured all the same.
#[test]
fn no_commit_is_decided_without_all_the_states() {
    for (why, kind) in [
        (Unlisted::Failed, Kind::State),
        (Unlisted::TooMany, Kind::Limit),
    ] {
        let mut world = with_commit(&[]);
        world.unlisted = Some(why);
        for _ in 0..4 {
            assert!(world.drain()[0].is_unread);
        }
        assert!(world.has_event(5) && !world.has_event(1));
        assert!(world.links().is_empty() && world.set_aside.is_empty());
        assert_eq!(kinds(&world), [(Operation::Link, kind, 0, 0); 4]);
        world.unlisted = None;
        assert!(!world.drain()[0].is_unread);
        assert!(world.queue.is_empty());
        assert_eq!(world.links().len(), 1);
    }
}

// REQ-NFR-008 (ARCHITECTURE section 7.2): a file outside the folders of its agent is not read, and its event is set aside
// at once. One of a session that another one started is left out of the capture.
#[test]
fn a_transcript_outside_its_folders_is_set_aside() {
    let line = |session: &str| (Operation::Capture, Kind::Outside, key(session).id().clone());
    let lines = |world: &World| -> Vec<_> {
        let lines = world.log.iter();
        let of = |line: &LogLine| match &line.about {
            Some(About::Session(id)) => (line.operation, line.kind, id.clone()),
            other => panic!("{other:?}"),
        };
        lines.map(of).collect()
    };
    let mut world = a_session();
    world.outside.insert(transcript_of(ONE));
    let rounds = world.drain();
    assert_eq!(world.set_aside, [name(1).to_string()]);
    assert!(world.queue.is_empty() && world.reads.is_empty() && !rounds[0].is_unread);
    assert!(world.tried.is_empty());
    assert_eq!(lines(&world), [line(ONE)]);

    let mut world = a_session();
    world.write(TWO, &(header(TWO, Some(ONE)) + &moment(150)));
    world.outside.insert(transcript_of(TWO));
    world.drain();
    assert!(world.queue.is_empty() && world.set_aside.is_empty());
    assert_eq!(world.reads, [key(ONE)]);
    assert_eq!(lines(&world), [line(TWO)]);

    // The marker of a commit names a session that has such a file: the commit waits for another one.
    let mut world = with_commit(&[TWO]);
    world.write(TWO, &header(TWO, None));
    world.outside.insert(transcript_of(TWO));
    world.drain();
    assert!(world.has_event(5) && world.links().is_empty());
    assert_eq!(world.state(&key(TWO)), None);
    assert_eq!(lines(&world), [line(TWO)]);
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
        (String::new(), Some(Kind::Begun)),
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

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): a transcript that does not say yet of which session it is stops before
// every commit. While the session is open the commit waits for more, a day at most, and asks nothing until there is news.
#[test]
fn a_commit_waits_for_a_transcript_that_is_only_begun() {
    let whole = header(ONE, None) + &edit(90, "src/a.rs") + &moment(150);
    let begun = |text: &str| {
        let mut world = World::new(200);
        world.write(ONE, text);
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(1, stopped(95, ONE));
        world.add(5, Body::Commit(commit(101, &id(), &[])));
        world.drain();
        world
    };
    let half = &whole[..whole.find('\n').unwrap()];
    for text in ["", half] {
        let mut world = begun(text);
        assert_eq!(kinds(&world), [(Operation::Capture, Kind::Begun, 0, 0)]);
        assert!(!world.has_event(1) && world.has_event(5), "{text:?}");
        assert!(world.links().is_empty() && world.tried().is_decided(&name(5)));
        let reads = world.reads.len();
        world.drain();
        assert_eq!((world.reads.len(), world.log.len()), (reads, 1));

        // The agent has written on.
        world.write(ONE, &whole);
        world.add(7, stopped(150, ONE));
        world.drain();
        assert_eq!(world.links(), ["claude-code:one assisted files:1"]);

        // It never does.
        let mut world = begun(text);
        world.now += 2 * DAY;
        world.drain();
        assert!(world.queue.is_empty() && world.links().is_empty());

        // The session has ended, so nothing more comes.
        let mut world = with_commit(&[]);
        world.write(ONE, text);
        world.add(4, Body::Session(session(102, ONE, Phase::End)));
        world.drain();
        assert!(world.queue.is_empty(), "{text:?}");
    }
    // This is another file, whatever is written to it.
    assert!(begun(&header(TWO, None)).queue.is_empty());
}

// REQ-NFR-006, REQ-LINK-008: only a round that settles an event of the session says that its file is begun. One that looks at it again
// for a commit does not. What is wrong with a file for good is said as before.
#[test]
fn a_file_that_is_only_begun_is_said_for_its_own_event() {
    let looked_again = |one: &str| {
        let mut world = World::new(200);
        world.write(ONE, one);
        world.add(1, stopped(95, ONE));
        world.drain();
        let first = kinds(&world);
        world.log.clear();
        for n in 0..3 {
            let made = commit_id('b', n as usize);
            world.made(&made, 101 + n, &["src/a.rs"]);
            world.add(5 + n, Body::Commit(commit(101 + n, &made, &[])));
            world.drain();
        }
        (first, kinds(&world))
    };
    let line = |kind| (Operation::Capture, kind, 0, 0);
    assert_eq!(looked_again(""), (vec![line(Kind::Begun)], vec![]));
    let other = line(Kind::OtherSession);
    assert_eq!(
        looked_again(&header(TWO, None)),
        (vec![other], vec![other; 3])
    );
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
        (br#"{"events":{},"t":"tried","v":3}"#, false),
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
        others: BTreeSet::new(),
        replaced: Replacements::default(),
        news: BTreeSet::new(),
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
        .answer(&BTreeMap::new(), BTreeSet::new(), &BTreeMap::new())
        .answer(Ok(LookedAt::default()));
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

// REQ-CAPTURE-009, REQ-LINK-008 (ARCHITECTURE section 5.2, "Not without its session"): the round has looked at the session for its
// end, and the shell does not say what the store has of it. That is a failure of the question, and not a store without the session.
#[test]
fn a_family_without_its_answer_about_the_store_is_a_failure() {
    for is_answered in [true, false] {
        let begun = begin(Opening {
            files: vec![
                file(name(1), bytes(Body::Session(session(100, ONE, Phase::End)))),
                file(name(2), bytes(Body::Commit(commit(100, &id(), &[])))),
            ],
            carried: Carried::default(),
            others: BTreeSet::new(),
            replaced: Replacements::default(),
            news: BTreeSet::new(),
            tried: Ok(Parsed::Known(Tried::new())),
            now: time(101),
            is_paused: false,
            worktrees: vec![path(HERE)],
        });
        let family = Family::alone(Looked::Failed(Fault::Unreadable));
        let ledger = Ledger::new();
        let captured = begun
            .answer(BTreeMap::new())
            .answer([(key(ONE), family)].into());
        let matched = captured.answer(&ledger).answer(
            &[(name(2), Standing::Here)].into(),
            BTreeSet::new(),
            &BTreeMap::new(),
        );
        assert!(matched.asks_store() && matched.sessions().is_empty());
        let known: Vec<_> = matched
            .known()
            .iter()
            .map(|(ask, _)| ask.session.clone())
            .collect();
        assert_eq!(known, [key(ONE)]);
        let mut looked = LookedAt::default();
        if is_answered {
            looked.stored.insert(key(ONE), BTreeMap::new());
        }
        let (planned, _) = matched
            .answer(Ok(looked))
            .answer(&BTreeMap::new())
            .plan(None, &BTreeMap::new());
        let ended = planned.answer(Written::Whole).answer(&BTreeSet::new());
        assert_eq!(ended.kept, [name(1), name(2)]);
        let of_link = |line: &&LogLine| line.operation == Operation::Link;
        let kinds: Vec<_> = ended
            .log
            .iter()
            .filter(of_link)
            .map(|line| line.kind)
            .collect();
        let expected = if is_answered {
            Kind::Unreadable
        } else {
            Kind::Git
        };
        assert_eq!(kinds, [expected]);
    }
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
        (Kind::Begun, "begun"),
        (Kind::Limit, "limit"),
        (Kind::LeftOut, "left-out"),
        (Kind::Newer, "newer"),
        (Kind::Outside, "outside"),
        (Kind::Parts, "parts"),
        (Kind::Stalled, "stalled"),
    ];
    for (kind, word) in kinds {
        assert_eq!(kind.as_str(), word);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.3, DECISIONS D104): the file that a search found cannot be read. It is the
// file of the session all the same, so both commits of its worktree wait for it, whether their markers name it or not. No try is
// counted. When their day is over they are decided.
// model: Drain.NoEventIsLost (NamedByAnother)
#[test]
fn a_found_file_that_cannot_be_read_is_waited_for() {
    for is_read_again in [true, false] {
        let mut world = with_commit(&[ONE]);
        world.queue.remove(&name(1).to_string());
        let other = commit_id('b', 1);
        world.made(&other, 101, &["src/a.rs"]);
        world.add(6, Body::Commit(commit(101, &other, &[])));
        world.unreadable.insert(transcript_of(ONE));
        for _ in 0..4 {
            world.log.clear();
            world.drain();
            assert!(world.has_event(5) && world.has_event(6));
            assert_eq!((world.tries(&name(5)), world.tries(&name(6))), (0, 0));
            assert_eq!(
                kinds(&world),
                [(Operation::Capture, Kind::Unreadable, 0, 0)]
            );
        }
        // So nobody has to look for it again.
        assert!(world.state(&key(ONE)).unwrap().is_silent());
        if is_read_again {
            world.unreadable.clear();
        } else {
            world.now += 2 * DAY;
        }
        world.drain();
        assert!(world.queue.is_empty(), "{is_read_again}");
        let pair = world.ledger.pair(&other, &key(ONE));
        assert_eq!(!pair.links().is_empty(), is_read_again);
    }
}

// REQ-CAPTURE-008: a transcript that is not there fails no commit, and a line of the log says so. An open session can still
// write it, so the commit waits as for one that is behind.
#[test]
fn a_candidate_without_a_transcript_gives_a_line() {
    let mut world = with_commit(&[]);
    world.queue.remove(&name(1).to_string());
    world.add(1, Body::Session(session(80, ONE, Phase::Start)));
    world.transcripts.clear();
    world.drain();
    assert!(world.has_event(5) && world.links().is_empty());
    assert_eq!(kinds(&world), [(Operation::Capture, Kind::Missing, 0, 0)]);
    let mut late = world.clone();
    late.write(ONE, &(header(ONE, None) + &edit(90, "src/a.rs")));
    late.add(7, stopped(170, ONE));
    late.drain();
    assert_eq!(late.links(), ["claude-code:one assisted files:1"]);
    world.now += 2 * DAY;
    world.drain();
    assert!(world.queue.is_empty() && world.links().is_empty());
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
        (Looked::Excluded, "Excluded"),
        (Looked::Paused, "Paused"),
        (Looked::NoRoom, "NoRoom"),
        (Looked::Refused(Refused::TooLarge), "Refused(TooLarge)"),
        (Looked::Failed(Fault::Git), "Failed(Git)"),
    ];
    for (looked, shown) in cases {
        assert_eq!(format!("{looked:?}"), shown);
    }
}
