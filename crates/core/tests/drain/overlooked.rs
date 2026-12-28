//! No commit leaves the queue without a link that the transcripts or the last captures show, whatever fails (DECISIONS D82, D88).

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{History, Member, Presence, SessionState, Standing, candidates, decide};
use register_core::event::{self, Body, EventName, Phase};
use register_core::ids::SessionKey;

use crate::events::{path, time, transcript_of};
use crate::properties::{
    SUBS, Told, a_family_at_work, a_world, family_step, is_broken, is_of, states, step, trouble,
    turn,
};
use crate::support::{Rng, check};
use crate::world::World;

/// The sessions that can have made a commit, each with the main one through which it can, as the round knows them. The states are
/// those that `after` has. A session that only a marker names is one when there is something of it. One that the marker of another
/// commit named for the first time in the round is none: a commit is matched before anybody looks for that.
fn can_have_made(
    before: &World,
    after: &World,
    commit: &event::Commit,
) -> BTreeSet<(SessionKey, SessionKey)> {
    let named = commit.markers.sessions();
    let has_told = |session: &SessionKey| before.queue.values().any(|one| is_of(one, session));
    let mut states = states(after);
    states.retain(|session, _| {
        before.state(session).is_some() || has_told(session) || named.contains(session)
    });
    let worktrees: Vec<_> = after.worktrees.iter().map(|one| path(one)).collect();
    let found = candidates(commit, &states, &worktrees);
    let known = found.search.iter();
    let known = known.filter(|session| before.facts(session).is_some());
    let mut all = BTreeSet::new();
    for main in found.sessions.iter().chain(known) {
        let family = before.family(main).into_iter().map(|(session, _)| session);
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
fn makers(before: &World, after: &World, commit: &event::Commit) -> Vec<SessionKey> {
    let states = states(after);
    let mut facts = BTreeMap::new();
    for (session, main) in can_have_made(before, after, commit) {
        let is_listed = is_listed(before, &session, &main);
        let known = facts.entry(session.clone()).or_insert(None);
        *known = match is_listed {
            true => before.facts(&session),
            false => known.take().or_else(|| before.facts_in_store(&session)),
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
    let decided = decide(commit, &history, &worktrees, &members, now).unwrap();
    let links = decided.links.iter();
    links.map(|link| link.session().clone()).collect()
}

/// Whether a session that can have made the commit cannot be read, and the store does not have it as far as the commit, and an
/// event of it is tried again. A file that is found for a marker counts as if an event had named it, when the store has nothing of
/// the session. A sub-session whose file is not listed any more is none: nobody can tell that it was there.
fn is_missing(before: &World, after: &World, commit: &event::Commit) -> bool {
    let at = after.commits[&commit.commit].time;
    let asks = |session: &SessionKey| {
        let mut events = before.queue.values().filter(|one| is_of(one, session));
        events.any(|one| asks_for_capture(one))
    };
    let is_found = |session: &SessionKey| {
        let place = transcript_of(session.as_str());
        before.transcripts.contains_key(&place)
            && before.unreadable.contains(&place)
            && before.facts_in_store(session).is_none()
    };
    let mut named = commit.markers.sessions().into_iter();
    let has_told = |session: &SessionKey| before.queue.values().any(|one| is_of(one, session));
    if named.any(|one| before.state(&one).is_none() && !has_told(&one) && is_found(&one)) {
        return true;
    }
    let mut all = can_have_made(before, after, commit).into_iter();
    all.any(|(session, main)| {
        let place = transcript_of(session.as_str());
        let is_there = is_listed(before, &session, &main);
        let is_unread = is_broken(before, &place) || !before.transcripts.contains_key(&place);
        let stored = before.facts_in_store(&session);
        let is_past = stored.is_some_and(|facts| facts.last().is_some_and(|last| last > at));
        is_unread && is_there && !is_past && (asks(&main) || asks(&session))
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

/// Whether an event of a session is in the queue and the state of the session does not have what it says, because the state could not be
/// written. The later rounds of the same drain do not know where the session worked, so they can decide a commit without it. The model
/// has no such step.
fn has_unwritten_state(before: &World, after: &World) -> bool {
    let states = states(after);
    before.queue.values().any(|bytes| {
        let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
            return false;
        };
        let Body::Session(event) = event.body() else {
            return false;
        };
        let state = states.get(&event.session).cloned();
        state.is_none() || SessionState::fold(state.clone(), [event]) != state
    })
}

/// That each commit whose event is done has the links that it should have, and that no commit fails which can be decided.
fn assert_linked(before: &World, after: &World) {
    if has_unwritten_state(before, after) {
        return;
    }
    let is_well = !before.store_fails && !before.states_fail && !before.search_fails;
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
                !is_well || is_missing(before, after, commit),
                "{name} failed"
            );
        } else if !after.queue.contains_key(name) {
            assert!(!is_missing(before, after, commit), "{name} was decided");
            for session in makers(before, after, commit) {
                let pair = after.ledger.pair(&commit.commit, &session);
                assert!(!pair.links().is_empty(), "{name} {session:?}");
            }
        }
    }
}

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE section 5.2, DECISIONS D82): transcripts are captured, and then they cannot be read or are
// gone, for a while or for good. A drain gives way between its rounds, and can be killed at any write. A commit that leaves the
// queue has every link that is found in what the transcripts say and, where one cannot be used, in what the store has of it. So it
// is also when the day of the commit is over. One fails only for a session with an event of its own that cannot be read, when the
// store does not have it as far as the commit, and then it does fail.
// model: Drain.NoLinkIsOverlooked, Drain.NoEventIsLost, Drain.OnlyFailuresCount (Vanishes, SubVanishes, Broken)
#[test]
fn no_link_is_overlooked() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = a_world(&mut rng);
        let mut drain = None;
        let is_family = rng.below(2) == 0;
        if is_family {
            a_family_at_work(&mut rng, &mut world, &mut Told::new());
        }
        for n in 10..10 + *size as u64 {
            let before = world.clone();
            match is_family && rng.below(3) > 0 {
                true => family_step(&mut rng, &mut world, n),
                false => step(&mut rng, &mut world, &SUBS, n),
            }
            assert_linked(&before, &world);
            trouble(&mut rng, &mut world);
            if rng.below(2) == 0 {
                let before = world.clone();
                world.writes = (rng.below(6) == 0).then(|| rng.below(12));
                drain = turn(&mut world, drain, 1, true);
                world.writes = None;
                assert_linked(&before, &world);
            }
        }
        true
    });
}
