//! Laws of the selection over generated ledgers and answers.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::Stored;
use register_core::record::{Body, Record};
use register_core::session_tree::MAX_SNAPSHOTS;
use register_core::sync::commits::{Standing, commits_to_ask};
use register_core::sync::{
    Item, Level, Push, RecordPath, Selection, SessionPush, Sharing, State, Tree, Why, after,
    effective, session_push,
};

use crate::support::{Rng, check};
use crate::world::*;

pub const CASES: u64 = 3_000;
pub const MAX_SIZE: usize = 24;
const SESSIONS: [&str; 4] = [ROOT, SUB, DEEP, OTHER];
/// Two of 40 digits and two of 64.
const COMMITS: [char; 4] = ['a', 'b', 'c', 'd'];

fn an_entry(rng: &mut Rng) -> Record {
    let session = *rng.pick(&SESSIONS);
    let number = 1 + rng.below(4);
    let mut entry = Entry::new(session, number);
    entry.parent = match session {
        SUB => Some(ROOT),
        DEEP => Some(SUB),
        _ => None,
    };
    // A false one.
    if rng.below(12) == 0 {
        entry.parent = Some(*rng.pick(&SESSIONS)).filter(|parent| {
            *parent != session && key(parent).provider() == key(session).provider()
        });
    }
    if rng.below(12) == 0 {
        entry = entry.mixed();
    }
    let old = 1 + rng.below(8);
    if old < number {
        entry = entry.replacing(old);
    }
    if rng.below(12) == 0 {
        entry.bytes += 1;
    }
    entry.record()
}

fn a_record(rng: &mut Rng) -> Record {
    let (of, session) = (*rng.pick(&COMMITS), *rng.pick(&SESSIONS));
    match rng.below(24) {
        0..8 => link(of, session),
        8 | 9 => void(of, session),
        10 => manual(of, session, &void(of, session)),
        11 | 12 => scrub(session, 1 + rng.below(4)),
        13 => purge(session),
        _ => an_entry(rng),
    }
}

pub fn a_world(rng: &mut Rng, size: usize) -> World {
    let mut world = World::new();
    for _ in 0..rng.below(size + 1) {
        let record = a_record(rng);
        world = match rng.below(12) {
            0..8 => world.local([&record]),
            8..11 => world.both([&record]),
            // The merge of step 4 was left out.
            _ => {
                world.remote.insert(record);
                world
            }
        };
    }
    for _ in 0..rng.below(3) {
        let session = *rng.pick(&SESSIONS);
        let newer = match rng.below(12) {
            0 => newer_entry(session),
            1 => newer_tombstone(session),
            2 => newer_link(*rng.pick(&COMMITS)),
            _ => continue,
        };
        world = match rng.below(2) {
            0 => world.newer_local(&newer),
            _ => world.newer_both(&newer),
        };
    }
    for session in SESSIONS {
        let some = |rng: &mut Rng, of: usize| -> Vec<usize> {
            (1..=4).filter(|_| rng.below(4) < of).collect()
        };
        let (here, there) = (some(rng, 3), some(rng, 1));
        world = world.here(session, &here);
        world = match rng.below(12) {
            0 => world.tree(session, Tree::Newer),
            1 => world.tree(session, Tree::Invalid),
            2 => world,
            3 => world.tree(session, Tree::Unread),
            _ => world.there(session, &there),
        };
        if rng.below(5) == 0 {
            world = world.state(session, *rng.pick(&[State::Never, State::Allow]));
        }
    }
    for of in COMMITS {
        world = match rng.below(9) {
            8 => world.answer(of, Standing::Elsewhere),
            0..5 => world.answer(of, Standing::Published),
            5 => world.answer(of, Standing::Local),
            6 => world.answer(of, Standing::Other),
            _ => world,
        };
    }
    let levels = [
        Level::All,
        Level::All,
        Level::All,
        Level::Ledger,
        Level::None,
    ];
    let level = *rng.pick(&levels);
    world.level(level)
}

fn record<'a>(world: &'a World, path: &str) -> &'a Record {
    world.local.get(path).and_then(Stored::known).unwrap()
}

