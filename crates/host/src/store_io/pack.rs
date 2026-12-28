//! Packing the store on request (ARCHITECTURE section 5.1, "Packing"; DECISIONS D30).

use super::{Store, StoreError, leftovers::Others};
use crate::{Host, Locked};

const COUNT_OBJECTS: &str = "count-objects";
const GC: &str = "gc";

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
    /// Packs the store, unless there is nothing to pack: a second call changes no file. Objects that nothing reaches are kept
    /// for two weeks, because a person may want them back; they go into a pack of their own. `lock` is what
    /// [`Host::try_lock`] answered for the lock of the store. While there is a pack without an index it is an error: an
    /// older Git deletes such a pack, and it can be one that lost its index. [`Store::tidy`] gives it the index.
    pub fn pack(&mut self, lock: Locked) -> Result<Packed, StoreError> {
        Others::with(lock)?;
        let printed = self.ask(COUNT_OBJECTS, &[COUNT_OBJECTS, "-v"], b"")?;
        let loose = String::from_utf8_lossy(&printed)
            .lines()
            .find_map(|line| line.strip_prefix("count: ")?.parse().ok())
            .ok_or(StoreError::Unexpected {
                operation: COUNT_OBJECTS,
            })?;
        let (packs, unreachable, without_index) = self.packs()?;
        if loose == 0 && packs <= 1 && unreachable <= 1 {
            return Ok(Packed::Before);
        }
        if let Some(path) = without_index {
            return Err(StoreError::PackWithoutIndex { path });
        }
        // From Git 2.41 on this is so without a word. An older one would leave what nothing reaches as it is.
        self.gc("gc.cruftPacks=true", "--prune=2.weeks.ago")?;
        Ok(Packed::Now { loose, packs })
    }

    /// Runs `git gc`. `cruft` is the setting that says whether what nothing reaches gets a pack of its own.
    pub(super) fn gc(&mut self, cruft: &str, prune: &str) -> Result<(), StoreError> {
        let args = [
            "-c",
            cruft,
            // A Git that is killed while it does one of these leaves a lock with which no later `gc` runs. The store has no
            // merges to remember, and its commits are few.
            "-c",
            "rerere.enabled=false",
            "-c",
            "gc.writeCommitGraph=false",
            GC,
            "--quiet",
            prune,
        ];
        self.ask(GC, &args, b"").map(|_| ())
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
            if !has(format!("{pack}.idx")) {
                without_index.get_or_insert(format!("{PACKS}/{}", entry.name));
            }
        }
        Ok((packs, unreachable, without_index))
    }
}
