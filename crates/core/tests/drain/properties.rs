//! What holds for every queue, whatever is in it and whatever fails.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::Directory;
use register_core::drain::{Carried, Fault, Parsed, SessionState, Standing, candidates, is_over};
use register_core::event::{self, Body, EventName, Pairs, Phase, Pushed, RemoteName, Rewrite};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::{self, Limits};
use register_core::record::{self, LinkKind};

use crate::events::{
    DAY, HERE, ONE, TWO, bytes, commit, commit_id, name, path, session, time, transcript_of,
};
use crate::format::{call, edit, header, moment};
use crate::support::{Rng, check};
use crate::world::{Learned, World};

const SESSIONS: [&str; 3] = [ONE, TWO, "codex:three"];
/// The transcript of a session that `ONE` started. No event tells of it, and a marker can name it.
const SUB: &str = "claude-code:one.sub";
/// The second worktree.
const OTHER: &str = "/work/other";
const FILES: [&str; 3] = ["src/a.rs", "b.rs", "c/d.rs"];

/// The commits and the seconds at which they were made.
fn commits() -> Vec<(CommitId, u64)> {
    (0..4)
        .map(|n| (commit_id('a', n), 100 + 20 * n as u64))
        .collect()
}

/// A world to begin with. About half of them have a second worktree, and about half have room for one transcript in a round.
fn a_world(rng: &mut Rng) -> World {
    let mut world = World::new(200);
    if rng.below(2) == 0 {
        world.worktrees.push(OTHER.to_string());
    }
    if rng.below(2) == 0 {
        world.room = Some(1);
    }
    for (n, (id, at)) in commits().iter().enumerate() {
        world.made(id, *at, &FILES[..n % 4]);
    }
    world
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
            let (one, parent) = match rng.below(4) {
                0 => (SUB, Some(ONE)),
                _ => (one, None),
            };
            let place = transcript_of(one);
            let text = world.transcripts.entry(place);
            *text.or_insert_with(|| header(one, parent)) += &a_line(rng);
        }
        3..=5 => {
            let phase = *rng.pick(&[Phase::Start, Phase::Stop, Phase::Stop, Phase::End]);
            let event = event::Session {
                cwd: path(rng.pick(&world.worktrees)),
                ..session(at, one, phase)
            };
            world.add(n, Body::Session(event));
        }
        6..=8 => {
            let (id, at) = rng.pick(&commits()).clone();
            let markers: &[&[&str]] = &[&[], &["claude-code"], &[ONE], &["codex:three"], &[SUB]];
            let event = event::Commit {
                worktree: path(rng.pick(&world.worktrees)),
                ..commit(at, &id, rng.pick(markers))
            };
            world.add(n, Body::Commit(event));
        }
        9 => {
            let bytes = match rng.below(3) {
                0 => b"?".to_vec(),
                1 => bytes(Body::Pushed(Pushed {
                    at: time(at),
                    remote: RemoteName::new("origin").unwrap(),
                    pusher: None,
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
// model: Drain.OnlyFailuresCount
#[test]
fn a_drain_in_turns_leaves_what_one_drain_leaves() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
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
// model: Drain.NoEventIsLost
#[test]
fn every_event_is_accounted_for() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(1500, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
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

/// How many drains a queue needs at most until one changes nothing, when nobody does anything any more. Each one before that
/// takes an event out of the queue or counts a try, of which an event has three, or decides that it waits.
fn most_drains(world: &World) -> usize {
    1 + 4 * world.queue.len()
}

/// What the next drain finds.
fn found(world: &World) -> impl PartialEq + use<> {
    let failed = failed(world).into_iter();
    let failed: Vec<(String, u64)> = failed.map(|(name, tries)| (name.clone(), tries)).collect();
    let waits = world.queue.keys().cloned().collect::<Vec<String>>();
    // Which of them were decided is in there too.
    let tried = world.tried.clone();
    (waits, failed, tried, world.links(), left(world))
}

/// The events in which an agent told that its turn or its session ended, each with the session and what the transcript said then.
type Told = Vec<(String, SessionKey, String)>;

/// Notes what the event with this number told, if it told something of a transcript.
fn note(told: &mut Told, world: &World, n: u64) {
    let name = name(n).to_string();
    let Some(Ok(event::Parsed::Known(event))) = world.queue.get(&name).map(|one| event::parse(one))
    else {
        return;
    };
    if let Body::Session(event) = event.body()
        && event.phase != Phase::Start
        && let Some(text) = world.transcripts.get(event.transcript.as_str())
    {
        told.push((name, event.session.clone(), text.clone()));
    }
}

/// Whether an agent wrote the event, about this session.
fn is_of(bytes: &[u8], session: &SessionKey) -> bool {
    match event::parse(bytes) {
        Ok(event::Parsed::Known(event)) => {
            matches!(event.body(), Body::Session(event) if event.session == *session)
        }
        _ => false,
    }
}

/// Whether the transcript says something of a later time.
fn reaches_past(text: &str, at: Time) -> bool {
    let lines = text.lines();
    let lines = lines.filter_map(|line| json::parse(line.as_bytes(), Limits::TRANSCRIPT_LINE).ok());
    let times = lines.flat_map(|line| ["at", "end"].map(|key| line.get(key)?.as_u64()));
    times
        .flatten()
        .max()
        .is_some_and(|last| last > at.seconds())
}

/// Whether a commit waits for a transcript, and rightly so (the `KeptOnPurpose` of the model): a session that is open and can have
/// made it, or that was started by one that can, stops before it, or cannot be read. Or the session has gone on past it, and nobody has said so: no event did, the
/// store has nothing of it, and it is none at whose file every drain looks, because a marker names it and its agent is silent.
/// That `tried` calls the commit decided is no reason.
fn is_awaited(world: &World, commit: &event::Commit, told: &Told) -> bool {
    let states = world.states.iter();
    let states = states.filter(|((directory, _), _)| *directory == Directory::Sessions);
    let states = states.filter_map(|(_, bytes)| match SessionState::parse(bytes) {
        Ok(Parsed::Known(state)) => Some((state.session().clone(), state)),
        _ => None,
    });
    let states: BTreeMap<SessionKey, SessionState> = states.collect();
    let worktrees: Vec<_> = world.worktrees.iter().map(|one| path(one)).collect();
    let found = candidates(commit, &states, &worktrees);
    let at = world.commits[&commit.commit].time;
    let named = commit.markers.sessions();
    let started_by = |session: &SessionKey| {
        let text = world
            .transcripts
            .get(states[session].transcript().as_str())?;
        let first = json::parse(text.lines().next()?.as_bytes(), Limits::TRANSCRIPT_LINE).ok()?;
        SessionKey::new(first.get("parent")?.as_str()?)
    };
    let can_have = |session: &SessionKey| {
        found.sessions.contains(session)
            || started_by(session).is_some_and(|main| found.sessions.contains(&main))
    };
    let waits_for = |session: &SessionKey| {
        let state = &states[session];
        let place = state.transcript().as_str();
        let text = world.transcripts.get(place);
        let text = text.filter(|_| !world.unreadable.contains(place));
        if !text.is_some_and(|text| reaches_past(text, at)) {
            return state.is_open();
        }
        // What a sub-session says under its own name, because another commit has its marker, reaches no commit that knows only the
        // session that started it. Such a commit waits for an event of that one, or for its day's end.
        if !found.sessions.contains(session) {
            return state.is_open();
        }
        // One whose event was set aside could not be captured, so the commit waits for its next one, or for `repair`.
        if world.failed.values().any(|bytes| is_of(bytes, session)) {
            return state.is_open();
        }
        // An event that is still there has told nothing.
        let mut told = told
            .iter()
            .filter(|(event, _, _)| !world.queue.contains_key(event));
        let is_told = told.any(|(_, of, text)| of == session && reaches_past(text, at));
        let mut stored = world.trees.get(session).into_iter().flatten();
        let is_stored =
            stored.any(|(_, (_, text))| reaches_past(str::from_utf8(text).unwrap(), at));
        let is_looked_at = state.is_silent() && named.contains(session);
        state.is_open() && !is_told && !is_stored && !is_looked_at
    };
    let is_over = is_over(commit.at, time(world.now));
    // The drain that saw a marker with the name of a session that is nowhere waits until somebody tells of it.
    let mut sessions = states.keys().filter(|session| can_have(session));
    !is_over && (!found.search.is_empty() || sessions.any(waits_for))
}

/// The commits of a rewrite, and of the rewrites in the queue that lead to it.
fn chain(world: &World, rewrite: &Rewrite) -> BTreeSet<CommitId> {
    let events = world
        .queue
        .values()
        .filter_map(|bytes| event::parse(bytes).ok());
    let rewrites = events.filter_map(|event| match event {
        event::Parsed::Known(event) => match event.body() {
            Body::Rewrite(rewrite) => Some(rewrite.pairs.clone()),
            _ => None,
        },
        event::Parsed::Newer => None,
    });
    let others: Vec<Pairs> = rewrites.collect();
    let both = |pairs: &Pairs| -> Vec<CommitId> {
        let pairs = pairs.as_slice().iter();
        pairs
            .flat_map(|(old, new)| [old.clone(), new.clone()])
            .collect()
    };
    let mut all: BTreeSet<CommitId> = both(&rewrite.pairs).into_iter().collect();
    for _ in 0..others.len() {
        let mut leading = others.iter().filter(|pairs| {
            let mut pairs = pairs.as_slice().iter();
            pairs.any(|(_, new)| all.contains(new))
        });
        let more: Vec<CommitId> = leading.by_ref().flat_map(both).collect();
        all.extend(more);
    }
    all
}

/// Whether the event stays in the queue on purpose, whatever else is in it.
fn is_kept(world: &World, name: &str, told: &Told) -> bool {
    use register_core::event::Parsed;
    let event = match register_core::event::parse(&world.queue[name]) {
        Ok(Parsed::Known(event)) => event,
        // Only a later version knows what to do with it.
        Ok(Parsed::Newer) => return true,
        Err(_) => return false,
    };
    // It was judged and waits. Without state files nobody can write that down.
    let is_decided = || {
        let name = EventName::parse(name).unwrap();
        world.is_paused || world.states_fail || world.tried().is_decided(&name)
    };
    // Git still works in its worktree, or nothing reaches the commit, which has a day for that.
    let is_early = |id: &CommitId| {
        let made = world.commits.get(id);
        made.is_some_and(|made| matches!(made.standing, Standing::Busy | Standing::Unreached))
    };
    match event.body() {
        // For a command that shares.
        Body::Pushed(_) => true,
        Body::Session(_) => world.is_paused,
        Body::Commit(event) => {
            let is_held = world.is_paused || world.states_fail;
            is_early(&event.commit) || is_held || is_awaited(world, event, told)
        }
        Body::Rewrite(event) => {
            // What it passes on is not known before the old commit is decided, and before the rewrites that lead to that one.
            chain(world, event).iter().any(is_early) || is_decided()
        }
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.1, "A drain ends"): the files do not change any more, and what goes
// wrong goes on. After some drains, of which the queue says how many they are at most, one leaves nothing to the next one and
// changes nothing, and what is still in the queue stays there on purpose. So it is when each drain gives its lock back after
// every round, when the user names secrets, so that every drain reads each transcript again, and when nothing can be written
// down of what was read. A commit that waits is there on purpose only as long as nobody has told of a transcript that reaches
// past it.
// model: Drain.EveryEventIsDecided, Drain.QuietQueueIsDecided
#[test]
fn every_event_is_decided_by_some_drain() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
        let mut told = Told::new();
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
            note(&mut told, &world, n + 1);
        }
        // More that the first session started.
        for n in 0..rng.below(4) {
            let one = format!("{ONE}.{n}");
            world.write(&one, &(header(&one, Some(ONE)) + &a_line(&mut rng)));
        }
        world.has_secrets = rng.below(2) == 0;
        world.cache_fails = rng.below(4) == 0;
        // A drain leaves the commits that wait, and agents write on and tell nobody.
        if rng.below(2) == 0 {
            world.drain();
            for text in world.transcripts.values_mut() {
                if rng.below(2) == 0 {
                    *text += &moment(190);
                }
            }
        }
        let gives_way = rng.below(2) == 0;
        for _ in 0..=most_drains(&world) {
            let before = found(&world);
            let last = match gives_way {
                true => world.drain_in_turns(),
                false => world.drain().pop().unwrap(),
            };
            if !last.is_stalled && before == found(&world) {
                let mut left = world.queue.keys();
                return left.all(|name| is_kept(&world, name, &told));
            }
        }
        false
    });
}

/// A drain between two of its turns: what it says to the next one, and what it learned of transcripts.
type Turned = (Carried, Learned);

/// One turn of a drain that gives way after so many rounds, or of a new drain. None when it came to its end. When events come
/// during its last round it goes on, also when that round left nothing.
fn turn(world: &mut World, drain: Option<Turned>, rounds: usize, comes: bool) -> Option<Turned> {
    let (mut carried, learned) = drain.unwrap_or_default();
    world.remembered = learned;
    let queue = world.queue.clone();
    // As in the shell: once when the turn before ended, and once with what the queue has now.
    carried = carried.for_next_turn(|_| true);
    carried = carried.for_next_turn(|event| queue.contains_key(&event.to_string()));
    for _ in 0..rounds {
        let ended = world.round(carried);
        // One that was killed says nothing to anybody.
        let goes_on = ended.more || (comes && !ended.is_stalled);
        if !goes_on || world.writes == Some(0) {
            return None;
        }
        carried = ended.carried;
    }
    Some((carried, std::mem::take(&mut world.remembered)))
}

// REQ-CAPTURE-008, REQ-LINK-008, REQ-STORE-007 (ARCHITECTURE section 5.1): two drains take turns over one queue while agents work
// and commits are made, and either can be killed at any write. When all is quiet, what is left is there on purpose. Each transcript
// can be read, and each write that a drain lives to make is made: a commit that was judged without a transcript, for a fault that
// passes while drains work, can wait for its day's end, with one drain as well.
// model: Drain.QuietQueueIsDecided
#[test]
fn two_drains_that_take_turns_decide_every_event() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
        for (session, parent) in SESSIONS
            .map(|one| (one, None))
            .into_iter()
            .chain([(SUB, Some(ONE))])
        {
            world.write(session, &header(session, parent));
        }
        let mut told = Told::new();
        let mut drains = [None, None];
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
            world.unreadable.clear();
            (world.store_fails, world.states_fail, world.search_fails) = (false, false, false);
            note(&mut told, &world, n + 1);
            if rng.below(2) == 0 {
                let one = rng.below(2);
                world.writes = (rng.below(3) == 0).then(|| rng.below(12));
                let (drain, rounds) = (drains[one].take(), 1 + rng.below(2));
                drains[one] = turn(&mut world, drain, rounds, true);
                world.writes = None;
            }
        }
        // Nobody does anything any more. Those that gave way come to their end, and then others look.
        let most = most_drains(&world);
        for mut drain in drains {
            for _ in 0..100 {
                drain = match drain {
                    Some(_) => turn(&mut world, drain, 1, false),
                    None => break,
                };
            }
            assert!(drain.is_none(), "the drain does not end");
        }
        for _ in 0..=most {
            let before = found(&world);
            let last = world.drain().pop().unwrap();
            if !last.is_stalled && before == found(&world) {
                let mut left = world.queue.keys();
                return left.all(|name| is_kept(&world, name, &told));
            }
        }
        false
    });
}

