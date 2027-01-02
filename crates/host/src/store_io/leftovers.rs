//! What a writer that was killed leaves in the store, and taking it away (ARCHITECTURE section 5.1, DECISIONS D31
//! and D35).
//!
//! Finding and removing are apart, so that a check says exactly what the next writer would remove. What stays does no
//! harm to a reader, and the next call finds it again: each kind is looked for where Git puts it, whatever else is
//! there.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;

use register_core::ids::CommitId;
use register_core::plan::{Run, TempRef, delete_temporary};

use super::index::{Giver, Needed, Unindexed};
use super::loose::is_rest;
use super::refs::{Found, REFS, TEMP_REFS};
use super::{Store, StoreError, failed};
use crate::store::is_fan;
use crate::{DirEntry, EntryKind, Host, HostError, Locked};

/// The start of the names of the files that `git fast-import` writes when it fails. They hold parts of its input, so
/// they are removed unread.
const CRASH_FILE: &str = "fast_import_crash_";

/// What Git puts beside `packed-refs` while it writes that file.
pub(super) const PACKED_REFS: [&str; 2] = [PACKED_REFS_LOCK, "packed-refs.new"];

/// The one that every transaction needs which deletes a ref, so every write. The other is in the way only when a ref goes
/// that is in `packed-refs`.
pub(super) const PACKED_REFS_LOCK: &str = "packed-refs.lock";

/// What `git gc` keeps the time and the number of its process in. A later `gc` refuses while that process may be at work, and
/// takes the file over by itself when it is not.
pub(super) const GC_PID: &str = "gc.pid";

/// The file that Git makes that one from. While it is there no `gc` begins, however old it is.
pub(super) const GC_LOCK: &str = "gc.pid.lock";

/// The start of the names of unfinished packs, and of what belongs to one: those of `fast-import`, and those of `gc`.
const UNFINISHED_PACKS: [&str; 2] = ["tmp_", ".tmp-"];
const UNFINISHED_OBJECT: &str = "tmp_obj_";

/// A file with this ending keeps Git from replacing a pack.
pub(super) const KEEP: &str = ".keep";

/// What `fast-import` writes into such a file while it works. Anything else is the reason of somebody else.
const KEPT_BY_IMPORT: &[u8] = b"fast-import";

/// How much of such a file is read.
const KEEP_BYTES: u64 = 64;

/// A fetch can still be running here or on another machine. The note is only a
/// fact for doctor. Neither a process number nor the age proves who owns the file.
fn mentions_fetch(bytes: &[u8]) -> bool {
    let Some(note) = bytes
        .strip_prefix(b"fetch-pack ")
        .and_then(|s| s.strip_suffix(b"\n"))
    else {
        return false;
    };
    let mut words = note.split(|b| *b == b' ');
    let (Some(pid), Some(on), Some(machine), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return false;
    };
    on == b"on"
        && !machine.is_empty()
        && machine.iter().all(u8::is_ascii_graphic)
        && !pid.starts_with(b"0")
        && pid.iter().all(u8::is_ascii_digit)
        && std::str::from_utf8(pid).is_ok_and(|pid| pid.parse::<u32>().is_ok())
}

/// How old a thing has to be, in nanoseconds, to count as left behind when other writers cannot be excluded: one hour.
const OLD: u64 = 3_600_000_000_000;

