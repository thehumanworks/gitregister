//! Damaged files of single objects: those that are no object, which go before anything is written, and those that Git stops at when
//! it packs the store (ARCHITECTURE section 5.1, "Leftovers"; DECISIONS D96, points 7 and 8).

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_host::{Damaged, Locked, StoreError, Unread, Unreadable, Why};

use super::{DAMAGED_PACK_FIRST, FILE_FIRST, Place, Remaining, Step};
use crate::advice;
use crate::machine::Machine;
use crate::words::things;

/// What the steps say that did not begin.
pub const NOT_LOOKED_AT: &str =
    "not looked at, because it is not known which files of single objects are damaged";

/// Removes the files that are no object where nothing is lost with them, and says so in the step for leftovers. Gives those that
/// stay. None when Git could not be asked: then nothing may be written.
pub fn step(
    machine: &mut impl Machine,
    place: &Place<'_>,
    step: &mut Step,
) -> Option<Vec<Damaged>> {
    // Such a file has a fixed name, so without locks somebody else can have written a good one there meanwhile.
    if place.lock != Locked::Held {
        return Some(Vec::new());
    }
    let found = match place.open(machine).remove_no_objects() {
        Ok(found) => found,
        Err(error) => {
            let error = advice::of_store(&error, place.program);
            let what = "the damaged files of single objects could not be found and removed";
            step.remaining.push(Remaining::new(
                format!("{what}: {error}"),
                "nothing else was looked at or changed; when that is put right, run this again",
            ));
            return None;
        }
    };
    if found.removed > 0 {
        let removed = u64::try_from(found.removed).unwrap_or(u64::MAX);
        let removed = things(removed, "damaged file");
        // What was said there is that there was nothing, or what was removed.
        step.done = match step.done.strip_prefix("none to remove") {
            Some(rest) => format!("removed {removed}{rest}"),
            None => {
                let rest = step.done.strip_prefix("removed ").unwrap_or(&step.done);
                format!("removed {removed}, {rest}")
            }
        };
    }
    Some(found.stay)
}

/// What there is to say of those that are still there at the end.
pub fn remaining(
    machine: &mut impl Machine,
    place: &Place<'_>,
    stay: Vec<Damaged>,
) -> Vec<Remaining> {
    let mut stay = stay;
    stay.retain(|file| {
        let path = format!("{}/{}", place.layout.store(), file.path);
        !matches!(machine.metadata(&path), Err(error) if error.is_not_found())
    });
    stay.iter().map(|file| said(place, file)).collect()
}

/// What there is to say of a file that is no object, or may be none, and stays.
fn said(place: &Place<'_>, file: &Damaged) -> Remaining {
    let path = format!("{}/{}", place.layout.store(), file.path);
    match file.why {
        Why::LastTrace => Remaining::new(
            format!(
                "{path:?} is damaged: Git finds no object in it, no pack has that object whole, and a ref of the store needs it or cannot be read"
            ),
            to_move(place, &path),
        ),
        Why::GitStops => Remaining::new(
            format!("Git ends with an error at {path:?}, which is damaged, or memory was short"),
            format!("run this again; if it stays, {}", to_move(place, &path)),
        ),
        Why::Unopened => Remaining::new(
            format!("{path:?} cannot be read, so it is not known whether it is damaged"),
            "check its permissions and the disk, then run this again",
        ),
    }
}

fn to_move(place: &Place<'_>, path: &str) -> String {
    format!(
        "move {path:?} out of the store, keep it, and run '{} repair' again, which then says what is lost, if anything is",
        place.program
    )
}

/// What cannot be read of what the refs need.
pub struct Losses {
    unread: Result<Unread, StoreError>,
    /// The files about which something is said in the step for leftovers.
    named: Vec<String>,
}

impl Losses {
    /// Reads everything that the refs need, but for the transcripts that this run has read `whole` ([`Store::unreadable`]).
    pub fn look(
        machine: &mut impl Machine,
        place: &Place<'_>,
        stay: &[Damaged],
        whole: &mut BTreeSet<String>,
    ) -> Losses {
        Losses {
            unread: place.open(machine).unreadable(whole),
            named: stay.iter().map(|file| file.path.clone()).collect(),
        }
    }

    /// Whether what the refs need could be looked at at all.
    pub fn is_known(&self) -> bool {
        self.unread.is_ok()
    }

    /// Whether an object was found that a ref needs and that cannot be read.
    pub fn has_object(&self) -> bool {
        let unread = self.unread.as_ref();
        unread.is_ok_and(|unread| !unread.objects.is_empty())
    }

    /// Whether a `git gc` can get through. It reads the whole copy of an object and takes the damaged one away, and stops where
    /// Git does not even take the single file for the object, or where there is none.
    pub fn can_be_packed(&self) -> bool {
        self.unread.as_ref().is_ok_and(|unread| {
            !unread.has_broken_ref && unread.objects.iter().all(|object| object.is_taken)
        })
    }

