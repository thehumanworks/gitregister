//! What holds for every queue, whatever is in it and whatever fails.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{Fault, Standing};
use register_core::event::{Body, EventName, Pairs, Phase, Pushed, RemoteName, Rewrite};
use register_core::ids::{CommitId, SessionKey};
use register_core::record::{self, LinkKind};

use crate::events::{
    DAY, HERE, ONE, TWO, bytes, commit, commit_id, name, path, session, time, transcript_of,
};
use crate::format::{call, edit, header, moment};
use crate::support::{Rng, check};
use crate::world::World;

const SESSIONS: [&str; 3] = [ONE, TWO, "codex:three"];
const FILES: [&str; 3] = ["src/a.rs", "b.rs", "c/d.rs"];

/// The commits and the seconds at which they were made.
fn commits() -> Vec<(CommitId, u64)> {
    (0..4)
        .map(|n| (commit_id('a', n), 100 + 20 * n as u64))
        .collect()
}

fn a_line(rng: &mut Rng) -> String {
    let at = 80 + rng.below(100) as u64;
    match rng.below(4) {
        0 => moment(at),
        1 | 2 => edit(at, rng.pick(&FILES)),
        _ => {
            let shown = format!("[main {}] x", &rng.pick(&commits()).0.as_str()[..7]);
            let end = (rng.below(4) > 0).then(|| (at + rng.below(30) as u64, shown.as_str()));
            call(at, end, rng.pick(&["git commit", "make"]))
        }
    }
}

/// One thing that happens: a transcript grows, an event is queued, something breaks or is repaired, or time passes.
fn step(rng: &mut Rng, world: &mut World, n: u64) {
    let one = *rng.pick(&SESSIONS);
    let at = 80 + rng.below(100) as u64;
    match rng.below(16) {
        0..=2 => {
            let place = transcript_of(one);
            let text = world.transcripts.entry(place);
            *text.or_insert_with(|| header(one, None)) += &a_line(rng);
        }
        3..=5 => {
            let phase = *rng.pick(&[Phase::Start, Phase::Stop, Phase::Stop, Phase::End]);
            world.add(n, Body::Session(session(at, one, phase)));
        }
        6..=8 => {
            let (id, at) = rng.pick(&commits()).clone();
            let markers: &[&[&str]] = &[&[], &["claude-code"], &[ONE], &["codex:three"]];
            world.add(n, Body::Commit(commit(at, &id, rng.pick(markers))));
        }
        9 => {
            let bytes = match rng.below(3) {
                0 => b"?".to_vec(),
                1 => bytes(Body::Pushed(Pushed {
                    at: time(at),
                    remote: RemoteName::new("origin").unwrap(),
                })),
                _ => br#"{"t":"later","v":9}"#.to_vec(),
            };
            world.queue.insert(name(n).to_string(), bytes);
        }
        10 => {
            let (id, _) = rng.pick(&commits()).clone();
            let all = [
                Standing::Here,
                Standing::Here,
                Standing::Busy,
                Standing::Gone,
                Standing::Unreached,
                Standing::Failed(Fault::Git),
            ];
            world.commits.get_mut(&id).unwrap().standing = *rng.pick(&all);
        }
        11 => match rng.below(6) {
            0 => world.store_fails ^= true,
            1 => world.states_fail ^= true,
            2 => world.search_fails ^= true,
            3 => world.is_paused ^= true,
            4 => {
                let place = transcript_of(one);
                if !world.unreadable.remove(&place) {
                    world.unreadable.insert(place);
                }
            }
            _ => world.room = *rng.pick(&[None, Some(1)]),
        },
        12 => world.now += *rng.pick(&[1, 60, DAY]),
        13 | 14 => {
            // Two of them, or one that is nowhere.
            let mut some = commits();
            some.push((commit_id('b', 1), at));
            let mut one = || rng.pick(&some).0.clone();
            let pairs = vec![(one(), one()), (one(), one())];
            world.add(
                n,
                Body::Rewrite(Rewrite {
                    at: time(at),
                    worktree: path(HERE),
                    how: *rng.pick(&[record::Rewrite::Amend, record::Rewrite::Rebase]),
                    pairs: Pairs::new(pairs).unwrap(),
                }),
            );
        }
        _ => drain(world),
    }
}

