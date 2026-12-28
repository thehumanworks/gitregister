//! Refs of the store that gitregister did not make (DECISIONS D101). It deletes none of them: what such a ref leads to is in the store
//! because of that ref alone. Those that are a disorder are named, with what a person can do.

use register_host::{Holds, StoreError, Stranger};

use super::damaged::Losses;
use super::{PACK_FIRST, Place, Remaining, Step};
use crate::machine::Machine;
use crate::shell;
use crate::words::things;

/// What a ref that names an object is told of for.
enum Why {
    /// What it leads to cannot be read whole. Gives what comes before the ref is given up, if anything does.
    LeadsToLoss(Option<&'static str>),
    InTheWay,
}

/// Notes each ref that is in the way of one of the register, that holds nothing, or that leads to what cannot be read, and the
/// `HEAD` of the store when that does. Says in the step for leftovers how many strange ones are none of this. True when one of the
/// refs keeps Git from packing.
pub fn name(
    machine: &mut impl Machine,
    place: &Place<'_>,
    losses: &Losses,
    step: &mut Step,
) -> bool {
    let strangers = match place.open(machine).strangers() {
        Ok(strangers) => strangers,
        Err(error) => {
            step.remaining.push(failed(&error, place));
            return false;
        }
    };
    let mut harmless = 0;
    let mut stops_packing = false;
    for stranger in &strangers {
        let why = match &stranger.holds {
            Holds::Object(id) => match losses.below(machine, place, id) {
                Some(first) => Some(Why::LeadsToLoss(first)),
                None => stranger.is_in_the_way.then_some(Why::InTheWay),
            },
            Holds::Nowhere => stranger.is_in_the_way.then_some(Why::InTheWay),
            Holds::Nothing | Holds::BadName => {
                stops_packing = true;
                step.remaining.push(without_id(place, stranger));
                continue;
            }
        };
        match why {
            Some(why) => {
                stops_packing |= matches!(why, Why::LeadsToLoss(_));
                step.remaining.push(with_id(place, stranger, &why));
            }
            None if stranger.is_temporary => harmless += 1,
            None => {}
        }
    }
    if harmless > 0 {
        step.done.push_str(&format!(
            "; {} under refs/register/tmp/ not made by this version left, which {} no harm",
            things(harmless, "ref"),
            if harmless == 1 { "does" } else { "do" }
        ));
    }
    stops_packing
}

fn failed(error: &StoreError, place: &Place<'_>) -> Remaining {
    let what = "the refs that gitregister did not make cannot be read";
    Remaining::failed(what, error, place.program)
}

/// A ref, or the `HEAD`, that names an object, or a ref that names another one.
fn with_id(place: &Place<'_>, stranger: &Stranger, why: &Why) -> Remaining {
    let name = shell::shown(&stranger.name);
    let id = match &stranger.holds {
        Holds::Object(id) => Some(id),
        _ => None,
    };
    let delete = shell::delete_ref(place.layout, &stranger.name, id);
    let is_head = stranger.name == b"HEAD";
    let (what, advice, first) = match why {
        Why::InTheWay => (
            format!(
                "{name} is in the way of a ref of the register, which Git cannot write; this version of gitregister did not make it and does not remove it"
            ),
            format!(
                "if a newer gitregister made it, use that version; if nothing needs it, delete it with: {delete}; what only it leads to then goes with the next packing (to keep that, run first: {})",
                shell::keep_ref(place.layout, &stranger.name)
            ),
            None,
        ),
        Why::LeadsToLoss(first) if is_head => (
            "the HEAD of the store leads to an object that is missing or damaged, so no `git gc` gets through".to_string(),
            format!(
                "{}; or give it another name with: {} symbolic-ref HEAD refs/heads/main",
                moved_out(place),
                shell::git(place.layout)
            ),
            *first,
        ),
        Why::LeadsToLoss(first) => (
            format!(
                "{name} leads to an object that is missing or damaged, so no `git gc` gets through and no purge can end; gitregister did not make it and does not remove it"
            ),
            format!(
                "{}; or delete the ref with: {delete}; what it leads to goes then, also what is missing now",
                moved_out(place)
            ),
            *first,
        ),
    };
    // Nobody can say what would go with the ref while something in the store can still have it.
    let first = if place.has_unindexed {
        Some(PACK_FIRST)
    } else {
        first
    };
    Remaining::new(what, first.map_or(advice, str::to_string))
}

/// A ref that Git only warns about.
fn without_id(place: &Place<'_>, stranger: &Stranger) -> Remaining {
    let name = shell::shown(&stranger.name);
    let what = match stranger.holds {
        Holds::BadName => {
            format!(
                "{name} is a name that Git does not take for a ref, so no `git gc` gets through"
            )
        }
        _ => format!(
            "{name} holds no object ID, so nobody can say what it led to, and no `git gc` gets through"
        ),
    };
    let way_out = match (place.has_unindexed, stranger.has_file) {
        (true, _) => return Remaining::new(what, PACK_FIRST),
        (false, true) => {
            let file = shell::file_of_ref(place.layout, &stranger.name);
            format!(
                "when no Git is at work in the store, move the file {file} out of it and keep it"
            )
        }
        // It stands in `packed-refs`, together with others.
        (false, false) => format!(
            "delete it with: {}",
            shell::delete_ref(place.layout, &stranger.name, None)
        ),
    };
    Remaining::new(
        what,
        format!("{way_out}; what no other ref leads to can then go with a later packing"),
    )
}

/// What comes before anything is given up that is missing.
pub fn moved_out(place: &Place<'_>) -> String {
    format!(
        "if a pack or a file was moved out of this store, copy it back while no other gitregister or Git command is at work in it, and run '{} repair' again, because it can have what is missing",
        place.program
    )
}