/// A kind of thing that a killed writer leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Leftover {
    /// A ref that held new objects until the transaction.
    TemporaryRef,
    /// The lock of a ref.
    RefLock,
    /// `packed-refs.lock` or `packed-refs.new`.
    PackedRefsLock,
    /// `gc.pid`. Nobody of ours removes it: only Git can tell whether its process is at work, and takes the file of one that is
    /// not over by itself (DECISIONS D89).
    GcPid,
    /// `gc.pid.lock`. No writer removes it, at any age: it can be the one of a `git gc` that a person starts (DECISIONS D76).
    /// Only the person who says that nothing else is running has it removed.
    GcLock,
    /// A config writer can still have this until the person says nobody is running.
    ConfigLock,
    /// A pack, or a file that belongs to one, that was not finished.
    UnfinishedPack,
    /// A pack that has its name and no index. Git reads none like that. No writer removes it, at any age: it can be the one
    /// that the `git gc` of a person is making (DECISIONS D72). It gets its index, and only when Git cannot make one it goes,
    /// for the person who says that nothing else is running.
    PackWithoutIndex,
    /// A single object that was not finished.
    UnfinishedObject,
    /// A zero-length file under the name of a loose object. Git may take the name for the object (D102).
    EmptyObject,
    /// The file with which `fast-import` kept its pack while it worked. The pack itself is good.
    Keep,
    /// What `fast-import` wrote about its own failure.
    CrashReport,
    /// The directory of a run that waited for a signature (ARCHITECTURE section 5.5, "Signing"). It is beside the store.
    Signature,
    /// A ref among the temporary ones whose name this version does not make, whether it is text or not. It can belong to
    /// a newer version, and what it leads to is there because of it alone, so nobody removes it, on nobody's word (DECISIONS
    /// D101).
    StrangeRef,
}

impl Leftover {
    /// Whether later writers use the same name again. Without locks, a file with such a name can have become that of a
    /// writer at work since it was looked at, so only the person who says that there is none may have it removed.
    pub fn has_fixed_name(self) -> bool {
        matches!(
            self,
            Leftover::RefLock
                | Leftover::PackedRefsLock
                | Leftover::GcPid
                | Leftover::GcLock
                | Leftover::ConfigLock
                | Leftover::EmptyObject
        )
    }
}

/// How many there are of each kind.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Leftovers {
    counts: BTreeMap<Leftover, usize>,
    fetch_notes: usize,
    /// The first of the kinds that no writer removes, by its path in the store.
    first: BTreeMap<Leftover, String>,
}

impl Leftovers {
    /// How many there are of a kind.
    pub fn of(&self, kind: Leftover) -> usize {
        self.counts.get(&kind).copied().unwrap_or_default()
    }

    /// The path in the store of the first pack without its index, or of a file of a `git gc`, that is among them. The other
    /// kinds have none: the next writer removes them.
    pub fn first(&self, kind: Leftover) -> Option<&str> {
        self.first.get(&kind).map(String::as_str)
    }

    /// Pack .keep files whose text looks like a fetch's. These are never counted as leftovers.
    pub fn fetch_notes(&self) -> usize {
        self.fetch_notes
    }

    /// True when there are no leftovers of any kind.
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    /// The same but for one kind.
    pub fn without(mut self, kind: Leftover) -> Leftovers {
        self.counts.remove(&kind);
        self.first.remove(&kind);
        self
    }

    fn add(&mut self, kind: Leftover) {
        *self.counts.entry(kind).or_default() += 1;
    }

    fn add_file(&mut self, kind: Leftover, path: String) {
        self.add(kind);
        if matches!(
            kind,
            Leftover::GcPid | Leftover::GcLock | Leftover::ConfigLock | Leftover::PackWithoutIndex
        ) {
            self.first.entry(kind).or_insert(path);
        }
    }
}

/// What a call of [`Store::tidy`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tidied {
    pub removed: Leftovers,
    /// Entries that were not looked at because their names are not UTF-8. No name of Git's or of ours is like that.
    pub not_utf8: usize,
    /// How many packs without an index have it now.
    pub indexed: usize,
    /// The packs without an index that stay.
    pub without_index: Vec<Unindexed>,
    /// What keeps those of them that Git refused, when a person says that nothing else is at work.
    pub needed: Option<Needed>,
    /// How many there are of [`Leftover::StrangeRef`]. They stay.
    pub strange_refs: usize,
    /// The first thing that could not be looked at or removed. The rest was gone through all the same.
    pub problem: Option<StoreError>,
}

/// Whether somebody else can be writing to the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Others {
    /// No other gitregister, and no Git that one started. A Git that a person started can be there.
    Excluded,
    Possible,
    /// Nobody at all, as a person says.
    Nobody,
}

