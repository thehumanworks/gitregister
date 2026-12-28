//! The answers for all sessions, which are found in one pass, are those of a plain walk up from each session, also for
//! long lines of sessions.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use register_core::ids::{CommitId, SessionKey};
use register_core::ledger::{Ledger, LogicalLink};
use register_core::record::{Body, Scope, SessionEntry};
use register_core::sync::commits::{Standing, commits_to_ask};
use register_core::sync::{Item, Sharing, State, States, Why, effective};

use crate::support::{Rng, check};
use crate::world::*;

/// Enough for lines of more than 16 steps.
static NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let name = |number| &*Box::leak(format!("claude-code:w{number:02}").into_boxed_str());
    (0..40).map(name).collect()
});
const COMMITS: [char; 4] = ['a', 'b', 'c', 'd'];

fn entries<'a>(ledger: &'a Ledger, session: &SessionKey) -> Vec<&'a SessionEntry> {
    let records = ledger.records_under("").filter_map(|(_, one)| one.known());
    let entries = records.filter_map(|record| match record.body() {
        Body::Session(entry) => Some(entry),
        _ => None,
    });
    entries
        .filter(|one| one.body().session() == session)
        .collect()
}

/// The sessions above `session` by any entry, up to those for which `goes_on` is false, and whether no session on the way
/// has entries that disagree.
fn above(
    session: &SessionKey,
    ledger: &Ledger,
    goes_on: impl Fn(&SessionKey) -> bool,
) -> (Vec<SessionKey>, bool) {
    let (mut above, mut agreed) = (Vec::new(), true);
    let mut waiting = vec![session.clone()];
    while let Some(one) = waiting.pop() {
        let entries = entries(ledger, &one);
        let parents: BTreeSet<_> = entries.iter().map(|one| one.body().parent()).collect();
        agreed &= parents.len() < 2;
        for parent in parents.into_iter().flatten() {
            if parent != session && !above.contains(parent) {
                above.push(parent.clone());
                if goes_on(parent) {
                    waiting.push(parent.clone());
                }
            }
        }
    }
    (above, agreed)
}

fn sharing(session: &SessionKey, ledger: &Ledger, states: &States) -> Sharing {
    let state_of = |session: &SessionKey| states.get(session.id()).copied();
    match state_of(session) {
        Some(State::Never) => return Sharing::Never,
        Some(State::Allow) => return Sharing::Allow,
        None => {}
    }
    let (above, agreed) = above(session, ledger, |one| state_of(one).is_none());
    if above.iter().any(|one| state_of(one) == Some(State::Never)) {
        return Sharing::Never;
    }
    let nearest = ledger.ancestors(session).into_iter().find_map(state_of);
    if agreed && nearest == Some(State::Allow) {
        return Sharing::Allow;
    }
    let mut all = [session].into_iter().chain(&above);
    let is_mixed = |session: &SessionKey| {
        let entries = entries(ledger, session);
        entries.iter().any(|one| one.body().scope() == Scope::Mixed)
    };
    Sharing::Default {
        shared: !all.any(is_mixed),
    }
}

/// Why nothing of a session may go whatever is published, or whether the user allowed it.
fn open(session: &SessionKey, ledger: &Ledger, states: &States) -> Result<bool, Why> {
    let (above, _) = above(session, ledger, |_| true);
    let mut all = [session].into_iter().chain(&above);
    let is_purged = |one| ledger.session(one).is_some_and(|state| state.purged());
    match sharing(session, ledger, states) {
        Sharing::Never => Err(Why::Private),
        _ if all.any(is_purged) => Err(Why::Purged),
        Sharing::Default { shared: false } => Err(Why::MixedScope),
        Sharing::Default { shared: true } => Ok(false),
        Sharing::Allow => Ok(true),
    }
}

/// The commits of the links of a session that count, with whether one counts on the remote too, and whether the remote has any link
/// of the pair.
fn work(session: &SessionKey, world: &World) -> Vec<(CommitId, bool, bool)> {
    let of_session = |ledger: &Ledger| {
        let mut pairs = ledger.pairs();
        pairs.retain(|pair| pair.session() == session);
        pairs
    };
    let there = of_session(&world.remote);
    let known: BTreeSet<&CommitId> = world
        .remote
        .records_under("")
        .filter_map(|(_, stored)| match stored.known()?.body() {
            Body::Link(link) if link.session() == session => Some(link.commit()),
            _ => None,
        })
        .collect();
    let mut work = Vec::new();
    for pair in of_session(&world.local) {
        let mut there = there.iter().filter(|one| one.commit() == pair.commit());
        let there = there.next().map_or(&[][..], |pair| pair.links());
        for link in pair.links() {
            let same =
                |one: &LogicalLink| (one.kind(), one.origin()) == (link.kind(), link.origin());
            let commit = pair.commit();
            let is_known = known.contains(commit);
            work.push((commit.clone(), there.iter().any(same), is_known));
        }
    }
    work
}

