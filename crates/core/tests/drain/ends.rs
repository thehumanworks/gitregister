//! A drain ends, and every event is decided by some drain (ARCHITECTURE section 5.1, "A drain ends").

use register_core::drain::{Carried, Kind, Operation};
use register_core::event::{self, Body, Phase};
use register_core::ids::CommitId;

use crate::events::{HERE, ONE, TWO, commit, commit_id, key, name, path, session, transcript_of};
use crate::format::{header, moment};
use crate::round::{kinds, stopped};
use crate::world::World;

const OTHER: &str = "/work/other";
/// A session that is idle, and one that works in the other worktree.
const IDLE: &str = "claude-code:idle";
const THREE: &str = "codex:three";

fn made(number: usize) -> CommitId {
    commit_id('a', number)
}

/// Queues a commit as the event of the same number.
fn commits(world: &mut World, number: u64, at: u64, worktree: &str, markers: &[&str]) {
    let id = made(usize::try_from(number).unwrap());
    world.made(&id, at, &[]);
    let event = event::Commit {
        worktree: path(worktree),
        ..commit(at, &id, markers)
    };
    world.add(number, Body::Commit(event));
}

/// Queues the start of a session.
fn began(world: &mut World, number: u64, at: u64, one: &str, cwd: &str) {
    let event = event::Session {
        cwd: path(cwd),
        ..session(at, one, Phase::Start)
    };
    world.add(number, Body::Session(event));
}

fn grow(world: &mut World, one: &str, line: &str) {
    *world.transcripts.get_mut(&transcript_of(one)).unwrap() += line;
}

/// The numbers of the events that are left.
fn left(world: &World) -> Vec<u64> {
    (1..40).filter(|number| world.has_event(*number)).collect()
}

fn is_linked(world: &World, number: usize, one: &str) -> bool {
    !world
        .ledger
        .pair(&made(number), &key(one))
        .links()
        .is_empty()
}

/// Nothing fails. An idle session stopped before a commit of a person, which waits for it. `ONE` was captured once and has
/// grown since, and no event tells of that. Its next commit is in another worktree, where a session has just begun, and a
/// round has room for one transcript.
fn two_worktrees() -> World {
    let mut world = World::new(200);
    world.worktrees.push(OTHER.to_string());
    world.write(IDLE, &(header(IDLE, None) + &moment(90)));
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    began(&mut world, 1, 80, IDLE, HERE);
    world.add(2, stopped(91, IDLE));
    began(&mut world, 3, 80, ONE, HERE);
    commits(&mut world, 10, 100, HERE, &[ONE]);
    world.drain();
    grow(&mut world, ONE, &moment(105));
    grow(&mut world, IDLE, &moment(105));
    world.add(4, stopped(110, IDLE));
    world.drain();
    assert_eq!(left(&world), [0; 0]);
    commits(&mut world, 11, 130, HERE, &[]);
    world.drain();
    assert_eq!(left(&world), [11]);
    grow(&mut world, ONE, &moment(149));
    world.write(THREE, &(header(THREE, None) + &moment(140)));
    began(&mut world, 5, 140, THREE, OTHER);
    commits(&mut world, 12, 150, OTHER, &[ONE]);
    world.room = Some(1);
    world
}

// REQ-CAPTURE-008, REQ-LINK-008: the shape in which the program went round without end, with nothing that fails.
#[test]
fn a_commit_that_waits_does_not_hold_up_a_commit_in_another_worktree() {
    let mut world = two_worktrees();
    world.drain();
    // The person's commit still waits for the idle session, and the other for the one that has just begun.
    assert!(is_linked(&world, 12, ONE));
    assert_eq!(left(&world), [11, 12]);
    assert_eq!(world.log, []);
    let mut in_turns = two_worktrees();
    in_turns.drain_in_turns();
    assert_eq!(in_turns.links(), world.links());
    assert_eq!((in_turns.queue, in_turns.log), (world.queue, world.log));
}

/// The smallest case that the generator found: the files of the state cannot be written, the first commit names a session
/// that was captured and has no state, and the second one names another. A round has room for one transcript.
fn states_that_fail() -> World {
    let mut world = World::new(200);
    world.write(THREE, &(header(THREE, None) + &moment(90)));
    world.add(1, stopped(95, THREE));
    world.drain();
    world
        .states
        .retain(|(directory, _), _| directory.as_str() == "captured");
    world.ledger = Default::default();
    world.trees.clear();
    world.write(THREE, &header(THREE, None));
    world.write(ONE, &header(ONE, None));
    commits(&mut world, 11, 100, HERE, &[THREE]);
    commits(&mut world, 13, 160, HERE, &[ONE]);
    world.fail_states(&[ONE, THREE], true);
    (world.cache_fails, world.room) = (true, Some(1));
    world
}