impl Others {
    pub(super) fn with(lock: Locked) -> Result<Others, StoreError> {
        match lock {
            Locked::Held => Ok(Others::Excluded),
            Locked::Unsupported => Ok(Others::Possible),
            Locked::Busy => Err(StoreError::Busy),
        }
    }
}

/// What one look at the files of the store found. Paths start in the store.
#[derive(Default)]
struct Seen {
    files: Vec<(Leftover, String)>,
    fetch_notes: usize,
    /// The names of the directories for temporary refs, one for each attempt to write.
    runs: Vec<String>,
    /// The packs without an index. They are not among the files, because no writer takes one away.
    without_index: Vec<String>,
    not_utf8: usize,
    problem: Option<StoreError>,
}

/// What [`Store::tidy_and_find`] did, with the packs that it left to [`Store::with_indexes`].
pub(super) struct Swept {
    tidied: Tidied,
    /// A Git lock under refs/register that cannot be removed on this filesystem.
    ref_lock: Option<String>,
    without_index: Vec<String>,
    /// The first directory of a signature that could not be looked at or removed. It is beside the store and has no text of a
    /// session, so it is told by the tidying of a repair and does not keep a removal open.
    of_signing: Option<StoreError>,
}

impl Seen {
    fn note(&mut self, error: impl Into<StoreError>) {
        self.problem.get_or_insert(error.into());
    }
}