    /// Whether there is a damaged file, about which something is said.
    pub fn has_file(&self) -> bool {
        let unread = self.unread.as_ref().ok();
        let mut objects = unread.into_iter().flat_map(|unread| &unread.objects);
        !self.named.is_empty() || objects.any(|object| object.file.is_some())
    }

    /// Whether the damaged copy of such an object is in a pack, or can be.
    pub fn has_pack(&self) -> bool {
        let unread = self.unread.as_ref();
        unread.is_ok_and(|unread| {
            let mut objects = unread.objects.iter();
            !unread.indexes.is_empty() || objects.any(|object| !object.packs.is_empty())
        })
    }

    /// The same for what this commit leads to, or for anything when it is not known which commit it is. Then an import cannot
    /// write anew what is lost.
    pub fn is_in_pack(
        &self,
        machine: &mut impl Machine,
        place: &Place<'_>,
        commit: Option<&CommitId>,
    ) -> bool {
        match commit {
            Some(commit) => {
                self.has_pack()
                    && self.below(machine, place, commit) == Some(Some(DAMAGED_PACK_FIRST))
            }
            None => self.has_pack(),
        }
    }

    /// Whether this object leads to something that cannot be read, or is that itself. Gives what the person has to see to before a
    /// ref on it is given up, if anything: a damaged file, or a damaged pack, can still have it.
    pub fn below(
        &self,
        machine: &mut impl Machine,
        place: &Place<'_>,
        id: &CommitId,
    ) -> Option<Option<&'static str>> {
        let unread = self.unread.as_ref().ok()?;
        let lost = self.ids();
        if lost.is_empty() {
            return None;
        }
        // Without an answer nothing is given up.
        let below = place.open(machine).lost_below(id, &lost).unwrap_or(lost);
        let below = unread
            .objects
            .iter()
            .filter(|object| below.contains(&object.id));
        let below: Vec<&Unreadable> = below.collect();
        if below.is_empty() {
            return None;
        }
        let is_in_pack =
            !unread.indexes.is_empty() || below.iter().any(|object| !object.packs.is_empty());
        Some(if below.iter().any(|object| object.file.is_some()) {
            Some(FILE_FIRST)
        } else {
            is_in_pack.then_some(DAMAGED_PACK_FIRST)
        })
    }

    /// The IDs of the objects that were found.
    pub fn ids(&self) -> BTreeSet<String> {
        let unread = self.unread.as_ref().ok();
        let objects = unread.into_iter().flat_map(|unread| &unread.objects);
        objects.map(|object| object.id.clone()).collect()
    }

    /// What keeps Git from packing the store, unless `is_told`, or a line about a file or a pack says it. `verify` knows only what
    /// is the register's, so nobody is sent there alone.
    pub fn untold(&self, place: &Place<'_>, is_told: bool) -> Option<Remaining> {
        let unread = self.unread.as_ref().ok()?;
        if is_told || place.has_unindexed || self.has_file() || self.has_pack() {
            return None;
        }
        let why = match u64::try_from(unread.objects.len()).unwrap_or(u64::MAX) {
            0 if unread.has_broken_ref => {
                "a ref of the store, or its `HEAD`, holds no object ID".to_string()
            }
            0 => return None,
            count => format!(
                "Git cannot read {} that a ref of the store or its `HEAD` needs, and no whole copy is there",
                things(count, "object")
            ),
        };
        Some(Remaining::new(
            format!("the store cannot be packed, because {why}"),
            format!(
                "run '{} verify', which names what is wrong with the register; when that is nothing, look at the other refs of the store: {}",
                place.program,
                place.all_refs()
            ),
        ))
    }

    /// What there is to say of each file, but for those about which it was said, and of each damaged pack. While an object has a
    /// damaged file the pack waits: the next run says it.
    pub fn remaining(self, place: &Place<'_>) -> Vec<Remaining> {
        let unread = match self.unread {
            Ok(unread) => unread,
            Err(error) => {
                let what = "what the refs need cannot be read whole";
                return vec![Remaining::failed(what, &error, place.program)];
            }
        };
        let packs = advice::of_damaged_packs(&unread, place.layout, place.program).into_iter();
        let packs = packs.map(|(what, advice)| Remaining::new(what, advice));
        let files = unread.objects.into_iter().filter_map(|object| object.file);
        let files = files.filter(|file| !self.named.contains(file));
        let files = files.map(|file| {
            let path = format!("{}/{file}", place.layout.store());
            Remaining::new(
                format!("{path:?} is damaged and could not be put right, and a ref of the store needs that object"),
                to_move(place, &path),
            )
        });
        files.chain(packs).collect()
    }
}