// REQ-CAPTURE-008: the drain ends also when nothing can be written down, and both commits have their links.
#[test]
fn a_drain_whose_states_cannot_be_written_ends() {
    let mut world = states_that_fail();
    world.drain();
    assert!(is_linked(&world, 11, THREE) && is_linked(&world, 13, ONE));
}

/// A session whose event asks for a capture, with others that it started. A round has room for one transcript.
fn family(subs: usize) -> (World, Vec<String>) {
    let mut world = World::new(200);
    world.room = Some(1);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    let all: Vec<String> = (0..subs).map(|n| format!("{ONE}.{n}")).collect();
    for one in &all {
        world.write(one, &(header(one, Some(ONE)) + &moment(95)));
    }
    world.add(1, stopped(100, ONE));
    (world, all)
}

const STALLED: (Operation, Kind, u64, u64) = (Operation::Queue, Kind::Stalled, 1, 0);

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1): an agent and its sub-agent write to their transcripts each time that a round reads one,
// and a round has room for one. The drain ends after the round that stored the session a second time, and the event waits without a
// count. When they are quiet the next drain does it.
// model: Drain.ADrainEnds, Drain.ADrainIsBounded
#[test]
fn a_transcript_that_grows_in_every_round_does_not_keep_the_drain_going() {
    let (mut world, subs) = family(1);
    world.growing.insert(transcript_of(ONE));
    world.growing.insert(transcript_of(&subs[0]));
    let before = world.clone();
    let rounds = world.drain();
    // The second round is that of the sub-agent, for which the first one had no room.
    assert_eq!(world.reads, [key(ONE), key(&subs[0]), key(ONE)]);
    assert_eq!(rounds.len(), 3);
    let last = &rounds[2];
    assert!(last.is_stalled && last.is_unread && !last.more);
    assert!(!rounds[0].is_stalled && !rounds[0].is_unread);
    assert_eq!(kinds(&world), [STALLED]);
    assert!(world.has_event(1) && world.tries(&name(1)) == 0);
    assert_eq!(world.trees[&key(ONE)].len(), 1);

    // One that gives way after each round is one drain for this.
    let mut in_turns = before;
    in_turns.drain_in_turns();
    assert_eq!((in_turns.reads.len(), kinds(&in_turns)), (3, vec![STALLED]));

    world.growing.clear();
    world.drain();
    assert!(world.queue.is_empty() && world.trees.contains_key(&key(&subs[0])));
}

// REQ-CAPTURE-008, REQ-LINK-008: the same with two commits that the session made in two worktrees. Each of them is judged
// once and has its link.
#[test]
fn commits_of_a_transcript_that_grows_are_judged_in_one_drain() {
    let mut world = World::new(200);
    world.worktrees.push(OTHER.to_string());
    world.room = Some(1);
    for (n, one, cwd) in [(1, ONE, HERE), (2, TWO, HERE), (3, THREE, OTHER)] {
        world.write(one, &(header(one, None) + &moment(90)));
        began(&mut world, n, 80, one, cwd);
    }
    commits(&mut world, 11, 100, HERE, &[ONE]);
    commits(&mut world, 12, 101, OTHER, &[ONE]);
    world.growing.insert(transcript_of(ONE));
    let mut in_turns = world.clone();
    let rounds = world.drain();
    assert!(rounds.len() <= 5, "{}", rounds.len());
    in_turns.drain_in_turns();
    for world in [world, in_turns] {
        assert!(is_linked(&world, 11, ONE) && is_linked(&world, 12, ONE));
    }
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: the store has all of a family, and nothing says so, as when the user has named secrets. A
// round that finds a transcript as it was has settled something too, or the drain would end before the last of them, and
// each one after it at the same place.
#[test]
fn what_the_store_has_already_does_not_end_the_drain() {
    let (mut world, _) = family(4);
    world.has_secrets = true;
    world.drain();
    assert!(world.queue.is_empty());
    world.add(2, stopped(101, ONE));
    world.reads.clear();
    assert_eq!(world.drain().len(), 5);
    assert_eq!(world.reads.len(), 5);
    assert!(world.queue.is_empty() && world.log.is_empty());
}

/// A commit that waits because the transcript of `ONE` stops before it. The marker names that session, which is silent.
fn waiting() -> World {
    let mut world = World::new(200);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    began(&mut world, 1, 80, ONE, HERE);
    commits(&mut world, 11, 100, HERE, &[ONE]);
    world.drain();
    assert_eq!(left(&world), [11]);
    world
}

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): that a transcript changed is news once in a drain. What the agent
// writes after a round in which the commit waited is read by the next drain, also when this one gives way in between.
#[test]
fn news_from_the_disk_counts_once_in_a_drain() {
    for gives_way in [false, true] {
        // There is news from the start, or none.
        for is_judged in [false, true] {
            let mut world = waiting();
            if is_judged {
                grow(&mut world, ONE, &moment(95));
            }
            world.reads.clear();
            let mut carried = world.round(Carried::default()).carried;
            assert_eq!(world.reads.len(), usize::from(is_judged));
            for at in [96, 97] {
                if gives_way {
                    carried = carried.for_next_turn(|_| true);
                }
                grow(&mut world, ONE, &moment(at));
                world.reads.clear();
                let ended = world.round(carried);
                assert_eq!((world.reads.len(), ended.more), (0, false));
                carried = ended.carried;
            }
            grow(&mut world, ONE, &moment(150));
            // An event tells of it, and that counts.
            let mut told = world.clone();
            told.add(2, stopped(151, ONE));
            told.round(carried);
            assert_eq!(left(&told), [0; 0]);
            world.drain();
            assert_eq!((world.reads.len(), left(&world)), (1, vec![]));
        }
    }
}

