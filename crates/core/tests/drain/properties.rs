//! What holds for every queue, whatever is in it and whatever fails.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::Directory;
use register_core::drain::{
    Candidates, Carried, Fault, Parsed, SessionState, Standing, candidates, is_over,
};
use register_core::event::{self, Body, EventName, Pairs, Phase, Pushed, RemoteName, Rewrite};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::{self, Limits};
use register_core::record::{self, LinkKind};

use crate::events::{
    DAY, HERE, ONE, TWO, bytes, commit, commit_id, name, path, session, time, transcript_of,
};
use crate::format::{call, edit, edit_at, header, moment};
use crate::support::{Rng, check};
use crate::world::{Learned, World};

pub const SESSIONS: [&str; 3] = [ONE, TWO, "codex:three"];
/// The transcript of a session that `ONE` started. No event tells of it, and a marker can name it.
pub const SUB: &str = "claude-code:one.sub";
/// The same of one that `SUB` started.
pub const DEEP: &str = "claude-code:one.sub.deep";
/// Both, each with the session that started it.
pub const SUBS: [(&str, &str); 2] = [(SUB, ONE), (DEEP, SUB)];
/// The second worktree.
pub const OTHER: &str = "/work/other";
/// One in which no agent works.
pub const THIRD: &str = "/work/third";
pub const FILES: [&str; 3] = ["src/a.rs", "b.rs", "c/d.rs"];

/// The commits and the seconds at which they were made.
pub fn commits() -> Vec<(CommitId, u64)> {
    (0..4)
        .map(|n| (commit_id('a', n), 100 + 20 * n as u64))
        .collect()
}