/// Drains, and looks at what became of each event.
fn drain(world: &mut World) {
    let before = world.clone();
    let rounds = world.drain();
    // Each event ends in exactly one place. `World::finish` has seen that no round names one twice.
    let mut ended: BTreeSet<String> = BTreeSet::new();
    for round in &rounds {
        let settled = round.settled.iter().map(ToString::to_string);
        for name in settled.chain(round.set_aside.iter().cloned()) {
            assert!(ended.insert(name.clone()), "{name} ended twice");
        }
    }
    let last = rounds.last().unwrap();
    let kept = last.kept.iter().map(ToString::to_string);
    let stayed: BTreeSet<String> = kept.chain(last.left.iter().cloned()).collect();
    for name in before.queue.keys() {
        let is_there = world.queue.contains_key(name);
        assert_ne!(is_there, ended.contains(name), "{name}");
        // The last round names what stays, but for what an earlier round is done with.
        let is_named = stayed.contains(name)
            || rounds
                .iter()
                .any(|round| round.kept.iter().any(|kept| kept.to_string() == *name));
        assert!(!is_there || is_named, "{name}");
    }
    for name in ended {
        if !world.set_aside.contains(&name) {
            assert_done(&before, world, &name);
        }
    }
}

/// That the store has what a settled event asked for.
fn assert_done(before: &World, world: &World, name: &str) {
    let event = match register_core::event::parse(&before.queue[name]) {
        Ok(register_core::event::Parsed::Known(event)) => event,
        other => panic!("{other:?}"),
    };
    match event.body() {
        Body::Session(event) => {
            let state = world.state(&event.session).unwrap();
            assert!(state.first() <= event.at && event.at <= state.last());
            assert!(!world.is_paused, "{name} did not wait");
            if event.phase != Phase::Start {
                assert_captured(world, &event.session);
            }
        }
        Body::Commit(event) => {
            let commit = &world.commits[&event.commit];
            if matches!(commit.standing, Standing::Gone | Standing::Unreached) {
                return;
            }
            // Whoever this drain linked it to is captured, when the transcript could be read.
            assert_eq!(commit.standing, Standing::Here);
            // A marker that names a session with a state is evidence without any transcript.
            for named in event.markers.sessions() {
                if before.state(&named).is_some() {
                    let pair = world.ledger.pair(&event.commit, &named);
                    assert!(!pair.links().is_empty(), "{name}");
                }
            }
            for pair in world.ledger.pairs_of_commit(&event.commit) {
                let earlier = before.ledger.pair(&event.commit, pair.session());
                // What was copied from another commit says nothing new about the session.
                let mut links = pair.links().iter();
                let is_copied = links.all(|link| link.kind() == LinkKind::Rewritten);
                if !earlier.links().is_empty() || is_copied {
                    continue;
                }
                let place = transcript_of(pair.session().as_str());
                let is_readable =
                    world.transcripts.contains_key(&place) && !world.unreadable.contains(&place);
                if is_readable && !world.is_paused {
                    assert_captured(world, pair.session());
                }
            }
        }
        Body::Rewrite(event) => {
            for (old, new) in event.pairs.as_slice() {
                let made = world.commits.get(new);
                if made.is_none_or(|made| made.standing != Standing::Here) {
                    continue;
                }
                for pair in world.ledger.pairs_of_commit(old) {
                    let copy = world.ledger.pair(new, pair.session());
                    assert!(
                        pair.links().is_empty() || !copy.links().is_empty(),
                        "{name}"
                    );
                }
            }
        }
        other => panic!("{other:?}"),
    }
}

