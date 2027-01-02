//! Packing the store (DECISIONS D30), and what to say when Git does not get through.

use register_host::{HostError, Packed, StoreError};

use super::captures::Found;
use super::damaged::Losses;
use super::{GC_LOCK, INDEX_FIRST, PACK_FIRST, Place, Remaining, Step};
use crate::advice;
use crate::machine::Machine;
use crate::words::things;

/// What is said of a store that is whole as far as it is needed.
const CANNOT_PACK: &str = "the store cannot be packed: `git gc` failed, and everything that a ref of the store or its `HEAD` needs can be read";

/// How it went.
pub enum Packing {
    /// Git would stop at the first object that has no whole copy, so it was not started.
    LeftOut,
    Ended(Result<Packed, StoreError>),
}

impl Packing {
    /// Whether nothing in the store changed.
    pub fn changed_nothing(&self) -> bool {
        !matches!(self, Packing::Ended(Ok(Packed::Now { .. }) | Err(_)))
    }

    /// Whether something is said about the `gc.pid.lock` when it is there.
    pub fn names_gc(&self) -> bool {
        !matches!(self, Packing::Ended(Ok(_)))
    }

    /// Whether Git began to pack and did not get through.
    pub fn has_failed(&self) -> bool {
        matches!(self, Packing::Ended(Err(StoreError::Host(_))))
    }
}

/// Packs the store, unless Git gets through nowhere.
pub fn pack(
    machine: &mut impl Machine,
    place: &Place<'_>,
    found: &Found,
    losses: &Losses,
) -> Packing {
    match found.has_damaged_ref() || !losses.can_be_packed() {
        true => Packing::LeftOut,
        false => Packing::Ended(place.open(machine).pack(place.lock)),
    }
}

/// Says in the step that the store got the settings that it lacked, or why it has not got them (DECISIONS D102).
pub fn add_keys(step: &mut Step, keys: Result<bool, StoreError>, place: &Place<'_>) {
    match keys {
        Ok(false) => {}
        Ok(true) => step
            .done
            .push_str("; gave the store the settings that it lacked"),
        Err(error) => {
            let error = advice::of_store(&error, place.program);
            step.remaining.push(Remaining::new(
                format!("the settings that keep a `git gc` of others from harm could not be written: {error}"),
                "then run this again",
            ));
        }
    }
}

/// The step. `losses` is what cannot be read now, and `is_told` whether something was said of all of it.
pub fn step(
    machine: &mut impl Machine,
    place: &Place<'_>,
    packing: Packing,
    losses: &Losses,
    is_told: bool,
) -> Step {
    let mut step = Step::new("packing", "not done");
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
    let untold = losses.untold(place, is_told);
    match packing {
        // What is said about each of them is enough.
        Packing::LeftOut => {
            step.done = format!("not done, because {}", why(place, losses));
            step.remaining.extend(untold);
            let path = format!("{}/{GC_LOCK}", place.layout.store());
            // Beside a pack that waits for it, the file was named already.
            if !place.has_unindexed && machine.metadata(&path).is_ok() {
                step.remaining.push(beside(GC_LOCK, alone));
            }
        }
        Packing::Ended(Ok(Packed::Before)) => step.done = "nothing to pack".to_string(),
        Packing::Ended(Ok(Packed::Now { loose, packs })) => {
            step.done = format!(
                "packed {} and {}",
                things(loose, "single object"),
                things(packs, "pack")
            );
        }
        // What it waits for was said.
        Packing::Ended(Err(StoreError::PackWaits { .. })) if place.has_unindexed => {
            step.done = format!("not done, because {}", why(place, losses));
        }
        // `losses` was looked at after it. What Git takes for an object until it reads it is damaged all the same.
        Packing::Ended(Err(StoreError::Host(_)))
            if losses.has_object() || !losses.can_be_packed() =>
        {
            step.done = format!("not done, because {}", why(place, losses));
            step.remaining.extend(untold);
        }
        Packing::Ended(Err(error)) => step.remaining.push(match &error {
            StoreError::Host(HostError::GitFailed { .. }) if losses.has_index() => Remaining::new(
                CANNOT_PACK,
                INDEX_FIRST,
            ),
            StoreError::Host(HostError::GitFailed { .. }) => Remaining::new(
                CANNOT_PACK,
                "see that there is room in memory and on the disk, then run this again; if it stays, an object can be damaged that nothing needs: that does no harm, and Git drops such an object when it is two weeks old",
            ),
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
        }),
    }
    step
}

/// Why Git does not get through. The line about each thing has more.
fn why(place: &Place<'_>, losses: &Losses) -> &'static str {
    if place.has_unindexed {
        "a pack has no index"
    } else if !losses.is_known() {
        "what the refs need could not be read"
    } else if losses.has_file() {
        "Git stops at a damaged file"
    } else if losses.has_index() {
        "Git cannot read the index of a pack"
    } else if losses.has_pack() {
        "Git stops at a damaged pack"
    } else {
        "objects are missing or a ref is damaged"
    }
}
