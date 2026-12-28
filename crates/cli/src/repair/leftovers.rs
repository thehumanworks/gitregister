//! What killed writers left, and refs that keep Git from writing (ARCHITECTURE section 5.1, DECISIONS D35).

use register_host::{InTheWay, Leftover, Leftovers, Locked, StoreError, Tidied};

use super::{Place, Remaining, Step, drains};
use crate::machine::Machine;
use crate::words::things;

/// The kinds that are counted together, by a name for one of them.
const KINDS: [(&str, &[Leftover]); 6] = [
    ("temporary ref", &[Leftover::TemporaryRef]),
    (
        "lock",
        &[
            Leftover::RefLock,
            Leftover::PackedRefsLock,
            Leftover::GcLock,
        ],
    ),
    ("crash report", &[Leftover::CrashReport]),
    (
        "unfinished file",
        &[
            Leftover::UnfinishedPack,
            Leftover::UnfinishedObject,
            Leftover::Keep,
        ],
    ),
    ("unindexed pack", &[Leftover::PackWithoutIndex]),
    ("strange ref", &[Leftover::StrangeRef]),
];

pub fn step(machine: &mut impl Machine, place: &Place<'_>) -> Step {
    let mut step = Step {
        name: "leftovers",
        done: String::new(),
        remaining: Vec::new(),
    };
    let drains = drains::look(machine, place);
    let mut store = place.open(machine);
    let tidied = match place.is_alone {
        true => store.tidy_undisturbed(),
        false => store.tidy(place.lock),
    };
    let tidied = tidied.unwrap_or_else(|error| Tidied {
        problem: Some(error),
        ..Tidied::default()
    });
    let cleared = if place.is_alone {
        store.clear_the_way()
    } else {
        Ok(0)
    };
    // As if nobody else were at work: what is too young to be removed without locks is named too.
    let left = store.leftovers(Locked::Held);
    let in_the_way = store.in_the_way();

    let mut removed = list(&tidied.removed, &KINDS);
    if let Ok(cleared) = cleared
        && cleared > 0
    {
        let cleared = u64::try_from(cleared).unwrap_or(u64::MAX);
        removed.push(format!("{} in the way", things(cleared, "ref")));
    }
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
    if !place.is_alone {
        step.remaining
            .extend(tidied.without_index.iter().map(|path| {
                Remaining::new(
                    format!("{path} has no index, and Git cannot make one, so nobody can read it"),
                    alone.clone(),
                )
            }));
    }
    let mut problem = tidied.problem.or(cleared.err());
    match left {
        Ok(left) => remaining(&mut step, place, &left, &mut problem, &alone),
        Err(error) => drop(problem.get_or_insert(error)),
    }
    match in_the_way {
        Ok(InTheWay { refs, broken }) => {
            let what = "in the way of a ref of the register, which Git cannot write";
            step.remaining.extend(refs.iter().map(|name| {
                let advice = match place.is_alone {
                    false => alone.clone(),
                    true => format!("run '{} update-ref --no-deref -d {name}'", place.git()),
                };
                Remaining::new(format!("{name} is {what}"), advice)
            }));
            step.remaining.extend(broken.iter().map(|name| {
                let file = format!("{}/{name}", place.layout.store());
                Remaining::new(
                    format!("{name} is {what}, and holds no object ID"),
                    format!("when no Git is at work in the store, remove the file {file:?}; it names no commit, so nothing is lost with it"),
                )
            }));
        }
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

/// Notes what is still there after the removal.
fn remaining(
    step: &mut Step,
    place: &Place<'_>,
    left: &Leftovers,
    problem: &mut Option<StoreError>,
    alone: &str,
) {
    let [own @ .., unindexed, _] = &KINDS;
    let mut own = list(left, own);
    if place.is_alone {
        // Otherwise it is not removed, and that was said about each.
        own.extend(list(left, std::slice::from_ref(unindexed)));
    }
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
    let strange = left.of(Leftover::StrangeRef);
    if strange == 0 {
        return;
    }
    let strange = things(u64::try_from(strange).unwrap_or(u64::MAX), "ref");
    let refs = format!("{strange} under refs/register/tmp/");
    if place.is_alone {
        if own.is_empty() {
            // That Git could not delete them is what the problem is.
            *problem = None;
        }
        step.remaining.push(Remaining::new(
            format!("{refs} could not be removed; a file system can refuse such a name"),
            format!(
                "when no Git is at work, take the lines with refs/register/tmp/ out of the file {:?}",
                format!("{}/packed-refs", place.layout.store())
            ),
        ));
    } else {
        step.done.push_str(&format!(
            "; {refs} not made by this version left, which do no harm; to remove them: {alone}"
        ));
    }
}

/// How many there are of each kind that has any.
fn list(of: &Leftovers, kinds: &[(&str, &[Leftover])]) -> Vec<String> {
    let counts = kinds.iter().map(|(name, kinds)| {
        let count: usize = kinds.iter().map(|kind| of.of(*kind)).sum();
        (u64::try_from(count).unwrap_or(u64::MAX), name)
    });
    let found = counts.filter(|(count, _)| *count > 0);
    found.map(|(count, name)| things(count, name)).collect()
}
