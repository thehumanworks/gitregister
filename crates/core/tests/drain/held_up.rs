//! No event is held up by an agent that writes on, when there is not room for all transcripts in a round (DECISIONS D92).

use std::collections::BTreeSet;

use register_core::drain::{Carried, candidates};
use register_core::event::{self, Body, Phase};
use register_core::ids::SessionKey;

use crate::events::{HERE, ONE, TWO, commit, path, session, transcript_of};
use crate::format::{header, moment};
use crate::overlooked::asks_for_capture;
use crate::properties::{
    DEEP, FILES, OTHER, SESSIONS, SUB, SUBS, THIRD, Told, a_line, commits, is_kept, is_of, note,
    queued, states,
};
use crate::support::{Rng, check};
use crate::world::World;

/// Whether one of these transcripts is that of a session that the event asks about, or of one that such a session started.
fn needs(world: &World, bytes: &[u8], places: &BTreeSet<String>) -> bool {
    let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
        return false;
    };
    let sessions = match event.body() {
        Body::Session(event) => vec![event.session.clone()],
        Body::Commit(commit) => {
            let worktrees: Vec<_> = world.worktrees.iter().map(|one| path(one)).collect();
            let found = candidates(commit, &states(world), &worktrees);
            [found.sessions, found.search].concat()
        }
        _ => Vec::new(),
    };
    let mut families = sessions.iter().flat_map(|main| world.family(main));
    families.any(|(session, _)| places.contains(&transcript_of(session.as_str())))
}

/// An event of the scenarios in which an agent writes on: `ONE` works in the first worktree and the others in the second one, and a
/// person in a third.
fn queue_one(rng: &mut Rng, world: &mut World, told: &mut Told, n: u64, of_one: bool) {
    let at = 80 + rng.below(100) as u64;
    let is_session = rng.below(2) == 0;
    let (one, worktree) = match (of_one, rng.below(4)) {
        (true, _) | (_, 0) => (ONE, HERE),
        (_, 1) => (TWO, OTHER),
        (_, 2) => ("codex:three", OTHER),
        _ => (TWO, THIRD),
    };
    let body = match is_session && worktree != THIRD {
        true => {
            let phase = *rng.pick(&[Phase::Start, Phase::Stop, Phase::Stop, Phase::End]);
            Body::Session(event::Session {
                cwd: path(worktree),
                ..session(at, one, phase)
            })
        }
        false => {
            let (id, at) = rng.pick(&commits()).clone();
            let markers = [one];
            let markers = &markers[..rng.below(2)];
            Body::Commit(event::Commit {
                worktree: path(worktree),
                ..commit(at, &id, if worktree == THIRD { &[] } else { markers })
            })
        }
    };
    world.add(n, body);
    note(told, world, n);
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004 (ARCHITECTURE section 5.1, DECISIONS D92): an agent and those that it started write on
// between any two rounds, all of them or some, and a round has no room for the family. Its turns can end meanwhile, and people can
// commit. Beside them, before and after its commits, are the events of other sessions, which are quiet, and commits in other
// worktrees. After one drain, which can give way after each round, each event whose own transcripts do not change is done, or stays on
// purpose.
// model: Drain.NoEventIsHeldUp (HeldUp, HeldMore, HeldBoth, HeldBehind, Late)
#[test]
fn no_event_is_held_up() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 10, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = World::new(200);
        world.worktrees.extend([OTHER, THIRD].map(str::to_string));
        for (n, (id, at)) in commits().iter().enumerate() {
            world.made(id, *at, &FILES[..n % 4]);
        }
        let family = [ONE, SUB, DEEP];
        let mut told = Told::new();
        // The store can have them all as they were.
        let is_stored = rng.below(2) == 0;
        for part in 0..2 {
            for (one, parent) in SESSIONS.map(|one| (one, None)).into_iter().chain(
                SUBS.into_iter()
                    .map(|(sub, parent)| (sub, Some(parent)))
                    .take(1 + rng.below(2)),
            ) {
                let text = world.transcripts.entry(transcript_of(one));
                *text.or_insert_with(|| header(one, parent)) += &a_line(&mut rng);
            }
            if part == 0 && is_stored {
                for n in 0..3 {
                    queue_one(&mut rng, &mut world, &mut told, 1 + n, false);
                }
                world.drain();
            }
        }
        for n in 0..*size as u64 {
            queue_one(&mut rng, &mut world, &mut told, 10 + n, false);
        }
        world.room = Some(1 + rng.below(2));
        let mut busy: BTreeSet<String> = family.map(transcript_of).into();
        busy.retain(|place| world.transcripts.contains_key(place) && rng.below(4) > 0);
        let write_on = |world: &mut World, at: u64| {
            for place in &busy {
                *world.transcripts.get_mut(place).unwrap() += &moment(at);
            }
        };
        let queue = world.queue.clone();
        let gives_way = rng.below(2) == 0;
        let mut to_come = rng.below(4) as u64;
        let mut carried = Carried::default();
        for round in 1.. {
            assert!(round < 100, "the drain does not end");
            let ended = world.round(carried);
            if !ended.more {
                break;
            }
            carried = ended.carried;
            if gives_way {
                let queue = &world.queue;
                carried = carried.for_next_turn(|event| queue.contains_key(&event.to_string()));
            }
            write_on(&mut world, 200 + round);
            if to_come > 0 {
                to_come -= 1;
                queue_one(&mut rng, &mut world, &mut told, 100 + round, true);
            }
        }
        let held = |world: &World, told: &Told| -> Vec<&Vec<u8>> {
            let left = queue
                .iter()
                .filter(|(name, _)| world.queue.contains_key(*name));
            let held = left
                .filter(|(name, bytes)| !needs(world, bytes, &busy) && !is_kept(world, name, told));
            held.map(|(_, bytes)| bytes).collect()
        };
        let late = held(&world, &told);
        // An event of this drain can have said that a session began again. From then on every drain looks at its file for the commits
        // while one of them names it, and only the next drain begins with that (the promise of the model has no number of drains).
        let began = |session: &SessionKey| {
            let mut events = queue.values().filter(|one| is_of(one, session));
            events.any(|one| !asks_for_capture(one))
        };
        let mut named = queued(&world)
            .into_iter()
            .flat_map(|commit| commit.markers.sessions());
        let is_commit = |bytes: &&Vec<u8>| {
            let event = event::parse(bytes);
            matches!(event, Ok(event::Parsed::Known(event)) if matches!(event.body(), Body::Commit(_)))
        };
        if !late.is_empty() && late.iter().all(is_commit) && named.any(|one| began(&one)) {
            // The agent writes on in this one as well.
            let mut carried = Carried::default();
            for round in 1.. {
                assert!(round < 100, "the drain does not end");
                let ended = world.round(carried);
                if !ended.more {
                    break;
                }
                carried = ended.carried;
                write_on(&mut world, 400 + round);
            }
            return held(&world, &told).is_empty();
        }
        late.is_empty()
    });
}
