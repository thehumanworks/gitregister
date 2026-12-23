//! Taking away what an interrupted call left in the store. All of it is best effort: nothing reads these files and
//! refs, so one that stays does no harm, and the next call tries again.

use register_core::ids::CommitId;
use register_core::plan::{TempRef, delete_temporary};

use super::Store;
use super::refs::{Found, TEMP_REFS};
use crate::{EntryKind, Host, HostError};

/// The start of the names of the files that `git fast-import` writes when it fails. They hold parts of its input, so
/// they are removed unread.
const CRASH_FILE: &str = "fast_import_crash_";

/// How old a temporary ref has to be, in nanoseconds, to count as left behind when other writers cannot be excluded:
/// one hour.
const OLD: u64 = 3_600_000_000_000;

impl<H: Host> Store<'_, H> {
    /// Removes the files that a killed Git left. Without the lock another Git may be writing its own, so then only
    /// reports of a crash go, which are never in use.
    pub(super) fn remove_leftover_files(&mut self, is_alone: bool) {
        self.remove_crash_files();
        if is_alone {
            let _ = self.remove_unfinished_objects();
        }
    }

    pub(super) fn remove_crash_files(&mut self) {
        let store = self.directory.clone();
        let _ = self.remove_files(&store, |name| name.starts_with(CRASH_FILE));
    }

    /// `fast-import` writes a pack first, keeps it with a `.keep` file while it works, and then takes a small one apart
    /// into single objects. So wherever a single object is unfinished there is an unfinished pack too. The pack goes
    /// last, and only when the rest is gone: until then the next call sees that there is something to look for.
    fn remove_unfinished_objects(&mut self) -> Result<(), HostError> {
        let objects = format!("{}/objects", self.directory);
        let packs = format!("{objects}/pack");
        let is_unfinished = |name: &str| name.starts_with("tmp_") || name.ends_with(".keep");
        let files = self.names(&packs, EntryKind::File)?;
        if !files.iter().any(|name| is_unfinished(name)) {
            return Ok(());
        }
        for name in self.names(&objects, EntryKind::Dir)? {
            if name.len() == 2 {
                let directory = format!("{objects}/{name}");
                self.remove_files(&directory, |name| name.starts_with("tmp_obj_"))?;
            }
        }
        self.remove_files(&packs, is_unfinished)
    }

    /// Deletes the temporary refs among `found` that no call uses any more.
    pub(super) fn delete_leftover_refs(&mut self, found: Found, is_alone: bool) {
        let now = self.host.now();
        let is_left =
            |place: &TempRef| is_alone || now.saturating_sub(place.run().nanoseconds()) > OLD;
        let left: Vec<(TempRef, CommitId)> = found
            .into_iter()
            .filter_map(|(name, id)| Some((TempRef::parse(&name)?, id)))
            .filter(|(place, _)| is_left(place))
            .collect();
        if let Some(input) = delete_temporary(&left) {
            let names = left.iter().map(|(place, _)| place.name());
            self.delete_refs(&input, names.collect(), is_alone);
        }
        if is_alone {
            let _ = self.remove_temporary_locks();
        }
    }

    /// Runs a transaction that only deletes temporary refs, as far as that is possible.
    pub(super) fn delete_refs(&mut self, input: &[u8], names: Vec<String>, is_alone: bool) {
        let is_done = matches!(self.update_refs(input), Ok(0));
        if !is_done && is_alone {
            // A Git that was killed while it moved refs also had locks on the temporary ones and on `packed-refs`.
            self.remove_ref_locks(names.into_iter());
            let _ = self.update_refs(input);
        }
    }

    /// Removes the locks on temporary refs that are not there themselves: Git was killed before it made them, or after
    /// it deleted them. Nobody will ever ask for such a ref again, so nothing else would find its lock.
    fn remove_temporary_locks(&mut self) -> Result<(), HostError> {
        let directory = format!("{}/{TEMP_REFS}", self.directory);
        for run in self.names(&directory, EntryKind::Dir)? {
            self.remove_files(&format!("{directory}/{run}"), |name| {
                let of = name.strip_suffix(".lock").unwrap_or_default();
                TempRef::parse(&format!("{TEMP_REFS}/{run}/{of}")).is_some()
            })?;
        }
        Ok(())
    }

    /// Removes the lock files of refs. Git creates them for the moment of a change, and one that is there although Git
    /// waited for it was left by a Git that was killed. Only for a caller that has the lock of the store, so that no
    /// other Git is at work.
    pub(super) fn remove_ref_locks(&mut self, names: impl Iterator<Item = String>) {
        for name in names.chain(["packed-refs".to_string()]) {
            let lock = format!("{}/{name}.lock", self.directory);
            let _ = self.host.remove_file(&lock);
        }
    }

    /// Removes the files in a directory whose names are `unwanted`.
    fn remove_files(
        &mut self,
        directory: &str,
        unwanted: impl Fn(&str) -> bool,
    ) -> Result<(), HostError> {
        for name in self.names(directory, EntryKind::File)? {
            if unwanted(&name) {
                self.host.remove_file(&format!("{directory}/{name}"))?;
            }
        }
        Ok(())
    }

    fn names(&mut self, directory: &str, kind: EntryKind) -> Result<Vec<String>, HostError> {
        let entries = self.host.list_dir(directory)?.entries;
        let of_kind = entries.into_iter().filter(|entry| entry.kind == kind);
        Ok(of_kind.map(|entry| entry.name).collect())
    }
}
