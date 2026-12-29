//! A commit whose marker names a session (DECISIONS D42): when it waits for that session, and when it does not.

use std::collections::BTreeSet;

use register_core::drain::{Carried, Fault, Kind, Operation, Standing};
use register_core::event::{self, Body, Pairs, Phase, Rewrite};
use register_core::record;

use crate::events::{
    DAY, HERE, ONE, TWO, commit, commit_id, key, name, path, session, time, transcript_of,
};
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

/// Two commits by `ONE` that one round takes: nobody is named by the first one (5), and the marker of the second one (6) names the
/// session. Nothing else tells of it.
fn two_of_one() -> World {
    let mut world = World::new(200);
    for (n, digit, markers) in [(5, 'a', &[][..]), (6, 'b', &[ONE])] {
        world.made(&commit_id(digit, 1), 101, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(101, &commit_id(digit, 1), markers)));
    }
    world.write(ONE, &transcript());
    world
}

/// Which of the two are linked to `ONE`.
fn linked(world: &World) -> [bool; 2] {
    ['a', 'b'].map(|digit| {
        let pair = world.ledger.pair(&commit_id(digit, 1), &key(ONE));
        !pair.links().is_empty()
    })
}

const ELSEWHERE: &str = "/work/other";

/// A round has room for one transcript, and that of a session that has ended takes it. The session has nothing to do with the commits.
fn takes_the_room(world: &mut World) {
    world.room = Some(1);
    world.write(TWO, &(header(TWO, None) + &moment(150)));
    let ended = event::Session {
        cwd: path("/work/third"),
        ..session(160, TWO, Phase::End)
    };
    world.worktrees.push("/work/third".to_string());
    world.add(1, Body::Session(ended));
}

/// A commit in another worktree.
fn commits_elsewhere(world: &mut World, n: u64, digit: char, markers: &[&str]) {
    if !world.worktrees.contains(&ELSEWHERE.to_string()) {
        world.worktrees.push(ELSEWHERE.to_string());
    }
    let id = commit_id(digit, 1);
    world.made(&id, 101, &[]);
    let made = event::Commit {
        worktree: path(ELSEWHERE),
        ..commit(101, &id, markers)
    };
    world.add(n, Body::Commit(made));
}

/// What the search of a round gives for `ONE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gives {
    /// A file that reaches past both commits.
    AFile,
    /// One that stops before them.
    AnEarlyFile,
    /// One for which the round has no room.
    NoRoom,
    /// One that nobody reads now, because capture is paused.
    APause,
    /// None that can be read, and a capture that reaches past the commits, or not so far.
    ACapture,
    AnEarlyCapture,
    /// None that can be read.
    AnUnreadableFile,
    /// The file is gone, and the store has it.
    TheStore,
    /// The same, and it was captured in another clone, so nobody knows where the session worked.
    TheStoreOfAnother,
    Nothing,
    AFileThatIsOnlyBegun,
    AFileOfAnotherSession,
    AFileOutside,
}

