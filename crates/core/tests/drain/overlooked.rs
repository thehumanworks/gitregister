//! No commit leaves the queue without a link that the transcripts or the last captures show, whatever fails (DECISIONS D82, D88, D104).

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{History, Member, Presence, SessionState, Standing, decide};
use register_core::event::{self, Body, EventName, Phase};
use register_core::ids::SessionKey;
use register_core::link::Observer;

use crate::events::{ONE, TWO, key, path, time, transcript_of};
use crate::properties::{
    DEEP, SUB, SUBS, Told, a_family_at_work, a_world, family_step, for_event, go_on, is_broken,
    is_folded, is_of, known_or_found, step, trouble, turn,
};
use crate::support::{Rng, check};
use crate::world::World;

/// The sessions that can have made a commit, each with the main one through which it can, as the round knows them. The states are
/// those that `after` has, with what the events in the queue said and what the round found for the marker of any commit. A session that
/// only the marker of this one names is one when there is something of it. One whose file is not listed any more is one when the store
/// has it: otherwise nobody can tell who started it. One whose state file cannot be read is not looked for.
fn can_have_made(
    before: &World,
    after: &World,
    name: &str,
    commit: &event::Commit,
) -> BTreeSet<(SessionKey, SessionKey)> {
    let states = known_or_found(before, after);
    let found = for_event(after, name, commit, &states);
    let searched = found.search.iter();
    let searched = searched.filter(|session| !before.is_state_unread(session.id()));
    let searched = searched.filter(|session| before.facts(session).is_some());
    let mut all = BTreeSet::new();
    for main in found.sessions.iter().chain(searched) {
        let family = before.family(main).into_iter().map(|(session, _)| session);
        let family = family.filter(|session| is_listed(before, session, main));
        for session in family.chain(before.below(main)).chain([main.clone()]) {
            all.insert((session, main.clone()));
        }
    }
    all
}

/// Whether a session is found by its file from a main one: its own is there, and those of the sessions between the two. What was started
/// by one whose file is gone counts as gone too (the model has a family of two levels, where nothing is between).
fn is_listed(world: &World, session: &SessionKey, main: &SessionKey) -> bool {
    let above = world.above(session);
    let between = above.iter().take_while(|one| *one != main);
    let mut all = [session].into_iter().chain(between);
    all.all(|one| {
        let place = transcript_of(one.as_str());
        session == main || world.transcripts.contains_key(&place)
    })
}

/// The sessions that a commit is linked to by what the transcripts say, and by the last capture where one cannot be read or is
/// gone.
fn makers(before: &World, after: &World, name: &str, commit: &event::Commit) -> Vec<SessionKey> {
    let states = known_or_found(before, after);
    let mut facts = BTreeMap::new();
    for (session, main) in can_have_made(before, after, name, commit) {
        let is_listed = is_listed(before, &session, &main);
        let fact = facts.entry(session.clone()).or_insert(None);
        *fact = match is_listed {
            true => before.facts(&session),
            false => fact.take().or_else(|| before.facts_in_store(&session)),
        };
    }
    let members = facts.iter().map(|(session, facts)| {
        let is_open = states.get(session).is_some_and(SessionState::is_open);
        let presence = match (is_open, facts) {
            (false, _) => Presence::Closed,
            (true, Some(_)) => Presence::Open,
            (true, None) => Presence::Unread,
        };
        let facts = facts.as_ref();
        (session.clone(), Member { facts, presence })
    });
    let made = &after.commits[&commit.commit];
    let history = History {
        time: made.time,
        changed: made.changed.clone(),
    };
    let (members, now) = (members.collect(), time(after.now));
    let worktrees: Vec<_> = after.worktrees.iter().map(|one| path(one)).collect();
    let observer = Observer::from(commit);
    let decided = decide(commit, &observer, &history, &worktrees, &members, now).unwrap();
    let links = decided.links.iter();
    links.map(|link| link.session().clone()).collect()
}

