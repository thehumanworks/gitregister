//! `repair`: puts a store in order that was interrupted or disturbed (REQ-INST-006). It never deletes content.

mod caches;
mod captures;
mod drains;
mod events;
mod leftovers;
mod show;

use register_core::ids::Time;
use register_host::{Host, Layout, Locked, Packed, Store, StoreError};

use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{self, enter_store, take_lock};
use crate::words::things;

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
            StoreError::Damaged { .. } => {
                let error = error.to_string();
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
}

impl Place<'_> {
    fn open<'h, H: Host>(&self, host: &'h mut H) -> Store<'h, H> {
        place::open(host, self.layout)
    }

    /// `git` on the store, as a person types it.
    fn git(&self) -> String {
        // In single quotes everything but a single quote stands for itself.
        let store = self.layout.store().replace('\'', "'\\''");
        format!("git --git-dir='{store}'")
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
    };
    let leftovers = leftovers::step(machine, &place);
    let (captures, sessions, seen) = captures::steps(machine, &place, at);
    let caches = caches::step(machine, &place, &seen);
    let back = events::put_back(machine, &place);
    let has_lock = match back.is_empty() {
        true => Ok(lock),
        false => {
            // The drain takes the lock itself.
            let _ = machine.unlock(&path);
            Err(())
        }
    };
    let events = events::settle(machine, &place, back);
    let packing = match has_lock.or_else(|()| take_lock(machine, &layout, program)) {
        Ok(lock) => {
            place.lock = lock;
            pack(machine, &place, &seen)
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
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    Ok(vec![leftovers, captures, caches, sessions, events, packing])
}

/// Packs the store (DECISIONS D30).
fn pack(machine: &mut impl Machine, place: &Place<'_>, seen: &captures::Seen) -> Step {
    let done = "not done, because objects are missing or a ref is damaged";
    let mut step = Step::new("packing", done);
    // Git would stop at the first of them. What is said about each is enough.
    if !seen.is_whole {
        return step;
    }
    match place.open(machine).pack(place.lock) {
        Ok(Packed::Before) => step.done = "nothing to pack".to_string(),
        Ok(Packed::Now { loose, packs }) => {
            step.done = format!(
                "packed {} and {}",
                things(loose, "single object"),
                things(packs, "pack")
            );
        }
        Err(error) => {
            step.done = "not done".to_string();
            let what = "the store cannot be packed";
            let locks = ["gc.pid.lock", "gc.pid"];
            let locks = locks.map(|name| format!("{}/{name}", place.layout.store()));
            let lock = locks.iter().find(|path| machine.metadata(path).is_ok());
            step.remaining.push(match lock {
                Some(lock) => Remaining::new(
                    format!("{what} while the file {lock:?} is there, which a `git gc` at work has"),
                    format!(
                        "when no other gitregister or Git command is at work in this repository, run '{} repair --nothing-running'",
                        place.program
                    ),
                ),
                None => Remaining::failed(what, &error, place.program),
            });
        }
    }
    step
}
