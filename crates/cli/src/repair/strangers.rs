//! Refs of the store that gitregister did not make (DECISIONS D101). It deletes none of them: what such a ref leads to is in the store
//! because of that ref alone. Those that are a disorder are named, with what a person can do, and so is a copy of a remote's ref beside
//! which Git cannot pack.

use register_host::{Holds, StoreError, Stranger};

use super::damaged::{Below, Losses};
use super::{DAMAGED_PACK_FIRST, Place, Remaining, Step};
use crate::machine::Machine;
use crate::shell;
use crate::words::things;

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
            let what = "the refs that gitregister did not make cannot be read";
            step.remaining.push(failed(what, &error, place));
            return false;
        }
    };
    let mut harmless = 0;
    let mut stops_packing = false;
    for stranger in &strangers {
        let below = match &stranger.holds {
            Holds::Object(id) => match losses.below(machine, place, id) {
                Ok(below) => below,
                Err(error) => {
                    let name = shell::shown(&stranger.name);
                    let what = format!("what {name} leads to cannot be looked at");
                    step.remaining.push(failed(&what, &error, place));
                    continue;
                }
            },
            Holds::Nowhere => Below::Whole,
            Holds::Nothing | Holds::BadName => {
                stops_packing = true;
                step.remaining.push(without_id(place, stranger, losses));
                continue;
            }
        };
        let is_lost = matches!(below, Below::Lost(_) | Below::LostInPack);
        if is_lost || stranger.is_in_the_way {
            stops_packing |= is_lost;
            step.remaining.push(with_id(place, stranger, &below));
        } else if stranger.is_temporary {
            harmless += 1;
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

fn failed(what: &str, error: &StoreError, place: &Place<'_>) -> Remaining {
    Remaining::failed(what, error, place.program)
}

const IN_THE_WAY: &str = "is in the way of a ref of the register, which Git cannot write";

/// How the line about a copy of a remote's ref ends.
const FETCHED_AGAIN: &str =
    "; as long as the remote has it, the next command that needs it fetches it again";

/// A ref, or the `HEAD`, that names an object, or a ref that names another one.
fn with_id(place: &Place<'_>, stranger: &Stranger, below: &Below) -> Remaining {
    let name = shell::shown(&stranger.name);
    let is_head = stranger.name == b"HEAD";
    let what = match below {
        Below::Whole | Below::Unknown(_) => format!(
            "{name} {IN_THE_WAY}; this version of gitregister did not make it and does not remove it"
        ),
        Below::Lost(_) | Below::LostInPack => {
            let lost = "leads to an object that is missing or damaged, so no `git gc` gets through";
            let its = match stranger.is_in_the_way {
                true => format!("{name} {IN_THE_WAY}, and it"),
                false if is_head => "the HEAD of the store".to_string(),
                false => name,
            };
            // This version makes the copies, and the store always has a `HEAD`.
            let rest = match (is_head, stranger.is_copy) {
                (true, _) => "",
                (false, true) => " and no purge can end",
                (false, false) => " and no purge can end; gitregister does not remove it",
            };
            format!("{its} {lost}{rest}")
        }
    };
    let first = match below {
        Below::Unknown(first) | Below::Lost(Some(first)) => {
            return Remaining::new(what, *first);
        }
        // Without a copy of the pack nothing else lets a purge end.
        Below::LostInPack => format!("{DAMAGED_PACK_FIRST}; "),
        Below::Whole | Below::Lost(None) => String::new(),
    };
    let id = match &stranger.holds {
        Holds::Object(id) => Some(id),
        _ => None,
    };
    let delete = shell::delete_ref(place.layout, &stranger.name, id);
    let advice = match below {
        Below::Whole | Below::Unknown(_) => {
            // One that leads nowhere has nothing to be kept.
            let goes = id.map_or(String::new(), |_| {
                format!(
                    "; what only it leads to then goes with the next packing (to keep that, run first: {})",
                    shell::keep_ref(place.layout, &stranger.name)
                )
            });
            format!(
                "if a newer gitregister made it, use that version; if nothing needs it, delete it with: {delete}{goes}"
            )
        }
        Below::Lost(_) | Below::LostInPack => {
            let way_out = match is_head {
                true => format!(
                    "give it another name with: {} symbolic-ref HEAD refs/heads/main",
                    shell::git(place.layout)
                ),
                false => format!("delete the ref with: {delete}"),
            };
            let again = if stranger.is_copy { FETCHED_AGAIN } else { "" };
            format!(
                "{first}{}, because it can have what cannot be read; or {way_out}; what it leads to goes then, also what cannot be read now{again}",
                moved_out(place)
            )
        }
    };
    Remaining::new(what, advice)
}

/// A ref that Git only warns about.
fn without_id(place: &Place<'_>, stranger: &Stranger, losses: &Losses) -> Remaining {
    let mut its = shell::shown(&stranger.name);
    if stranger.is_in_the_way {
        its = format!("{its} {IN_THE_WAY}, and it");
    }
    let what = match stranger.holds {
        Holds::BadName => {
            format!("{its} is a name that Git does not take for a ref, so no `git gc` gets through")
        }
        _ => format!(
            "{its} holds no object ID, so nobody can say what it led to, and no `git gc` gets through"
        ),
    };
    let what = match stranger.is_copy {
        true => what,
        false => format!("{what}; gitregister does not remove it"),
    };
    if let Some(first) = losses.first(place) {
        return Remaining::new(what, first);
    }
    let way_out = match stranger.has_file {
        true => {
            let file = shell::file_of_ref(place.layout, &stranger.name);
            format!(
                "when no Git is at work in the store, move the file {file} out of it and keep it"
            )
        }
        // It stands in `packed-refs`, together with others.
        false => format!(
            "delete it with: {}",
            shell::delete_ref(place.layout, &stranger.name, None)
        ),
    };
    let again = if stranger.is_copy { FETCHED_AGAIN } else { "" };
    Remaining::new(
        what,
        format!("{way_out}; what no other ref leads to can then go with a later packing{again}"),
    )
}

/// What comes before anything is given up that cannot be read.
pub fn moved_out(place: &Place<'_>) -> String {
    format!(
        "if a pack or a file was moved out of this store, copy it back while no other gitregister or Git command is at work in it, and run '{} repair' again",
        place.program
    )
}
