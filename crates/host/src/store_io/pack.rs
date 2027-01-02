//! Packing the store on request (ARCHITECTURE section 5.1, "Packing"; DECISIONS D102).

use register_core::drain::Packed as Weight;

use super::leftovers::{GC_LOCK, GC_PID, Others};
use super::{Store, StoreError};
use crate::{Host, HostError, Locked};

const COUNT_OBJECTS: &str = "count-objects";
const GC: &str = "gc";

/// How long Git respects a `gc.pid` whose process it cannot ask for, in nanoseconds: 12 hours.
const RESPECTED: u64 = 12 * 3_600_000_000_000;

/// The directory of the packs.
pub(super) const PACKS: &str = "objects/pack";

/// What a call of [`Store::pack`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packed {
    /// Everything was packed, and Git was not started.
    Before,
    /// Git packed the store, which had this many single objects and packs.
    Now { loose: u64, packs: u64 },
}

impl<H: Host> Store<'_, H> {
    /// What the store weighs now (D102).
    pub fn weight(&mut self) -> Result<Weight, StoreError> {
        self.counts().map(|(_, weight)| weight)
    }

    /// The number of loose objects and the weight, from a single look.
    fn counts(&mut self) -> Result<(u64, Weight), StoreError> {
        let printed = self.ask(COUNT_OBJECTS, &[COUNT_OBJECTS, "-v"], b"")?;
        let text = String::from_utf8_lossy(&printed);
        let number = |prefix: &str| {
            let mut values = text.lines().filter_map(|line| line.strip_prefix(prefix));
            values
                .next()
                .filter(|value| {
                    values.next().is_none() && value.bytes().all(|byte| byte.is_ascii_digit())
                })
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or(StoreError::Unexpected {
                    operation: COUNT_OBJECTS,
                })
        };
        let count = number("count: ")?;
        let weight = Weight::weigh(
            number("size: ")?,
            number("size-pack: ")?,
            count,
            number("packs: ")?,
        );
        Ok((count, weight))
    }

    /// Packs the store, unless there is nothing to pack: a second call changes no file. Objects that nothing reaches are kept
    /// for two weeks, because a person may want them back; they go into a pack of their own. `lock` is what
    /// [`Host::try_lock`] answered for the lock of the store. While there is a pack without an index it is an error: an
    /// older Git deletes such a pack, and it can be one that lost its index. [`Store::tidy`] gives it the index.
    ///
    /// Git is also started when the file of another `git gc` is all that is there. It takes over one that nobody has any more,
    /// and otherwise the error names the file.
    pub fn pack(&mut self, lock: Locked) -> Result<Packed, StoreError> {
        let others = Others::with(lock)?;
        let (loose, _) = self.counts()?;
        let (packs, unreachable, without_index) = self.packs()?;
        let is_packed = loose == 0 && packs <= 1 && unreachable <= 1;
        if is_packed && self.file_of_gc()?.is_none() {
            return Ok(Packed::Before);
        }
        if let Some(path) = without_index {
            return Err(match self.gc_at_work()? {
                Some(file) => StoreError::PackWaits { path, file },
                None => StoreError::PackWithoutIndex { path },
            });
        }
        // From Git 2.41 on this is so without a word. An older one would leave what nothing reaches as it is.
        let prune = match others {
            Others::Possible => "--prune=never",
            Others::Excluded | Others::Nobody => "--prune=2.weeks.ago",
        };
        self.gc("gc.cruftPacks=true", prune, others)?;
        Ok(match is_packed {
            true => Packed::Before,
            false => Packed::Now { loose, packs },
        })
    }

    /// What an ordinary pack would have to do, before taking the ledger's lock file.
    pub fn needs_pack(&mut self) -> Result<bool, StoreError> {
        let (packs, unreachable, without_index) = self.packs()?;
        if let Some(path) = without_index {
            return Err(StoreError::PackWithoutIndex { path });
        }
        Ok(packs > 1 || unreachable > 1 || self.counts()?.0 > 0)
    }

    /// A gc can outlive its parent. Git alone takes over its file if the process is gone.
    /// It can also fail later (a needed pack without its index), so it is the file we ask for afterwards.
    /// Says whether a `gc.pid.lock` was in the way and went.
    pub fn probe_gc(&mut self) -> Result<bool, StoreError> {
        match self.host.metadata(&self.path(GC_PID)) {
            Ok(_) => {}
            Err(error) if error.is_not_found() => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        let had_lock = match self.host.remove_file(&self.path(GC_LOCK)) {
            Ok(()) => true,
            Err(error) if error.is_not_found() => false,
            Err(error) => return Err(error.into()),
        };
        let _ = self.gc_with_refs(
            "gc.pruneExpire=never",
            "--prune=never",
            Others::Nobody,
            false,
        );
        if let Some(file) = self.file_of_gc()? {
            return Err(StoreError::GcAtWork { file });
        }
        Ok(had_lock)
    }

    /// Runs `git gc`. `cruft` is the setting that says whether what nothing reaches gets a pack of its own. When Git refuses
    /// beside the file of another one, the error names that file. When it fails, what it left under a temporary name goes, if there
    /// are locks.
    pub(super) fn gc(
        &mut self,
        cruft: &str,
        prune: &str,
        others: Others,
    ) -> Result<(), StoreError> {
        self.gc_with_refs(cruft, prune, others, true)
    }

    /// The two runs of repair on the person's word without locks cannot pack refs (D94).
    pub(super) fn gc_with_refs(
        &mut self,
        cruft: &str,
        prune: &str,
        others: Others,
        pack_refs: bool,
    ) -> Result<(), StoreError> {
        let args = [
            "-c",
            cruft,
            // A Git that is killed while it does one of these leaves a lock with which no later `gc` runs. The store has no
            // merges to remember, and its commits are few.
            "-c",
            "rerere.enabled=false",
            "-c",
            "gc.writeCommitGraph=false",
            // Git leaves out by name what a pack has that a file keeps, and then deletes the single copy, also when the one in the
            // pack is damaged (DECISIONS D96, point 9).
            "-c",
            "repack.packKeptObjects=true",
            "-c",
            if pack_refs {
                "gc.packRefs=true"
            } else {
                "gc.packRefs=false"
            },
            GC,
            "--quiet",
            prune,
        ];
        let Err(error) = self.ask(GC, &args, b"") else {
            return Ok(());
        };
        if matches!(error, StoreError::Host(HostError::GitFailed { .. }))
            && let Some(file) = self.file_of_gc()?
        {
            // Ours did not begin, and what is there can be of that one.
            return Err(StoreError::GcAtWork { file });
        }
        // One that stops at an object leaves a pack that is not finished, nearly as large as the store.
        if others == Others::Excluded {
            self.remove_unfinished();
        }
        Err(error)
    }

    /// The file of a `git gc` that can be at work, so that nobody may change which packs Git sees: `gc.pid.lock` at any age, or a
    /// `gc.pid` that Git respects (DECISIONS D80).
    pub(super) fn gc_at_work(&mut self) -> Result<Option<String>, StoreError> {
        let Some((file, time)) = self.gc_file()? else {
            return Ok(None);
        };
        let is_respected = file == GC_LOCK || self.host.now().saturating_sub(time) <= RESPECTED;
        Ok(is_respected.then(|| file.to_string()))
    }

    /// The same however old it is.
    fn file_of_gc(&mut self) -> Result<Option<String>, StoreError> {
        Ok(self.gc_file()?.map(|(file, _)| file.to_string()))
    }

    /// Which of the files of a `git gc` is there, and from when. Git renames the first one to the second, so a `gc` that begins
    /// meanwhile is not missed in this order.
    fn gc_file(&mut self) -> Result<Option<(&'static str, u64)>, StoreError> {
        for file in [GC_LOCK, GC_PID] {
            match self.host.metadata(&self.path(file)) {
                Ok(found) => return Ok(Some((file, found.modified))),
                Err(error) if error.is_not_found() => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }

    /// How many packs Git would put together, and how many there are of objects that nothing reaches. One that has a file
    /// that keeps it stays as it is. Last the path in the store of one that has no index.
    fn packs(&mut self) -> Result<(u64, u64, Option<String>), StoreError> {
        let path = format!("{}/{PACKS}", self.directory);
        let names = match self.host.list_dir(&path) {
            Ok(listing) => listing.entries,
            Err(error) if error.is_not_found() => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let has = |name: String| {
            names
                .binary_search_by(|entry| entry.name.cmp(&name))
                .is_ok()
        };
        let (mut packs, mut unreachable, mut without_index) = (0, 0, None);
        for entry in &names {
            let Some(pack) = entry.name.strip_suffix(".pack") else {
                continue;
            };
            if has(format!("{pack}.mtimes")) {
                unreachable += 1;
            } else if !has(format!("{pack}.keep")) {
                packs += 1;
            }
            // An unfinished one, which has another name, gets none.
            if pack.starts_with("pack-") && !has(format!("{pack}.idx")) {
                without_index.get_or_insert(format!("{PACKS}/{}", entry.name));
            }
        }
        Ok((packs, unreachable, without_index))
    }
}
