//! Giving a pack without its index the index (ARCHITECTURE section 5.1, "Leftovers"; DECISIONS D72).
//!
//! A `git gc` that ends between its two renames leaves such a pack, and no Git reads it. It is never removed for that: a pack
//! is named after its content, so the `gc` of a person who packs the same objects again gives its new pack that very name. Who
//! took the pack away because of an earlier look would take the new one, while that `gc` deletes the old ones.
//!
//! Nor does it get its index while a `gc` can be at work (D80): one that began while the pack had an index has it on its list of
//! packs to delete, and writes nothing again that is in it.
//!
//! Git compares each object of the pack with the copy that the store has, and stops at a damaged one. So a repair tries a pack
//! that Git refuses once more beside nothing (D96). Every other writer leaves such a pack to a repair.

use register_core::ids::CommitId;

use super::leftovers::Others;
use super::pack::PACKS;
use super::unreached::REACHED;
use super::{Object, Store, StoreError};
use crate::{Host, Output};

pub(super) const INDEX_PACK: &str = "index-pack";

/// No repository. `index-pack` needs none, and then it has no copy of an object to compare with.
pub(super) const NOWHERE: &str = "--git-dir=/dev/null";

/// Who gives a pack its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Giver {
    /// It tries a pack that Git refuses once more beside nothing.
    Repair,
    /// A command that has something else to do.
    Other,
}

/// A pack that has no index and gets none now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unindexed {
    /// Where it is in the store.
    pub path: String,
    pub why: WhyNot,
}

/// Why a pack got no index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyNot {
    /// A `git gc` can be at work, which has this file in the store.
    GcAtWork(String),
    /// Git did not make it, for a repair beside nothing either, and said this, in whatever characters. It is no proof that the
    /// pack is damaged: memory or disk can be short.
    Refused(Option<String>),
    /// Something else failed, which is the problem that goes with it.
    Failed,
}

impl From<Unindexed> for StoreError {
    fn from(pack: Unindexed) -> StoreError {
        let path = pack.path;
        match pack.why {
            WhyNot::GcAtWork(file) => StoreError::PackWaits { path, file },
            WhyNot::Refused(_) | WhyNot::Failed => StoreError::PackWithoutIndex { path },
        }
    }
}

/// What cannot be read whole while the packs that Git refused have no index, and so keeps them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needed {
    /// The ledger or a session.
    ByRegister,
    /// Only another ref of the store, whoever made it, or its `HEAD`.
    ByOthers,
}

/// What became of the packs without an index.
#[derive(Default)]
pub(super) struct Indexed {
    /// How many have their index now.
    pub given: usize,
    /// Those that were removed, because Git could not make the index, nothing needs them and nobody else is at work.
    pub removed: Vec<String>,
    /// Those that are as they were.
    pub without_index: Vec<Unindexed>,
    /// What keeps those that Git refused, if that was asked and found out.
    pub needed: Option<Needed>,
    pub problem: Option<StoreError>,
}

/// What came of one pack.
enum Made {
    Given,
    /// It is gone, or Git gave it an index itself.
    Settled,
    /// It has none, for this reason.
    Not(WhyNot),
}

