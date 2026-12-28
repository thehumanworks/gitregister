//! Giving a pack without its index the index (ARCHITECTURE section 5.1, "Leftovers"; DECISIONS D72).
//!
//! A `git gc` that ends between its two renames leaves such a pack, and no Git reads it. It is never removed for that: a pack
//! is named after its content, so the `gc` of a person who packs the same objects again gives its new pack that very name. Who
//! took the pack away because of an earlier look would take the new one, while that `gc` deletes the old ones.

use super::leftovers::Others;
use super::pack::PACKS;
use super::{Store, StoreError};
use crate::{Host, HostError};

const INDEX_PACK: &str = "index-pack";

/// What became of the packs without an index.
#[derive(Default)]
pub(super) struct Indexed {
    /// How many have their index now.
    pub given: usize,
    /// How many were removed, because Git could not make the index and nobody else is at work.
    pub removed: usize,
    /// The paths in the store of those that are as they were.
    pub without_index: Vec<String>,
    pub problem: Option<StoreError>,
}

/// What came of one pack.
enum Made {
    Given,
    /// It is gone, or Git gave it an index itself.
    Settled,
    /// Git cannot make one from what the pack has.
    Refused,
}

impl<H: Host> Store<'_, H> {
    /// Makes the index of each of these packs, which are paths in the store. One for which Git cannot do it stays, and goes only
    /// when there is nobody else.
    pub(super) fn give_indexes(&mut self, packs: Vec<String>, others: Others) -> Indexed {
        let mut indexed = Indexed::default();
        for pack in packs {
            let made = match self.give_index(&pack) {
                Ok(Made::Refused) if others == Others::Nobody => {
                    match self.host.remove_file(&self.path(&pack)) {
                        Ok(()) => {
                            indexed.removed += 1;
                            continue;
                        }
                        Err(error) => Err(error.into()),
                    }
                }
                made => made,
            };
            match made {
                Ok(Made::Given) => indexed.given += 1,
                Ok(Made::Settled) => {}
                Ok(Made::Refused) => indexed.without_index.push(pack),
                Err(error) => {
                    indexed.without_index.push(pack);
                    indexed.problem.get_or_insert(error);
                }
            }
        }
        indexed
    }

    fn give_index(&mut self, pack: &str) -> Result<Made, StoreError> {
        let Some(name) = pack.strip_suffix(".pack") else {
            return Ok(Made::Settled);
        };
        let (pack, index) = (self.path(pack), self.path(&format!("{name}.idx")));
        let temporary = self.path(&temporary(name, self.host.now()));
        let args = [
            INDEX_PACK,
            // It would lie beside the pack under its last name, and no Git needs it.
            "--no-rev-index",
            "-o",
            &temporary,
            &pack,
        ];
        let made = match self.ask(INDEX_PACK, &args, b"") {
            Ok(_) => match self.host.rename(&temporary, &index) {
                Ok(()) => return Ok(Made::Given),
                Err(error) => Err(error.into()),
            },
            Err(StoreError::Host(HostError::GitFailed { .. })) => Ok(Made::Refused),
            Err(error) => Err(error),
        };
        // The next writer finds it when it stays.
        let _ = self.host.remove_file(&temporary);
        // A `gc` that somebody started can have ended meanwhile, and with it this pack or the lack of its index.
        let is_gone = matches!(self.host.metadata(&pack), Err(error) if error.is_not_found());
        match is_gone || self.host.metadata(&index).is_ok() {
            true => Ok(Made::Settled),
            false => made,
        }
    }
}

/// A name that begins like the unfinished files of Git, so that every writer removes what a killed one left. It does not end
/// like an index: a `gc` deletes those that have no pack of their name. The attempt in it is there for a file system without
/// locks, where two can be at work on one pack.
fn temporary(pack: &str, now: u64) -> String {
    let name = pack.strip_prefix(PACKS).unwrap_or(pack);
    let name = name.trim_start_matches('/');
    format!("{PACKS}/tmp_idx_{name}-{now}-{}", std::process::id())
}
