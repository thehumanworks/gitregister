//! What killed writers left (ARCHITECTURE section 5.1, DECISIONS D35).

use register_host::{Leftover, Leftovers, Locked, Needed, StoreError, Tidied, Unindexed, WhyNot};

use register_core::sync::cut_words;

use super::drains::{self, Drains};
use super::{GC_LOCK, Place, Remaining, Step};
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
            Leftover::Keep,
        ],
    ),
    ("unfinished signature", &[Leftover::Signature]),
    ("unindexed pack", &[Leftover::PackWithoutIndex]),
];

/// What a run took away, in each hold of the lock, and what the last one could not.
#[derive(Default)]
pub struct Cleared {
    /// How many files that are no object were removed.
    files: u64,
    removed: Leftovers,
    /// How many notes of drains were removed.
    notes: u64,
    /// How many packs got their index.
    indexed: u64,
    drains: Drains,
    without_index: Vec<Unindexed>,
    needed: Option<Needed>,
    problem: Option<StoreError>,
}

impl Cleared {
    /// Takes away what killed writers left. The place knows then whether there is a pack without its index.
    pub fn clear(&mut self, machine: &mut impl Machine, place: &mut Place<'_>) {
        // Before the store, because what a drain says of itself keeps the one of this run away.
        self.drains = drains::look(machine, place);
        self.notes = self.notes.saturating_add(self.drains.removed());
        let mut store = place.open(machine);
        let tidied = match place.has_word {
            true => store.tidy_undisturbed(),
            false => store.tidy(place.lock),
        };
        let has_begun = tidied.is_ok();
        let tidied = tidied.unwrap_or_else(|error| Tidied {
            problem: Some(error),
            ..Tidied::default()
        });
        place.has_unindexed = !tidied.without_index.is_empty();
        // Something else can have gone wrong. Then a second look says whether the first one saw every pack.
        place.has_looked = has_begun
            && (tidied.problem.is_none()
                || store.leftovers(Locked::Held).is_ok_and(|left| {
                    left.of(Leftover::PackWithoutIndex) == tidied.without_index.len()
                }));
        self.removed.add_all(tidied.removed);
        let indexed = u64::try_from(tidied.indexed).unwrap_or(u64::MAX);
        self.indexed = self.indexed.saturating_add(indexed);
        self.without_index = tidied.without_index;
        self.needed = tidied.needed;
        self.problem = tidied.problem;
    }

    /// Counts files that are no object and were removed.
    pub fn add_files(&mut self, removed: usize) {
        let removed = u64::try_from(removed).unwrap_or(u64::MAX);
        self.files = self.files.saturating_add(removed);
    }

    /// The step. What is there now is what remains, so nobody writes after this in the run that has the lock. `is_gc_named` when
    /// something was said about the `gc.pid.lock`.
    pub fn step(
        mut self,
        machine: &mut impl Machine,
        place: &Place<'_>,
        is_gc_named: bool,
    ) -> Step {
        let mut problem = self.problem.take();
        // As if nobody else were at work: what is too young to be removed without locks is named too.
        let left = match place.open(machine).leftovers(Locked::Held) {
            Ok(left) => left,
            Err(error) => {
                problem.get_or_insert(error);
                Leftovers::default()
            }
        };
        self.told(place, &left, problem, is_gc_named)
    }

    /// The same without the lock, which somebody else has: only what this run did, and what it could not do.
    pub fn step_unseen(mut self, place: &Place<'_>) -> Step {
        let problem = self.problem.take();
        self.told(place, &Leftovers::default(), problem, true)
    }

    fn told(
        self,
        place: &Place<'_>,
        left: &Leftovers,
        mut problem: Option<StoreError>,
        is_gc_named: bool,
    ) -> Step {
        let files = (self.files > 0).then(|| things(self.files, "damaged file"));
        let mut removed: Vec<String> = files.into_iter().collect();
        removed.extend(list(&self.removed, &KINDS));
        removed.extend(drains::told(self.notes));
        let mut done = match removed.is_empty() {
            true => "none to remove".to_string(),
            false => format!("removed {}", removed.join(", ")),
        };
        if self.indexed > 0 {
            let packs = things(self.indexed, "pack");
            done.push_str(&format!("; made the index of {packs} that had none"));
        }

        let alone = format!(
            "when no other gitregister or Git command is at work in this repository, run '{} repair --nothing-running'",
            place.program
        );
        let mut step = Step::new("leftovers", done);
        let packs = self.without_index.iter();
        step.remaining
            .extend(packs.map(|pack| unindexed(place, pack, self.needed, &alone)));
        if left.of(Leftover::PackWithoutIndex) > self.without_index.len()
            && let Some(pack) = left.first(Leftover::PackWithoutIndex)
        {
            step.remaining.push(Remaining::new(
                format!("{pack} came without its index while this ran, from a `git gc` that is at work or was interrupted"),
                "run this again when it has ended",
            ));
        }
        let of_a_person = [
            (Leftover::GcLock, "a `git gc`", !is_gc_named),
            (Leftover::ConfigLock, "a `git config`", true),
        ];
        for (kind, whose, _) in of_a_person.into_iter().filter(|(_, _, is_new)| *is_new) {
            // With that word it was to go, and then it is one of those below.
            if !place.has_word
                && let Some(file) = left.first(kind)
            {
                let path = format!("{}/{file}", place.layout.store());
                step.remaining.push(Remaining::new(
                    format!("the file {path:?} is of {whose} that is at work or was interrupted"),
                    &alone,
                ));
            }
        }
        remaining(&mut step, place, left, &mut problem, &alone);
        step.remaining.extend(self.drains.remaining(&alone));
        if let Some(error) = problem {
            let what = "not all of the store could be tidied";
            step.remaining
                .push(Remaining::failed(what, &error, place.program));
        }
        step
    }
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
    // Something was said about each pack without an index.
    let [own @ .., _] = &KINDS;
    let left = match place.has_word {
        true => left.clone(),
        // Only with that word they are asked to be removed, and something was said about each.
        false => left
            .clone()
            .without(Leftover::GcLock)
            .without(Leftover::ConfigLock),
    };
    let own = list(&left, own);
    if !own.is_empty() {
        let what = own.join(", ");
        // Whoever removed the others without a failure did not see these.
        let is_new = problem.is_none();
        if left.of(Leftover::RefLock) + left.of(Leftover::PackedRefsLock) > 0 {
            // They keep Git from deleting a ref, and what is said about them is all that is to be known.
            *problem = None;
        }
        step.remaining.push(match (place.lock, place.has_word) {
            (Locked::Unsupported, false) => Remaining::new(
                format!("{what} from the last hour or with a name that a running Git may have; this file system has no locks to tell"),
                alone,
            ),
            _ if is_new => Remaining::new(
                format!("{what} that came while this ran"),
                "run this again when no other Git is at work in the store",
            ),
            _ => Remaining::new(
                format!("{what} could not be removed"),
                "check the permissions of the store and the disk, then run this again",
            ),
        });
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
