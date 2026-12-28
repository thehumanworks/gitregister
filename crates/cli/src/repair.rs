//! `repair`: puts a store in order that was interrupted or disturbed (REQ-INST-006). It never deletes content.

mod caches;
mod captures;
mod damaged;
mod drains;
mod events;
mod leftovers;
mod show;

use std::collections::BTreeSet;

use register_core::ids::Time;
use register_host::{Damage, Host, HostError, Layout, Locked, Packed, Store, StoreError};

use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{self, enter_store, take_lock};
use crate::words::things;

/// The file that a `git gc` makes when it begins. No `gc` begins while it is there.
const GC_LOCK: &str = "gc.pid.lock";

/// What to do about anything else before a ref is given up: the pack can have what the ref needs (DECISIONS D96).
const PACK_FIRST: &str = "see first what is said about the pack that has no index";

/// The same where a damaged file is in the way: with it in its place an import writes nothing (DECISIONS D96, point 8).
const FILE_FIRST: &str = "see first what is said about the damaged file";

/// The same where the damaged copy is in a pack, or can be.
const DAMAGED_PACK_FIRST: &str = "see first what is said about the damaged pack";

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
    /// Whether a pack of the store has no index, for whatever reason. Nobody can read what is in it, so what is not found can be
    /// there, and no advice of this command gives a ref up.
    has_unindexed: bool,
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

    /// `git` on the store, as a person types it.
    fn git(&self) -> String {
        // In single quotes everything but a single quote stands for itself.
        let store = self.layout.store().replace('\'', "'\\''");
        format!("git --git-dir='{store}'")
    }

    /// How a person finds every ref of the store, and what its `HEAD` is. By default Git looks at the object of each ref, and stops
    /// at the first that it does not find.
    fn all_refs(&self) -> String {
        format!(
            "'{} for-each-ref --format='%(refname)'' lists the refs, and the file {:?} says what `HEAD` is",
            self.git(),
            format!("{}/HEAD", self.layout.store())
        )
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
    let path = layout.lock();
    let lock = take_lock(machine, &layout, program)?;
    let mut place = Place {
        layout: &layout,
        program,
        is_alone,
        lock,
        has_unindexed: false,
    };
    let (mut leftovers, has_unindexed) = leftovers::step(machine, &place);
    place.has_unindexed = has_unindexed;
    // When the packs have their indexes, and before anything reads the store for a plan or writes into it.
    let Some(stay) = damaged::step(machine, &place, &mut leftovers) else {
        let _ = machine.unlock(&path);
        let rest = ["captures", "caches", "sessions", "events", "packing"];
        let rest = rest.map(|name| Step::new(name, damaged::NOT_LOOKED_AT));
        return Ok([leftovers].into_iter().chain(rest).collect());
    };
    let mut found = captures::read(machine, &place, at, &BTreeSet::new());
    let mut caches = caches::step(machine, &place, &found.seen());
    // Where sessions cannot be read, an event would fail once more for nothing.
    let has_to_wait = place.has_unindexed && !found.seen().is_whole;
    let back = (!has_to_wait).then(|| events::put_back(machine, &place));
    let has_lock = match back.as_ref().is_none_or(events::Back::is_empty) {
        true => Ok(lock),
        false => {
            // The drain takes the lock itself.
            let _ = machine.unlock(&path);
            Err(())
        }
    };
    let events = match back {
        Some(back) => events::settle(machine, &place, back),
        None => Step::new("events", "not looked at, because a pack has no index"),
    };
    let has_met_loss = found.has_met_loss();
    let mut losses = match has_met_loss {
        true => damaged::Losses::look(machine, &place, &stay),
        false => damaged::Losses::none(&stay),
    };
    let packing = match has_lock.or_else(|()| take_lock(machine, &layout, program)) {
        Ok(lock) => {
            place.lock = lock;
            let can_help = !has_met_loss || (!found.has_damaged_ref() && losses.can_be_packed());
            let (packing, is_packed) = pack(machine, &place, can_help, &mut losses);
            if losses.has_object() {
                // A `gc` that ended well read what is whole and took the rest away, so only now it is known what is lost.
                let lost = match is_packed {
                    true => BTreeSet::new(),
                    false => losses.ids(),
                };
                found = captures::read(machine, &place, at, &lost).after(found);
                if is_packed {
                    losses = match found.has_met_loss() {
                        true => damaged::Losses::look(machine, &place, &stay),
                        false => damaged::Losses::none(&stay),
                    };
                    if !caches.remaining.is_empty() {
                        caches = caches::step(machine, &place, &found.seen()).after(caches);
                    }
                }
            }
            packing
        }
        Err(problem) => {
            let mut step = Step::new("packing", "not done");
            let what = "the store cannot be packed";
            step.remaining.push(Remaining::new(
                format!("{what}: {problem}"),
                "run this again later",
            ));
            step
        }
    };
    // An older Git takes away a file that it did not have to read, when a pack has the object.
    leftovers
        .remaining
        .extend(damaged::remaining(machine, &place, stay));
    let (captures, sessions) = captures::steps(found, machine, &place, &losses);
    let mut packing = packing;
    packing.remaining.extend(losses.remaining(&place));
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    Ok(vec![leftovers, captures, caches, sessions, events, packing])
}