/// That the newest snapshot of the session has its whole transcript.
fn assert_captured(world: &World, session: &SessionKey) {
    let text = &world.transcripts[&transcript_of(session.as_str())];
    let mut stored = world.trees[session].values();
    assert!(stored.any(|(_, transcript)| transcript == text.as_bytes()));
    assert!(world.ledger.session(session).is_some());
}

/// How often each event that waits failed.
fn failed(world: &World) -> BTreeMap<&String, u64> {
    let names = world.queue.keys();
    let failed = names.filter_map(|name| Some((name, world.tries(&EventName::parse(name)?))));
    failed.filter(|(_, tries)| *tries > 0).collect()
}

/// The snapshots that a drain recorded, and what it set aside.
fn left(world: &World) -> impl PartialEq + std::fmt::Debug + use<> {
    let mut set_aside = world.set_aside.clone();
    set_aside.sort();
    let trees = world.trees.iter();
    let trees = trees.map(|(session, tree)| (session.clone(), tree.keys().cloned().collect()));
    let trees: Vec<(SessionKey, Vec<_>)> = trees.collect();
    (set_aside, trees)
}

// REQ-CAPTURE-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.1): a drain that gives its lock back between its rounds, and to
// which nobody does anything then, records what one records that keeps it, and counts no event twice. What failed in the one
// fails in the other. What only waited is looked at again in the next turn, as in the next drain: it can fail there, and
// rewrites that lead in a circle can give one more link. An event that fails for the third time holds nothing up in the next
// turn, as in the next drain, so there is none here.
#[test]
fn a_drain_in_turns_leaves_what_one_drain_leaves() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = World::new(200);
        for (n, (id, at)) in commits().iter().enumerate() {
            world.made(id, *at, &FILES[..n % 4]);
        }
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
        }
        let before = world.clone();
        let tries = failed(&before);
        if tries.values().any(|tries| *tries > 1) {
            return true;
        }
        world.room = Some(1);
        let mut in_turns = world.clone();
        world.drain();
        in_turns.drain_in_turns();
        for name in before.queue.keys() {
            if !in_turns.queue.contains_key(name) && !in_turns.set_aside.contains(name) {
                assert_done(&before, &in_turns, name);
            }
        }
        let (one, turns) = (failed(&world), failed(&in_turns));
        let is_once = |(name, now): (&&String, &u64)| *now <= tries.get(*name).unwrap_or(&0) + 1;
        assert!(turns.iter().all(is_once), "{turns:?}");
        assert!(one.iter().all(|(name, now)| turns.get(name) == Some(now)));
        let links = in_turns.links();
        assert!(world.links().iter().all(|link| links.contains(link)));
        left(&world) == left(&in_turns)
    });
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: every event ends in exactly one place, and nothing is settled that the store does
// not have.
#[test]
fn every_event_is_accounted_for() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(1500, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = World::new(200);
        for (n, (id, at)) in commits().iter().enumerate() {
            world.made(id, *at, &FILES[..n % 4]);
        }
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
        }
        drain(&mut world);
        // When all is well again and every session has ended, nothing waits for more than a day.
        world.unreadable.clear();
        (world.store_fails, world.states_fail, world.search_fails) = (false, false, false);
        world.is_paused = false;
        for made in world.commits.values_mut() {
            made.standing = Standing::Here;
        }
        for one in SESSIONS {
            let place = transcript_of(one);
            world
                .transcripts
                .entry(place)
                .or_insert_with(|| header(one, None));
        }
        drain(&mut world);
        world.now += 2 * DAY;
        drain(&mut world);
        world.queue.values().all(|bytes| {
            let event = register_core::event::parse(bytes);
            match event {
                Ok(register_core::event::Parsed::Known(event)) => {
                    matches!(event.body(), Body::Pushed(_))
                }
                Ok(register_core::event::Parsed::Newer) => true,
                Err(_) => false,
            }
        })
    });
}
