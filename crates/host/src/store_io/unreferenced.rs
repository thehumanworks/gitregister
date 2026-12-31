//! Removing what no ref leads to, now and in every form (ARCHITECTURE section 5.6).

use std::collections::BTreeSet;

use register_core::ids::CommitId;

use super::index::Giver;
use super::leftovers::{KEEP, Others};
use super::pack::PACKS;
use super::refs::ALL_REFS;
use super::{Store, StoreError};
use crate::{Host, Locked};

/// Where Git keeps what it has worked out about commits.
const COMMIT_GRAPH: &str = "objects/info/commit-graph";

impl<H: Host> Store<'_, H> {
    /// Removes every object that no ref leads to: loose ones, those in a pack, also in one that a file keeps, and what killed
    /// writers left. The refs to what is to go have to be gone before. Nobody can name all objects of a session: its earlier
    /// states have no ref either, and a run that was killed after it moved the refs is not told which they were. So the refs
    /// that are left decide. Whether something is still there is another question ([`Store::unreached`]).
    ///
    /// `lock` is what [`Host::try_lock`] answered for the lock of the store. Without locks no object goes: another writer can
    /// have found one in the store that it needs, so that it did not write it, and no ref names it yet (DECISIONS D89).
    pub fn remove_unreferenced(&mut self, lock: Locked) -> Result<(), StoreError> {
        let others = Others::with(lock)?;
        if others == Others::Possible {
            return Ok(());
        }
        // A temporary ref leads to objects too, and the files of an unfinished pack have content in them.
        let (_, swept, _) = self.tidy_and_find(others, &[ALL_REFS])?;
        // Git takes away what is in a pack only when it can read it.
        let tidied = self.with_indexes(swept, others, Giver::Other);
        if let Some(problem) = tidied.problem {
            return Err(problem);
        }
        self.remove_crash_files()?;
        if let Some(pack) = tidied.without_index.into_iter().next() {
            // What is in that pack stays, and an older Git deletes the pack when it packs the store.
            return Err(pack.into());
        }
        self.unkeep()?;
        // Beside a file that is no object Git ends with an error when no ref reaches the object of its name. One that stays keeps
        // Git from dropping anything, or it does not matter; the content that is still there is asked for afterwards.
        self.remove_no_objects()?;
        self.gc("gc.cruftPacks=false", "--prune=now", others)?;
        // Nothing of ours writes one. That of a person names commits that may be gone now, and Git complains about each.
        let _ = self.host.remove_file(&self.path(COMMIT_GRAPH));
        Ok(())
    }

    /// On a file system without locks this file stops writers before their first object (D94).
    /// Only repair on the person's word uses this, after it has finished all its own ref changes.
    pub fn start_removal(&mut self) -> Result<(), StoreError> {
        let path = self.path("refs/register/ledger.lock");
        if !self.host.create_unsynced(&path, b"")? {
            return Err(StoreError::LockedByGit { path });
        }
        Ok(())
    }

    /// The only prune without locks. The caller has made the ledger's lock file.
    pub fn prune_now(&mut self) -> Result<(), StoreError> {
        self.gc_with_refs("gc.cruftPacks=false", "--prune=now", Others::Nobody, false)?;
        let _ = self.host.remove_file(&self.path(COMMIT_GRAPH));
        Ok(())
    }

    /// Ends the time in which the command may rely on being alone. Called also if the gc failed.
    pub fn end_removal(&mut self) -> Result<(), StoreError> {
        Ok(self
            .host
            .remove_file(&self.path("refs/register/ledger.lock"))?)
    }

    /// Those of the commits that the store has, in whatever form.
    pub fn still_here(
        &mut self,
        commits: &BTreeSet<CommitId>,
    ) -> Result<BTreeSet<CommitId>, StoreError> {
        let names: Vec<String> = commits.iter().map(|id| id.as_str().to_string()).collect();
        let found = commits.iter().zip(self.measure(&names)?);
        let here = found.filter(|(_, found)| found.is_some());
        Ok(here.map(|(commit, _)| commit.clone()).collect())
    }

    /// Removes the files with which packs are kept. What a ref leads to in such a pack goes into the new one, so whoever kept
    /// it loses nothing but the rest.
    pub fn unkeep(&mut self) -> Result<(), StoreError> {
        let directory = self.path(PACKS);
        let entries = match self.host.list_dir(&directory) {
            Ok(listing) => listing.entries,
            Err(error) if error.is_not_found() => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        // Git asks only whether there is something of that name.
        for entry in entries.iter().filter(|entry| entry.name.ends_with(KEEP)) {
            let path = format!("{directory}/{}", entry.name);
            match self.host.remove_file(&path) {
                Err(error) if !error.is_not_found() => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }
}
