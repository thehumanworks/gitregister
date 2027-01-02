//! `repair`: puts a store in order that was interrupted or disturbed (REQ-INST-006). It finishes a purge only when requested.

mod alone;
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
use crate::advice;
use crate::drain::announce;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{self, enter_store, take_lock};
use crate::sync::merges;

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
    let result = locked(machine, &mut place, at, &mut whole);
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    result
}

/// The first hold is for the events alone. Nobody can come in between the look for
/// leftovers after the drain and the answer (D72, D76).
fn locked(
    machine: &mut impl Machine,
    place: &mut Place<'_>,
    at: Time,
    whole: &mut BTreeSet<String>,
) -> Result<Vec<Step>, String> {
    let (announcement, retired) = match place.lock {
        Locked::Unsupported => {
            let own = announce::for_repair(machine, place.layout, place.is_alone)
                .map_err(|error| advice::of_host(&error, place.program))?;
            let Some((path, retired)) = own else {
                return Err(format!(
                    "another gitregister command is running; try again. When no other gitregister or Git command is at work in this repository, run '{} repair --nothing-running'.",
                    place.program
                ));
            };
            (Some(path), retired)
        }
        _ => (None, 0),
    };
    let first = match &announcement {
        Some(path) if place.is_alone => {
            let early = alone::settle(machine, place, path);
            // Only the first part can act on the person's word (D94).
            place.is_alone = false;
            Some(early)
        }
        _ => None,
    };
    let stopped = first
        .as_ref()
        .is_some_and(|step| !step.as_ref().is_ok_and(|step| step.remaining.is_empty()));
    let back = (!stopped).then(|| events::put_back(machine, place, announcement.as_deref()));
    if let Some(path) = announcement {
        // Our own drain, if there is work, must be able to announce itself in turn.
        announce::end(machine, &path).map_err(|error| advice::of_host(&error, place.program))?;
    }
    let first = first.transpose()?;
    let Some(back) = back else {
        return Ok(first.into_iter().collect());
    };
    let drain = !back.is_empty();
    if drain {
        let _ = machine.unlock(&place.layout.lock());
    }
    let mut events = events::settle(machine, place, back);
    if drain {
        place.lock = match take_lock(machine, place.layout, place.program) {
            Ok(lock) => lock,
            Err(problem) => {
                // The caller has already moved events, and possibly changed the store. Say what it did.
                let mut packing = Step::new("packing", "not done");
                packing.remaining.push(Remaining::new(
                    format!("the store cannot be packed: {problem}"),
                    "run this again later",
                ));
                return Ok(first.into_iter().chain([events, packing]).collect());
            }
        };
    }
    if drain && events.remaining.is_empty() {
        let extra = crate::sync::combine_pushes(machine, place.layout);
        if extra > 0 {
            let markers = crate::words::things(extra, "extra push marker");
            events.done.push_str(&format!(", removed {markers}"));
        }
    }
    let mut leftovers = leftovers::step(machine, place, Some(retired), false);
    if let Some(first) = first {
        leftovers = leftovers.after(first);
    }
    if let Err(error) = place.open(machine).protect(place.lock) {
        leftovers.remaining.push(Remaining::failed(
            "the store's config cannot be updated",
            &error,
            place.program,
        ));
    }
    // When the packs have their indexes, and before anything reads the store for a plan or writes into it.
    let Some(stay) = damaged::step(machine, place, &mut leftovers) else {
        let losses = Losses::look(machine, place, &[], whole);
        let losses = losses.ask_packs(machine, place, false);
        strangers::name(machine, place, &losses, &mut leftovers);
        leftovers.remaining.extend(losses.remaining(place));
        let skipped = |name| Step::new(name, damaged::NOT_LOOKED_AT);
        return Ok(vec![
            leftovers,
            skipped("captures"),
            skipped("caches"),
            skipped("sessions"),
            events,
            skipped("packing"),
        ]);
    };
    if place.has_looked && !place.has_unindexed {
        finish_merges(machine, place, &mut leftovers);
    }
    let scrubs = crate::sync::scrubbing::repair(machine, place.layout, place.lock, place.program);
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
            return Err(problem);
        }
    }
    let mut losses = Losses::look(machine, place, &stay, whole);
    let mut found = captures::read(machine, place, at, &losses.ids());
    let mut caches = caches::step(machine, place, &found.seen());
    let had_loss = losses.has_object();
    let packing = packing::pack(machine, place, &found, &losses);
    // A gc that ended well read what is whole and took the rest away, so only then it is known what is lost.
    if !packing.changed_nothing() {
        losses = Losses::look(machine, place, &stay, whole);
        if had_loss || losses.has_object() {
            found = captures::read(machine, place, at, &losses.ids()).after(found);
            if !caches.remaining.is_empty() {
                caches = caches::step(machine, place, &found.seen()).after(caches);
            }
        }
    }
    // Nothing is written any more.
    let losses = losses.ask_packs(machine, place, packing.has_failed());
    // An older Git takes away a file that it did not have to read, when a pack has the object.
    leftovers
        .remaining
        .extend(damaged::remaining(machine, place, stay));
    let is_told = strangers::name(machine, place, &losses, &mut leftovers) || found.has_met_loss();
    let (captures, sessions) = captures::steps(found, machine, place, &losses);
    let mut packing = packing::step(machine, place, packing, &losses, is_told);
    packing.remaining.extend(losses.remaining(place));
    if [&leftovers, &captures, &caches, &sessions, &events, &packing]
        .iter()
        .all(|step| step.remaining.is_empty())
    {
        leftovers::last(machine, place, &mut leftovers);
    }
    Ok(vec![leftovers, captures, caches, sessions, events, packing])
}

/// The copy of a remote's ledger moved first. Finish the merge before looking
/// for captures that might have been mentioned by what arrived.
fn finish_merges(machine: &mut impl Machine, place: &Place<'_>, step: &mut Step) {
    let pending = match merges::pending(machine, place.layout) {
        Ok(remotes) => remotes,
        Err(error) => {
            step.remaining.push(Remaining::failed(
                "the copies of the ledgers could not be read",
                &error,
                place.program,
            ));
            return;
        }
    };
    for remote in pending {
        let name = remote.as_str();
        match merges::finish(machine, place.layout, &remote, place.lock, place.program) {
            Ok(true) => step
                .done
                .push_str(&format!("; finished the merge from {name}")),
            Ok(false) => {}
            Err(problem) => step.remaining.push(Remaining::new(
                format!("the merge from {name} was cut short: {problem}"),
                "then run this again",
            )),
        }
    }
}
