//! The promises of the model, asked after each step. They are said here once more in their own words, from the records, so that a
//! wrong rule of the product does not make them true.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SnapshotId};
use register_core::ledger::Ledger;
use register_core::record::{Body, Record};
use register_core::sync::{Level, State, States};

use super::run::{At, Command, Did, Run};
use super::world::{
    COMMITS, Clone, Hub, SESSIONS, World, answered_voids, current, described, has_link, is_linked,
    is_withdrawn, voids_of,
};
use crate::world::{commit, key};

/// How often each promise had something to say, and those that did not hold, with what led there.
#[derive(Default)]
pub struct Kept {
    pub asked: BTreeMap<&'static str, usize>,
    pub broken: BTreeMap<&'static str, String>,
}

impl Kept {
    pub fn promise(&mut self, name: &'static str, holds: bool, world: &World) {
        *self.asked.entry(name).or_default() += 1;
        if !holds && !self.broken.contains_key(name) {
            self.broken.insert(name, world.trace.join("\n"));
        }
    }
}

/// What a step started from.
pub struct Before {
    clones: [Clone; 2],
    hub: Hub,
    run: Option<Run>,
    runs: Vec<Run>,
    copies: [Ledger; 2],
    ledger: Ledger,
}

impl Before {
    pub fn of(world: &World, run: Option<usize>) -> Before {
        Before {
            clones: world.clones.clone(),
            hub: world.hub.clone(),
            run: run.map(|run| world.runs[run].clone()),
            runs: world.runs.clone(),
            copies: [0, 1].map(|at| world.tree(world.clones[at].kept.as_ref())),
            ledger: world.tree(world.hub.ledger.as_ref()),
        }
    }
}

/// Whether anything of a session may leave a clone with these marks. `mixed` says that it worked elsewhere too.
fn may_leave(states: &States, own: &Ledger, session: &str) -> bool {
    match states.get(key(session).id()) {
        Some(State::Never) => false,
        Some(State::Allow) => true,
        None => {
            let mut records = own.records_under("").filter_map(|(_, one)| one.known());
            !records.any(|record| match record.body() {
                Body::Session(entry) => {
                    let body = entry.body();
                    let is_mixed = body.scope() == register_core::record::Scope::Mixed;
                    body.session().as_str() == session && is_mixed
                }
                _ => false,
            })
        }
    }
}

/// The records of `after` that `before` does not have.
fn new_records<'a>(before: &Ledger, after: &'a Ledger) -> Vec<&'a Record> {
    let all = after.records_under("");
    let new = all.filter(|(path, _)| before.get(path).is_none());
    new.filter_map(|(_, stored)| stored.known()).collect()
}

/// The commit that a link or a void is about, by its digit, and the session of a record. The kind is the third.
fn of(record: &Record) -> (Option<char>, &str, &'static str) {
    let digit = |of: &CommitId| {
        let mut digits = COMMITS.iter().map(|(digit, _)| *digit);
        digits.find(|digit| commit(*digit) == *of)
    };
    match record.body() {
        Body::Link(link) => (digit(link.commit()), link.session().as_str(), "link"),
        Body::Void(void) => (digit(void.commit()), void.session().as_str(), "void"),
        Body::Session(entry) => (None, entry.body().session().as_str(), "entry"),
        Body::Tombstone(tombstone) => (None, tombstone.session().as_str(), "tombstone"),
    }
}

/// The digits of the commits of a session.
fn commits_of(session: &str) -> impl Iterator<Item = char> {
    let of = COMMITS.into_iter().filter(move |(_, one)| *one == session);
    of.map(|(digit, _)| digit)
}

fn held(refs: &register_core::sync::Snapshots, session: &str) -> BTreeSet<SnapshotId> {
    refs.get(key(session).id()).cloned().unwrap_or_default()
}

/// What each step has to keep. Nothing did it but a program when `before` has one.
pub fn after_step(kept: &mut Kept, before: &Before, world: &World, did: Did) {
    let ledger = world.tree(world.hub.ledger.as_ref());
    if let Some(run) = &before.run {
        of_a_program(kept, before, world, run, did, &ledger);
    }
    // Most steps of a program change only what it knows.
    if before.clones != world.clones || before.hub != world.hub {
        of_the_places(kept, before, world, &ledger);
        at_rest(kept, world, &ledger);
    }
}