// REQ-LINK-008, REQ-CAPTURE-008: the commit of a person reads a transcript that it is not linked to and that nobody stores.
// Then a commit comes that names a session of which nobody told, and the next round stores that. So the first commit is judged
// again. The third one, which no round has judged yet, comes before it then, or that round would settle nothing.
#[test]
fn a_commit_that_is_judged_again_does_not_take_the_room() {
    let mut world = World::new(200);
    world.worktrees.push(OTHER.to_string());
    world.room = Some(1);
    for one in [ONE, TWO, THREE] {
        world.write(one, &(header(one, None) + &moment(90)));
    }
    began(&mut world, 1, 80, ONE, HERE);
    began(&mut world, 3, 80, THREE, OTHER);
    commits(&mut world, 11, 102, HERE, &[]);
    commits(&mut world, 13, 102, OTHER, &[]);
    let first = world.round(Carried::default());
    assert!(first.more && world.tried().is_decided(&name(11)));
    assert!(!world.tried().is_decided(&name(13)));
    commits(&mut world, 12, 101, HERE, &[TWO]);
    let second = world.round(first.carried);
    assert!(is_linked(&world, 12, TWO) && !world.tried().is_decided(&name(11)));
    assert!(!world.tried().is_decided(&name(13)));
    let third = world.round(second.carried);
    let decided = [11, 12, 13].map(|n| world.tried().is_decided(&name(n)));
    assert_eq!((third.more, decided), (false, [true; 3]));
    assert_eq!(kinds(&world), []);
}

/// `ONE` has grown and nobody told of it. A round read it for the commit of a person, which is not linked to it and waits for
/// the idle session. So the store does not have the transcript.
fn judged_again() -> (World, Carried) {
    let mut world = two_worktrees();
    let text = grown(&world, ONE);
    world.queue.remove(&name(12).to_string());
    commits(&mut world, 15, 148, HERE, &[]);
    world.reads.clear();
    let ended = world.round(Carried::default());
    assert!(!ended.more && world.reads.contains(&key(ONE)));
    assert_eq!(grown(&world, ONE), text);
    (world, ended.carried)
}

fn grown(world: &World, one: &str) -> String {
    world.transcripts[&transcript_of(one)].clone()
}

// REQ-LINK-008, REQ-NFR-004: what the drain has read of a transcript is enough to judge a commit that is not linked to it. It
// is not read once more, and the commit does not wait for a round that has room for it.
#[test]
fn what_was_read_before_is_enough_for_a_commit_without_a_link() {
    let (mut world, carried) = judged_again();
    commits(&mut world, 13, 150, OTHER, &[]);
    commits(&mut world, 14, 151, HERE, &[]);
    world.reads.clear();
    let ended = world.round(carried);
    // The first of them has the room.
    assert_eq!(world.reads, [key(THREE)]);
    assert!(!ended.more && ended.kept.contains(&name(14)));
    assert!(world.tried().is_decided(&name(13)) && world.tried().is_decided(&name(14)));
}

// REQ-CAPTURE-001, REQ-LINK-008: when the commit is linked to the session, the store has to have the transcript, and what was
// read of it before is not enough. The next round has room for it.
#[test]
fn what_was_read_before_is_not_enough_for_a_link() {
    let (mut world, carried) = judged_again();
    commits(&mut world, 13, 150, OTHER, &[]);
    commits(&mut world, 14, 151, HERE, &[ONE]);
    world.reads.clear();
    let ended = world.round(carried);
    assert!(ended.more && !is_linked(&world, 14, ONE));
    world.round(ended.carried);
    assert!(is_linked(&world, 14, ONE));
    assert_eq!(world.reads, [key(THREE), key(ONE)]);
    let text = grown(&world, ONE);
    let mut stored = world.trees[&key(ONE)].values();
    assert!(stored.any(|(_, transcript)| transcript == text.as_bytes()));
}