// REQ-CAPTURE-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.1, "A drain ends"): whatever is in the queue, whatever fails and however
// the agents write on, also while a round reads and when the drain gives way after each one, it has at most three rounds for each
// event, two for each session and one more. Hooks of the agents can queue events meanwhile, and each counts as an event.
// model: Drain.ADrainEnds, Drain.ADrainIsBounded
#[test]
fn a_drain_is_bounded_however_the_transcripts_grow() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
        }
        for n in 0..rng.below(4) {
            let one = format!("{ONE}.{n}");
            world.write(&one, &(header(&one, Some(ONE)) + &a_line(&mut rng)));
        }
        world.cache_fails = rng.below(4) == 0;
        let gives_way = rng.below(2) == 0;
        let all: Vec<String> = world.transcripts.keys().cloned().collect();
        world.growing = all.iter().filter(|_| rng.below(2) == 0).cloned().collect();
        let (mut events, mut to_come) = (world.queue.len(), rng.below(3));
        let mut carried = Carried::default();
        let mut rounds = 0;
        while rounds <= 3 * events + 2 * all.len() {
            rounds += 1;
            let ended = world.round(carried);
            if !ended.more {
                return true;
            }
            carried = ended.carried;
            if gives_way {
                let queue = &world.queue;
                carried = carried.for_next_turn(|event| queue.contains_key(&event.to_string()));
            }
            for place in &all {
                if rng.below(3) > 0 {
                    *world.transcripts.get_mut(place).unwrap() += &a_line(&mut rng);
                }
            }
            if to_come > 0 {
                (events, to_come) = (events + 1, to_come - 1);
                let one = rng.pick(&SESSIONS);
                let event = session(world.now, one, Phase::Stop);
                world.add(1000 + events as u64, Body::Session(event));
            }
        }
        false
    });
}