fn gate(session: &SessionKey, world: &World) -> Result<(), Why> {
    let ledger = &world.local;
    let standing = |commit: &CommitId| world.commits[commit];
    let allowed = open(session, ledger, &world.states)?;
    let (above, agreed) = above(session, ledger, |_| true);
    let line = if agreed {
        ledger.ancestors(session)
    } else {
        vec![]
    };
    let (mut is_shared, mut unpublished) = (false, BTreeSet::new());
    for one in [session].into_iter().chain(line) {
        let may_go = open(one, ledger, &world.states).is_ok();
        for (commit, there, is_known) in work(one, world) {
            // A link of a pair that the remote knows goes wherever the commit is now.
            let is_eligible = is_known || standing(&commit) == Standing::Published;
            is_shared |= there || (may_go && is_eligible);
            if may_go && !is_eligible {
                unpublished.insert(commit);
            }
        }
    }
    match unpublished.len() {
        _ if is_shared => {}
        0 => return Err(Why::NoLinkShared),
        commits => return Err(Why::Unpublished(commits)),
    }
    let all = [session].into_iter().chain(&above);
    let commits = all
        .flat_map(|one| work(one, world))
        .map(|(commit, ..)| commit);
    let pending = commits.filter(|commit| standing(commit).is_pending());
    let pending: BTreeSet<CommitId> = pending.collect();
    let mut standings = pending.iter().map(standing);
    match pending.len() {
        0 => Ok(()),
        _ if allowed => Ok(()),
        commits if standings.all(|one| one == Standing::Elsewhere) => {
            Err(Why::PendingElsewhere(commits))
        }
        commits => Err(Why::PendingWork(commits)),
    }
}

/// Lines of sessions, some of them long, with cycles, entries that disagree and parents without an entry.
fn a_family(rng: &mut Rng, size: usize) -> World {
    let mut world = World::new();
    let break_in = 4 + rng.below(60);
    let names = &NAMES[..size.min(NAMES.len())];
    for (number, session) in names.iter().enumerate() {
        let mut entry = Entry::new(session, 1);
        entry.parent = number.checked_sub(1).map(|parent| names[parent]);
        if rng.below(break_in) == 0 {
            entry.parent = Some(*rng.pick(names)).filter(|parent| parent != session);
        }
        if rng.below(60) == 0 {
            entry = entry.mixed();
        }
        if rng.below(60) != 0 {
            world = world.local([&entry.record()]);
        }
        if rng.below(break_in) == 0 {
            let mut other = Entry::new(session, 2);
            other.parent = Some(*rng.pick(names)).filter(|parent| parent != session);
            world = world.local([&other.record()]);
        }
        let of = *rng.pick(&COMMITS);
        world = match rng.below(80) {
            0 => world.state(session, State::Never),
            1 => world.state(session, State::Allow),
            2 => world.local([&purge(session)]),
            3..12 => world.local([&link(of, session)]),
            12..15 => world.both([&link(of, session)]),
            15 => world.both([&link(of, session)]).local([&void(of, session)]),
            16 => {
                let (first, void) = (by_hand(of, session), void(of, session));
                let again = manual(of, session, &void);
                world.both([&first, &void]).local([&again])
            }
            _ => world,
        };
    }
    for of in COMMITS {
        let answers = [
            Standing::Published,
            Standing::Other,
            Standing::Local,
            Standing::Elsewhere,
        ];
        world = world.answer(of, answers[[0, 0, 0, 1, 2, 3][rng.below(6)]]);
    }
    world
}

// REQ-SYNC-004, REQ-PRIV-004
#[test]
fn one_pass_gives_what_a_walk_from_each_session_gives() {
    check(400, NAMES.len(), a_family, |world| {
        let held = world.select().held;
        let held: BTreeMap<&SessionKey, Why> = held
            .iter()
            .filter_map(|held| match &held.what {
                Item::Session(session) => Some((session, held.why)),
                _ => None,
            })
            .collect();
        let mut asked: BTreeSet<CommitId> = BTreeSet::new();
        for (path, stored) in world.local.records_under("") {
            let (commit, session) = match stored.known().map(|record| record.body()) {
                Some(Body::Link(link)) => (link.commit(), link.session()),
                Some(Body::Void(void)) => (void.commit(), void.session()),
                _ => continue,
            };
            let is_open = open(session, &world.local, &world.states).is_ok();
            if world.remote.get(path).is_none() && is_open {
                asked.insert(commit.clone());
            }
        }
        let answers = NAMES.iter().all(|name| {
            let session = key(name);
            if entries(&world.local, &session).is_empty() {
                return true;
            }
            if open(&session, &world.local, &world.states) == Ok(false) {
                let (above, _) = above(&session, &world.local, |_| true);
                let all = [session.clone()].into_iter().chain(above);
                asked.extend(
                    all.flat_map(|one| work(&one, world))
                        .map(|(commit, ..)| commit),
                );
            }
            effective(&session, &world.local, &world.states)
                == sharing(&session, &world.local, &world.states)
                && held.get(&session).copied() == gate(&session, world).err()
        });
        answers && asked == commits_to_ask(&world.local, &world.remote, &world.states)
    });
}

