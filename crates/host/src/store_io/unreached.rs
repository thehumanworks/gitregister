//! What the store has beside what gitregister's own refs reach, and what keeps it there (ARCHITECTURE section 5.6).

use std::collections::BTreeSet;

use register_core::ids::CommitId;

use super::pack::PACKS;
use super::refs::ALL_REFS;
use super::{Store, StoreError};
use crate::{DirEntry, EntryKind, Host, HostError, Listing};

/// The most refs, and the most files, that [`Unreached`] names.
pub const MOST_KEEPERS: usize = 10;

/// The ending of the file that says that a pack came from a partial clone. Git keeps all of such a pack.
const PROMISOR: &str = ".promisor";

/// Every object of the store, each once, in the order of the names. The command sees the store alone.
const EVERY: [&str; 3] = [
    "cat-file",
    "--batch-all-objects",
    "--batch-check=%(objectname)",
];

/// Every object that the commits on standard input reach. No graph of commits is used: one can name commits that are gone.
pub(super) const REACHED: [&str; 6] = [
    "-c",
    "core.commitGraph=false",
    "rev-list",
    "--objects",
    "--no-object-names",
    "--stdin",
];

/// The most that is read of a file that can name commits. A longer one is named unread.
const MOST_READ: u64 = 16 * 1024 * 1024;

/// How deep the directories of the reflogs are gone into. Git itself stops nowhere, and nobody has a ref of so many parts.
const DEPTH: usize = 32;

/// What keeps objects in the store that no ref of gitregister reaches. Both lists stop at [`MOST_KEEPERS`]; both are empty when
/// it is something that gitregister does not look for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unreached {
    /// The refs that lead to one, and that gitregister neither reads nor deletes: the bytes of their names, and what they hold.
    pub refs: Vec<(Vec<u8>, CommitId)>,
    /// The paths of the files that keep one: the store's `HEAD`, reflogs, and the marks of packs that Git keeps whole.
    pub files: Vec<String>,
}

impl<H: Host> Store<'_, H> {
    /// Asks for every object that no ref of gitregister reaches. None when there is no such object: after
    /// [`Store::remove_unreferenced`] whatever is left is kept by something that is not gitregister's.
    ///
    /// A ref leads to such an object exactly when the object that it names is one: who reaches an object reaches all that this
    /// one leads to.
    pub fn unreached(&mut self) -> Result<Option<Unreached>, StoreError> {
        let (strangers, ours) = self.find(&[ALL_REFS])?.strangers();
        let ours: BTreeSet<String> = ours.iter().map(|id| format!("{}\n", id.as_str())).collect();
        let reached = match ours.is_empty() {
            true => Vec::new(),
            false => {
                let ours: String = ours.into_iter().collect();
                self.ask("rev-list", &REACHED, ours.as_bytes())?
            }
        };
        let mut reached: Vec<&[u8]> = lines(&reached).collect();
        reached.sort_unstable();
        let every = self.ask("cat-file", &EVERY, b"")?;
        let is_left = |id: &&[u8]| reached.binary_search(id).is_err();
        let left: BTreeSet<&[u8]> = lines(&every).filter(is_left).collect();
        let mut files: Vec<_> = self
            .unfinished()?
            .iter()
            .map(|path| self.path(path))
            .collect();
        if left.is_empty() {
            files.truncate(MOST_KEEPERS);
            return Ok((!files.is_empty()).then_some(Unreached {
                refs: vec![],
                files,
            }));
        }
        let refs = strangers.into_iter();
        let refs = refs.filter(|(_, id)| left.contains(id.as_str().as_bytes()));
        let refs = refs.take(MOST_KEEPERS).collect();
        self.add_naming(self.path("HEAD"), &left, &mut files)?;
        self.add_logs(self.path("logs"), &left, DEPTH, &mut files)?;
        for entry in entries_of(self.host.list_dir(&self.path(PACKS)))? {
            // Whether one of the objects is in it is not known, but Git keeps it whole whatever it has.
            if entry.name.ends_with(PROMISOR) {
                files.push(self.path(&format!("{PACKS}/{}", entry.name)));
            }
        }
        files.truncate(MOST_KEEPERS);
        Ok(Some(Unreached { refs, files }))
    }

    /// Whether an immediate gc has anything to remove, including in packs. Without a purge pending,
    /// the refs of others lead to objects to keep, as do HEAD and reflogs (D94, D101).
    pub fn has_unreached(&mut self) -> Result<bool, StoreError> {
        let reached = self.ask(
            "rev-list",
            &[
                "-c",
                "core.commitGraph=false",
                "rev-list",
                "--objects",
                "--no-object-names",
                "--all",
                "--reflog",
            ],
            b"",
        )?;
        let reached: BTreeSet<_> = lines(&reached).collect();
        let every = self.ask("cat-file", &EVERY, b"")?;
        Ok(lines(&every).any(|id| !reached.contains(id)))
    }

    /// Adds the files below a directory that name one of the objects.
    fn add_logs(
        &mut self,
        directory: String,
        left: &BTreeSet<&[u8]>,
        depth: usize,
        files: &mut Vec<String>,
    ) -> Result<(), StoreError> {
        for entry in entries_of(self.host.list_dir(&directory))? {
            let path = format!("{directory}/{}", entry.name);
            match (entry.kind, depth.checked_sub(1)) {
                (EntryKind::Dir, Some(depth)) => self.add_logs(path, left, depth, files)?,
                (EntryKind::File, _) => self.add_naming(path, left, files)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Adds the file when one of its words is the name of one of the objects.
    fn add_naming(
        &mut self,
        path: String,
        left: &BTreeSet<&[u8]>,
        files: &mut Vec<String>,
    ) -> Result<(), StoreError> {
        let names = match self.host.read_file(&path, MOST_READ) {
            Ok(content) => content
                .split(|byte| byte.is_ascii_whitespace())
                .any(|word| left.contains(word)),
            Err(HostError::FileTooLarge { .. }) => true,
            Err(error) if error.is_not_found() => false,
            Err(error) => return Err(error.into()),
        };
        if names {
            files.push(path);
        }
        Ok(())
    }
}

/// What a directory has. One that is not there has nothing.
pub(super) fn entries_of(listing: Result<Listing, HostError>) -> Result<Vec<DirEntry>, StoreError> {
    match listing {
        Ok(listing) => Ok(listing.entries),
        Err(error) if error.is_not_found() => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn lines(printed: &[u8]) -> impl Iterator<Item = &[u8]> {
    printed
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
}