// REQ-CAPTURE-001: nor is it for an event of the session, which asks for a capture.
#[test]
fn what_was_read_before_is_not_enough_for_a_capture() {
    let (mut world, carried) = judged_again();
    world.write(THREE, &(header(THREE, None) + &moment(160)));
    // The first by its key has the room. The other one has it as well, because a commit that no round has judged needs it, and it
    // is read once more.
    world.write(IDLE, &(header(IDLE, None) + &moment(160)));
    world.add(20, stopped(160, IDLE));
    world.add(21, stopped(160, ONE));
    world.reads.clear();
    let ended = world.round(carried);
    assert!(!ended.more && !world.has_event(20) && !world.has_event(21));
    assert_eq!(world.reads, [key(IDLE), key(ONE)]);
    let text = grown(&world, ONE);
    let mut stored = world.trees[&key(ONE)].values();
    assert!(stored.any(|(_, transcript)| transcript == text.as_bytes()));
}

// REQ-CAPTURE-009 (ARCHITECTURE section 5.1, "A drain ends", DECISIONS D92): a transcript that could not be read had no room in that
// round, because nobody has seen what it says. When it can be read in the next one it comes before that of an agent that writes on.
#[test]
fn a_transcript_that_failed_comes_before_one_that_was_read() {
    let mut world = World::new(200);
    world.room = Some(1);
    for (n, one) in [(1, ONE), (2, TWO)] {
        world.write(one, &(header(one, None) + &moment(90)));
        world.add(n, stopped(100, one));
    }
    world.unreadable.insert(transcript_of(TWO));
    let ended = world.round(Carried::default());
    assert_eq!((left(&world), &world.reads[..]), (vec![2], &[key(ONE)][..]));

    world.unreadable.clear();
    for (n, one) in [(3, ONE), (4, TWO)] {
        grow(&mut world, one, &moment(110));
        world.add(n, stopped(110, one));
    }
    world.round(ended.carried);
    assert_eq!(world.reads, [key(ONE), key(TWO)]);
    assert_eq!(left(&world), [2, 3]);
}

// model: SessionEvidence.OnlyKnownChildEnds and SessionEvidence.EveryCaseIsDecided.
// A marker found the child, but its hook only told the parent. Only a later parent End can close it.
#[test]
fn a_parent_end_closes_an_older_child() {
    let child = "claude-code:one.sub";
    for (ended, when, is_closed) in [(ONE, 120, true), (ONE, 80, false), (TWO, 120, false)] {
        let mut world = World::new(200);
        world.write(ended, &(header(ended, None) + &moment(when)));
        world.write(child, &(header(child, Some(ONE)) + &moment(95)));
        commits(&mut world, 1, 100, HERE, &[child]);
        world.drain();
        assert_eq!(world.state(&key(child)).unwrap().phase(), Phase::Start);
        world.add(2, Body::Session(session(when, ended, Phase::End)));
        commits(&mut world, 3, 140, HERE, &[]);
        world.drain();
        let state = world.state(&key(child)).unwrap();
        assert_eq!(!state.is_open(), is_closed, "{ended} {when}");
        if is_closed {
            assert!(!world.has_event(3));
        }
    }
}

// A child purged after the hook checked its file cannot come back, even when its transcript is still there.
#[test]
fn a_child_end_without_its_state_is_settled_without_a_capture() {
    let mut world = World::new(200);
    let child = "claude-code:one.sub";
    world.write(child, &(header(child, Some(ONE)) + &moment(95)));
    world.add(1, Body::Session(session(100, child, Phase::ChildEnd)));
    world.drain();
    assert!(!world.has_event(1));
    assert!(world.state(&key(child)).is_none() && world.reads.is_empty());
}

// model: SessionEvidence.OnlyDirectEvidence and NoAdditionalScope. No hook ran in the nested worktree.
#[test]
fn an_edit_can_nominate_a_session_but_cannot_add_a_hook_directory() {
    let side = format!("{HERE}/nested");
    for (file, expected) in [
        (format!("{side}/file"), true),
        (format!("{HERE}/file"), false),
        (format!("{side}/else/../file"), false),
        ("/outside/file".to_string(), false),
    ] {
        let mut world = World::new(200);
        world.worktrees.push(side.clone());
        let edit = crate::format::edit_at(90, &file);
        world.write(ONE, &(header(ONE, None) + &edit + &moment(95)));
        world.add(1, Body::Session(session(100, ONE, Phase::End)));
        commits(&mut world, 2, 101, &side, &[]);
        world.made(&made(2), 101, &["file"]);
        world.drain();
        assert_eq!(is_linked(&world, 2, ONE), expected, "{file}");
        let state = world.state(&key(ONE)).unwrap();
        assert_eq!(
            state.directories().cloned().collect::<Vec<_>>(),
            [path(HERE)]
        );
    }
}