/// What holds for the clones and the remote after any change of one of them.
fn of_the_places(kept: &mut Kept, before: &Before, world: &World, ledger: &Ledger) {
    let hub = &world.hub;
    let is_lost = hub.lost > before.hub.lost;
    let has_all = |new: &Ledger, old: &Ledger| new.extends(old) == Ok(());
    let grows = (0..2).all(|at| has_all(&world.clones[at].own, &before.clones[at].own));
    let holds = grows && (is_lost || has_all(ledger, &before.ledger));
    kept.promise("NoRecordIsLost", holds, world);
    for at in 0..2 {
        let copy = world.tree(world.clones[at].kept.as_ref());
        let now = world.clones[at].own.merge(&copy).unwrap();
        let then = before.clones[at].own.merge(&before.copies[at]).unwrap();
        kept.promise("WhatCameInStays", has_all(&now, &then), world);
        moves_forward(kept, before, world, at);
        for session in SESSIONS {
            let has_changed =
                held(&world.clones[at].refs, session) != held(&before.clones[at].refs, session);
            if has_changed {
                let is_ours = world.clones[at].captured.contains_key(key(session).id());
                kept.promise("ATranscriptIsAskedFor", is_ours, world);
            }
        }
    }
    let ledgers = world.clones.iter().map(|clone| &clone.own).chain([ledger]);
    for one in ledgers {
        for (digit, session) in COMMITS {
            let voids = voids_of(one, digit, session);
            // As the product reads a ledger: a link of the pair counts.
            let (of, whose) = (commit(digit), key(session));
            let mut pairs = one.pairs();
            pairs.retain(|pair| *pair.commit() == of && *pair.session() == whose);
            let counts = pairs.iter().any(|pair| !pair.links().is_empty());
            if counts && !voids.is_empty() {
                // Somebody who knew of each withdrawal made the link again: that link is where it was made.
                let knew = voids.iter().all(|void| {
                    let mut owns = world.clones.iter().map(|clone| &clone.own);
                    owns.any(|own| answered_voids(own, digit, session).contains(void))
                });
                kept.promise("AWithdrawalStands", knew, world);
            }
        }
    }
    for session in SESSIONS {
        let there = held(&hub.refs, session);
        if hub.lost == 0 && !there.is_empty() {
            let holds = there.is_subset(&described(ledger, session));
            kept.promise("ATranscriptHasItsEntry", holds, world);
        }
        let old = held(&before.hub.refs, session);
        let mut gone = old.difference(&there);
        if hub.lost == 0 && !old.is_empty() && old != there {
            let current = current(&before.ledger, session);
            kept.promise(
                "NoTranscriptIsLost",
                !gone.any(|one| current.contains(one)),
                world,
            );
        }
    }
}

/// Neither the copy nor `trusted` goes back, but by the word of the user. A program that is killed inside its merge has moved the
/// copy, and that is no step of it: then any program of the clone may be the one.
fn moves_forward(kept: &mut Kept, before: &Before, world: &World, at: usize) {
    let (old, new) = (&before.clones[at], &world.clones[at]);
    let runs = match &before.run {
        Some(run) => std::slice::from_ref(run),
        None => before.runs.as_slice(),
    };
    let is_accepted = runs.iter().any(|run| {
        run.home == at && run.is_accepting() && matches!(run.at, At::Looked | At::Merged)
    });
    let newest = match world.descends(old.kept.as_ref(), old.file.as_ref()) {
        true => &old.kept,
        false => &old.file,
    };
    if old.kept != new.kept {
        let holds = is_accepted || world.descends(new.kept.as_ref(), newest.as_ref());
        kept.promise("TrustedNeverGoesBack", holds, world);
    }
    if old.file != new.file {
        let holds = is_accepted || world.descends(new.file.as_ref(), old.file.as_ref());
        kept.promise("TrustedNeverGoesBack", holds, world);
    }
}

