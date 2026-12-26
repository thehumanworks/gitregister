//! What a drain that gave its lock back says to its next turn (ARCHITECTURE section 5.1).

use register_core::drain::round::Directory;
use register_core::drain::{Carried, Fault, Standing};
use register_core::event::{Body, EventName};

use crate::events::{ONE, commit, key, name, transcript_of};
use crate::round::{a_session, id, with_commit};
use crate::world::World;

const LINKED: [&str; 1] = ["claude-code:one assisted files:1"];

/// What a round said, for the next turn of its drain.
fn next(world: &World, carried: &Carried) -> Carried {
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
