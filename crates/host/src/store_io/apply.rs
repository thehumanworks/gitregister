//! Writing a plan (ARCHITECTURE section 5.1): first the objects, under temporary refs, then session refs and
//! the ledger, in transactions that name the value of each ref that the plan was computed from.
//!
//! Whatever interrupts this, the store is valid, and the same plan or a new one can be applied again. Nothing here
//! retries by itself after another writer, and nothing moves a ref without its old value.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};

use register_core::ids::CommitId;
use register_core::plan::{Decision, Moves, Refs, Run, StorePlan, Written};
use register_kernel::names::{FORMAT_PATH, LEDGER_REF};

use super::ledger::at;
use super::leftovers::{Others, PACKED_REFS, PACKED_REFS_LOCK};
use super::objects::Object;
use super::refs::Found;
use super::{ObjectKind, Store, StoreError, failed};
use crate::{Host, Locked};

const FAST_IMPORT: &str = "fast-import";
const UPDATE_REF: &str = "update-ref";
const DIFF_TREE: &str = "diff-tree";

/// Up to this many paths are looked up one by one. For more it is faster to list the whole ledger.
const LOOKUPS: usize = 1000;

/// From this many bytes of complete input, keep the compressed pack even for a few objects.
const LARGE_IMPORT: usize = 16 * 1024 * 1024;

fn import_args(bytes: usize) -> Vec<&'static str> {
    // Wait for loose objects to reach disk before a ref can name them.
    let mut args = Vec::with_capacity(9);
    args.extend(["-c", "core.fsync=loose-object"]);
    if bytes < LARGE_IMPORT {
        // Git normally unpacks a small batch and compresses the loose objects again at level 1.
        args.extend(["-c", "pack.compression=1"]);
    } else {
        // Avoid compressing a large transcript twice. Git can reuse this compression at the next gc,
        // so use level 4 to stay close to the size gc would produce from loose objects.
        args.extend(["-c", "pack.compression=4", "-c", "fastimport.unpackLimit=0"]);
    }
    // Otherwise Git tries to make the transcript a delta of its manifest.
    args.extend([FAST_IMPORT, "--depth=0", "--quiet"]);
    args
}

/// What became of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The store is as the plan wants it. These are the refs that this call moved: none when all of it was there.
    Done(Moves),
    /// The plan no longer fits. Its first transaction may have succeeded already.
    /// Read the store again and plan from what is there now.
    Moved,
}