fn session_of(record: &Record) -> &str {
    match record.body() {
        Body::Link(link) => link.session().as_str(),
        Body::Void(void) => void.session().as_str(),
        Body::Session(entry) => entry.body().session().as_str(),
        Body::Tombstone(tombstone) => tombstone.session().as_str(),
    }
}

/// The generator reaches what the properties are about.
#[test]
fn the_generated_worlds_are_not_all_alike() {
    let selections: Vec<Selection> = (0..CASES)
        .map(|seed| a_world(&mut Rng::new(seed), 1 + seed as usize % MAX_SIZE).select())
        .collect();
    let many = |holds: &dyn Fn(&Selection) -> bool| {
        selections.iter().filter(|one| holds(one)).count() > 20
    };
    assert!(many(&|one| !one.snapshots.is_empty()));
    assert!(many(&|one| one
        .records
        .iter()
        .any(|path| path.as_str().starts_with("tomb"))));
    type Is = fn(&Why) -> bool;
    let reasons: [Is; 10] = [
        |why| *why == Why::Private,
        |why| *why == Why::MixedScope,
        |why| matches!(why, Why::Unpublished(_)),
        |why| matches!(why, Why::PendingWork(_)),
        |why| matches!(why, Why::PendingElsewhere(_)),
        |why| *why == Why::Purged,
        |why| *why == Why::UnknownFormat,
        |why| *why == Why::Conflict,
        |why| *why == Why::NoContentHere,
        |why| *why == Why::NoLinkShared,
    ];
    for (number, reason) in reasons.iter().enumerate() {
        assert!(
            many(&|one| one.held.iter().any(|held| reason(&held.why))),
            "{number}"
        );
    }
}

/// The commit and the session of a link or a void.
fn pair_of(record: &Record) -> Option<(&CommitId, &SessionKey)> {
    match record.body() {
        Body::Link(link) => Some((link.commit(), link.session())),
        Body::Void(void) => Some((void.commit(), void.session())),
        Body::Session(_) | Body::Tombstone(_) => None,
    }
}

/// Whether any session was purged.
fn has_purge(world: &World) -> bool {
    let known = world.local.merge(&world.remote).unwrap();
    known.sessions().iter().any(|state| state.purged())
}

/// Whether the remote has a link of the pair that this link or void is about, also one that is withdrawn there.
fn is_linked_there(world: &World, record: &Record) -> bool {
    let of = pair_of(record);
    let there = world.remote.records_under("");
    let mut there = there.filter_map(|(_, stored)| stored.known());
    of.is_some() && there.any(|one| matches!(one.body(), Body::Link(_)) && pair_of(one) == of)
}

// REQ-PRIV-002, REQ-PRIV-003, REQ-PRIV-004, REQ-SYNC-004: what withdraws or removes something goes where it is known.
#[test]
fn of_a_private_session_nothing_goes_but_a_tombstone_to_a_remote_that_knows_it() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let selection = world.select();
        let known = world.local.merge(&world.remote).unwrap();
        let is_private =
            |session: &str| effective(&key(session), &known, &world.states) == Sharing::Never;
        // Also a newer record of the session, which only its path names.
        let is_known = |session: &str| {
            world.remote.records_under("").any(|(path, stored)| {
                let of = stored.known().map(session_of);
                of == Some(session) || path.contains(key(session).id().as_str())
            })
        };
        let may_go = |path: &RecordPath| {
            let record = record(world, path.as_str());
            let is_tombstone = matches!(record.body(), Body::Tombstone(_));
            let is_void = matches!(record.body(), Body::Void(_));
            !is_private(session_of(record))
                || (is_tombstone && is_known(session_of(record)))
                || (is_void && is_linked_there(world, record))
        };
        let tombstones = world.level == Level::None
            || world
                .local
                .records_under("tombstones/")
                .all(|(path, stored)| {
                    let session = stored.known().map(session_of);
                    !session.is_some_and(is_known)
                        || world.remote.get(path).is_some()
                        || selection.records.iter().any(|sent| sent.as_str() == path)
                });
        tombstones
            && selection.records.iter().all(may_go)
            && !selection
                .snapshots
                .iter()
                .any(|one| is_private(one.session.as_str()))
    });
}