impl<H: Host> Store<'_, H> {
    /// Removes what killed writers left. `lock` is what [`Host::try_lock`] answered for the lock of the store. Every
    /// Git that we start has that lock until it ends, so whoever holds it knows that nothing here is in use. On a filesystem
    /// without locks only what is older than an hour goes, and nothing that has a fixed name. The files of a `git gc` stay with
    /// locks too. A pack without its index gets it, with and without locks, unless a `git gc` can be at work, and one that Git
    /// refuses is tried a second time: this is the tidying of a repair (DECISIONS D96).
    ///
    /// An error stops cleanup if the refs cannot be read, a draft cannot be marked, an empty object
    /// cannot be removed, or somebody else holds the lock.
    pub fn tidy(&mut self, lock: Locked) -> Result<Tidied, StoreError> {
        let others = Others::with(lock)?;
        let (_, swept, _) = self.tidy_and_find(others, &[])?;
        Ok(self.with_indexes(swept, others, Giver::Repair))
    }

    /// Each attempt to fetch is a write. A Git lock under refs/register that stays would
    /// turn every retry into another pack of objects with no ref (D94).
    pub(crate) fn before_fetch(&mut self, lock: Locked) -> Result<(), StoreError> {
        let (_, swept, _) = self.tidy_and_find(Others::with(lock)?, &[])?;
        if let Some(path) = swept.ref_lock {
            return Err(StoreError::LockedByGit {
                path: self.path(&path),
            });
        }
        swept.tidied.problem.map_or(Ok(()), Err)
    }

    /// Immediately before a detached drain packs. The older Git can delete a pack
    /// without an index. As for a removal, first give it the index (D80).
    pub fn prepare_to_pack(&mut self, lock: Locked) -> Result<(), StoreError> {
        self.protect(lock)?;
        self.before_writing(Others::with(lock)?, Giver::Other)
    }

    /// An event must not fail another try because the object it wants is in a pack
    /// whose index is being made. The repair after the drain names what had to wait.
    pub fn before_retry(&mut self, lock: Locked, alone: bool) -> Result<(), StoreError> {
        let others = match (lock, alone) {
            (Locked::Held, true) => Others::Nobody,
            _ => Others::with(lock)?,
        };
        self.before_writing(others, Giver::Repair)
    }

    fn before_writing(&mut self, others: Others, giver: Giver) -> Result<(), StoreError> {
        let mut seen = self.look();
        if let Some(problem) = seen.problem {
            return Err(problem);
        }
        let indexed = self.give_indexes(std::mem::take(&mut seen.without_index), others, giver);
        if let Some(problem) = indexed.problem {
            return Err(problem);
        }
        if let Some(pack) = indexed.without_index.into_iter().next() {
            return Err(pack.into());
        }
        Ok(())
    }

    /// Gives the packs that were found without an index theirs.
    pub(super) fn with_indexes(&mut self, swept: Swept, others: Others, giver: Giver) -> Tidied {
        let mut tidied = swept.tidied;
        let indexed = self.give_indexes(swept.without_index, others, giver);
        for path in indexed.removed {
            tidied.removed.add_file(Leftover::PackWithoutIndex, path);
        }
        let of_signing = swept.of_signing.filter(|_| giver == Giver::Repair);
        Tidied {
            indexed: indexed.given,
            without_index: indexed.without_index,
            needed: indexed.needed,
            problem: tidied.problem.or(indexed.problem).or(of_signing),
            ..tidied
        }
    }

    /// The same without the lock and at any age, for a person who says that no other gitregister and no Git is at work
    /// in the store. `gc.pid.lock` goes too. `gc.pid` stays: Git says whose it is.
    pub fn tidy_undisturbed(&mut self) -> Result<Tidied, StoreError> {
        let (_, swept, _) = self.tidy_and_find(Others::Nobody, &[])?;
        Ok(self.with_indexes(swept, Others::Nobody, Giver::Repair))
    }

    /// What killed writers left, as far as that can be known: without locks, only what is older than an hour, but for a pack
    /// without its index, which counts at any age.
    /// [`Store::tidy`] removes it, except for such packs, the strange refs, the files of a `git gc` and, without locks, the other
    /// kinds with a fixed name. When the lock is busy, this is what would be left if whoever holds it were gone. The error is the
    /// first thing that cannot be looked at.
    pub fn leftovers(&mut self, lock: Locked) -> Result<Leftovers, StoreError> {
        let others = Others::with(lock).unwrap_or(Others::Excluded);
        let mut seen = self.look();
        let mut leftovers = Leftovers {
            fetch_notes: seen.fetch_notes,
            ..Leftovers::default()
        };
        for (kind, path) in self.left_behind(&mut seen, others) {
            leftovers.add_file(kind, path);
        }
        for path in std::mem::take(&mut seen.without_index) {
            leftovers.add_file(Leftover::PackWithoutIndex, path);
        }
        for _ in self.left_signing(others, &mut seen) {
            leftovers.add(Leftover::Signature);
        }
        let found = self.find(&[TEMP_REFS])?;
        for _ in self.left_refs(&found, others) {
            leftovers.add(Leftover::TemporaryRef);
        }
        for _ in self.left_broken(&found, others) {
            leftovers.add(Leftover::TemporaryRef);
        }
        for _ in &found.strange {
            leftovers.add(Leftover::StrangeRef);
        }
        seen.problem.map_or(Ok(leftovers), Err)
    }

    /// Tidies up, and gives the refs that have one of `names`. One command reads both kinds of refs. The last answer is
    /// whether a file with a fixed name was seen that stays because there are no locks.
    pub(super) fn tidy_and_find(
        &mut self,
        others: Others,
        names: &[&str],
    ) -> Result<(Found, Swept, bool), StoreError> {
        let mut seen = self.look();
        // They keep no ref from being written, so whoever writes one need not hear of them.
        seen.files.retain(|(kind, _)| match kind {
            Leftover::GcPid => false,
            Leftover::EmptyObject => others != Others::Possible,
            Leftover::GcLock | Leftover::ConfigLock => others == Others::Nobody,
            _ => true,
        });
        let mut removed = Leftovers::default();
        let mut stays = false;
        let mut ref_lock = None;
        if others == Others::Possible {
            // Whatever is found out about such a file is about the one that was there a moment ago (DECISIONS D35).
            let count = seen.files.len();
            seen.files.retain(|(kind, path)| {
                if *kind == Leftover::RefLock {
                    ref_lock.get_or_insert_with(|| path.clone());
                }
                !kind.has_fixed_name()
            });
            stays = seen.files.len() < count;
        }
        // Locks go first, because one of them can be in the way of deleting the refs.
        for (kind, path) in self.left_behind(&mut seen, others) {
            match self.host.remove_file(&self.path(&path)) {
                Ok(()) => removed.add_file(kind, path),
                Err(error) if error.is_not_found() => {}
                // Otherwise a writer might move a ref to content which Git declined to write.
                Err(error) if kind == Leftover::EmptyObject => return Err(error.into()),
                Err(error) => seen.note(error),
            }
        }
        let mut signing = Seen::default();
        for directory in self.left_signing(others, &mut signing) {
            match self.remove_own(&directory) {
                Ok(()) => removed.add(Leftover::Signature),
                Err(error) => signing.note(error),
            }
        }

        let found = self.find(&[&[TEMP_REFS], names].concat())?;
        let broken = self.left_broken(&found, others);
        let left = self.left_refs(&found, others);
        // Even a broken ref can be the last name of a session. Mark each session
        // before either kind of ref goes, or leave the refs for the next attempt.
        let places = left
            .iter()
            .map(|(place, _)| place)
            .chain(broken.iter().copied());
        for id in places.filter_map(TempRef::session).collect::<BTreeSet<_>>() {
            self.mark_draft(id)?;
        }
        // Git deletes no ref that holds nothing, and each `gc` stops at it. Nothing but the writer that made it ever reads one.
        for place in broken {
            match self.host.remove_file(&self.path(&place.name())) {
                Ok(()) => removed.add(Leftover::TemporaryRef),
                Err(error) if error.is_not_found() => {}
                Err(error) => seen.note(error),
            }
        }
        if let Some(input) = delete_temporary(&left) {
            match self.update_refs(&input) {
                Ok(0) => left
                    .iter()
                    .for_each(|_| removed.add(Leftover::TemporaryRef)),
                Ok(status) => seen.note(failed("update-ref", status)),
                Err(error) => seen.note(error),
            }
        }
        for run in std::mem::take(&mut seen.runs) {
            let name = format!("{TEMP_REFS}/{run}");
            let is_old = Run::parse(&run).is_some_and(|run| self.is_old(run.nanoseconds()));
            if others != Others::Possible || is_old {
                // One that is not empty stays, and an empty one is in nobody's way.
                let _ = self.host.remove_dir(&self.path(&name));
            }
        }
        let tidied = Tidied {
            removed,
            not_utf8: seen.not_utf8,
            strange_refs: found.strange.len(),
            problem: seen.problem,
            ..Tidied::default()
        };
        let without_index = seen.without_index;
        let swept = Swept {
            tidied,
            ref_lock,
            without_index,
            of_signing: signing.problem,
        };
        Ok((found, swept, stays))
    }

    /// Removes the reports of crashes at any age. Nothing ever reads one.
    pub(super) fn remove_crash_files(&mut self) -> Result<(), StoreError> {
        let mut seen = Seen::default();
        for entry in self.entries("", &mut seen) {
            if entry.name.starts_with(CRASH_FILE)
                && let Err(error) = self.host.remove_file(&self.path(&entry.name))
                && !error.is_not_found()
            {
                seen.note(error);
            }
        }
        seen.problem.map_or(Ok(()), Err)
    }

    /// Removes what a Git of this process that has just failed left under temporary names. The caller has the lock, and nobody
    /// is told of what stays: the next writer finds it.
    pub(super) fn remove_unfinished(&mut self) {
        for (kind, path) in self.look().files {
            if matches!(kind, Leftover::UnfinishedPack | Leftover::UnfinishedObject) {
                let _ = self.host.remove_file(&self.path(&path));
            }
        }
    }

    /// A ref lock, even when it is too young to count as a leftover. Nothing removes it on this look.
    pub fn ref_lock(&mut self) -> Result<Option<String>, StoreError> {
        let mut seen = Seen::default();
        self.ref_files(&mut seen);
        if let Some(problem) = seen.problem {
            return Err(problem);
        }
        Ok(seen.files.into_iter().next().map(|(_, path)| path))
    }

    fn ref_files(&mut self, seen: &mut Seen) {
        // Git takes no ref with a name that ends like this, so each of these is a lock.
        let mut directories = vec![REFS.to_string()];
        while let Some(directory) = directories.pop() {
            for entry in self.entries(&directory, seen) {
                let path = format!("{directory}/{}", entry.name);
                match entry.kind {
                    EntryKind::File if path.ends_with(".lock") => {
                        seen.files.push((Leftover::RefLock, path));
                    }
                    EntryKind::Dir => {
                        directories.push(path);
                        if directory == TEMP_REFS {
                            seen.runs.push(entry.name);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// These can hold content that Git never shows as an object, even after a successful gc.
    pub(super) fn unfinished(&mut self) -> Result<Vec<String>, StoreError> {
        let seen = self.look();
        if let Some(problem) = seen.problem {
            return Err(problem);
        }
        let mut paths = seen.without_index;
        paths.extend(seen.files.into_iter().filter_map(|(kind, path)| {
            matches!(
                kind,
                Leftover::UnfinishedPack
                    | Leftover::UnfinishedObject
                    | Leftover::CrashReport
                    | Leftover::Keep
            )
            .then_some(path)
        }));
        Ok(paths)
    }

    /// Finds every file that is of one of the kinds, however old it is.
    fn look(&mut self) -> Seen {
        let mut seen = Seen::default();
        for name in self.files("", &mut seen) {
            if name.starts_with(CRASH_FILE) {
                seen.files.push((Leftover::CrashReport, name));
            } else if PACKED_REFS.contains(&name.as_str()) {
                seen.files.push((Leftover::PackedRefsLock, name));
            } else if name == "config.lock" {
                seen.files.push((Leftover::ConfigLock, name));
            } else if name == GC_PID {
                seen.files.push((Leftover::GcPid, name));
            } else if name == GC_LOCK {
                seen.files.push((Leftover::GcLock, name));
            }
        }

        self.ref_files(&mut seen);

        let packs: BTreeSet<String> = self.files("objects/pack", &mut seen).into_iter().collect();
        for name in &packs {
            let path = format!("objects/pack/{name}");
            let pack = name.strip_suffix(".pack");
            let pack = pack.filter(|pack| pack.starts_with("pack-"));
            let has_no_index = pack.is_some_and(|pack| !packs.contains(&format!("{pack}.idx")));
            if has_no_index {
                seen.without_index.push(path);
            } else if UNFINISHED_PACKS.iter().any(|start| name.starts_with(start)) {
                seen.files.push((Leftover::UnfinishedPack, path));
            } else if name.ends_with(KEEP) && self.is_kept_by_import(&path, &mut seen) {
                seen.files.push((Leftover::Keep, path));
            }
        }
        // A very large object is begun beside the directories for the first two digits, and any other in one of them.
        let objects = self.entries("objects", &mut seen);
        let is_pair = |entry: &&DirEntry| entry.kind == EntryKind::Dir && entry.name.len() == 2;
        let mut places = vec![("objects".to_string(), objects.clone())];
        for fan in objects.iter().filter(is_pair) {
            let directory = format!("objects/{}", fan.name);
            let entries = self.entries(&directory, &mut seen);
            places.push((directory, entries));
        }
        for (directory, entries) in places {
            let fan = directory.strip_prefix("objects/").is_some_and(is_fan);
            for entry in entries
                .into_iter()
                .filter(|entry| entry.kind == EntryKind::File)
            {
                let kind = if entry.name.starts_with(UNFINISHED_OBJECT) {
                    Leftover::UnfinishedObject
                } else if fan && entry.size == 0 && is_rest(&entry.name, self.object_format) {
                    Leftover::EmptyObject
                } else {
                    continue;
                };
                seen.files
                    .push((kind, format!("{directory}/{}", entry.name)));
            }
        }
        seen
    }

    fn is_kept_by_import(&mut self, path: &str, seen: &mut Seen) -> bool {
        match self.host.read_file(&self.path(path), KEEP_BYTES) {
            Ok(content) => {
                if mentions_fetch(&content) {
                    seen.fetch_notes += 1;
                }
                content == KEPT_BY_IMPORT
            }
            Err(HostError::FileTooLarge { .. }) => false,
            Err(error) if error.is_not_found() => false,
            Err(error) => {
                seen.note(error);
                false
            }
        }
    }

    /// Those of the files that were seen that no writer uses any more.
    fn left_behind(&mut self, seen: &mut Seen, others: Others) -> Vec<(Leftover, String)> {
        let mut files = std::mem::take(&mut seen.files);
        if others == Others::Possible {
            files.retain(|(_, path)| match self.host.metadata(&self.path(path)) {
                Ok(found) => self.is_old(found.modified),
                Err(error) if error.is_not_found() => false,
                Err(error) => {
                    seen.note(error);
                    false
                }
            });
        }
        files
    }

    /// The directories of the runs that waited for a signature and are over. A run at work has the lock on a file in its own, also
    /// when a person says that there is none; without locks one that is older than an hour counts as over, or each with the word of
    /// that person. A name that this version does not make is left alone.
    fn left_signing(&mut self, others: Others, seen: &mut Seen) -> Vec<String> {
        let entries = match self.host.list_dir(&self.signing) {
            Ok(listing) => listing.entries,
            // Most registers have none.
            Err(error) if error.is_not_found() => return Vec::new(),
            Err(error) => {
                seen.note(error);
                return Vec::new();
            }
        };
        let mut left = Vec::new();
        for entry in entries {
            let Some(run) = Run::parse(&entry.name).filter(|_| entry.kind == EntryKind::Dir) else {
                continue;
            };
            let directory = format!("{}/{}", self.signing, entry.name);
            let is_over = match others {
                Others::Excluded | Others::Nobody => {
                    self.is_at_work(&directory).map(|is_at_work| !is_at_work)
                }
                Others::Possible => Ok(self.is_old(run.nanoseconds())),
            };
            match is_over {
                Ok(true) => left.push(directory),
                Ok(false) => {}
                Err(error) => seen.note(error),
            }
        }
        left
    }

    /// Those of the refs that are temporary and that no writer uses any more.
    fn left_refs(&self, found: &Found, others: Others) -> Vec<(TempRef, CommitId)> {
        let temporary = found
            .refs
            .iter()
            .filter_map(|(name, id)| Some((TempRef::parse(name)?, id.clone())));
        temporary
            .filter(|(place, _)| self.is_left(place, others))
            .collect()
    }

    /// Those that hold no object ID.
    fn left_broken<'a>(&self, found: &'a Found, others: Others) -> Vec<&'a TempRef> {
        found
            .broken_temporary
            .iter()
            .filter(|place| self.is_left(place, others))
            .collect()
    }

    fn is_left(&self, place: &TempRef, others: Others) -> bool {
        others != Others::Possible || self.is_old(place.run().nanoseconds())
    }

    /// Whether a time, in nanoseconds since 1970, is more than an hour ago.
    fn is_old(&self, time: u64) -> bool {
        self.host.now().saturating_sub(time) > OLD
    }

    pub(super) fn path(&self, path: &str) -> String {
        format!("{}/{path}", self.directory)
    }

    /// The names of the files in a directory of the store.
    fn files(&mut self, directory: &str, seen: &mut Seen) -> Vec<String> {
        let entries = self.entries(directory, seen).into_iter();
        let files = entries.filter(|entry| entry.kind == EntryKind::File);
        files.map(|entry| entry.name).collect()
    }

    /// What a directory of the store has. One that is not there has nothing.
    fn entries(&mut self, directory: &str, seen: &mut Seen) -> Vec<DirEntry> {
        let path = match directory {
            "" => self.directory.clone(),
            directory => self.path(directory),
        };
        match self.host.list_dir(&path) {
            Ok(listing) => {
                seen.not_utf8 += listing.not_utf8;
                listing.entries
            }
            Err(error) if error.is_not_found() => Vec::new(),
            // A ref of somebody else has the name.
            Err(HostError::Io {
                kind: ErrorKind::NotADirectory,
                ..
            }) if directory == REFS => Vec::new(),
            Err(error) => {
                seen.note(error);
                Vec::new()
            }
        }
    }
}