/// The two commits, and the search is to give that.
fn that_gives(gives: Gives) -> World {
    let mut world = two_of_one();
    if matches!(
        gives,
        Gives::ACapture | Gives::AnEarlyCapture | Gives::TheStore | Gives::TheStoreOfAnother
    ) {
        // What `import` leaves, as above.
        let mut other = World::new(160);
        let text = match gives {
            Gives::AnEarlyCapture => before(),
            _ => transcript(),
        };
        other.write(ONE, &text);
        other.add(1, stopped(160, ONE));
        other.drain();
        (world.ledger, world.trees, world.states) = (other.ledger, other.trees, other.states);
        let mut states = std::mem::take(&mut world.states);
        states.retain(|(directory, _), _| {
            directory.as_str() != "sessions" && gives != Gives::TheStoreOfAnother
        });
        world.states = states;
    }
    match gives {
        Gives::AFile => {}
        Gives::AnEarlyFile => world.write(ONE, &before()),
        Gives::NoRoom => {
            // A session has it, and what the first commit needs is something else.
            takes_the_room(&mut world);
            commits_elsewhere(&mut world, 4, 'c', &[]);
        }
        Gives::APause => world.is_paused = true,
        Gives::ACapture | Gives::AnEarlyCapture | Gives::AnUnreadableFile => {
            world.unreadable.insert(transcript_of(ONE));
        }
        Gives::TheStore | Gives::TheStoreOfAnother | Gives::Nothing => world.transcripts.clear(),
        Gives::AFileThatIsOnlyBegun => world.write(ONE, ""),
        Gives::AFileOfAnotherSession => world.write(ONE, &header(TWO, None)),
        Gives::AFileOutside => {
            world.outside.insert(transcript_of(ONE));
        }
    }
    world
}

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE section 5.3, DECISIONS D42, D102): what the search of a round finds counts for every
// commit of the round, as if an event had named the session, and not only for the one whose marker names it. So it is also when
// the file cannot be read: then both wait. What is not the file of the session counts for nobody, and only the commit that
// names it waits. No try is counted in any case.
// model: Drain.NoLinkIsOverlooked, Drain.NoEventIsLost, Drain.OnlyFailuresCount (NamedAtOnce, NamedByAnother, NamedNoRoom, NamedPaused)
#[test]
fn what_a_marker_finds_counts_for_every_commit_of_the_round() {
    const BOTH: [bool; 2] = [true, true];
    const NONE: [bool; 2] = [false, false];
    const NAMED: [bool; 2] = [false, true];
    // Which of the two the first round leaves, and which it links.
    for (gives, left, now) in [
        (Gives::AFile, NONE, BOTH),
        (Gives::AnEarlyFile, BOTH, BOTH),
        (Gives::NoRoom, BOTH, NONE),
        (Gives::APause, BOTH, NONE),
        (Gives::ACapture, NONE, BOTH),
        (Gives::AnEarlyCapture, BOTH, BOTH),
        (Gives::AnUnreadableFile, BOTH, NAMED),
        (Gives::TheStore, NONE, BOTH),
        (Gives::TheStoreOfAnother, NONE, NAMED),
        (Gives::Nothing, NAMED, NONE),
        (Gives::AFileThatIsOnlyBegun, NAMED, NONE),
        (Gives::AFileOfAnotherSession, NAMED, NONE),
        (Gives::AFileOutside, NAMED, NONE),
    ] {
        let mut world = that_gives(gives);
        let round = world.round(Carried::default());
        assert_eq!([5, 6].map(|n| world.has_event(n)), left, "{gives:?}");
        assert_eq!(linked(&world), now, "{gives:?}");
        assert_eq!(round.more, gives == Gives::NoRoom, "{gives:?}");
        assert!(world.set_aside.is_empty());
        for n in [5, 6] {
            assert_eq!(world.tries(&name(n)), 0, "{gives:?}");
        }
        if left != BOTH {
            continue;
        }
        // Then all is well, and the session says so.
        world.is_paused = false;
        world.unreadable.clear();
        world.write(ONE, &transcript());
        world.round(round.carried);
        if world.queue.len() > 1 {
            world.add(7, stopped(170, ONE));
            world.drain();
        }
        assert!(world.queue.is_empty(), "{gives:?}");
        assert_eq!(linked(&world), BOTH, "{gives:?}");
    }
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE sections 5.1 and 5.3, DECISIONS D102): in each round one commit has its transcripts read
// whatever the room is, the first that no round has judged. A session that the marker of any commit in its worktree finds can have made
// it, so that transcript is one of them.
// model: Drain.NoEventIsHeldUp (NamedTwice)
#[test]
fn the_first_commit_has_a_found_transcript_read_too() {
    let nameless = |world: &mut World| {
        world.made(&commit_id('a', 1), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &commit_id('a', 1), &[])));
    };
    let named = |world: &mut World, n| {
        world.made(&commit_id('b', 1), 101, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(101, &commit_id('b', 1), &[ONE])));
    };
    let a_world = || {
        let mut world = World::new(200);
        world.write(ONE, &transcript());
        takes_the_room(&mut world);
        world
    };

    // The marker is that of a commit in the same worktree.
    let mut world = a_world();
    nameless(&mut world);
    named(&mut world, 6);
    world.round(Carried::default());
    assert!(world.reads.contains(&key(ONE)) && world.queue.is_empty());
    assert_eq!(linked(&world), [true, true]);

    // It is that of a commit in another one.
    let mut world = a_world();
    nameless(&mut world);
    commits_elsewhere(&mut world, 6, 'c', &[ONE]);
    let round = world.round(Carried::default());
    assert!(!world.reads.contains(&key(ONE)));
    assert_eq!((round.kept, round.more), (vec![name(6)], true));

    // There is one in either worktree, that in the other one before.
    let mut world = a_world();
    nameless(&mut world);
    commits_elsewhere(&mut world, 6, 'c', &[ONE]);
    named(&mut world, 7);
    world.round(Carried::default());
    assert!(world.reads.contains(&key(ONE)) && world.queue.is_empty());
    assert_eq!(linked(&world), [true, true]);

    // A round has judged the first commit, which waits for a session. That one has news and the room when the others come.
    let three = "claude-code:three";
    let mut world = World::new(200);
    world.write(ONE, &transcript());
    world.room = Some(1);
    commits_elsewhere(&mut world, 4, 'c', &[]);
    world.write(three, &(header(three, None) + &moment(80)));
    let told = |at, phase| {
        Body::Session(event::Session {
            cwd: path(ELSEWHERE),
            ..session(at, three, phase)
        })
    };
    world.add(2, told(80, Phase::Start));
    let carried = world.round(Carried::default()).carried;
    assert!(world.tried().is_decided(&name(4)));
    world.write(three, &(header(three, None) + &moment(80) + &moment(90)));
    world.add(3, told(90, Phase::Stop));
    nameless(&mut world);
    named(&mut world, 6);
    world.reads.clear();
    world.round(carried);
    assert_eq!(world.reads, [three, ONE].map(key));
    assert_eq!(linked(&world), [true, true]);
    assert!(world.has_event(4) && world.queue.len() == 1);
}