// REQ-SYNC-004: about a published commit, or about a pair that the remote has a link of. And of such a pair no withdrawal stays
// here, but one of a session that was purged.
#[test]
fn every_selected_link_and_void_is_about_a_published_commit() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let selection = world.select();
        let goes = selection.records.iter().all(|path| {
            let record = record(world, path.as_str());
            pair_of(record).is_none_or(|(commit, _)| {
                world.commits.get(commit) == Some(&Standing::Published)
                    || is_linked_there(world, record)
            })
        });
        let stays = selection.held.iter().all(|held| match &held.what {
            Item::Record(path) => {
                let stored = world.local.get(path.as_str()).and_then(Stored::known);
                let is_correction = |record: &Record| {
                    matches!(record.body(), Body::Void(_)) && is_linked_there(world, record)
                };
                // A purged session can be private too, and then that is said.
                !stored.is_some_and(is_correction)
                    || held.why == Why::Purged
                    || (held.why == Why::Private && has_purge(world))
            }
            Item::Session(_) | Item::Snapshot(..) | Item::Ref(_) => true,
        });
        goes && stays
    });
}

// REQ-SYNC-002, REQ-PRIV-002, REQ-NFR-007
#[test]
fn every_selected_snapshot_has_its_entry_there_and_is_current_there() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let selection = world.select();
        let after = after(&world.remote, &world.local, &selection).unwrap();
        let known = world.local.merge(&world.remote).unwrap();
        selection.snapshots.iter().all(|one| {
            let there = after.session(&one.session).unwrap();
            let here = known.session(&one.session).unwrap();
            let is_newer = |(path, stored): (&str, &Stored)| {
                stored.known().is_none() && path.contains(one.session.id().as_str())
            };
            world.level == Level::All
                && !here.purged()
                && [&here, &there].iter().all(|state| {
                    state.current().contains(&one.snapshot)
                        && matches!(state.entries(&one.snapshot), [entry]
                            if entry.body().transcript().bytes() == one.bytes
                                && entry.body().stats().redactions() == one.redactions)
                })
                && !known.records_under("").any(is_newer)
                && world.here[one.session.id()].contains(&one.snapshot)
                && !world.held_there(&one.session).contains(&one.snapshot)
        })
    });
}

// REQ-PRIV-002, REQ-PRIV-003
#[test]
fn a_session_never_arrives_without_its_tombstones() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let selection = world.select();
        let after = after(&world.remote, &world.local, &selection).unwrap();
        let selected = selection.records.iter();
        let entries = selected.filter(|path| path.as_str().starts_with("sessions/"));
        let sessions: BTreeSet<&str> = entries
            .map(|path| session_of(record(world, path.as_str())))
            .collect();
        world
            .local
            .records_under("tombstones/")
            .all(|(path, stored)| {
                let is_its = |record| sessions.contains(session_of(record));
                !stored.known().is_some_and(is_its) || after.get(path).is_some()
            })
    });
}

// REQ-LEDGER-001, REQ-NFR-007
#[test]
fn the_ledger_afterwards_keeps_every_byte_of_the_remote_and_adds_what_was_selected() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let selection = world.select();
        let after = after(&world.remote, &world.local, &selection).unwrap();
        let is_new = |path: &str| world.remote.get(path).is_none();
        let added: Vec<&str> = after
            .records_under("")
            .map(|(path, _)| path)
            .filter(|path| is_new(path))
            .collect();
        let selected: Vec<&str> = selection.records.iter().map(|path| path.as_str()).collect();
        after.extends(&world.remote) == Ok(())
            && added == selected
            && selected.iter().all(|path| {
                after.get(path) == world.local.get(path)
                    && after.get(path).unwrap().known().is_some()
            })
    });
}

