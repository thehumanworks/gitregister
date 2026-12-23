//! Writing a plan (ARCHITECTURE section 5.1): first the objects, under temporary refs, then all refs in one
//! transaction that names the value of each ref that the plan was computed from.
//!
//! Whatever interrupts this, the store is valid, and the same plan or a new one can be applied again. Nothing here
//! retries by itself after another writer, and nothing moves a ref without its old value.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};

use register_core::ids::CommitId;
use register_core::plan::{Decision, Moves, Refs, Run, StorePlan, Written};
use register_kernel::names::{FORMAT_PATH, LEDGER_REF};

use super::ledger::at;
use super::objects::Object;
use super::refs::TEMP_REFS;
use super::{ObjectKind, Store, StoreError, failed};
use crate::{Host, Locked};

const FAST_IMPORT: &str = "fast-import";
const UPDATE_REF: &str = "update-ref";
const DIFF_TREE: &str = "diff-tree";

/// Up to this many paths are looked up one by one. For more it is faster to list the whole ledger.
const LOOKUPS: usize = 1000;

/// What became of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The store is as the plan wants it. These are the refs that this call moved: none when all of it was there.
    Done(Moves),
    /// The store is not as it was when the plan was computed, and nothing was moved. Read it again and plan again.
    Moved,
}

impl<H: Host> Store<'_, H> {
    /// Writes `plan`. `lock` is what [`Host::try_lock`] answered for the lock of the store: the caller holds the lock
    /// from before it read the store until this returns, or the filesystem has no locks.
    pub fn apply(&mut self, plan: &StorePlan<'_>, lock: Locked) -> Result<Applied, StoreError> {
        let is_alone = match lock {
            Locked::Held => true,
            Locked::Unsupported => false,
            Locked::Busy => return Err(StoreError::Busy),
        };
        if plan.is_empty() {
            return Ok(Applied::Done(Moves::default()));
        }
        self.remove_leftover_files(is_alone);
        let current = self.refs_of(plan, Some(is_alone))?;
        let files: BTreeMap<&str, &[u8]> = plan.files().collect();
        let present = match &current.ledger {
            Some(head) => self.present(head, &files)?,
            None => BTreeSet::new(),
        };
        if present.len() < files.len() && current.ledger.as_ref() != plan.base() {
            return Ok(Applied::Moved);
        }

        let import = plan.import(self.new_run(), &present);
        let printed = match import.stream() {
            Some(stream) => self.fast_import(stream)?,
            None => Vec::new(),
        };
        let written = import.written(&printed).ok_or(StoreError::Unexpected {
            operation: FAST_IMPORT,
        })?;
        let applied = self.move_refs(plan, &written, current, is_alone);
        let is_committed =
            matches!(&applied, Ok(Applied::Done(moves)) if *moves != Moves::default());
        if !is_committed && let Some(input) = written.discard() {
            // Best effort: what stays is removed by a later call.
            self.delete_refs(&input, Vec::new(), is_alone);
        }
        applied
    }

    fn move_refs(
        &mut self,
        plan: &StorePlan<'_>,
        written: &Written<'_>,
        mut current: Refs,
        is_alone: bool,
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
        let mut may_unlock = is_alone;
        loop {
            let (input, moves) = match written.decide(&current) {
                Decision::Nothing => return Ok(Applied::Done(Moves::default())),
                Decision::Moved => return Ok(Applied::Moved),
                Decision::Transaction { input, moves } => (input, moves),
            };
            let status = self.update_refs(&input)?;
            if status == 0 {
                return Ok(Applied::Done(moves));
            }
            // Another writer was faster, or a ref cannot be locked. The refs tell which.
            let now = self.refs_of(plan, None)?;
            if now == current {
                if !may_unlock {
                    return Err(failed(UPDATE_REF, status));
                }
                may_unlock = false;
                let refs = plan.session_refs().map(|(_, name)| name);
                self.remove_ref_locks(refs.chain([LEDGER_REF]).map(str::to_string));
            }
            current = now;
        }
    }

    /// The refs of the plan as they are. With `clean`, temporary refs that earlier calls left are deleted: all of them
    /// when it is true, and otherwise only old ones, because another writer may be at work.
    fn refs_of(&mut self, plan: &StorePlan<'_>, clean: Option<bool>) -> Result<Refs, StoreError> {
        let mut names = vec![LEDGER_REF];
        names.extend(clean.map(|_| TEMP_REFS));
        names.extend(plan.session_refs().map(|(_, name)| name));
        let mut found = self.find(&names)?;
        let refs = Refs {
            ledger: found.remove(LEDGER_REF),
            sessions: plan
                .session_refs()
                .filter_map(|(id, name)| Some((id.clone(), found.remove(name)?)))
                .collect(),
        };
        if let Some(is_alone) = clean {
            self.delete_leftover_refs(found, is_alone);
        }
        Ok(refs)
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
    fn fast_import(&mut self, stream: &[u8]) -> Result<Vec<u8>, StoreError> {
        // Git by default does not wait until single objects are on the disk, but does so for refs. After a power cut a
        // ref could then name an object that is not there.
        let args = ["-c", "core.fsync=loose-object", FAST_IMPORT, "--quiet"];
        let output = self.git(&args, stream)?;
        if output.status != 0 {
            self.remove_crash_files();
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
    fn check_addition(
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

    fn new_run(&self) -> Run {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        Run::new(self.host.now(), std::process::id(), number)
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
