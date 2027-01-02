//! What killed writers left (ARCHITECTURE section 5.1, DECISIONS D35).

use register_host::{Leftover, Leftovers, Locked, Needed, StoreError, Tidied, Unindexed, WhyNot};

use register_core::sync::cut_words;

use super::{GC_LOCK, Place, Remaining, Step, drains};
use crate::drain::announce;
use crate::machine::Machine;
use crate::words::things;

/// The kinds that are counted together, by a name for one of them. `gc.pid` is in none: nobody removes it, and the packing says
/// what it is in the way of. The last one is told apart from the others: something is said about each such pack.
const KINDS: [(&str, &[Leftover]); 6] = [
    ("temporary ref", &[Leftover::TemporaryRef]),
    (
        "lock",
        &[
            Leftover::RefLock,
            Leftover::PackedRefsLock,
            Leftover::GcLock,
            Leftover::ConfigLock,
        ],
    ),
    ("crash report", &[Leftover::CrashReport]),
    (
        "unfinished file",
        &[
            Leftover::UnfinishedPack,
            Leftover::UnfinishedObject,
            Leftover::EmptyObject,
            Leftover::Keep,
        ],
    ),
    ("unfinished signature", &[Leftover::Signature]),
    ("unindexed pack", &[Leftover::PackWithoutIndex]),
];

/// The step. The place knows then whether there is a pack without its index.
/// `retired` counts announcements that went before we drained. None while the caller's own directory must stay.
/// `had_gc_lock` is whether the caller has removed a `gc.pid.lock` already, which counts as removed here.
pub fn step(
    machine: &mut impl Machine,
    place: &mut Place<'_>,
    retired: Option<u64>,
    had_gc_lock: bool,
) -> Step {
    let mut step = Step {
        name: "leftovers",
        done: String::new(),
        remaining: Vec::new(),
    };
    let drains = retired
        .map(|n| drains::look(machine, place, n))
        .unwrap_or_default();
    let unfinished = match announce::tidy(machine, place.layout) {
        Ok(count) => count,
        Err(error) => {
            step.remaining.push(Remaining::failed(
                "unfinished files of the register could not be removed",
                &error.into(),
                place.program,
            ));
            0
        }
    };
    let mut store = place.open(machine);
    let tidied = match place.is_alone {
        true => store.tidy_undisturbed(),
        false => store.tidy(place.lock),
    };
    let has_begun = tidied.is_ok();
    let tidied = tidied.unwrap_or_else(|error| Tidied {
        problem: Some(error),
        ..Tidied::default()
    });
    // As if nobody else were at work: what is too young to be removed without locks is named too.
    let left = store.leftovers(Locked::Held);

    let more = [
        ("unfinished file", unfinished),
        ("lock", u64::from(had_gc_lock)),
    ];
    let mut removed = list(&tidied.removed, &KINDS, &more);
    removed.extend(drains.removed());
    step.done = match removed.is_empty() {
        true => "none to remove".to_string(),
        false => format!("removed {}", removed.join(", ")),
    };
    if tidied.indexed > 0 {
        let packs = u64::try_from(tidied.indexed).unwrap_or(u64::MAX);
        let packs = things(packs, "pack");
        step.done
            .push_str(&format!("; made the index of {packs} that had none"));
    }

    let alone = format!(
        "when no other gitregister or Git command is at work in this repository, run '{} repair --nothing-running'",
        place.program
    );
    place.has_unindexed = !tidied.without_index.is_empty();
    // Something else can have gone wrong. Then the second look says whether the first one saw every pack.
    place.has_looked = has_begun
        && (tidied.problem.is_none()
            || left.as_ref().is_ok_and(|left| {
                left.of(Leftover::PackWithoutIndex) == tidied.without_index.len()
            }));
    let packs = tidied.without_index.iter();
    step.remaining
        .extend(packs.map(|pack| unindexed(place, pack, tidied.needed, &alone)));
    let mut problem = tidied.problem;
    match left {
        Ok(left) => remaining(&mut step, place, &left, &mut problem, &alone),
        Err(error) => drop(problem.get_or_insert(error)),
    }
    step.remaining.extend(drains.remaining(&alone));
    if let Some(error) = problem {
        let what = "not all of the store could be tidied";
        step.remaining
            .push(Remaining::failed(what, &error, place.program));
    }
    step
}