// REQ-SYNC-003, REQ-STORE-006
#[test]
fn a_second_run_sends_nothing() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let first = world.select();
        let mut world = world.clone();
        world.remote = after(&world.remote, &world.local, &first).unwrap();
        for one in &first.snapshots {
            let mut held = world.held_there(&one.session);
            held.insert(one.snapshot.clone());
            let id = one.session.id().clone();
            world.there.insert(id, Tree::Holds(held));
        }
        let second = world.select();
        second.records.is_empty() && second.snapshots.is_empty() && second.held == first.held
    });
}

// REQ-SYNC-003, REQ-STORE-006
#[test]
fn a_second_run_sends_nothing_of_a_session_with_more_snapshots_than_a_tree_holds() {
    const MOST: usize = MAX_SNAPSHOTS + 4;
    let link = link('a', ROOT);
    let entries: Vec<Record> = (0..MOST).map(|number| entry(ROOT, number)).collect();
    // How many there are, and which of them are not here, and which the remote has.
    let generate = |rng: &mut Rng, size: usize| {
        let count = MOST - rng.below(9);
        let few = |rng: &mut Rng| (0..rng.below(size)).map(|_| rng.below(count)).collect();
        let absent: BTreeSet<usize> = few(rng);
        let some: BTreeSet<usize> = few(rng);
        // Nothing, a few, or as many as there can be.
        let there: Vec<usize> = match rng.below(3) {
            0 => vec![],
            1 => some.into_iter().collect(),
            _ => {
                let others = (0..count).filter(|number| !some.contains(number));
                others.rev().take(MAX_SNAPSHOTS).collect()
            }
        };
        (count, absent, there)
    };
    check(150, 8, generate, |(count, absent, there)| {
        let here: Vec<usize> = (0..*count).filter(|n| !absent.contains(n)).collect();
        let mut world = World::new()
            .both([&link])
            .local(&entries[..*count])
            .here(ROOT, &here)
            .there(ROOT, there)
            .answer('a', Standing::Published);
        let first = world.select();
        world.remote = after(&world.remote, &world.local, &first).unwrap();
        let sent: BTreeSet<SnapshotId> = first
            .snapshots
            .iter()
            .map(|one| one.snapshot.clone())
            .collect();
        let push = session_push(&SessionPush {
            session: &key(ROOT),
            ledger: &world.remote,
            known: &world.local,
            tree: &Tree::Holds(ids(there)),
            selected: &sent,
            not_moved: false,
        });
        // What was announced is what is sent.
        let tree: BTreeSet<SnapshotId> = match push {
            Push::Write { snapshots, new, .. } => {
                if !new.iter().eq(&sent) {
                    return false;
                }
                snapshots.into_iter().collect()
            }
            _ => {
                if !sent.is_empty() {
                    return false;
                }
                ids(there)
            }
        };
        // The smallest IDs of what is there or here.
        let all: BTreeSet<SnapshotId> = ids(there).union(&ids(&here)).cloned().collect();
        let expected: BTreeSet<SnapshotId> = all.iter().take(MAX_SNAPSHOTS).cloned().collect();
        let over: BTreeSet<Item> = all
            .difference(&expected)
            .filter(|id| !ids(there).contains(*id))
            .map(|id| Item::Snapshot(key(ROOT), id.clone()))
            .collect();
        let held: BTreeSet<Item> = first
            .held
            .iter()
            .filter(|held| held.why == Why::OverLimit)
            .map(|held| held.what.clone())
            .collect();
        let there = Tree::Holds(tree.clone());
        world.there.insert(key(ROOT).id().clone(), there);
        let second = world.select();
        tree == expected && held == over && second.records.is_empty() && second.snapshots.is_empty()
    });
}

// REQ-SYNC-004
#[test]
fn publishing_a_commit_never_takes_something_out_of_the_selection() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let before = world.select();
        COMMITS.iter().all(|digit| {
            let more = world.clone().answer(*digit, Standing::Published).select();
            before
                .records
                .iter()
                .all(|path| more.records.contains(path))
                && before
                    .snapshots
                    .iter()
                    .all(|one| more.snapshots.contains(one))
        })
    });
}

// REQ-SYNC-004
#[test]
fn the_commits_asked_about_are_all_that_the_selection_needs() {
    check(CASES, MAX_SIZE, a_world, |world| {
        let asked = commits_to_ask(&world.local, &world.remote, &world.states);
        let mut less = world.clone();
        less.commits.retain(|commit, _| asked.contains(commit));
        less.select() == world.select()
    });
}

