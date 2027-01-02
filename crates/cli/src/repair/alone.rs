//! Between the repair announcement and putting events back, without locks (D94).
//! Only this part of the run may rely on the person's word that no other writer is running.

use register_core::ids::SessionId;
use register_core::sync::purge::Purging;
use register_host::{EntryKind, StoreError};

use super::{Place, Remaining, Step, damaged, leftovers};
use crate::sync::{
    leaving, left,
    purging::{self, Note},
};
use crate::{advice, machine::Machine};

/// Steps 2 to 5. A surviving gc must be dealt with before touching even a single unfinished pack.
pub(super) fn settle(
    machine: &mut impl Machine,
    place: &mut Place<'_>,
    announcement: &str,
) -> Result<Step, String> {
    let had_gc_lock = match place.open(machine).probe_gc() {
        Ok(had_lock) => had_lock,
        Err(error) => {
            let mut step = Step::new("packing", "not done");
            let problem = match &error {
                StoreError::GcAtWork { file } => {
                    let path = format!("{}/{file}", place.layout.store());
                    Remaining::new(
                        format!(
                            "the store cannot be packed while the file {path:?} is there, which a `git gc` at work has"
                        ),
                        "try again when it has ended. Git also respects the file of one on another machine for 12 hours",
                    )
                }
                other => Remaining::failed("the store cannot be packed", other, place.program),
            };
            step.remaining.push(problem);
            return Ok(step);
        }
    };
    let mut step = leftovers::step(machine, place, None, had_gc_lock);
    if !step.remaining.is_empty() {
        return Ok(step);
    }
    let program = place.program;
    let of_store = |error| advice::of_store(&error, program);
    place.open(machine).unkeep().map_err(of_store)?;
    let notes = leaving::for_repair(machine, place.layout, program)?;
    let mut store = place.open(machine);
    if notes.is_empty()
        && !store.needs_pack().map_err(of_store)?
        && !store.has_unreached().map_err(of_store)?
    {
        return Ok(step);
    }
    // Only while this name is taken may the command remove objects. A failed prune must not block
    // every later capture. A killed one leaves this name for step 3 of the next run.
    store.start_removal().map_err(of_store)?;
    let result = prune(machine, place, &mut step, announcement, notes);
    place.open(machine).end_removal().map_err(of_store)?;
    result?;
    Ok(step)
}

/// Step 5. Git cannot pack refs beside the lock file that keeps other writers away.
fn prune(
    machine: &mut impl Machine,
    place: &Place<'_>,
    step: &mut Step,
    announcement: &str,
    notes: Vec<(SessionId, Purging)>,
) -> Result<(), String> {
    let of_store = |error| advice::of_store(&error, place.program);
    let Some(stay) = damaged::remove(machine, place, step) else {
        return Ok(());
    };
    let pruned = place.open(machine).prune_now();
    step.remaining
        .extend(damaged::remaining(machine, place, stay));
    if let Err(error) = pruned {
        step.remaining.push(Remaining::failed(
            "the store could not be packed and was not checked for remaining objects",
            &error,
            place.program,
        ));
        return Ok(());
    }
    let mut store = place.open(machine);
    if notes.is_empty() {
        if store.has_unreached().map_err(of_store)? {
            step.remaining.push(Remaining::new(
                "the store still holds objects no ref leads to",
                "check for files that keep packs in the store and try again",
            ));
        }
        return Ok(());
    }
    if let Some(unreached) = store.unreached().map_err(of_store)? {
        step.remaining.push(Remaining::new(
            "a removal in this clone is unfinished",
            left::kept_by(place.layout, &unreached),
        ));
    }
    if step.remaining.is_empty() {
        for (id, note) in notes {
            finish(machine, place, announcement, &id, note)?;
        }
    }
    Ok(())
}

/// A drain can have taken over our announcement, or a second purge can have started.
/// Only the unchanged file for a removal that we prepared is ours to finish.
fn finish(
    machine: &mut impl Machine,
    place: &Place<'_>,
    announcement: &str,
    id: &SessionId,
    mut expected: Purging,
) -> Result<(), String> {
    let of_host = |error| advice::of_host(&error, place.program);
    let own = crate::place::there(machine.metadata(announcement)).map_err(of_host)?;
    let current = purging::read(machine, place.layout, id).map_err(of_host)?;
    if !own.is_some_and(|info| info.kind == EntryKind::Dir)
        || !matches!(current,Some(Note::Known(note)) if note==expected)
    {
        return Err(left::deferred(place.program));
    }
    leaving::finish_here(machine, place.layout, id, &mut expected, place.program)
}