/// What a step of a program has to keep.
fn of_a_program(
    kept: &mut Kept,
    before: &Before,
    world: &World,
    run: &Run,
    did: Did,
    ledger: &Ledger,
) {
    let clone = &world.clones[run.home];
    match did {
        Did::Nothing | Did::Step => {}
        Did::Refused => kept.promise("NoFalseAlarm", world.hub.lost > 0, world),
        Did::Done => {
            if world.hub.lost == 0 {
                let newest = world.newest(run.home);
                let holds = world.descends(newest.as_ref(), run.now.as_ref());
                kept.promise("ADoneSyncIsNoted", holds, world);
            }
        }
        Did::PushedLedger | Did::PutLedgerBack => {
            let gate = run.gate.as_ref().unwrap();
            let new = new_records(&before.ledger, ledger);
            let is_there = |record: &Record| {
                let (digit, session, _) = of(record);
                digit.is_some_and(|digit| has_link(&before.ledger, digit, session))
            };
            let may_go = |record: &&Record| {
                let (_, session, kind) = of(record);
                may_leave(&gate.states, &run.own, session) || (kind == "void" && is_there(record))
            };
            kept.promise("NothingPrivateIsSent", new.iter().all(may_go), world);
            kept.promise(
                "NothingAboveTheLevelIsSent",
                gate.level != Level::None,
                world,
            );
            if did == Did::PutLedgerBack {
                let now = world.hub.ledger.as_ref();
                let holds = world.descends(now, gate.newest.as_ref());
                kept.promise("ARestoreBringsTheNewest", holds, world);
                return;
            }
            let is_published = |digit: char| run.heads.contains(&commit(digit));
            let is_known = |digit, session| has_link(&before.ledger, digit, session);
            let holds = new.iter().all(|record| match of(record) {
                (Some(digit), session, _) => is_published(digit) || is_known(digit, session),
                (None, session, _) => {
                    commits_of(session).any(|digit| is_published(digit) || is_known(digit, session))
                }
            });
            kept.promise("OnlyPublishedCommitsAreSent", holds, world);
            for record in &new {
                if let (None, session, _) = of(record) {
                    waits(kept, world, run, session);
                }
            }
            let selected = &run.selection.records;
            let is_new = |path: &str| before.ledger.get(path).is_none();
            let holds = !selected.is_empty() && selected.iter().all(|path| is_new(path.as_str()));
            kept.promise("NothingIsSentTwice", holds, world);
        }
        Did::PushedRef(session) | Did::PutRefBack(session) => {
            // The gate and the push of a ref that goes back are one step.
            let gate = match did {
                Did::PutRefBack(_) => clone,
                _ => &before.clones[run.home],
            };
            let gate = match &run.gate {
                Some(gate) if did == Did::PushedRef(session) => (gate.level, &gate.states),
                _ => (gate.level, &gate.states),
            };
            let there = held(&world.hub.refs, session);
            let new = &there - &held(&before.hub.refs, session);
            kept.promise("NothingAboveTheLevelIsSent", gate.0 != Level::None, world);
            if !new.is_empty() {
                kept.promise("NothingAboveTheLevelIsSent", gate.0 == Level::All, world);
                let holds = may_leave(gate.1, &run.own, session);
                kept.promise("NothingPrivateIsSent", holds, world);
                waits(kept, world, run, session);
            }
            if did == Did::PushedRef(session) {
                let ours = |one: &SnapshotId| {
                    let by = world.by.iter();
                    let mut by = by.filter(|((of, id), _)| *of == session && id == one);
                    by.any(|(_, at)| *at == run.home)
                };
                kept.promise("OnlyOwnTranscriptsAreSent", new.iter().all(ours), world);
            } else {
                let now = world.tree(run.now.as_ref());
                let holds = there.is_subset(&current(&now, session));
                kept.promise("ARestoredTranscriptHasItsEntry", holds, world);
            }
        }
    }
}

/// A session with work that the remote does not have goes only when the user allowed it, wherever that work is.
fn waits(kept: &mut Kept, world: &World, run: &Run, session: &str) {
    let is_allowed = run.states.get(key(session).id()) == Some(&State::Allow);
    let places = [
        ("PendingWorkIsHeldBack", &run.local),
        ("WorkElsewhereIsHeldBack", &run.away),
    ];
    for (name, place) in places {
        let mut work = commits_of(session).filter(|digit| {
            let commit = commit(*digit);
            is_linked(&run.own, *digit, session)
                && place.contains(&commit)
                && !run.heads.contains(&commit)
        });
        kept.promise(name, is_allowed || work.next().is_none(), world);
    }
}

/// What holds when a program is about to come to its end undisturbed.
pub fn before_step(kept: &mut Kept, world: &World, number: usize) {
    if !world.is_finishing(number) {
        return;
    }
    let run = &world.runs[number];
    kept.promise(
        "AFinishedSyncLeavesNothing",
        world.is_at_rest(run.home),
        world,
    );
}

/// What holds when a program came to its end. `was_finishing` says that it did undisturbed.
pub fn after_end(kept: &mut Kept, world: &World, run: &Run, was_finishing: bool) {
    let ledger = world.tree(world.hub.ledger.as_ref());
    at_rest(kept, world, &ledger);
    let is_alone = world.runs.iter().all(|run| run.at == At::Idle);
    if !was_finishing || !is_alone || run.command != Command::Restore {
        return;
    }
    // What this clone keeps of the remote, and what the ledger there calls current, is there, if it may go.
    let clone = &world.clones[run.home];
    let left = SESSIONS.into_iter().filter(|session| {
        let kept = held(&clone.refs, session);
        let is_allowed = clone.states.get(key(session).id()) == Some(&State::Allow);
        clone.level == Level::All
            && !kept.is_empty()
            && held(&world.hub.refs, session).is_empty()
            && kept.is_subset(&current(&ledger, session))
            && kept.is_subset(&current(&clone.own, session))
            && commits_of(session).any(|digit| {
                is_linked(&clone.own, digit, session) && has_link(&ledger, digit, session)
            })
            && may_leave(&clone.states, &clone.own, session)
            && (is_allowed || !has_pending(clone, &world.hub, session))
    });
    kept.promise("ARestoreLeavesNothingBehind", left.count() == 0, world);
}

