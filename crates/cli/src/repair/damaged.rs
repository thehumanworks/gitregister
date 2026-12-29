//! Damaged files of single objects: those that are no object, which go before anything is written, and those that Git stops at when
//! it packs the store (ARCHITECTURE section 5.1, "Leftovers"; DECISIONS D96, points 7 and 8).

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_host::{BadPacks, Damaged, Locked, StoreError, Unread, Unreadable, Why};

use super::{
    FILE_FIRST, INDEX_FIRST, NEEDS_FIRST, PACK_FIRST, PACKS_FIRST, Place, Remaining, STORE_FIRST,
    Step,
};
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
    remove(machine, place, step)
}

/// The caller must have the operating system lock or the ledger's lock file during step 5 of repair (D94).
pub(super) fn remove(
    machine: &mut impl Machine,
    place: &Place<'_>,
    step: &mut Step,
) -> Option<Vec<Damaged>> {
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
    /// Which packs and indexes are damaged, once that was asked.
    packs: Option<Result<BadPacks, StoreError>>,
}

/// What one ref leads to.
pub enum Below {
    /// Everything can be read.
    Whole,
    /// That is not known. What the person has to see to first.
    Unknown(&'static str),
    /// Something cannot. What the person has to see to before the ref is given up, if anything.
    Lost(Option<&'static str>),
    /// Something cannot, and the one copy is damaged in a pack. Nothing in the store can still have it.
    LostInPack,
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
            packs: None,
        }
    }

    /// Asks which packs and indexes are damaged, for what is said at the end: when something cannot be read, a ref holds no ID, or a
    /// `git gc` `has_failed`. That reads every pack, so nobody else asks.
    pub fn ask_packs(
        mut self,
        machine: &mut impl Machine,
        place: &Place<'_>,
        has_failed: bool,
    ) -> Losses {
        let is_wrong = |unread: &Unread| unread.has_broken_ref || !unread.objects.is_empty();
        if has_failed || self.unread.as_ref().is_ok_and(is_wrong) {
            self.packs = Some(place.open(machine).bad_packs(&self.ids()));
        }
        self
    }

    /// Whether what the refs need could be looked at at all.
    pub fn is_known(&self) -> bool {
        self.unread.is_ok()
    }

    /// Whether an object was found that a ref needs and that cannot be read.
    pub fn has_object(&self) -> bool {
        self.objects().next().is_some()
    }

    fn objects(&self) -> impl Iterator<Item = &Unreadable> {
        let unread = self.unread.as_ref().ok();
        unread.into_iter().flat_map(|unread| &unread.objects)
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
        !self.named.is_empty() || self.objects().any(|object| object.file.is_some())
    }

    /// Whether an index is damaged.
    pub fn has_index(&self) -> bool {
        self.bad().is_some_and(|bad| !bad.indexes.is_empty())
    }

    /// Whether an index can be damaged, for all that is known.
    fn can_have_index(&self) -> bool {
        self.has_index() || self.bad().is_some_and(|bad| !bad.undecided.is_empty())
    }

    /// Whether the damaged copy of such an object is in a pack.
    pub fn has_pack(&self) -> bool {
        self.bad().is_some_and(|bad| !bad.packs.is_empty())
    }

    fn bad(&self) -> Option<&BadPacks> {
        self.packs.as_ref()?.as_ref().ok()
    }

    /// What can still have whole whatever is not found, so that a person sees to it before any ref is given up. A look that failed
    /// counts as if there were such a thing (DECISIONS D101, point 4).
    pub fn first(&self, place: &Place<'_>) -> Option<&'static str> {
        if place.has_unindexed {
            Some(PACK_FIRST)
        } else if !place.has_looked {
            Some(STORE_FIRST)
        } else if self.unread.is_err() {
            Some(NEEDS_FIRST)
        } else {
            match &self.packs {
                Some(Err(_)) => Some(PACKS_FIRST),
                _ => self.can_have_index().then_some(INDEX_FIRST),
            }
        }
    }

    /// What this object leads to, and whether something comes before a ref on it is given up.
    pub fn below(
        &self,
        machine: &mut impl Machine,
        place: &Place<'_>,
        id: &CommitId,
    ) -> Result<Below, StoreError> {
        let lost = self.ids();
        if lost.is_empty() {
            return Ok(match self.is_known() {
                true => Below::Whole,
                false => Below::Unknown(self.first(place).unwrap_or(NEEDS_FIRST)),
            });
        }
        let below = place.open(machine).lost_below(id, &lost)?;
        if below.is_empty() {
            return Ok(Below::Whole);
        }
        if let Some(first) = self.first(place) {
            return Ok(Below::Lost(Some(first)));
        }
        let mut objects = self.objects().filter(|object| below.contains(&object.id));
        if objects.any(|object| object.file.is_some()) {
            return Ok(Below::Lost(Some(FILE_FIRST)));
        }
        let mut packs = self.bad().into_iter().flat_map(|bad| &bad.packs);
        Ok(match packs.any(|(_, ids)| !ids.is_disjoint(&below)) {
            true => Below::LostInPack,
            false => Below::Lost(None),
        })
    }

    /// The IDs of the objects that were found.
    pub fn ids(&self) -> BTreeSet<String> {
        self.objects().map(|object| object.id.clone()).collect()
    }

    /// What keeps Git from packing the store, unless `is_told`, or a line about a file or a pack says it. `verify` knows only what
    /// is the register's.
    pub fn untold(&self, place: &Place<'_>, is_told: bool) -> Option<Remaining> {
        let unread = self.unread.as_ref().ok()?;
        let has_bad = self.has_file() || self.has_pack() || self.can_have_index();
        if is_told || place.has_unindexed || has_bad {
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
                "run '{} verify', which names what is wrong with the register; what is wrong with another ref is said above",
                place.program
            ),
        ))
    }

    /// What there is to say of each file, but for those about which it was said, and of each damaged pack and index. While an object
    /// has a damaged file the pack waits: the next run says it.
    pub fn remaining(self, place: &Place<'_>) -> Vec<Remaining> {
        let failed = |what, error| vec![Remaining::failed(what, &error, place.program)];
        let mut unread = match self.unread {
            Ok(unread) => unread,
            Err(error) => return failed("what the refs need cannot be read whole", error),
        };
        // When everything can be read, that an index is damaged matters only because Git does not pack beside it.
        let is_whole = unread.objects.is_empty() && !unread.has_broken_ref;
        unread.objects.retain(|object| object.file.is_some());
        let packs = match self.packs {
            None => Vec::new(),
            Some(Err(error)) => failed(
                "it was not found out which packs of the store are damaged",
                error,
            ),
            Some(Ok(mut bad)) => {
                // And beside a pack without its index that one comes first, for the same lack of memory or room.
                if is_whole || place.has_unindexed {
                    bad.undecided.clear();
                }
                let with_file = unread.objects.iter().map(|object| object.id.clone());
                let with_file = with_file.collect();
                let bad = advice::of_bad_packs(&bad, &with_file, place.layout, place.program);
                let bad = bad.into_iter();
                bad.map(|(what, advice)| Remaining::new(what, advice))
                    .collect()
            }
        };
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
