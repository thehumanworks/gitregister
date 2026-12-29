//! What a drain that gave its lock back says to its next turn (ARCHITECTURE section 5.1).

use register_core::capture::{Decision, Rules};
use register_core::drain::round::Directory;
use register_core::drain::{
    Carried, Fault, Looked, MAX_EVENTS, Parsed, Refused, Remembered, SessionFacts, Standing,
};
use register_core::event::{self, Body, EventName, Pairs, Phase};
use register_core::record::{self, Record, Tombstone};

use crate::events::{ONE, commit, commit_id, key, name, path, session, time, transcript_of};
use crate::format::{header, moment};
use crate::round::{a_session, id, stopped, with_commit};
use crate::world::World;

const OTHER: &str = "/work/other";
const THREE: &str = "codex:three";
const LINKED: [&str; 1] = ["claude-code:one assisted files:1"];

/// What a round said, for the next turn of its drain. It is asked for when a turn ends and when the next one has seen the queue.
fn next(world: &World, carried: &Carried) -> Carried {
    let carried = carried.for_next_turn(|_| true);
    carried.for_next_turn(|event: &EventName| world.queue.contains_key(&event.to_string()))
}

// REQ-CAPTURE-008, REQ-LINK-008: an event failed in one turn, and a commit that its session can have made comes before the
// next. The event is not tried again, and the commit is not decided without it. But when another command has handled the
// event in between, nothing holds the commit up.
#[test]
fn a_commit_is_not_decided_without_what_failed_in_an_earlier_turn() {
    fn transcript(world: &mut World) {
        world.unreadable.insert(transcript_of(ONE));
    }
    // Nobody knows then that the session works here.
    fn state(world: &mut World) {
        let place = (Directory::Sessions, key(ONE).id().clone());
        world.unreadable.insert(place.1.as_str().to_string());
        world.states.insert(place, Vec::new());
    }
    for plant in [transcript, state] {
        for is_handled in [false, true] {
            let mut world = a_session();
            plant(&mut world);
            let carried = world.round(Carried::default()).carried;
            assert_eq!(world.tries(&name(1)), 1);
            let mut carried = next(&world, &carried);
            if is_handled {
                world.unreadable.clear();
                world.drain();
                assert!(world.queue.is_empty());
                carried = next(&world, &carried);
            }
            world.made(&id(), 101, &["src/a.rs"]);
            world.add(5, Body::Commit(commit(101, &id(), &[])));
            world.round(carried);
            if is_handled {
                assert!(world.queue.is_empty());
            } else {
                assert_eq!((world.tries(&name(1)), world.tries(&name(5))), (1, 1));
                assert!(world.links().is_empty());
                world.unreadable.clear();
                world.drain();
            }
            assert_eq!(world.links(), LINKED);
        }
    }
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: a commit that failed waits for another drain. One that was kept because Git was at work
// did not fail, and the next turn looks at it, as a new drain does.
#[test]
fn what_was_only_kept_is_looked_at_in_the_next_turn() {
    for (standing, is_done) in [
        (Standing::Failed(Fault::Git), false),
        (Standing::Busy, true),
    ] {
        let mut world = with_commit(&[]);
        world.commits.get_mut(&id()).unwrap().standing = standing;
        let carried = world.round(Carried::default()).carried;
        assert!(world.has_event(5) && !world.has_event(1));
        world.commits.get_mut(&id()).unwrap().standing = Standing::Here;
        world.round(next(&world, &carried));
        assert_eq!(world.has_event(5), !is_done, "{standing:?}");
        assert_eq!(world.links().len(), usize::from(is_done));
        assert_eq!(world.tries(&name(5)), u64::from(!is_done));
    }
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1, DECISIONS D102): a round could not write the state of a session, and its drain gave
// way. Another drain writes it, with what the session said meanwhile, or a purge takes all of it away. The next turn does not
// bring back what the first one knew.
// model: Drain.NoEventLeavesUnfolded (UnwrittenTurns)
#[test]
fn a_state_that_another_drain_wrote_between_two_turns_stays() {
    for is_purged in [false, true] {
        let mut world = a_session();
        world.queue.clear();
        world.add(1, stopped(150, ONE));
        world.fail_states(&[ONE], true);
        let carried = world.round(Carried::default()).carried;
        assert!(world.has_event(1) && world.state(&key(ONE)).is_none());
        world.fail_states(&[ONE], false);
        if is_purged {
            world.purge(&key(ONE));
            world.queue.clear();
        } else {
            world.add(2, Body::Session(session(160, ONE, Phase::End)));
            world.drain();
            assert!(world.queue.is_empty());
        }
        let state = world.state(&key(ONE));
        assert_eq!(state.is_none(), is_purged);
        go_on(&mut world, &carried);
        assert_eq!(world.state(&key(ONE)), state, "{is_purged}");
    }
}

// REQ-CAPTURE-008, REQ-LINK-001 (ARCHITECTURE section 5.1): what a drain found out about a transcript that the store has counts
// for as long as the store has it, and as it has it. Without that the transcript is read again, and where there is no room for
// it, its facts judge a commit and link none.
// model: Drain.NoLinkWithoutItsSession
#[test]
fn what_the_store_had_counts_while_it_has_it() {
    let mut world = a_session();
    world.drain();
    let file = &world.states[&(Directory::Facts, key(ONE).id().clone())];
    let Ok(Parsed::Known(facts)) = SessionFacts::parse(file) else {
        panic!("{file:?}");
    };
    let snapshot = facts.snapshot().clone();
    let current = world.ledger.session(&key(ONE));
    assert!(current.as_ref().unwrap().current().contains(&snapshot));
    let scrubbed = Tombstone::new(key(ONE), Some(snapshot.clone()), time(170));
    let scrubbed = Record::new(record::Body::Tombstone(scrubbed)).unwrap();
    world.ledger.insert(scrubbed);
    let former = world.ledger.session(&key(ONE));
    assert!(former.as_ref().unwrap().current().is_empty());

    let read = |decision| Looked::Read {
        decision,
        facts: facts.clone(),
        before: None,
    };
    let unchanged = Decision::Unchanged {
        snapshot: snapshot.clone(),
        captured: None,
    };
    let as_current = Remembered::of(read(unchanged), false).unwrap();
    let as_former = Remembered::of(read(Decision::Known { snapshot }), false).unwrap();
    for (state, is_here, is_current, is_former) in [
        (&current, true, true, false),
        (&current, false, false, false),
        (&former, true, false, true),
        (&former, false, false, true),
        (&None, true, false, false),
        (&None, false, false, false),
    ] {
        for (known, counts) in [(&as_current, is_current), (&as_former, is_former)] {
            let expected = Looked::AsCaptured(facts.clone());
            let expected = counts.then_some(&expected);
            let found = known.instead_of_reading(state.as_ref(), is_here);
            assert_eq!(found, expected, "{state:?} {is_here}");
            assert_eq!(known.without_room(), Looked::Remembered(facts.clone()));
        }
    }

    // What the store has says nothing about a file that it does not take.
    let refused = Looked::Refused(Refused::OtherSession);
    let known = Remembered::of(refused.clone(), false).unwrap();
    assert_eq!(known.instead_of_reading(None, false), Some(&refused));
    assert_eq!((known.snapshot(), known.without_room()), (None, refused));
}

// REQ-REDACT-003 (ARCHITECTURE section 5.1, DECISIONS D73): what one turn found out goes on in the next one by the same rules.
// The secrets that the user names are compared as they are, because nothing on the disk may say whether they are the same. And
// what is printed of rules shows none.
#[test]
fn rules_are_the_same_when_their_secrets_are() {
    let rules = |literals: &[&str], values: &[&str], program| {
        let texts = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        Rules::new(&texts(literals), &texts(values), program).unwrap()
    };
    let all = || {
        [
            rules(&[], &[], "1.0"),
            rules(&[], &[], "1.1"),
            rules(&["a secret"], &[], "1.0"),
            rules(&["a secreT"], &[], "1.0"),
            rules(&["a secret", "another secret"], &[], "1.0"),
            rules(&["a secret more"], &[], "1.0"),
            rules(&[], &["a secret"], "1.0"),
            rules(&["a secret"], &["another secret"], "1.0"),
        ]
    };
    for (one, before) in all().iter().enumerate() {
        for (other, now) in all().iter().enumerate() {
            assert!((before == now) == (one == other), "{one} {other}");
        }
        assert!(!format!("{before:?}").contains("ecre"), "{before:?}");
    }
}

// REQ-CAPTURE-009, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D73): as many commits as a round takes were decided and wait
// for a session. A drain that gives way after each round comes to the event behind them all the same.
// model: Drain.QuietQueueIsDecided (FullBatch)
#[test]
fn what_waits_gives_up_its_place_for_the_next_turn() {
    let mut world = World::new(200);
    world.worktrees.push("/work/other".to_string());
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.add(1, stopped(91, ONE));
    world.made(&id(), 100, &[]);
    for n in 0..MAX_EVENTS {
        world.add(100 + n as u64, Body::Commit(commit(100, &id(), &[])));
    }
    world.drain();
    assert_eq!(world.queue.len(), MAX_EVENTS);
    let behind = event::Commit {
        worktree: path("/work/other"),
        ..commit(100, &id(), &[])
    };
    world.add(100_000, Body::Commit(behind));
    let mut in_turns = world.clone();
    world.drain();
    in_turns.drain_in_turns();
    for world in [world, in_turns] {
        assert!(!world.has_event(100_000) && world.queue.len() == MAX_EVENTS);
    }
}

/// A commit of a person or of `ONE` waits for `ONE`, which works on. A drain found it so and gave way. The result is also what it
/// says to its next turn. A round has room for one transcript.
fn a_commit_that_waits(markers: &[&str], more: &[(u64, Body)]) -> (World, Carried) {
    let mut world = World::new(200);
    world.worktrees.push(OTHER.to_string());
    world.room = Some(1);
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world.add(1, stopped(91, ONE));
    world.drain();
    world.made(&id(), 100, &[]);
    world.add(11, Body::Commit(commit(100, &id(), markers)));
    for (n, body) in more {
        world.add(*n, body.clone());
    }
    let first = world.round(Carried::default());
    assert!(world.has_event(11) && world.tried().is_decided(&name(11)));
    (world, first.carried)
}

/// The transcript of `ONE` reaches past the commit now, and its next event tells of it. A session that works elsewhere stops too, so
/// the round that captures `ONE` has no room for that one, and leaves the commit to the next round.
fn both_stop(world: &mut World) {
    *world.transcripts.get_mut(&transcript_of(ONE)).unwrap() += &moment(150);
    world.add(20, stopped(151, ONE));
    world.write(THREE, &(header(THREE, None) + &moment(90)));
    let elsewhere = event::Session {
        cwd: path(OTHER),
        ..session(152, THREE, Phase::Stop)
    };
    world.add(21, Body::Session(elsewhere));
}

/// The first round of another drain, after both have stopped. That the name of the commit is gone is all that is left of the news.
fn another_drain(world: &mut World) -> Carried {
    let learned = std::mem::take(&mut world.remembered);
    let other = world.round(Carried::default());
    assert!(other.more && !world.has_event(20) && world.has_event(21));
    assert!(world.has_event(11) && !world.tried().is_decided(&name(11)));
    world.remembered = learned;
    other.carried
}

/// One more turn of a drain, up to its end.
fn go_on(world: &mut World, carried: &Carried) {
    let mut ended = world.round(next(world, carried));
    while ended.more {
        ended = world.round(ended.carried);
    }
}

fn news_between_turns(is_killed: bool, markers: &[&str]) {
    let (mut world, first) = a_commit_that_waits(markers, &[]);
    both_stop(&mut world);
    let other = another_drain(&mut world);
    go_on(&mut world, &first);
    if !is_killed {
        go_on(&mut world, &other);
    }
    world.drain();
    assert_eq!(world.queue.len(), 0);
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.1, step 3): what waited keeps its place for the next turn, and `tried`
// says whether it still waits. Another drain can have captured the session meanwhile, and have noted that this is news for the
// commit, before it was killed.
// model: Drain.QuietQueueIsDecided
#[test]
fn what_a_killed_drain_noted_between_two_turns_is_news() {
    news_between_turns(true, &[ONE]);
}

// The same for the commit of a person.
// model: Drain.QuietQueueIsDecided
#[test]
fn what_a_killed_drain_noted_is_news_for_a_commit_without_a_marker() {
    news_between_turns(true, &[]);
}

// The same when nobody is killed, and the other drain gives way as well.
// model: Drain.QuietQueueIsDecided
#[test]
fn what_a_drain_noted_that_gave_way_as_well_is_news() {
    news_between_turns(false, &[ONE]);
}

// REQ-LINK-008, REQ-LINEAGE-001: another drain takes the name of a rewrite away as well when the judgement of its old commit fails.
// The rewrite can lose nothing by it: every round looks in the queue for the old commit, and handles the rewrite when that one is
// decided.
// model: Drain.QuietQueueIsDecided
#[test]
fn a_rewrite_follows_its_commit_when_another_drain_worked_between_two_turns() {
    let new = commit_id('b', 1);
    let rewrite = event::Rewrite {
        at: time(101),
        worktree: path("/work/project"),
        how: record::Rewrite::Amend,
        pairs: Pairs::new(vec![(id(), new.clone())]).unwrap(),
    };
    let (mut world, first) = a_commit_that_waits(&[ONE], &[(12, Body::Rewrite(rewrite))]);
    world.made(&new, 101, &[]);
    assert!(world.tried().is_decided(&name(12)));
    *world.transcripts.get_mut(&transcript_of(ONE)).unwrap() += &moment(150);
    world.add(20, stopped(151, ONE));
    world.commits.get_mut(&id()).unwrap().standing = Standing::Failed(Fault::Git);
    let learned = std::mem::take(&mut world.remembered);
    world.round(Carried::default());
    assert!(!world.has_event(20) && world.has_event(11) && world.has_event(12));
    assert!(!world.tried().is_decided(&name(11)) && !world.tried().is_decided(&name(12)));
    world.commits.get_mut(&id()).unwrap().standing = Standing::Here;
    world.remembered = learned;
    go_on(&mut world, &first);
    assert_eq!(world.queue.len(), 0);
    let links = world.links();
    assert_eq!(links.len(), 2, "{links:?}");
}

// REQ-CAPTURE-009, REQ-LINEAGE-001 (ARCHITECTURE section 5.1): the same, and the other drain decides the commit and is killed after any
// of its writes, also when the commit has left the queue and its rewrite has not. `tried` does not call the rewrite handled by then, so
// it does not wait on for a commit whose event is gone (seed 12066 of the audit of M3-20, M7-5 item 90).
// model: Drain.QuietQueueIsDecided (Amend)
#[test]
fn a_rewrite_does_not_wait_for_a_commit_that_a_killed_drain_decided() {
    let new = commit_id('b', 1);
    let rewrite = event::Rewrite {
        // Less than a minute ago, in which a rewrite that waits is left alone.
        at: time(180),
        worktree: path("/work/project"),
        how: record::Rewrite::Amend,
        pairs: Pairs::new(vec![(id(), new.clone())]).unwrap(),
    };
    let (mut start, first) = a_commit_that_waits(&[ONE], &[(12, Body::Rewrite(rewrite))]);
    start.made(&new, 101, &[]);
    *start.transcripts.get_mut(&transcript_of(ONE)).unwrap() += &moment(150);
    start.add(20, stopped(151, ONE));
    let mut alone = 0;
    for writes in 0.. {
        let mut world = start.clone();
        let learned = std::mem::take(&mut world.remembered);
        world.writes = Some(writes);
        world.round(Carried::default());
        let is_killed = world.writes.take() == Some(0);
        if !world.has_event(11) && world.has_event(12) {
            assert!(!world.tried().is_decided(&name(12)));
            alone += 1;
        }
        world.remembered = learned;
        go_on(&mut world, &first);
        world.drain();
        assert_eq!(world.queue.len(), 0, "{writes}");
        assert_eq!(world.links().len(), 2, "{writes}");
        if !is_killed {
            break;
        }
    }
    assert!(alone > 0);
}

// REQ-LINK-008 (FORMATS section 6): a later version wrote `tried` between the turns, so it says nothing. The commit waits on, and
// its session is not read for it again. What a round of this turn finds is news all the same.
#[test]
fn what_waited_waits_on_when_tried_cannot_be_read() {
    let (mut world, first) = a_commit_that_waits(&[ONE], &[]);
    world.tried = br#"{"t":"tried","v":2}"#.to_vec();
    let mut quiet = world.clone();
    quiet.reads.clear();
    quiet.git = 0;
    go_on(&mut quiet, &first);
    assert!(quiet.has_event(11));
    assert_eq!((quiet.reads.len(), quiet.git), (0, 0));

    both_stop(&mut world);
    go_on(&mut world, &first);
    assert_eq!(world.queue.len(), 0);
}