impl<H: Host> Store<'_, H> {
    /// Makes the index of each of these packs, which are paths in the store. One for which Git cannot do it stays. It goes only
    /// when there is nobody else and all that the refs lead to can be read without it (DECISIONS D90, D96).
    pub(super) fn give_indexes(
        &mut self,
        packs: Vec<String>,
        others: Others,
        giver: Giver,
    ) -> Indexed {
        let mut indexed = Indexed::default();
        for path in packs {
            let why = match self.give_index(&path, others, giver) {
                Ok(Made::Given) => {
                    indexed.given += 1;
                    continue;
                }
                Ok(Made::Settled) => continue,
                Ok(Made::Not(why)) => why,
                Err(error) => {
                    indexed.problem.get_or_insert(error);
                    WhyNot::Failed
                }
            };
            indexed.without_index.push(Unindexed { path, why });
        }
        if others == Others::Nobody {
            // After the others have theirs, because a ref can need what is in one of them.
            self.remove_unneeded(&mut indexed);
        }
        indexed
    }

    /// Removes the packs that Git refused, when no ref needs any of them.
    fn remove_unneeded(&mut self, indexed: &mut Indexed) {
        let is_refused = |pack: &Unindexed| matches!(pack.why, WhyNot::Refused(_));
        if !indexed.without_index.iter().any(is_refused) {
            return;
        }
        match self.needed() {
            Ok(None) => {}
            Ok(needed) => {
                indexed.needed = needed;
                return;
            }
            Err(error) => {
                indexed.problem.get_or_insert(error);
                return;
            }
        }
        for pack in std::mem::take(&mut indexed.without_index) {
            if is_refused(&pack) {
                match self.host.remove_file(&self.path(&pack.path)) {
                    Ok(()) => {
                        indexed.removed.push(pack.path);
                        continue;
                    }
                    Err(error) => drop(indexed.problem.get_or_insert(error.into())),
                }
            }
            indexed.without_index.push(pack);
        }
    }

    /// Whose refs lead to an object that cannot be read to its end. None when every one can that a ref of the store or its `HEAD`
    /// leads to. Any doubt counts as such an object.
    fn needed(&mut self) -> Result<Option<Needed>, StoreError> {
        let is_whole = match self.everything_named()? {
            Some(named) => self.can_read_all(&named)?,
            None => false,
        };
        if is_whole {
            return Ok(None);
        }
        let is_register_whole = match self.register_names()? {
            Some(named) => self.can_read_all(&named)?,
            None => false,
        };
        Ok(Some(match is_register_whole {
            true => Needed::ByOthers,
            false => Needed::ByRegister,
        }))
    }

    /// Whether every object that these lead to can be read to its end. Git opens no pack without its index, so this is about the
    /// store without those packs. Any doubt is a no.
    fn can_read_all(&mut self, named: &[CommitId]) -> Result<bool, StoreError> {
        let Some(ids) = self.reached(named)? else {
            return Ok(false);
        };
        let objects: Option<Vec<Object>> = self.measure(&ids)?.into_iter().collect();
        let Some(objects) = objects else {
            return Ok(false);
        };
        let mut is_whole = true;
        self.each(&objects, &mut |_, content| is_whole &= content.is_some())?;
        Ok(is_whole)
    }

    /// The name of every object that these lead to. None when Git cannot follow them to the end. The walk reads the commits
    /// and the trees, and only asks for the names of the rest.
    pub(super) fn reached(
        &mut self,
        named: &[CommitId],
    ) -> Result<Option<Vec<String>>, StoreError> {
        if named.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let names = named.iter().map(|id| format!("{}\n", id.as_str()));
        let names: String = names.collect();
        let output = self.git(&REACHED, names.as_bytes())?;
        let reached = std::str::from_utf8(&output.stdout).ok();
        let reached = reached.filter(|_| output.status == 0);
        Ok(reached.map(|reached| reached.lines().map(str::to_string).collect()))
    }

    fn give_index(&mut self, pack: &str, others: Others, giver: Giver) -> Result<Made, StoreError> {
        let Some(name) = pack.strip_suffix(".pack") else {
            return Ok(Made::Settled);
        };
        // Asked before the work as well: every writer comes by here, and the pack can be a large one.
        if let Some(file) = self.gc_beside(others)? {
            return Ok(Made::Not(WhyNot::GcAtWork(file)));
        }
        let (pack, index) = (self.path(pack), self.path(&format!("{name}.idx")));
        let temporary = self.path(&temporary(name, self.host.now()));
        let made = match self.index_pack(&pack, &temporary, giver) {
            Ok(output) if output.status == 0 => match self.gc_beside(others) {
                Ok(None) => match self.host.rename(&temporary, &index) {
                    Ok(()) => return Ok(Made::Given),
                    Err(error) => Err(error.into()),
                },
                Ok(Some(file)) => Ok(Made::Not(WhyNot::GcAtWork(file))),
                Err(error) => Err(error),
            },
            Ok(output) => Ok(Made::Not(WhyNot::Refused(said(&output.stderr)))),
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

    /// Runs Git for the index of a pack, and when it refuses, for a repair once more without the store. The answer is that of
    /// the last one: what it says is about the pack alone.
    fn index_pack(&mut self, pack: &str, index: &str, giver: Giver) -> Result<Output, StoreError> {
        // The other index would lie beside the pack under its last name, and no Git needs it.
        let args = [INDEX_PACK, "--no-rev-index", "-o", index, pack];
        let output = self.git(&args, b"")?;
        if output.status == 0 || giver == Giver::Other {
            return Ok(output);
        }
        let format = format!("--object-format={}", self.object_format.as_str());
        let [command, rest @ ..] = args;
        let args = [&[NOWHERE, command, &format], &rest[..]].concat();
        self.git(&args, b"")
    }

    /// The file of a `git gc` that can be at work. Nobody asks for it when a person says that there is none.
    fn gc_beside(&mut self, others: Others) -> Result<Option<String>, StoreError> {
        match others {
            Others::Nobody => Ok(None),
            Others::Excluded | Others::Possible => self.gc_at_work(),
        }
    }
}

/// The line in which Git says why it ended, or else the first one.
pub(super) fn said(stderr: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stderr);
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.clone().next();
    let line = lines.find_map(|line| line.strip_prefix("fatal: "));
    line.or(first).map(str::to_string)
}

/// A name that begins like the unfinished files of Git, so that every writer removes what a killed one left. It does not end
/// like an index: a `gc` deletes those that have no pack of their name. The attempt in it is there for a file system without
/// locks, where two can be at work on one pack.
fn temporary(pack: &str, now: u64) -> String {
    let name = pack.strip_prefix(PACKS).unwrap_or(pack);
    let name = name.trim_start_matches('/');
    format!("{PACKS}/tmp_idx_{name}-{now}-{}", std::process::id())
}