/// Whether a session that can have made the commit cannot be read, and the store does not have it as far as the commit, and an
/// event of it is tried again. A sub-session whose file is not listed any more counts only for an event of its own: that of the session
/// that started it does not fail for it.
///
/// The file of a sub-session can be there and that of the one between it and the main session not. Then only a round that takes its event
/// looks at it, and `is_unknown` says what counts for another one.
fn is_missing(
    before: &World,
    after: &World,
    name: &str,
    commit: &event::Commit,
    is_unknown: bool,
) -> bool {
    let at = after.commits[&commit.commit].time;
    let asks = |session: &SessionKey| {
        let mut events = before.queue.values().filter(|one| is_of(one, session));
        events.any(|one| asks_for_capture(one))
    };
    let mut all = can_have_made(before, after, name, commit).into_iter();
    all.any(|(session, main)| {
        let place = transcript_of(session.as_str());
        let is_there = is_listed(before, &session, &main);
        let is_unread = is_broken(before, &place)
            || !before.transcripts.contains_key(&place)
            || (is_unknown && !is_there);
        let stored = before.facts_in_store(&session);
        let is_past = stored.is_some_and(|facts| facts.last().is_some_and(|last| last > at));
        is_unread && !is_past && (asks(&session) || (is_there && asks(&main)))
    })
}

pub fn asks_for_capture(bytes: &[u8]) -> bool {
    match event::parse(bytes) {
        Ok(event::Parsed::Known(event)) => {
            matches!(event.body(), Body::Session(event) if event.phase != Phase::Start)
        }
        _ => false,
    }
}

/// That each commit whose event is done has the links that it should have, and that no commit fails which can be decided.
fn assert_linked(before: &World, after: &World) {
    let is_well = !before.store_fails && !before.search_fails;
    // Nobody knows where such a session works, as long as its event is there.
    let is_state_unread = !before.of_unread_states().is_empty();
    let mut unread = after.unread_states.iter();
    let was_state_unread = unread.any(|name| before.queue.contains_key(name));
    for (name, bytes) in &before.queue {
        let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
            continue;
        };
        let Body::Commit(commit) = event.body() else {
            continue;
        };
        if after.commits[&commit.commit].standing != Standing::Here {
            continue;
        }
        let event = EventName::parse(name).unwrap();
        let is_aside = after.set_aside.contains(name);
        if is_aside || after.tries(&event) > before.tries(&event) {
            assert!(
                !is_well || was_state_unread || is_missing(before, after, name, commit, true),
                "{name} failed"
            );
        } else if !after.queue.contains_key(name) {
            assert!(
                !is_state_unread && !is_missing(before, after, name, commit, false),
                "{name} was decided"
            );
            for session in makers(before, after, name, commit) {
                let pair = after.ledger.pair(&commit.commit, &session);
                assert!(!pair.links().is_empty(), "{name} {session:?}");
            }
        }
    }
}

/// That the state file has what each event of a session said that left the queue, done or set aside. And that there is one of each
/// session that the marker of a commit names whose event left it, when the round knew where the session works.
fn assert_folded(before: &World, after: &World) {
    for (name, bytes) in &before.queue {
        if after.queue.contains_key(name) {
            continue;
        }
        let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
            continue;
        };
        match event.body() {
            // It is set aside for that.
            Body::Session(event) if before.is_state_unread(event.session.id()) => {
                assert!(after.set_aside.contains(name), "{name}");
            }
            Body::Session(event) => {
                assert!(is_folded(after, event), "{name} was not written down");
            }
            Body::Commit(commit) if after.commits[&commit.commit].standing == Standing::Here => {
                let known = known_or_found(before, after);
                for session in commit.markers.sessions() {
                    let is_there = after.state(&session).is_some();
                    let is_known = known.contains_key(&session);
                    assert!(
                        is_there || !is_known,
                        "{name}: nothing leads to {session:?}"
                    );
                }
            }
            _ => {}
        }
    }
}

/// The state file of a session cannot be read, or it can again. Or somebody pauses the capture in the middle of a round.
fn state_trouble(rng: &mut Rng, world: &mut World) {
    world.is_paused_meanwhile = rng.below(20) == 0;
    if rng.below(6) == 0 {
        let all = [ONE, TWO, "codex:three", SUB, DEEP];
        let state = key(rng.pick(&all)).id().as_str().to_string();
        if !world.unreadable.remove(&state) {
            world.unreadable.insert(state);
        }
    }
}

