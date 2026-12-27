//! Removing what no ref leads to, now and in every form (ARCHITECTURE section 5.6).

use std::collections::BTreeSet;

use register_core::ids::CommitId;

use super::leftovers::{KEEP, KEEP_BYTES, KEPT_BY_IMPORT, Others};
use super::pack::PACKS;
use super::refs::ALL_REFS;
use super::{Store, StoreError};
use crate::{Host, HostError, Locked};

/// Where Git keeps what it has worked out about commits.
const COMMIT_GRAPH: &str = "objects/info/commit-graph";

impl<H: Host> Store<'_, H> {
    /// Removes every object that no ref leads to: loose ones, those in a pack, also in one that a file keeps, and what killed
    /// writers left. The refs to what is to go have to be gone before. Nobody can name all objects of a session: its earlier
    /// states have no ref either, and a run that was killed after it moved the refs is not told which they were. So the refs
    /// that are left decide. Whether something is still there is another question ([`Store::unreached`]).
    ///
    /// `lock` is what [`Host::try_lock`] answered for the lock of the store. Without locks, what another writer has made in
    /// this moment and no ref names yet goes too: Git then refuses to move that writer's refs, and it writes again.
    pub fn remove_unreferenced(&mut self, lock: Locked) -> Result<(), StoreError> {
        let others = Others::with(lock)?;
        // A temporary ref leads to objects too, and the files of an unfinished pack have content in them.
        let (_, tidied, _) = self.tidy_and_find(others, &[ALL_REFS])?;
        // Git takes away what is in a pack only when it can read it.
        let tidied = self.with_indexes(tidied, others);
        if let Some(problem) = tidied.problem {
            return Err(problem);
        }
        self.remove_crash_files()?;
        if let Some(path) = tidied.without_index.into_iter().next() {
            // What is in that pack stays, and an older Git deletes the pack when it packs the store.
            return Err(StoreError::PackWithoutIndex { path });
        }
        self.unkeep(others)?;
        self.gc("gc.cruftPacks=false", "--prune=now")?;
        // Nothing of ours writes one. That of a person names commits that may be gone now, and Git complains about each.
        let _ = self.host.remove_file(&self.path(COMMIT_GRAPH));
        Ok(())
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
    fn unkeep(&mut self, others: Others) -> Result<(), StoreError> {
        let directory = self.path(PACKS);
        let entries = match self.host.list_dir(&directory) {
            Ok(listing) => listing.entries,
            Err(error) if error.is_not_found() => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        // Git asks only whether there is something of that name.
        for entry in entries.iter().filter(|entry| entry.name.ends_with(KEEP)) {
            let path = format!("{directory}/{}", entry.name);
            if others == Others::Possible && self.is_at_work(&path) {
                continue;
            }
            match self.host.remove_file(&path) {
                Err(error) if !error.is_not_found() => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether a `fast-import` that nobody waits for may be working on the pack that this file keeps. An older one of its
    /// files is gone by now.
    fn is_at_work(&mut self, path: &str) -> bool {
        let read: Result<Vec<u8>, HostError> = self.host.read_file(path, KEEP_BYTES);
        read.is_ok_and(|content| content == KEPT_BY_IMPORT)
    }
}