/// How `a_commit_stays_while_its_session_has_no_state_file` lets a round know of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Knows {
    /// It searches for the file.
    ByItsSearch,
    /// An earlier round of the turn did, and had no room for the commit.
    FromAnEarlierRound,
    /// An event tells of the session as well.
    ByAnEvent,
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D102): the state file of the session that the marker names
// cannot be written, and there was none before. Perhaps nothing else tells of the session, so the commit stays, although it has
// its link. No try is counted, `tried` does not name it among the decided, and a reader says that something waits. The next turn
// looks for the file again, and so the next commit of the session has its link too.
// model: Drain.NoEventLeavesUnfolded, Drain.QuietQueueIsDecided (NamedByAnother, NamedEver, Recreated)
#[test]
fn a_commit_stays_while_its_session_has_no_state_file() {
    for knows in [
        Knows::ByItsSearch,
        Knows::FromAnEarlierRound,
        Knows::ByAnEvent,
    ] {
        for ever in [false, true] {
            let what = format!("{knows:?}, {ever}");
            let mut world = World::new(200);
            world.write(ONE, &transcript());
            world.made(&id(), 101, &["src/a.rs"]);
            world.add(6, Body::Commit(commit(101, &id(), &[ONE])));
            world.fail_states(&[ONE], true);
            let mut carried = Carried::default();
            match knows {
                Knows::ByItsSearch => {}
                Knows::FromAnEarlierRound => {
                    takes_the_room(&mut world);
                    commits_elsewhere(&mut world, 5, 'c', &[]);
                    let round = world.round(carried);
                    assert!(round.more && world.links().is_empty(), "{what}");
                    carried = round.carried;
                    world.room = None;
                }
                Knows::ByAnEvent => world.add(1, Body::Session(session(100, ONE, Phase::Start))),
            }
            let round = world.round(carried);
            assert!(world.has_event(6), "{what}");
            assert!(round.kept.contains(&name(6)) && round.is_unread, "{what}");
            assert!(round.carried.is_done(&name(6)), "{what}");
            assert_eq!(world.tries(&name(6)), 0, "{what}");
            assert!(!world.tried.is_empty() || !round.carried.is_waiting(&name(6)));
            assert!(
                world.tried.is_empty() || !world.tried().is_decided(&name(6)),
                "{what}"
            );
            // What can be done is done, and the log has one line for the session in a drain.
            assert_eq!(world.links(), [LINK], "{what}");
            let state = (Operation::Write, Kind::State, 0, 0);
            assert_eq!(kinds(&world), [state], "{what}");
            // A later round of the turn has nothing to do with it, and the next turn finds the session again.
            if !ever {
                world.fail_states(&[ONE], false);
            }
            let next = round.carried.for_next_turn(|_| true);
            let ended = world.round(next);
            assert_eq!(world.has_event(6), ever, "{what}");
            assert_eq!(world.state(&key(ONE)).is_none(), ever, "{what}");
            assert_eq!(ended.is_unread, ever, "{what}");
            // One more commit of the session, whose marker names nobody.
            world.made(&commit_id('b', 1), 120, &["src/a.rs"]);
            world.add(8, Body::Commit(commit(120, &commit_id('b', 1), &[])));
            world.drain();
            assert_eq!(linked(&world), [true, true], "{what}");
            assert!(!world.has_event(8), "{what}");
            world.fail_states(&[ONE], false);
            assert!(!world.drain().last().unwrap().is_unread, "{what}");
            assert!(world.queue.is_empty(), "{what}");
        }
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (DECISIONS D102): two more commits name such a session. The one that nothing reaches any more is
// dropped all the same. The one that is decided while capture is paused, because the store has all of the session, stays, and the log
// says why.
#[test]
fn a_commit_stays_for_a_state_file_only_when_it_is_decided() {
    let mut world = two_of_one();
    world.made(&commit_id('c', 1), 101, &[]);
    world.commits.get_mut(&commit_id('c', 1)).unwrap().standing = Standing::Unreached;
    world.add(7, Body::Commit(commit(101, &commit_id('c', 1), &[ONE])));
    world.fail_states(&[ONE], true);
    // The first drain notes it, and one that comes a minute later drops it.
    world.drain();
    assert!(world.has_event(7));
    world.now += 61;
    world.drain();
    let left = [5, 6, 7].map(|n| world.has_event(n));
    assert_eq!(left, [false, true, false]);

    let mut world = that_gives(Gives::TheStore);
    world.is_paused = true;
    world.fail_states(&[ONE], true);
    assert!(world.drain().last().unwrap().is_unread);
    assert_eq!(linked(&world), [true, true]);
    assert_eq!([5, 6].map(|n| world.has_event(n)), [false, true]);
    assert_eq!(kinds(&world), [(Operation::Write, Kind::State, 0, 0)]);
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D102): somebody amends such a commit while it stays. Its
// `rewrite` event, and the one that leads on from there, wait with it. Without them nothing reaches the old commit, and it would
// be dropped after its minute, and with it the only one that knows the session.
// model: Drain.NoEventIsLost (NamedAmend)
#[test]
fn a_rewrite_waits_with_a_commit_that_stays() {
    let amended = |at, old, new| {
        Body::Rewrite(Rewrite {
            at: time(at),
            worktree: path(HERE),
            how: record::Rewrite::Amend,
            pairs: Pairs::new(vec![(commit_id('a', old), commit_id('a', new))]).unwrap(),
        })
    };
    // Whether the pairs are there when a drain first sees the commit.
    for at_once in [true, false] {
        let mut world = World::new(102);
        world.write(ONE, &transcript());
        for n in 0..3 {
            world.made(&commit_id('a', n), 101, &["src/a.rs"]);
        }
        world.add(6, Body::Commit(commit(101, &commit_id('a', 0), &[ONE])));
        world.fail_states(&[ONE], true);
        if !at_once {
            world.drain();
        }
        for n in 0..2 {
            let old = world.commits.get_mut(&commit_id('a', n)).unwrap();
            old.standing = Standing::Unreached;
            world.add(7 + n as u64, amended(103, n, n + 1));
        }
        for _ in 0..3 {
            world.now += 120;
            let ended = world.drain().pop().unwrap();
            let kept: BTreeSet<_> = ended.kept.into_iter().collect();
            assert_eq!(kept, BTreeSet::from([6, 7, 8].map(name)), "{at_once}");
            assert!(ended.is_unread, "{at_once}");
            assert!([6, 7, 8].iter().all(|n| world.tries(&name(*n)) == 0));
        }
        world.fail_states(&[ONE], false);
        world.drain();
        assert!(world.queue.is_empty(), "{at_once}");
        assert!(world.state(&key(ONE)).is_some());
        let last = world.ledger.pair(&commit_id('a', 2), &key(ONE));
        assert!(!last.links().is_empty(), "{at_once}");
    }
}

// REQ-CAPTURE-008 (DECISIONS D102): a `rewrite` event that fails is counted and set aside like any other, also when it leads on from
// such a commit.
#[test]
fn a_rewrite_that_fails_does_not_wait_with_the_commit() {
    let mut world = World::new(200);
    world.write(ONE, &transcript());
    for n in 0..2 {
        world.made(&commit_id('a', n), 101, &["src/a.rs"]);
    }
    let new = world.commits.get_mut(&commit_id('a', 1)).unwrap();
    new.standing = Standing::Failed(Fault::Unreadable);
    world.fail_states(&[ONE], true);
    world.add(6, Body::Commit(commit(101, &commit_id('a', 0), &[ONE])));
    let rewrite = Rewrite {
        at: time(103),
        worktree: path(HERE),
        how: record::Rewrite::Amend,
        pairs: Pairs::new(vec![(commit_id('a', 0), commit_id('a', 1))]).unwrap(),
    };
    world.add(7, Body::Rewrite(rewrite));
    for tries in 1..=3 {
        world.drain();
        assert!(world.has_event(6), "{tries}");
        assert_eq!(world.has_event(7), tries < 3, "{tries}");
        let counted = world.tries(&name(7));
        assert_eq!(counted, if tries < 3 { tries } else { 0 });
    }
    assert!(world.set_aside.contains(&name(7).to_string()));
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

// REQ-PRIV-004: a file that the marker leads to is not read while capture is paused, so the commit waits for the end of that. While it
// does nobody hears that the state of the session cannot be written.
#[test]
fn a_named_session_waits_for_the_end_of_a_pause() {
    for fails in [false, true] {
        let mut world = World::new(200);
        world.write(ONE, &transcript());
        world.made(&id(), 101, &["src/a.rs"]);
        world.add(5, Body::Commit(commit(101, &id(), &[ONE])));
        world.is_paused = true;
        world.fail_states(&[ONE], fails);
        assert!(!world.drain().last().unwrap().is_unread, "{fails}");
        assert!(world.has_event(5) && world.reads.is_empty() && world.links().is_empty());
        assert_eq!(kinds(&world), [], "{fails}");
        world.is_paused = false;
        world.fail_states(&[ONE], false);
        world.drain();
        assert_eq!(world.links(), [LINK]);
        assert_eq!(kinds(&world), [], "{fails}");
    }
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