impl<H: Host> Store<'_, H> {
    /// Writes `plan`. `lock` is what [`Host::try_lock`] answered for the lock of the store: the caller holds the lock
    /// from before it read the store until this returns, or the filesystem has no locks.
    pub fn apply(&mut self, plan: &StorePlan<'_>, lock: Locked) -> Result<Applied, StoreError> {
        let others = Others::with(lock)?;
        if plan.is_empty() {
            return Ok(Applied::Done(Moves::default()));
        }
        // Best effort: what stays is looked for again by the next call.
        let (found, _, is_locked) = self.tidy_and_find(others, &names_of(plan))?;
        let current = refs_of(plan, found);
        let files: BTreeMap<&str, &[u8]> = plan.files().collect();
        let present = match &current.ledger {
            Some(head) => self.present(head, &files)?,
            None => BTreeSet::new(),
        };
        if present.len() < files.len() && current.ledger.as_ref() != plan.base() {
            return Ok(Applied::Moved);
        }

        let import = plan.import(self.new_run(), &present);
        // Without locks a lock of Git stays until a person removes it, and each write that fails because of it would add
        // its objects to the store. That of a writer at work is most likely gone by now.
        if is_locked
            && import.stream().is_some()
            && let Some(path) = self.lock_of_git(plan, &[PACKED_REFS_LOCK])?
        {
            return Err(StoreError::LockedByGit { path });
        }
        let printed = match import.stream() {
            Some(stream) => self.fast_import(stream)?,
            None => Vec::new(),
        };
        let written = import.written(&printed).ok_or(StoreError::Unexpected {
            operation: FAST_IMPORT,
        })?;
        let applied = self.move_refs(plan, &written, current);
        match &applied {
            // The transaction retired the temporary refs. A no-op still has them,
            // but the session refs already point to the right commits.
            Ok(Applied::Done(moves)) if *moves != Moves::default() => return applied,
            Ok(Applied::Done(_)) => {}
            Ok(Applied::Moved) | Err(_) => {
                for (id, _) in written.session_commits() {
                    self.mark_draft(id)?;
                }
            }
        }
        if let Some(input) = written.discard() {
            // Best effort: what stays is removed by a later call.
            let _ = self.update_refs(&input);
        }
        applied
    }

    fn move_refs(
        &mut self,
        plan: &StorePlan<'_>,
        written: &Written<'_>,
        mut current: Refs,
    ) -> Result<Applied, StoreError> {
        if let Some(new) = written.ledger_commit() {
            if let Some(base) = plan.base() {
                let is_planned = |paths: &[&str]| paths == written.added();
                self.check_addition(base, new, is_planned)?;
            }
            if let Some(merged) = plan.merged() {
                self.check_addition(merged, new, |_| true)?;
            }
        }
        let (first, input, moves) = match written.decide(&current) {
            Decision::Nothing => return Ok(Applied::Done(Moves::default())),
            Decision::Moved => return Ok(Applied::Moved),
            Decision::Transaction {
                first,
                input,
                moves,
            } => (first, input, moves),
        };
        if let Some(first) = first {
            let status = self.update_refs(&first)?;
            if status != 0 {
                return self.refused(plan, &current, status);
            }
            written.after_first(&mut current, &moves);
        }
        let status = self.update_refs(&input)?;
        if status != 0 {
            return self.refused(plan, &current, status);
        }
        Ok(Applied::Done(moves))
    }

    /// A faster writer calls for a new plan, even if this writer has
    /// already moved a session. A lock in the way is reported by name.
    fn refused(
        &mut self,
        plan: &StorePlan<'_>,
        current: &Refs,
        status: i32,
    ) -> Result<Applied, StoreError> {
        let now = refs_of(plan, self.find(&names_of(plan))?);
        if &now != current {
            return Ok(Applied::Moved);
        }
        let in_the_way = self.lock_of_git(plan, &PACKED_REFS)?;
        Err(
            in_the_way.map_or(failed(UPDATE_REF, status), |path| StoreError::LockedByGit {
                path,
            }),
        )
    }

    /// The file with which some Git locks a ref of the plan, or else the first one of `of_all`, if there is one.
    fn lock_of_git(
        &mut self,
        plan: &StorePlan<'_>,
        of_all: &[&str],
    ) -> Result<Option<String>, StoreError> {
        let refs = names_of(plan)
            .into_iter()
            .map(|name| format!("{name}.lock"));
        for name in refs.chain(of_all.iter().map(|name| name.to_string())) {
            let path = format!("{}/{name}", self.directory);
            match self.host.metadata(&path) {
                Ok(_) => return Ok(Some(path)),
                Err(error) if error.is_not_found() => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }

    /// The paths among `files` that the ledger of `head` has, with the same content.
    fn present<'f>(
        &mut self,
        head: &CommitId,
        files: &BTreeMap<&'f str, &'f [u8]>,
    ) -> Result<BTreeSet<&'f str>, StoreError> {
        let found: Vec<(&'f str, Object)> = if files.len() <= LOOKUPS {
            let names: Vec<String> = files.keys().map(|path| at(head, path)).collect();
            let objects = self.measure(&names)?;
            let found = files.keys().zip(objects);
            found
                .filter_map(|(path, object)| Some((*path, object?)))
                .collect()
        } else {
            let (_, tree) = self.commit_and_tree(head)?;
            let there = self.files_below(head, &tree, self.limits.ledger_files)?;
            let known = there.into_iter().filter_map(|file| {
                let path = std::str::from_utf8(&file.path).ok()?;
                let (path, _) = files.get_key_value(path)?;
                let object = Object {
                    id: file.id,
                    kind: ObjectKind::Blob,
                    size: file.size?,
                };
                Some((*path, object))
            });
            known.collect()
        };
        let conflict = |path: &str| StoreError::Conflict {
            path: path.to_string(),
        };
        for (path, object) in &found {
            let size = files.get(path).map(|bytes| bytes.len() as u64);
            if object.kind != ObjectKind::Blob || Some(object.size) != size {
                return Err(conflict(path));
            }
        }
        let (paths, objects): (Vec<&str>, Vec<Object>) = found.into_iter().unzip();
        let contents = self.load(&objects)?;
        for (path, content) in paths.iter().zip(&contents) {
            if files.get(path) != Some(&content.as_slice()) {
                return Err(conflict(path));
            }
        }
        Ok(paths.into_iter().collect())
    }

    /// Creates the objects of a stream, and gives what Git printed.
    pub(super) fn fast_import(&mut self, stream: &[u8]) -> Result<Vec<u8>, StoreError> {
        let output = self.git(&import_args(stream.len()), stream)?;
        if output.status != 0 {
            // What failed is told. The next write finds a file that stays.
            let _ = self.remove_crash_files();
            return Err(failed(FAST_IMPORT, output.status));
        }
        Ok(output.stdout)
    }

    /// Runs a transaction. 0 means that all of it was done, and anything else that nothing was.
    pub(super) fn update_refs(&mut self, input: &[u8]) -> Result<i32, StoreError> {
        // How long Git waits, in milliseconds, for a lock on a ref that another Git holds.
        let args = [
            "-c",
            "core.filesRefLockTimeout=1000",
            "-c",
            "core.packedRefsTimeout=1000",
            UPDATE_REF,
            "--stdin",
        ];
        let output = self.git(&args, input)?;
        // A transaction that breaks off before `commit` is dropped, and Git calls that a success.
        let is_done = output.stdout.ends_with(b"commit: ok\n");
        Ok(if output.status == 0 && !is_done {
            -1
        } else {
            output.status
        })
    }

    /// Checks on the objects themselves that `new` has every file of `parent` as it was, and more files at paths that
    /// `is_planned` accepts. So whatever the ledger was, a record cannot get lost here (REQ-LEDGER-001).
    pub(super) fn check_addition(
        &mut self,
        parent: &CommitId,
        new: &CommitId,
        is_planned: impl Fn(&[&str]) -> bool,
    ) -> Result<(), StoreError> {
        let args = [
            DIFF_TREE,
            "-r",
            "-z",
            "--raw",
            "--no-renames",
            parent.as_str(),
            new.as_str(),
        ];
        let printed = self.ask(DIFF_TREE, &args, b"")?;
        match added_paths(&printed) {
            Some(paths) if is_planned(&paths) => Ok(()),
            _ => Err(StoreError::NotAnAddition {
                parent: parent.clone(),
            }),
        }
    }

    pub(super) fn new_run(&self) -> Run {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        Run::new(self.host.now(), std::process::id(), number)
    }
}