/// Says why a pack still has no index, and what to do.
fn unindexed(
    place: &Place<'_>,
    pack: &Unindexed,
    needed: Option<Needed>,
    alone: &str,
) -> Remaining {
    let what = format!("{} has no index", pack.path);
    let refused = |said: &Option<String>| match said {
        Some(said) => format!(
            "{what}, and Git cannot make one, because of: {}",
            cut_words(said)
        ),
        None => format!("{what}, and Git cannot make one (what it said is not known)"),
    };
    match &pack.why {
        WhyNot::GcAtWork(file) => {
            let until = match file == GC_LOCK {
                // Git respects it at any age.
                true => "until that file is gone",
                false => {
                    "until that `git gc` has ended, and at most until the file is 12 hours old"
                }
            };
            let path = format!("{}/{file}", place.layout.store());
            let again = match file == GC_LOCK {
                true => String::new(),
                false => format!("run '{} repair' again then, or, ", place.program),
            };
            Remaining::new(
                format!(
                    "{what}, and waits for one while the file {path:?} is there, because a `git gc` at work may be deleting the pack: {until}; what only that pack has cannot be read before"
                ),
                format!("{again}{alone}"),
            )
        }
        // It is no proof that the pack is bad: memory can have been short. So nobody is told to give up what may be in it.
        WhyNot::Refused(said) => {
            let stays = match needed {
                Some(Needed::ByRegister) => {
                    "; the pack stays, because the register cannot be read whole without it"
                }
                // Not which one: the names of what came from a remote are not ours.
                Some(Needed::ByOthers) => {
                    "; the pack stays, because a ref of the store that is neither the ledger nor a session of the register, or its `HEAD`, cannot be read whole without it"
                }
                None if place.is_alone => "; the pack stays",
                None => "",
            };
            let or_alone = match place.is_alone {
                true => String::new(),
                false => format!(
                    "; {alone}, which removes the pack if the store can be read whole without it"
                ),
            };
            let path = format!("{}/{}", place.layout.store(), pack.path);
            Remaining::new(
                format!(
                    "{}{stays}; nobody can read it, and what is not found can be in that pack",
                    refused(said)
                ),
                format!(
                    "see that there is room in memory and on the disk, then run this again{or_alone}; if you know that the pack is bad, move {path:?} out of the store before anything else runs in it, keep it, and run '{} repair' again, which then says what is lost, if anything is; no purge reaches it there: if you put it back after one, run that purge again",
                    place.program
                ),
            )
        }
        WhyNot::Failed => Remaining::new(
            format!("{what}, and it was not found out whether Git can make one"),
            "run this again",
        ),
    }
}

/// Notes what is still there after the removal.
fn remaining(
    step: &mut Step,
    place: &Place<'_>,
    left: &Leftovers,
    problem: &mut Option<StoreError>,
    alone: &str,
) {
    if !place.is_alone && left.of(Leftover::ConfigLock) > 0 {
        step.remaining.push(Remaining::new(
            "config.lock can be held by a running Git",
            alone,
        ));
    }
    // Something was said about each pack without an index.
    let [own @ .., _] = &KINDS;
    let left = match place.is_alone {
        true => left.clone(),
        // Only that one is asked to be removed, and the packing says that it is there.
        false => left
            .clone()
            .without(Leftover::GcLock)
            .without(Leftover::ConfigLock),
    };
    let own = list(&left, own, &[]);
    if !own.is_empty() {
        let what = own.join(", ");
        if left.of(Leftover::RefLock) + left.of(Leftover::PackedRefsLock) > 0 {
            // They keep Git from deleting a ref, and what is said about them is all that is to be known.
            *problem = None;
        }
        step.remaining.push(match (place.lock, place.is_alone) {
            (Locked::Unsupported, false) => Remaining::new(
                format!("{what} from the last hour or with a name that a running Git may have; this file system has no locks to tell"),
                alone,
            ),
            _ => Remaining::new(
                format!("{what} could not be removed"),
                "check the permissions of the store and the disk, then run this again",
            ),
        });
    }
}

/// How many there are of each kind that has any. `more` is what was found elsewhere, by the name of its kind.
fn list(of: &Leftovers, kinds: &[(&str, &[Leftover])], more: &[(&str, u64)]) -> Vec<String> {
    let counts = kinds.iter().map(|(name, kinds)| {
        let count: usize = kinds.iter().map(|kind| of.of(*kind)).sum();
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        let more = more.iter().filter(|(kind, _)| kind == name);
        let count = more.fold(count, |sum, (_, more)| sum.saturating_add(*more));
        (count, name)
    });
    let found = counts.filter(|(count, _)| *count > 0);
    found.map(|(count, name)| things(count, name)).collect()
}

/// Nothing is called in order until after the last write. A listing of leftovers
/// and remote copies suffices here (D76).
pub fn last(machine: &mut impl Machine, place: &Place<'_>, step: &mut Step) {
    let mut store = place.open(machine);
    match store.leftovers(Locked::Held) {
        Err(error) => step.remaining.push(Remaining::failed(
            "the last look for leftovers failed",
            &error,
            place.program,
        )),
        Ok(left) => {
            let files = list(&left, &KINDS, &[]);
            if !files.is_empty() {
                let command = format!(
                    "run '{} repair' again when no command is at work in the store",
                    place.program
                );
                step.remaining.push(Remaining::new(
                    format!("{} found after the last write", files.join(", ")),
                    command,
                ));
            }
            if left.of(Leftover::GcPid) > 0 {
                step.remaining.push(Remaining::new(
                    "a git gc may be at work in the store (gc.pid)",
                    "run this again when it has ended",
                ));
            }
        }
    }
    match crate::sync::merges::pending(machine, place.layout) {
        Ok(pending) => {
            for remote in pending {
                step.remaining.push(Remaining::new(
                    format!("the merge from {} was cut short", remote.as_str()),
                    "run this again",
                ));
            }
        }
        Err(error) => step.remaining.push(Remaining::failed(
            "the last look for interrupted merges failed",
            &error,
            place.program,
        )),
    }
}