// REQ-SYNC-003
#[test]
fn whatever_the_remote_lacks_is_sent_or_held_back_with_a_reason() {
    check(CASES, MAX_SIZE, a_world, |world| {
        if world.level == Level::None {
            return world.select() == Selection::default();
        }
        let selection = world.select();
        let sent: BTreeSet<&str> = selection.records.iter().map(|path| path.as_str()).collect();
        let held = |item: &dyn Fn(&Item) -> bool| {
            selection
                .held
                .iter()
                .filter(|held| item(&held.what))
                .count()
        };
        let is_path = |item: &Item, path: &str| match item {
            Item::Record(held) => held.as_str() == path,
            Item::Session(_) | Item::Snapshot(..) | Item::Ref(_) => false,
        };
        let is_session = |item: &Item, session: &str| match item {
            Item::Session(held) => held.as_str() == session,
            Item::Record(_) | Item::Snapshot(..) | Item::Ref(_) => false,
        };
        let records = world.local.records_under("").all(|(path, stored)| {
            if world.remote.get(path).is_some() {
                return !sent.contains(path) && held(&|item| is_path(item, path)) == 0;
            }
            let times = usize::from(sent.contains(path));
            match stored.known().map(|record| (record, record.body())) {
                None | Some((_, Body::Link(_) | Body::Void(_))) => {
                    times + held(&|item| is_path(item, path)) == 1
                }
                Some((record, Body::Session(_) | Body::Tombstone(_))) => {
                    let session = session_of(record);
                    times == 1 || held(&|item| is_session(item, session)) == 1
                }
            }
        });
        let known = world.local.merge(&world.remote).unwrap();
        let contents = known.sessions().into_iter().all(|state| {
            let session = state.session();
            let missing = |id: &&SnapshotId| !world.held_there(session).contains(*id);
            world.level == Level::Ledger
                || state.current().iter().filter(missing).all(|id| {
                    let is_sent =
                        |one: &&_| -> bool { matches!(one, register_core::sync::Sending { session: s, snapshot, .. } if s == session && snapshot == id) };
                    let sent = selection.snapshots.iter().filter(is_sent).count();
                    let one = Item::Snapshot(session.clone(), id.clone());
                    let held = held(&|item| is_session(item, session.as_str()) || *item == one);
                    // Of a ref that nobody looked at nothing is known. Its session can still be held back for its records.
                    if world.there.get(session.id()) == Some(&Tree::Unread) {
                        return sent == 0 && !selection.held.iter().any(|held| held.what == one);
                    }
                    sent + held == 1
                })
        });
        records && contents
    });
}

// REQ-PRIV-004
#[test]
fn one_more_entry_of_a_session_never_makes_anything_less_private() {
    let two = |rng: &mut Rng, size: usize| {
        let world = a_world(rng, size);
        let number = 1 + rng.below(4);
        let session = *rng.pick(&SESSIONS);
        let mut entry = Entry::new(session, number);
        entry.bytes = rng.below(3) as u64;
        entry.parent = [None, Some(ROOT), Some(SUB), Some(DEEP)][rng.below(4)]
            .filter(|parent| *parent != session && session != OTHER);
        (world, session, entry.record())
    };
    let openness = |sharing: Sharing| match sharing {
        Sharing::Never => 0,
        Sharing::Default { shared: false } => 1,
        Sharing::Default { shared: true } => 2,
        Sharing::Allow => 3,
    };
    check(CASES, MAX_SIZE, two, |(world, session, entry)| {
        // The first entry of a session says for the first time where it comes from.
        let state = world.local.session(&key(session));
        if !state.is_some_and(|state| !state.current().is_empty()) {
            return true;
        }
        let more = world.local.merge(&ledger([entry])).unwrap();
        SESSIONS.iter().all(|one| {
            let of = |ledger| openness(effective(&key(one), ledger, &world.states));
            of(&more) <= of(&world.local)
        })
    });
}