/// Whether a session has work in the clone, on a local branch or on that of a fork, that the remote does not have.
fn has_pending(clone: &Clone, hub: &Hub, session: &str) -> bool {
    commits_of(session).any(|digit| {
        let commit = commit(digit);
        is_linked(&clone.own, digit, session)
            && (clone.local.contains(&commit) || clone.away.contains(&commit))
            && !hub.heads.contains(&commit)
    })
}

/// What holds where a clone has nothing to do.
fn at_rest(kept: &mut Kept, world: &World, ledger: &Ledger) {
    let hub = &world.hub;
    for (at, clone) in world.clones.iter().enumerate() {
        if clone.level == Level::None || !world.is_at_rest(at) {
            continue;
        }
        let is_there = |digit: char, session: &str| has_link(ledger, digit, session);
        let is_published = |digit| hub.heads.contains(&commit(digit));
        let may_stay = |record: &Record| {
            let (digit, session, kind) = of(record);
            let is_private = !may_leave(&clone.states, &clone.own, session);
            match (digit, kind) {
                (Some(digit), "void") => {
                    !is_there(digit, session) && (is_private || !is_published(digit))
                }
                (Some(digit), _) => {
                    is_private || !(is_there(digit, session) || is_published(digit))
                }
                (None, _) => {
                    let is_allowed = clone.states.get(key(session).id()) == Some(&State::Allow);
                    let mut shared = commits_of(session).filter(|digit| {
                        is_linked(&clone.own, *digit, session)
                            && (is_published(*digit) || is_there(*digit, session))
                    });
                    is_private
                        || (!is_allowed && has_pending(clone, hub, session))
                        || shared.next().is_none()
                }
            }
        };
        let has_all = clone.own.extends(ledger) == Ok(());
        let away = new_records(ledger, &clone.own);
        let mut holds = has_all && away.iter().all(|record| may_stay(record));
        for session in SESSIONS {
            let Some(captured) = clone.captured.get(key(session).id()) else {
                continue;
            };
            let there = held(&hub.refs, session);
            let replaced = &described(ledger, session) - &current(ledger, session);
            holds &= replaced.is_disjoint(&there);
            let mine = current(&clone.own, session);
            let entry_of = |snapshot: &SnapshotId| {
                let records = new_records(&Ledger::new(), &clone.own).into_iter();
                let mut entries = records.filter(|record| match record.body() {
                    Body::Session(entry) => entry.snapshot() == snapshot,
                    _ => false,
                });
                entries.next().cloned()
            };
            if clone.level == Level::All {
                holds &= captured.intersection(&mine).all(|one| {
                    there.contains(one) || entry_of(one).is_some_and(|entry| may_stay(&entry))
                });
            }
        }
        kept.promise("NothingStaysWithoutAReason", holds, world);
    }
    let is_settled = world.runs.iter().all(|run| run.at == At::Idle)
        && (0..2).all(|at| world.is_at_rest(at) && world.clones[at].level != Level::None);
    if !is_settled {
        return;
    }
    for session in SESSIONS {
        let there = held(&hub.refs, session);
        if !there.is_empty() {
            let replaced = &described(ledger, session) - &current(ledger, session);
            kept.promise("ASettledRemoteIsClean", replaced.is_disjoint(&there), world);
        }
    }
    for (digit, session) in COMMITS {
        if !has_link(ledger, digit, session) {
            continue;
        }
        for clone in &world.clones {
            if is_withdrawn(&clone.own, digit, session) {
                let holds = is_withdrawn(ledger, digit, session);
                kept.promise("AWithdrawalReachesTheOthers", holds, world);
            }
            let is_again = !answered_voids(&clone.own, digit, session).is_empty();
            let may_leave = may_leave(&clone.states, &clone.own, session);
            if is_again && is_linked(&clone.own, digit, session) && may_leave {
                let holds = is_linked(ledger, digit, session);
                kept.promise("ALinkMadeAgainReachesTheOthers", holds, world);
            }
        }
    }
}
