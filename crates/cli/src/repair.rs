//! `repair`: puts a store in order that was interrupted or disturbed (REQ-INST-006). It never deletes content.

mod caches;
mod captures;
mod damaged;
mod drains;
mod events;
mod leftovers;
mod packing;
mod show;
mod strangers;

use std::collections::BTreeSet;

use register_core::ids::Time;
use register_host::{Damage, Host, HostError, Layout, Locked, Store, StoreError};

use self::damaged::Losses;
use self::packing::Packing;
use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{self, enter_store, take_lock};

/// The file that a `git gc` makes when it begins. No `gc` begins while it is there.
const GC_LOCK: &str = "gc.pid.lock";

/// What to do about anything else before a ref is given up: the pack can have what the ref needs (DECISIONS D96).
const PACK_FIRST: &str = "see first what is said about the pack that has no index";

/// The same where a damaged file is in the way: with it in its place an import writes nothing (DECISIONS D96, point 8).
const FILE_FIRST: &str = "see first what is said about the damaged file";

/// The same where Git cannot read the index of a pack, or it is not known whether it can (DECISIONS D101, point 4).
const INDEX_FIRST: &str = "see first what is said about the damaged index of a pack";

/// What is said of a session whose only copy is damaged in a pack. A ref of others has its command after this.
const DAMAGED_PACK_FIRST: &str = "see first what is said about the damaged pack";

/// The looks that failed. What they would have found can be there.
const STORE_FIRST: &str = "see first why not all of the store could be tidied";
const NEEDS_FIRST: &str = "see first why what the refs need cannot be read whole";
const PACKS_FIRST: &str = "see first why it was not found out which packs are damaged";

/// What became of one of the kinds of things that are looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    name: &'static str,
    /// What was found and done.
    done: String,
    remaining: Vec<Remaining>,
}

impl Step {
    fn new(name: &'static str, done: impl Into<String>) -> Step {
        Step {
            name,
            done: done.into(),
            remaining: Vec::new(),
        }
    }

    /// The same step taken once more in one run. What the earlier one did is still so, and what it left undone was looked at again.
    fn after(mut self, earlier: Step) -> Step {
        let has_done = |step: &Step| step.done.starts_with("removed ");
        if has_done(&earlier) {
            self.done = match has_done(&self) {
                true => format!("{}; then {}", earlier.done, self.done),
                false => earlier.done,
            };
        }
        self
    }
}

/// Something that could not be put right.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Remaining {
    what: String,
    /// What the person can do.
    advice: String,
}

impl Remaining {
    fn new(what: impl Into<String>, advice: impl Into<String>) -> Remaining {
        let (what, advice) = (what.into(), advice.into());
        Remaining { what, advice }
    }

    /// Something that could not even be looked at.
    fn failed(what: &str, error: &StoreError, program: &str) -> Remaining {
        // The error says what to do as far as that is known, but never to do what is being done.
        let error = match error {
            StoreError::Damaged { .. } | StoreError::Host(HostError::GitFailed { .. }) => {
                let error = advice::of_store(error, program);
                error.split(" Run ").next().unwrap_or_default().to_string()
            }
            error => advice::of_store(error, program),
        };
        Remaining::new(
            format!("{what}: {error}"),
            format!("run '{program} verify' to see what is wrong"),
        )
    }
}

/// What the steps need to know.
struct Place<'a> {
    layout: &'a Layout,
    program: &'a str,
    /// Whether the person said that nothing else is at work.
    is_alone: bool,
    lock: Locked,
    /// Uncommitted scrub replacements are not captures to recover.
    unfinished: BTreeSet<register_core::ids::SessionId>,
    /// Whether a pack of the store has no index, for whatever reason. Nobody can read what is in it, so what is not found can be
    /// there, and no advice of this command gives a ref up.
    has_unindexed: bool,
    /// Whether this run has looked for all such packs. Before that the other says nothing.
    has_looked: bool,
}

impl Place<'_> {
    /// Whether this only says that an object was not found, which can be in a pack without its index.
    fn can_wait(&self, error: &StoreError) -> bool {
        let is_missing =
            matches!(error, StoreError::Damaged { damage, .. } if *damage == Damage::Missing);
        self.has_unindexed && is_missing
    }

    fn open<'h, H: Host>(&self, host: &'h mut H) -> Store<'h, H> {
        place::open(host, self.layout)
    }
}

/// The answer of `gitregister repair`.
pub fn run(machine: &mut impl Machine, is_alone: bool, program: &str) -> Answer {
    match repair(machine, is_alone, program) {
        Ok(steps) => show::answer(&steps),
        Err(problem) => Answer::failed(problem),
    }
}