/// Lets agents work while files fail, and drains that give way or are killed look at the queue. `watch` sees the world before and after
/// each round.
fn whatever_fails(watch: fn(&World, &World)) {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
        world.watch = Some(watch);
        // A drain between two of its rounds, and how many rounds there were then.
        let (mut drain, mut rounds) = (None, 0);
        let is_family = rng.below(2) == 0;
        if is_family {
            a_family_at_work(&mut rng, &mut world, &mut Told::new());
        }
        for n in 10..10 + *size as u64 {
            match is_family && rng.below(3) > 0 {
                true => family_step(&mut rng, &mut world, n),
                false => step(&mut rng, &mut world, &SUBS, n),
            }
            trouble(&mut rng, &mut world);
            state_trouble(&mut rng, &mut world);
            // When nobody else had the lock since then, it can go on in the same turn.
            let has_lock = rounds == world.rounds && rng.below(2) == 0;
            if rng.below(2) == 0 {
                if drain.is_none() {
                    world.unread_states.clear();
                }
                world.writes = (rng.below(6) == 0).then(|| rng.below(12));
                drain = match drain {
                    Some(drain) if has_lock => go_on(&mut world, drain, 1, true),
                    drain => turn(&mut world, drain, 1, true),
                };
                world.writes = None;
                rounds = world.rounds;
            }
        }
        true
    });
}

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE section 5.2, DECISIONS D82, D104): transcripts are captured, and then they cannot
// be read or are gone, for a while or for good, and the state files of sessions cannot be written. A drain gives way between its
// rounds or goes on, and can be killed at any write. A commit that leaves the queue has every link that is found in what the
// transcripts say and, where one cannot be used, in what the store has of it. So it is also when the day of the commit is over.
// One fails only for a session with an event of its own that cannot be read, when the store does not have it as far as the
// commit, and then it does fail.
// model: Drain.NoLinkIsOverlooked, Drain.NoEventIsLost, Drain.NoCommitFailsForAnother, Drain.OnlyFailuresCount (Vanishes, SubVanishes, Broken, Unwritten, UnwrittenFull, UnwrittenPaused, SubGone, NamedAtOnce, NamedByAnother, NamedFamily, NamedNoRoom, NamedPaused)
#[test]
fn no_link_is_overlooked() {
    whatever_fails(assert_linked);
}

// REQ-LINK-008 (D106). The event mentions only OTHER, the direct edit is in HERE.
// The oracle must require the files link even without a marker on the commit.
// model: Drain.NoLinkIsOverlooked, SessionEvidence.EveryCaseIsDecided
#[test]
fn an_edit_seen_in_another_worktree_requires_a_link() {
    use crate::events::{commit, commit_id, name, session};
    use crate::format::{edit, header, moment};
    use crate::properties::OTHER;

    let mut before = World::new(200);
    before.worktrees.push(OTHER.to_string());
    before.write(ONE, &(header(ONE, None) + &edit(107, "a") + &moment(150)));
    let id = commit_id('a', 2);
    before.made(&id, 140, &["a"]);
    let made = commit(140, &id, &[]);
    before.add(1, Body::Commit(made.clone()));
    before.add(
        2,
        Body::Session(event::Session {
            cwd: path(OTHER),
            ..session(150, ONE, Phase::Stop)
        }),
    );
    let mut after = before.clone();
    after.round(Default::default());
    assert!(!after.has_event(1));
    assert_eq!(
        makers(&before, &after, &name(1).to_string(), &made),
        [key(ONE)]
    );
    assert_linked(&before, &after);
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D104): an event of a session is all that says where the
// session works until its state file has it. Of a session that only a marker names it is the commit.
// model: Drain.NoEventLeavesUnfolded (Unwritten, UnwrittenEver, UnwrittenTurns, NamedByAnother, NamedNoRoom, Recreated)
#[test]
fn no_event_leaves_unfolded() {
    whatever_fails(assert_folded);
}