/// Sessions of which each started the next, the root first. The last is `steps` steps from the root.
fn chain(steps: usize) -> Vec<&'static str> {
    let name = |number| &*Box::leak(format!("claude-code:n{number}").into_boxed_str());
    (0..=steps).map(name).collect()
}

/// The entry of each session of a chain, its snapshot numbered from 1.
fn entries_of(chain: &[&'static str]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for (number, session) in chain.iter().enumerate() {
        let mut entry = Entry::new(session, number + 1);
        entry.parent = number.checked_sub(1).map(|parent| chain[parent]);
        entries.push(entry);
    }
    entries
}

// REQ-PRIV-004
#[test]
fn a_private_or_mixed_root_covers_any_distance_and_an_allowed_one_sixteen_steps() {
    for (steps, allowed) in [
        (16, Sharing::Allow),
        (17, Sharing::Default { shared: true }),
    ] {
        let chain = chain(steps);
        let mut entries = entries_of(&chain);
        let last = key(chain[steps]);
        let of = |entries: &[Entry], states: &States| {
            let records: Vec<_> = entries.iter().map(Entry::record).collect();
            effective(&last, &ledger(&records), states)
        };
        let root = |state| States::from([(key(chain[0]).id().clone(), state)]);
        assert_eq!(of(&entries, &root(State::Never)), Sharing::Never, "{steps}");
        assert_eq!(of(&entries, &root(State::Allow)), allowed, "{steps}");
        entries[0] = entries[0].clone().mixed();
        let mixed = Sharing::Default { shared: false };
        assert_eq!(of(&entries, &States::new()), mixed, "{steps}");
    }
}

// REQ-SYNC-004
#[test]
fn pending_work_of_the_root_holds_back_at_any_distance_and_its_link_shares_sixteen_steps() {
    for steps in [16, 17] {
        let chain = chain(steps);
        let last = chain[steps];
        let records: Vec<_> = entries_of(&chain).iter().map(Entry::record).collect();
        let why = |world: &World| {
            let held = world.select().held;
            let of_last = held
                .iter()
                .find(|held| held.what == Item::Session(key(last)));
            of_last.map(|held| held.why)
        };
        let pending = World::new()
            .local(&records)
            .local([&link('a', last), &link('b', chain[0]), &link('1', chain[0])])
            .answer('a', Standing::Published)
            .answer('b', Standing::Local)
            .answer('1', Standing::Local);
        assert_eq!(why(&pending), Some(Why::PendingWork(2)), "{steps}");
        let shared = World::new()
            .local(&records)
            .local([&link('b', chain[0])])
            .answer('b', Standing::Published);
        let expected = (steps > 16).then_some(Why::NoLinkShared);
        assert_eq!(why(&shared), expected, "{steps}");
    }
}

/// How long the work on a long chain may take. The whole test takes 4 to 5 seconds on a busy machine. A walk that goes up
/// the whole chain from each session has 200 million steps, and did not end in 5 minutes there.
const LIMIT: Duration = Duration::from_secs(60);

// REQ-SYNC-004, REQ-PRIV-004
#[test]
fn a_chain_of_twenty_thousand_sessions_is_selected_in_one_pass() {
    let chain = chain(19_999);
    let records: Vec<_> = entries_of(&chain).iter().map(Entry::record).collect();
    let links: Vec<_> = chain.iter().map(|session| link('a', session)).collect();
    let world = World::new()
        .local(&records)
        .local(&links)
        .answer('a', Standing::Published);
    let pending = World::new()
        .local(&records)
        .local(&links)
        .local([&link('b', chain[0])])
        .answer('a', Standing::Published)
        .answer('b', Standing::Local);
    let private = world.clone().state(chain[0], State::Never);
    let start = Instant::now();
    assert_eq!(
        commits_to_ask(&world.local, &world.remote, &world.states).len(),
        1
    );
    assert_eq!(world.select().records.len(), 2 * chain.len());
    let held = private.select().held;
    assert!(held.iter().all(|held| held.why == Why::Private));
    assert_eq!(held.len(), 2 * chain.len());
    // The link of the root, and every session.
    let held = pending.select().held;
    assert_eq!(held.len(), 1 + chain.len());
    let is_pending = |why| why == Why::PendingWork(1);
    assert!(held.iter().skip(1).all(|held| is_pending(held.why)));
    let taken = start.elapsed();
    assert!(taken < LIMIT, "{taken:?}");
}