/// Packs the store (DECISIONS D30), unless Git `can_help` nowhere: it stops at the first object that has no whole copy. Gives also
/// whether the store is packed now. When Git failed, `losses` has what it can have stopped at.
fn pack(
    machine: &mut impl Machine,
    place: &Place<'_>,
    can_help: bool,
    losses: &mut damaged::Losses,
) -> (Step, bool) {
    let done = match place.has_unindexed {
        true => "not done, because a pack has no index",
        false => "not done, because objects are missing or a ref is damaged",
    };
    let mut step = Step::new("packing", done);
    let alone = format!(
        "when no other gitregister or Git command is at work in this repository, run '{} repair --nothing-running'",
        place.program
    );
    let beside = |file: &str, advice: String| {
        let path = format!("{}/{file}", place.layout.store());
        let what = format!(
            "the store cannot be packed while the file {path:?} is there, which a `git gc` at work has"
        );
        Remaining::new(what, advice)
    };
    // What is said about each of them is enough.
    if !can_help {
        let path = format!("{}/{GC_LOCK}", place.layout.store());
        // Beside a pack that waits for it, the file was named already.
        if !place.has_unindexed && machine.metadata(&path).is_ok() {
            step.remaining.push(beside(GC_LOCK, alone));
        }
        return (step, false);
    }
    let packed = place.open(machine).pack(place.lock);
    let is_packed = packed.is_ok();
    if matches!(packed, Err(StoreError::Host(_))) {
        losses.look_after(machine, place);
    }
    match packed {
        // What it waits for was said.
        Err(StoreError::PackWaits { .. }) if place.has_unindexed => {}
        Ok(Packed::Before) => step.done = "nothing to pack".to_string(),
        Ok(Packed::Now { loose, packs }) => {
            step.done = format!(
                "packed {} and {}",
                things(loose, "single object"),
                things(packs, "pack")
            );
        }
        // What is said about the file says why.
        Err(StoreError::Host(_)) if losses.has_file() => {
            step.done = "not done, because Git stops at a damaged file".to_string();
        }
        Err(StoreError::Host(_)) if losses.has_pack() => {
            step.done = "not done, because Git stops at a damaged pack".to_string();
        }
        Err(StoreError::Host(HostError::GitFailed { .. }))
            if let Some(why) = losses.without_file(place) =>
        {
            step.done = "not done".to_string();
            step.remaining.push(why);
        }
        Err(error) => {
            step.done = "not done".to_string();
            step.remaining.push(match &error {
                // Nobody of ours removes the other one, on nobody's word.
                StoreError::GcAtWork { file } if file != GC_LOCK => beside(
                    file,
                    format!(
                        "run '{} repair' again when it has ended; the file of one that was interrupted is taken over by Git, after 12 hours also when it ran on another machine",
                        place.program
                    ),
                ),
                StoreError::GcAtWork { file } | StoreError::PackWaits { file, .. } => {
                    beside(file, alone)
                }
                // The error advises a repair.
                StoreError::PackWithoutIndex { path } => Remaining::new(
                    format!("the store cannot be packed while {path} has no index"),
                    match place.is_alone {
                        true => PACK_FIRST.to_string(),
                        false => alone,
                    },
                ),
                error => Remaining::failed("the store cannot be packed", error, place.program),
            });
        }
    }
    (step, is_packed)
}