fn repair(machine: &mut impl Machine, is_alone: bool, program: &str) -> Result<Vec<Step>, String> {
    let layout = enter_store(machine, program)?;
    let at = Time::new(machine.now() / 1_000_000_000)
        .ok_or("the clock of this machine is wrong, and a record needs the time. Set it right.")?;
    // To read every transcript takes seconds for each GB, so nobody waits for the lock meanwhile. What is said below comes from
    // looks with the lock, which read only what is not among these. One that fails here fails there again.
    let mut whole = BTreeSet::new();
    let _ = place::open(machine, &layout).unreadable(&mut whole);
    let path = layout.lock();
    let lock = take_lock(machine, &layout, program)?;
    let mut place = Place {
        layout: &layout,
        program,
        is_alone,
        lock,
        unfinished: BTreeSet::new(),
        has_unindexed: false,
        has_looked: false,
    };
    let mut leftovers = leftovers::step(machine, &mut place);
    // When the packs have their indexes, and before anything reads the store for a plan or writes into it.
    let Some(stay) = damaged::step(machine, &place, &mut leftovers) else {
        let losses = Losses::look(machine, &place, &[], &mut whole);
        let losses = losses.ask_packs(machine, &place, false);
        strangers::name(machine, &place, &losses, &mut leftovers);
        leftovers.remaining.extend(losses.remaining(&place));
        let _ = machine.unlock(&path);
        let rest = ["captures", "caches", "sessions", "events", "packing"];
        let rest = rest.map(|name| Step::new(name, damaged::NOT_LOOKED_AT));
        return Ok([leftovers].into_iter().chain(rest).collect());
    };
    let scrubs = crate::sync::scrubbing::repair(machine, &layout, lock, program);
    match scrubs {
        Ok(left) => {
            for (id, problem) in left {
                place.unfinished.insert(id);
                leftovers
                    .remaining
                    .push(Remaining::new("An unfinished scrub", problem));
            }
        }
        Err(problem) => {
            let _ = machine.unlock(&path);
            return Err(problem);
        }
    }
    let mut losses = Losses::look(machine, &place, &stay, &mut whole);
    let mut found = captures::read(machine, &place, at, &losses.ids());
    let mut caches = caches::step(machine, &place, &found.seen());
    // Where sessions cannot be read, an event would fail once more for nothing.
    let has_to_wait = place.has_unindexed && !found.seen().is_whole;
    let back = (!has_to_wait).then(|| events::put_back(machine, &place));
    let has_lock = back.as_ref().is_none_or(events::Back::is_empty);
    if !has_lock {
        // The drain takes the lock itself.
        let _ = machine.unlock(&path);
    }
    let events = match back {
        Some(back) => events::settle(machine, &place, back),
        None => Step::new("events", "not looked at, because a pack has no index"),
    };
    let taken = match has_lock {
        true => Ok(lock),
        false => take_lock(machine, &layout, program),
    };
    let packing = match taken {
        Ok(lock) => {
            place.lock = lock;
            let had_loss = losses.has_object();
            // The drain wrote, and others can have.
            if !has_lock {
                losses = Losses::look(machine, &place, &stay, &mut whole);
            }
            let packing = packing::pack(machine, &place, &found, &losses);
            // A `gc` that ended well read what is whole and took the rest away, so only then it is known what is lost.
            if !packing.changed_nothing() {
                losses = Losses::look(machine, &place, &stay, &mut whole);
            }
            let is_other = !has_lock || !packing.changed_nothing();
            if is_other && (had_loss || losses.has_object()) {
                found = captures::read(machine, &place, at, &losses.ids()).after(found);
                if !caches.remaining.is_empty() {
                    caches = caches::step(machine, &place, &found.seen()).after(caches);
                }
            }
            packing
        }
        Err(problem) => Packing::NoLock(problem),
    };
    // Nothing is written any more.
    let losses = losses.ask_packs(machine, &place, packing.has_failed());
    // An older Git takes away a file that it did not have to read, when a pack has the object.
    leftovers
        .remaining
        .extend(damaged::remaining(machine, &place, stay));
    let is_told = strangers::name(machine, &place, &losses, &mut leftovers) || found.has_met_loss();
    let (captures, sessions) = captures::steps(found, machine, &place, &losses);
    let mut packing = packing::step(machine, &place, packing, &losses, is_told);
    packing.remaining.extend(losses.remaining(&place));
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    Ok(vec![leftovers, captures, caches, sessions, events, packing])
}