/// A world to begin with. About half of them have a second worktree, and about half have room for one transcript in a round.
pub fn a_world(rng: &mut Rng) -> World {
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

pub fn a_line(rng: &mut Rng) -> String {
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

/// One thing that happens: a transcript grows, perhaps one of the `subs`, an event is queued, something breaks or is repaired, or
/// time passes.
pub fn step(rng: &mut Rng, world: &mut World, subs: &[(&str, &str)], n: u64) {
    let one = *rng.pick(&SESSIONS);
    let at = 80 + rng.below(100) as u64;
    match rng.below(16) {
        0..=2 => {
            let (one, parent) = match subs.get(rng.below(4)) {
                Some((sub, parent)) => (*sub, Some(*parent)),
                None => (one, None),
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
            let markers: &[&[&str]] = &[
                &[],
                &["claude-code"],
                &[ONE],
                &["codex:three"],
                &[SUB],
                &[DEEP],
            ];
            let markers = &markers[..4 + subs.len()];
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
                    updates: None,
                    pusher: None,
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
            1 => {
                // That of one session, or of all.
                let all = [SESSIONS[0], SESSIONS[1], SESSIONS[2], SUB, DEEP];
                let from = rng.below(all.len());
                let some = match rng.below(2) {
                    0 => &all[..],
                    _ => &all[from..=from],
                };
                world.fail_states(some, world.unwritten.is_empty());
            }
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
                if before.state(&named).is_some() && !before.is_state_unread(named.id()) {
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
                    world.transcripts.contains_key(&place) && !is_broken(world, &place);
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

/// Whether a file that is there cannot be read, or is gone when it is looked at.
pub fn is_broken(world: &World, place: &str) -> bool {
    world.unreadable.contains(place) || world.missing.contains(place)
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
            step(&mut rng, &mut world, &SUBS[..1], n + 1);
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
            step(&mut rng, &mut world, &SUBS, n + 1);
        }
        drain(&mut world);
        // When all is well again and every session has ended, nothing waits for more than a day.
        world.unreadable.clear();
        (world.store_fails, world.search_fails) = (false, false);
        world.unwritten.clear();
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

/// The events in which an agent told that its turn or its session ended, each with a session of the family and what its transcript
/// said then.
pub type Told = Vec<(String, SessionKey, String)>;

/// Notes what the event with this number told, if it told something of a transcript.
pub fn note(told: &mut Told, world: &World, n: u64) {
    let name = name(n).to_string();
    let Some(Ok(event::Parsed::Known(event))) = world.queue.get(&name).map(|one| event::parse(one))
    else {
        return;
    };
    if let Body::Session(event) = event.body()
        && event.phase != Phase::Start
    {
        let family = world.family(&event.session).into_iter();
        told.extend(family.map(|(session, text)| (name.clone(), session, text.clone())));
    }
}

/// Whether an agent wrote the event, about this session.
pub fn is_of(bytes: &[u8], session: &SessionKey) -> bool {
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

/// The commits of the events that are in the queue.
pub fn queued(world: &World) -> Vec<event::Commit> {
    let events = world
        .queue
        .values()
        .filter_map(|bytes| event::parse(bytes).ok());
    let commits = events.filter_map(|event| match event {
        event::Parsed::Known(event) => match event.body() {
            Body::Commit(commit) => Some(commit.clone()),
            _ => None,
        },
        event::Parsed::Newer => None,
    });
    commits.collect()
}

/// What the state files that can be read say of the sessions.
pub fn states(world: &World) -> BTreeMap<SessionKey, SessionState> {
    let states = world.states.iter();
    let states = states.filter(|((directory, session), _)| {
        *directory == Directory::Sessions && !world.is_state_unread(session)
    });
    let states = states.filter_map(|(_, bytes)| match SessionState::parse(bytes) {
        Ok(Parsed::Known(state)) => Some((state.session().clone(), state)),
        _ => None,
    });
    states.collect()
}

/// What a round knows of the sessions: what the state files say, with what the events in the queue of `before` said.
pub fn known(before: &World, world: &World) -> BTreeMap<SessionKey, SessionState> {
    with_queue(before, states(world))
}

/// The same with what no state file could say. The turn knows that until its end, also of a session to which only a marker led.
pub fn known_or_found(before: &World, world: &World) -> BTreeMap<SessionKey, SessionState> {
    let lost = world.lost.values().cloned();
    let lost = lost.map(|state| (state.session().clone(), state));
    with_queue(before, states(world).into_iter().chain(lost).collect())
}

fn with_queue(
    before: &World,
    mut known: BTreeMap<SessionKey, SessionState>,
) -> BTreeMap<SessionKey, SessionState> {
    for bytes in before.queue.values() {
        let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
            continue;
        };
        if let Body::Session(event) = event.body() {
            let old = known.remove(&event.session);
            let new = SessionState::fold(old, [event]).unwrap();
            known.insert(event.session.clone(), new);
        }
    }
    known
}

/// Whether the state file of its session has what the event says.
pub fn is_folded(world: &World, event: &event::Session) -> bool {
    let state = world.state(&event.session);
    state.is_some() && SessionState::fold(state.clone(), [event]) == state
}

/// The generated worlds fit both limits of 64 in §5.2. Add the direct evidence
/// seen for this event to the ordinary directory and marker candidates (D106).
pub fn for_event(
    world: &World,
    name: &str,
    commit: &event::Commit,
    states: &BTreeMap<SessionKey, SessionState>,
) -> Candidates {
    assert!(states.len() <= 64 && world.worktrees.len() <= 64);
    let worktrees: Vec<_> = world.worktrees.iter().map(|one| path(one)).collect();
    let mut found = candidates(commit, states, &worktrees);
    for session in world.direct.get(name).into_iter().flatten() {
        if let Some(state) = states.get(session)
            && commit.at.seconds().saturating_sub(state.last().seconds()) <= 30 * DAY
            && !found.sessions.contains(session)
        {
            found.sessions.push(session.clone());
        }
    }
    found
}

/// Whether a commit waits for a transcript, and rightly so (the `KeptOnPurpose` of the model): a session that is open and can have
/// made it, or that was started by one that can, stops before it, or cannot be read. Or the session has gone on past it, and nobody
/// has said so: no event did, the store has nothing of it, and it is none at whose file every drain looks, because the marker of a
/// commit in the queue names it and its agent is silent.
/// That `tried` calls the commit decided is no reason.
fn is_awaited(world: &World, name: &str, commit: &event::Commit, told: &Told) -> bool {
    let states = known_or_found(world, world);
    let found = for_event(world, name, commit, &states);
    let at = world.commits[&commit.commit].time;
    let named = queued(world).into_iter();
    let named: BTreeSet<SessionKey> = named.flat_map(|commit| commit.markers.sessions()).collect();
    let can_have = |session: &SessionKey| {
        let above = world.above(session);
        let mut line = [session].into_iter().chain(&above);
        line.any(|one| found.sessions.contains(one))
    };
    let waits_for = |session: &SessionKey| {
        let state = &states[session];
        let place = state.transcript().as_str();
        let text = world.transcripts.get(place);
        let text = text.filter(|_| !is_broken(world, place));
        if !text.is_some_and(|text| reaches_past(text, at)) {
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
        // A drain knows that by the state file alone. When there is none, the commit stays undecided and leads to the session again.
        // A `start` that could not be written down is not enough.
        let file = world.state(session);
        let is_looked_at = named.contains(session) && file.is_none_or(|state| state.is_silent());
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

/// Whether the state file of a session that the marker of the commit names cannot be written, and there is none.
fn lacks_its_state(world: &World, commit: &event::Commit) -> bool {
    let mut named = commit.markers.sessions().into_iter();
    named.any(|session| world.lost.contains_key(session.id()) && world.state(&session).is_none())
}

/// Whether the event stays in the queue on purpose, whatever else is in it.
pub fn is_kept(world: &World, name: &str, told: &Told) -> bool {
    use register_core::event::Parsed;
    let event = match register_core::event::parse(&world.queue[name]) {
        Ok(Parsed::Known(event)) => event,
        // Only a later version knows what to do with it.
        Ok(Parsed::Newer) => return true,
        Err(_) => return false,
    };
    // It was judged and waits.
    let is_decided = || {
        let name = EventName::parse(name).unwrap();
        world.is_paused || world.tried().is_decided(&name)
    };
    // When a later version wrote the file that would say so: it waits with the commits before it, or for its minute, while Git can
    // still tell what became of a commit that is not there.
    let is_newer = world.tried == NEWER;
    let waits = |id: &CommitId| {
        let is_gone = world.commits.get(id);
        let is_gone = is_gone.is_none_or(|made| made.standing == Standing::Gone);
        is_newer && (is_gone || queued(world).iter().any(|commit| commit.commit == *id))
    };
    // Git still works in its worktree, or nothing reaches the commit, which has a day for that.
    let is_early = |id: &CommitId| {
        let made = world.commits.get(id);
        made.is_some_and(|made| matches!(made.standing, Standing::Busy | Standing::Unreached))
    };
    match event.body() {
        // For a command that shares.
        Body::Pushed(_) => true,
        // The state file of its session cannot be written and lacks what this event or another one says.
        Body::Session(event) => {
            let is_unwritten = world.unwritten.contains(event.session.id());
            let knows = known(world, world);
            let lacks = world.state(&event.session).as_ref() != knows.get(&event.session);
            world.is_paused || (is_unwritten && lacks)
        }
        Body::Commit(event) => {
            let is_unwritten = lacks_its_state(world, event);
            let is_awaited = || is_awaited(world, name, event, told);
            is_early(&event.commit) || world.is_paused || is_unwritten || is_awaited()
        }
        Body::Rewrite(event) => {
            // What it passes on is not known before the old commit is decided, and before the rewrites that lead to that one.
            let chain = chain(world, event);
            // It waits with a commit that stays.
            let queued = queued(world).into_iter();
            let mut old = queued.filter(|commit| chain.contains(&commit.commit));
            let stays = old.any(|commit| lacks_its_state(world, &commit));
            stays || chain.iter().any(|id| is_early(id) || waits(id)) || is_decided()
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
        let is_family = rng.below(2) == 0;
        if is_family {
            a_family_at_work(&mut rng, &mut world, &mut told);
        }
        for n in 10..10 + *size as u64 {
            match is_family && rng.below(3) > 0 {
                true => family_step(&mut rng, &mut world, n),
                false => step(&mut rng, &mut world, &SUBS, n),
            }
            note(&mut told, &world, n);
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
        let mut left = most_drains(&world) + 1;
        while left > 0 {
            left -= 1;
            let before = found(&world);
            let last = match gives_way {
                true => world.drain_in_turns(),
                false => world.drain().pop().unwrap(),
            };
            if before != found(&world) {
                continue;
            }
            if last.is_stalled {
                // The store cannot be written either, so nothing is kept of what a turn read. Each turn takes the event again that
                // stays for its state, and has no room for it a second time. The drain ends with the word that it settles nothing
                // more, and all is still there when the store can be written again.
                if gives_way && world.store_fails && !world.unwritten.is_empty() {
                    world.store_fails = false;
                    left = most_drains(&world) + 1;
                }
            } else {
                let mut left = world.queue.keys();
                return left.all(|name| is_kept(&world, name, &told));
            }
        }
        false
    });
}

/// What a later version of the program can write into `tried`.
const NEWER: &[u8] = br#"{"t":"tried","v":3}"#;

/// A session with one that it started, and perhaps one that this one started. It works in the first worktree and those below it in the
/// second one, where a commit has named them (the scenarios `NewsElsewhere` and `NewsMeanwhile` of the model).
pub fn a_family_at_work(rng: &mut Rng, world: &mut World, told: &mut Told) {
    world.worktrees = [HERE, OTHER].map(str::to_string).into();
    // It is past every commit, or commits wait for it as well.
    let (last, phase) = *rng.pick(&[(85, Phase::Start), (185, Phase::Stop), (185, Phase::End)]);
    world.write(ONE, &(header(ONE, None) + &moment(85) + &moment(last)));
    let started = event::Session {
        cwd: path(HERE),
        ..session(last, ONE, phase)
    };
    world.add(1, Body::Session(started));
    for (n, (sub, parent)) in SUBS[..1 + rng.below(2)].iter().enumerate() {
        world.write(sub, &(header(sub, Some(parent)) + &moment(85)));
        by_a_sub_session(world, 2 + n as u64, sub, 0);
    }
    note(told, world, 1);
    world.drain();
}

/// A commit in the second worktree by a sub-session.
fn by_a_sub_session(world: &mut World, n: u64, sub: &str, commit_at: usize) {
    let (id, at) = commits()[commit_at].clone();
    let made = event::Commit {
        worktree: path(OTHER),
        ..commit(at, &id, &[sub])
    };
    world.add(n, Body::Commit(made));
}

/// What happens to that family: a person commits where the first session works, a sub-session writes on, commits elsewhere, or tells
/// of itself there.
pub fn family_step(rng: &mut Rng, world: &mut World, n: u64) {
    let sub = SUBS[rng.below(2)].0;
    match rng.below(5) {
        0 => {
            let (id, at) = rng.pick(&commits()[1..]).clone();
            world.add(n, Body::Commit(commit(at, &id, &[])));
        }
        1 => by_a_sub_session(world, n, sub, rng.below(4)),
        2 => {
            let phase = *rng.pick(&[Phase::Stop, Phase::End]);
            let told = event::Session {
                cwd: path(OTHER),
                ..session(100 + rng.below(90) as u64, sub, phase)
            };
            world.add(n, Body::Session(told));
        }
        _ => {
            if let Some(text) = world.transcripts.get_mut(&transcript_of(sub)) {
                *text += &moment(100 + rng.below(90) as u64);
            }
        }
    }
}

/// Something becomes of the files that a drain reads: one of a transcript cannot be read or is gone, or is there again, or a later
/// version of the program wrote `tried`.
pub fn trouble(rng: &mut Rng, world: &mut World) {
    let all = [ONE, TWO, "codex:three", SUB, DEEP];
    let place = transcript_of(rng.pick(&all));
    let files = match rng.below(60) {
        0 => {
            world.tried = NEWER.to_vec();
            return;
        }
        1..=10 => &mut world.unreadable,
        11..=20 => &mut world.missing,
        21..=23 => {
            // Not even its name is there, as when the agent tidies up.
            world.transcripts.remove(&place);
            return;
        }
        _ => return,
    };
    if !files.remove(&place) {
        files.insert(place);
    }
}

/// Each transcript can be read, each write is made, and Git answers.
fn all_is_well(world: &mut World) {
    world.unreadable.clear();
    world.missing.clear();
    (world.store_fails, world.search_fails) = (false, false);
    world.unwritten.clear();
    let sessions = SESSIONS.map(|one| (one, None)).into_iter();
    for (one, parent) in sessions.chain(SUBS.map(|(sub, parent)| (sub, Some(parent)))) {
        let text = world.transcripts.entry(transcript_of(one));
        text.or_insert_with(|| header(one, parent));
    }
    for made in world.commits.values_mut() {
        if matches!(made.standing, Standing::Failed(_)) {
            made.standing = Standing::Here;
        }
    }
}

/// A drain between two of its turns: what it says to the next one, and what it learned of transcripts.
pub type Turned = (Carried, Learned);

/// One turn of a drain that gives way after so many rounds, or of a new drain. None when it came to its end. When events come
/// during its last round it goes on, also when that round left nothing.
pub fn turn(
    world: &mut World,
    drain: Option<Turned>,
    rounds: usize,
    comes: bool,
) -> Option<Turned> {
    let (carried, learned) = drain.unwrap_or_default();
    world.lost.clear();
    let queue = &world.queue;
    // As in the shell: once when the turn before ended, and once with what the queue has now.
    let carried = carried.for_next_turn(|_| true);
    let carried = carried.for_next_turn(|event| queue.contains_key(&event.to_string()));
    go_on(world, (carried, learned), rounds, comes)
}

/// The next rounds of a turn. Nobody else had the lock since the last one.
pub fn go_on(
    world: &mut World,
    (mut carried, learned): Turned,
    rounds: usize,
    comes: bool,
) -> Option<Turned> {
    world.remembered = learned;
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
// and commits are made, and either can be killed at any write. Between any two rounds a transcript cannot be read, or is gone, or is
// there again, and a later version can have written `tried`. When all is quiet, what is left is there on purpose.
// model: Drain.QuietQueueIsDecided, Drain.EveryEventIsDecided (Vanishes, Appears, Newer)
#[test]
fn two_drains_that_take_turns_decide_every_event() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
        let mut told = Told::new();
        let mut drains = [None, None];
        let is_family = rng.below(2) == 0;
        if is_family {
            a_family_at_work(&mut rng, &mut world, &mut told);
        }
        for n in 10..10 + *size as u64 {
            match is_family && rng.below(3) > 0 {
                true => family_step(&mut rng, &mut world, n),
                false => step(&mut rng, &mut world, &SUBS, n),
            }
            trouble(&mut rng, &mut world);
            note(&mut told, &world, n);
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
        // Where nobody can count what fails, an event is tried for as long as it fails.
        if world.tried == NEWER {
            all_is_well(&mut world);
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
            step(&mut rng, &mut world, &SUBS, n + 1);
        }
        for n in 0..rng.below(4) {
            let one = format!("{ONE}.{n}");
            world.write(&one, &(header(&one, Some(ONE)) + &a_line(&mut rng)));
        }
        world.cache_fails = rng.below(4) == 0;
        for one in SESSIONS {
            world.fail_states(&[one], rng.below(3) == 0);
        }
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

/// Replay one step schedule of a_drain_in_turns_leaves_what_one_drain_leaves, including
/// the seed indirection used by check. These cases are outside the ordinary 3,000.
fn extra_turns(seed: u64) -> World {
    let mut rng = Rng::new(Rng::new(seed).next());
    let mut world = a_world(&mut rng);
    for n in 1..=(1 + seed % 40) {
        step(&mut rng, &mut world, &SUBS[..1], n);
    }
    world.room = Some(1);
    world.failed_writes = Some(Vec::new());
    world
}

/// Unlike the human-readable labels alone, these comparisons include the commit, origin,
/// time and evidence. Compare direct links separately from those introduced by a rewrite.
fn assert_same_outcome(seed: u64, one: &World, turns: &World) {
    let records = |world: &World, direct: bool| {
        let mut records = BTreeSet::new();
        for (_, bytes) in world.ledger.files() {
            if let Ok(record::Parsed::Known(record)) = record::parse(bytes)
                && let record::Body::Link(link) = record.body()
                && (!direct || link.kind() != LinkKind::Rewritten)
            {
                records.insert(bytes.to_vec());
            }
        }
        records
    };
    let pairs = |world: &World| {
        let mut pairs = BTreeSet::new();
        for (_, bytes) in world.ledger.files() {
            if let Ok(record::Parsed::Known(record)) = record::parse(bytes)
                && let record::Body::Link(link) = record.body()
            {
                pairs.insert((link.commit().clone(), link.session().clone()));
            }
        }
        pairs
    };
    assert_eq!(pairs(one), pairs(turns), "seed {seed}");
    assert_eq!(
        records(one, true),
        records(turns, true),
        "direct links of seed {seed}"
    );
    assert_eq!(
        records(one, false),
        records(turns, false),
        "origins of seed {seed}"
    );
    assert_eq!(
        left(one),
        left(turns),
        "snapshots and failed files of seed {seed}"
    );
    assert_eq!(one.queue, turns.queue, "queue of seed {seed}");
}

/// These rewrites have a single fault that can charge them: a Git write that actually
/// includes one of their records. Handling a commit and its rewrite in different turns
/// can put the rewrite on hold without submitting any write for it.
fn assert_write_counts(before: &World, after: &World, seed: u64) {
    let attempts = after.failed_writes.as_ref().unwrap();
    let mut charged = false;
    for (name, bytes) in &before.queue {
        let Some(name) = EventName::parse(name) else {
            continue;
        };
        let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
            continue;
        };
        let Body::Rewrite(rewrite) = event.body() else {
            continue;
        };
        let pairs = rewrite.pairs.as_slice();
        let writes = attempts
            .iter()
            .filter(|plan| pairs.iter().any(|pair| plan.contains(pair)))
            .count();
        assert!(writes <= 1, "seed {seed}, {name}");
        let count = after.tries(&name);
        assert_eq!(
            count,
            before.tries(&name) + writes as u64,
            "seed {seed}, {name}"
        );
        charged |= writes > 0;
    }
    // Exercise a previous failure as well as a first one. No try is spent by the identity witness.
    for (event, prior) in match seed {
        62185 => &[(24, 0)][..],
        109063 => &[(21, 0)],
        177033 => &[(16, 1), (31, 0)],
        _ => &[],
    } {
        let key = name(*event);
        assert_eq!(before.tries(&key), *prior);
        assert!(after.has_event(*event));
    }
    if matches!(seed, 4948 | 45264) {
        assert!(!charged);
    }
}

// REQ-CAPTURE-008, REQ-LINEAGE-001, D104. Check the actual question sent to Git,
// not just whether something else in the same drain failed.
// model: Drain.OnlyFailuresCount
#[test]
fn a_rewrite_pays_for_its_own_failed_write_once() {
    for seed in [4948, 62185, 109063, 177033, 45264] {
        let before = extra_turns(seed);
        let mut one = before.clone();
        let mut turns = before.clone();
        one.drain();
        turns.drain_in_turns();
        assert_write_counts(&before, &one, seed);
        assert_write_counts(&before, &turns, seed);
    }
}

// REQ-CAPTURE-008, REQ-LINEAGE-001. Once the store and session-state writes work
// again, a normal drain can continue either schedule without a lost link or event.
#[test]
fn recovery_preserves_the_decisions_across_turns() {
    for seed in [4948, 62185, 109063, 177033, 45264] {
        let mut one = extra_turns(seed);
        let mut turns = one.clone();
        one.drain();
        turns.drain_in_turns();
        assert_same_outcome(seed, &one, &turns);
        for world in [&mut one, &mut turns] {
            world.store_fails = false;
            world.unwritten.clear();
            let counts = failed(world)
                .into_iter()
                .map(|(name, n)| (name.clone(), n))
                .collect::<BTreeMap<_, _>>();
            world.drain();
            for (name, count) in counts {
                if world.queue.contains_key(&name) {
                    let key = EventName::parse(&name).unwrap();
                    assert!(
                        (count..=count + 1).contains(&world.tries(&key)),
                        "seed {seed}, {name}"
                    );
                }
            }
        }
        assert_same_outcome(seed, &one, &turns);
    }
}

// REQ-LINEAGE-001, D105. A2→B1→A0→A2, no object for B1. The first event
// alone tells us that Git left B1 unchanged. It must still be there after
// a round that cannot yet settle the amend from B1.
// model: RealSource.AmendHasWitness, RealSource.OnlyAmendOrigin
#[test]
fn a_rebase_pair_that_names_itself_survives_a_restart_in_a_cycle() {
    let before = extra_turns(45264);
    let mut one = before.clone();
    one.drain();
    let mut restarted = before;
    let first = restarted.round(Carried::default());
    assert!(first.more && restarted.has_event(15));
    assert!(restarted.has_event(1));
    restarted.drain();
    let origins = |world: &World| {
        let mut found = BTreeSet::new();
        for (_, bytes) in world.ledger.files() {
            if let Ok(record::Parsed::Known(record)) = record::parse(bytes)
                && let record::Body::Link(link) = record.body()
                && link.commit() == &commit_id('a', 0)
                && link.session().as_str() == "codex:three"
                && let Some(origin) = link.origin()
            {
                found.insert((origin.clone(), crate::world::say(link)));
            }
        }
        found
    };
    let expected = BTreeSet::from([(
        commit_id('b', 1),
        "codex:three rewritten rewrite:amend".to_string(),
    )]);
    assert_eq!(origins(&one), expected);
    assert_eq!(origins(&restarted), expected);
}

// REQ-LINK-008, REQ-CAPTURE-009 (D106, no_event_is_held_up seed 1). A marker in OTHER
// brings the round facts about HERE. Only direct evidence in those facts lets the
// earlier commit wait for this session. The session's hook still knows only OTHER.
// model: SessionEvidence.OnlyDirectEvidence, Drain.NoEventIsHeldUp
#[test]
fn a_commit_can_wait_for_work_seen_in_another_worktree() {
    let elsewhere = "codex:three";
    let edit_here = edit(107, "c/d.rs");
    for (line, asked, waits) in [
        (edit_here.clone(), true, true),
        (call(107, None, "make"), true, true),
        (edit_here.clone(), false, false),
        (moment(107), true, false),
        (edit_at(107, &format!("{HERE}2/a")), true, false),
        (edit_at(107, &format!("{HERE}/../a")), true, false),
        (edit_at(107, &format!("{HERE}/inner/a")), true, false),
        (edit_here + &moment(141), true, false),
    ] {
        let mut world = World::new(200);
        world.worktrees.push(OTHER.to_string());
        world.worktrees.push(format!("{HERE}/inner"));
        world.write(elsewhere, &(header(elsewhere, None) + &line));
        let id = commit_id('a', 2);
        world.made(&id, 140, &[]);
        let made = commit(140, &id, &[]);
        world.add(1, Body::Commit(made.clone()));
        if asked {
            world.add(
                2,
                Body::Commit(event::Commit {
                    worktree: path(OTHER),
                    ..commit(140, &id, &[elsewhere])
                }),
            );
        }
        world.add(
            3,
            Body::Session(event::Session {
                cwd: path(OTHER),
                ..session(113, elsewhere, Phase::Start)
            }),
        );
        world.drain();
        assert_eq!(world.has_event(1), waits, "{line} {asked}");
        let waiting = |world: &World| is_awaited(world, &name(1).to_string(), &made, &Told::new());
        assert_eq!(waiting(&world), waits, "{line} {asked}");
        if waits {
            // Replacing the file with one with no direct paths removes this reason to wait.
            world.write(elsewhere, &(header(elsewhere, None) + &moment(120)));
            world.drain();
            assert!(!world.has_event(1));
            assert!(!waiting(&world));
        }
    }
}

// REQ-CAPTURE-009, REQ-LINK-008 (D104, D106, seed 1114). The first commit must
// stay for its marker's state. The second has no room yet to show that TWO
// edited the first commit's file from a different worktree.
// model: Drain.OnlyFailuresCount, SessionEvidence.OnlyDirectEvidence
#[test]
fn a_kept_commit_sees_work_that_had_no_room_until_the_next_round() {
    let named = "codex:three";
    let mut world = World::new(DAY + 200);
    world.worktrees.push(OTHER.to_string());
    world.room = Some(1);
    world.fail_states(&[named], true);
    world.write(ONE, &(header(ONE, None) + &moment(135)));
    world.write(TWO, &(header(TWO, None) + &edit(87, "src/a.rs")));
    world.add(1, Body::Session(session(140, ONE, Phase::Stop)));
    for (n, who) in [(2, TWO), (3, named)] {
        world.add(
            n,
            Body::Session(event::Session {
                cwd: path(OTHER),
                ..session(106, who, Phase::Start)
            }),
        );
    }
    let here = commit_id('a', 1);
    let there = commit_id('a', 2);
    world.made(&here, 120, &["src/a.rs"]);
    world.made(&there, 140, &[]);
    world.add(4, Body::Commit(commit(120, &here, &[named])));
    world.add(
        5,
        Body::Commit(event::Commit {
            worktree: path(OTHER),
            ..commit(140, &there, &[])
        }),
    );

    let mut together = world.clone();
    together.room = None;
    assert_eq!(together.drain().len(), 1);
    let mut turns = world.clone();
    assert_eq!(world.drain().len(), 2);
    turns.drain_in_turns();
    assert_eq!(turns.rounds, 2);
    for after in [&world, &turns] {
        assert!(after.has_event(3) && after.has_event(4) && !after.has_event(5));
        assert_eq!(after.tries(&name(4)), 0);
        assert!(after.tried.is_empty() || !after.tried().is_decided(&name(4)));
        let edited = crate::events::key(TWO);
        let pair = after.ledger.pair(&here, &edited);
        assert_eq!(pair.links().len(), 1);
        assert_eq!(pair.links()[0].kind(), LinkKind::Assisted);
        assert_eq!(pair.links()[0].evidence(), [record::Evidence::Files(1)]);
        assert_captured(after, &edited);
    }
    assert_same_outcome(1114, &world, &turns);
    assert_same_outcome(1114, &world, &together);
    for after in [&mut world, &mut turns] {
        after.fail_states(&[named], false);
        after.drain();
        assert!(after.queue.is_empty());
    }
    assert_same_outcome(1114, &world, &turns);
}