/// The names of the refs that a plan is about.
fn names_of<'p>(plan: &'p StorePlan<'_>) -> Vec<&'p str> {
    let sessions = plan.session_refs().map(|(_, name)| name);
    let remote = plan.remote_ref();
    [LEDGER_REF]
        .into_iter()
        .chain(remote)
        .chain(plan.remote_session_refs())
        .chain(sessions)
        .collect()
}

/// The refs that a plan is about, among those that were found.
fn refs_of(plan: &StorePlan<'_>, mut found: Found) -> Refs {
    let sessions = plan.session_refs();
    Refs {
        ledger: found.refs.remove(LEDGER_REF),
        remote: plan.remote_ref().and_then(|name| found.refs.remove(name)),
        remote_sessions: plan
            .remote_session_refs()
            .filter_map(|name| Some((name.to_string(), found.refs.remove(name)?)))
            .collect(),
        sessions: sessions
            .filter_map(|(id, name)| Some((id.clone(), found.refs.remove(name)?)))
            .collect(),
    }
}

/// The paths in what `diff-tree` printed, or none unless every line says that a regular file is new:
/// `:000000 100644 <zeros> <id> A<nul><path><nul>`.
fn added_paths(printed: &[u8]) -> Option<Vec<&str>> {
    let mut paths = Vec::new();
    let mut parts = printed.split(|byte| *byte == 0);
    while let (Some(facts), Some(path)) = (parts.next(), parts.next()) {
        if !facts.starts_with(b":000000 100644 ") || !facts.ends_with(b" A") {
            return None;
        }
        paths.push(std::str::from_utf8(path).ok()?);
    }
    // The file `format` is not a record, and a parent has it always.
    paths
        .iter()
        .all(|path| *path != FORMAT_PATH)
        .then_some(paths)
}

#[cfg(test)]
mod tests {
    use super::import_args;

    // REQ-NFR-004: the size of the complete input selects the Git command, including the boundary.
    #[test]
    fn a_large_stream_keeps_its_pack_from_sixteen_mib() {
        let limit = 16 * 1024 * 1024;
        assert_eq!(
            import_args(limit - 1).join(" "),
            "-c core.fsync=loose-object -c pack.compression=1 fast-import --depth=0 --quiet"
        );
        assert_eq!(
            import_args(limit).join(" "),
            "-c core.fsync=loose-object -c pack.compression=4 -c fastimport.unpackLimit=0 fast-import --depth=0 --quiet"
        );
    }
}
