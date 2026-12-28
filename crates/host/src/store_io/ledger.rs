//! Reading the ledger: all of it, or the directories of some commits and sessions.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::sync_channel;
use std::thread::{self, Builder};

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{Content, Files, Leaf, Ledger, MODE_FILE, TreeError, TreeProblem};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{self, FORMAT_PATH, LEDGER_FORMAT, LEDGER_REF, LedgerPath};

use super::objects::{
    CAT_FILE, LS_TREE, MODE_TREE, Object, TreeEntry, TreeFile, check_commit, contents_in, listed,
    read_tree, tree_of, unexpected,
};
use super::refs::damaged;
use super::{Damage, ObjectKind, Store, StoreError};
use crate::{Host, HostError};

/// The class directories that this version knows (FORMATS section 3).
const KNOWN_CLASSES: [&str; 4] = ["links", "sessions", "tombstones", "voids"];

/// How many records Git is asked for at once. They have at most 64 MiB, because one has at most 64 KiB.
const RECORDS_AT_ONCE: usize = 1024;

/// How many answers of Git may wait until they are checked.
const PARTS_WAITING: usize = 2;

/// Some of the records of a ledger. For the commits and sessions that were asked for it answers like the whole ledger;
/// about others it says nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerPart {
    /// The records of those commits and sessions.
    pub ledger: Ledger,
    /// Whether the ledger has a class of records that this version does not know. An answer may then be incomplete
    /// (FORMATS section 3.0).
    pub has_unknown_classes: bool,
}

/// Whether the file `format` of a tree says that it is of a newer version than `ours`, which is the content that this
/// version writes: the same words, and a larger number, however long it is.
pub(super) fn is_newer(found: &[u8], ours: &[u8]) -> bool {
    let words = ours.iter().rposition(|byte| *byte == b' ').unwrap_or(0);
    let version = |bytes: &[u8]| {
        let (start, number) = bytes.strip_suffix(b"\n")?.split_at_checked(words + 1)?;
        let is_number = !number.starts_with(b"0") && number.iter().all(u8::is_ascii_digit);
        let is_one = ours.starts_with(start) && is_number && !number.is_empty();
        is_one.then(|| (number.len(), number.to_vec()))
    };
    match (version(found), version(ours)) {
        (Some(found), Some(ours)) => found > ours,
        _ => false,
    }
}

/// The directories by path that Git found, each with its entries.
type Directories = BTreeMap<String, Vec<TreeEntry>>;

/// How many slashes the path of the directory of one commit or session has: `<class>/<two digits>/<id>`. There are at most
/// 257 directories with fewer in each class.
const SLASHES_OF_ONE: usize = 2;

impl<H: Host> Store<'_, H> {
    /// The commit of the ledger, or none when nothing was recorded yet. Read everything else from this commit, so that
    /// it fits together whatever another process writes meanwhile.
    pub fn ledger_head(&mut self) -> Result<Option<CommitId>, StoreError> {
        self.resolve(LEDGER_REF)
    }

    /// Whether the ledger of a commit says that it is of a newer format than this version knows. That is no damage: a
    /// newer version of the program wrote it, and this one can neither read it nor write to it.
    pub fn is_ledger_newer(&mut self, commit: &CommitId) -> Result<bool, StoreError> {
        let name = at(commit, FORMAT_PATH);
        let bytes = self.ask(CAT_FILE, &[CAT_FILE, "blob", &name], b"")?;
        Ok(is_newer(&bytes, LEDGER_FORMAT))
    }

    /// The whole ledger of a commit.
    pub fn read_ledger(&mut self, commit: &CommitId) -> Result<Ledger, StoreError> {
        let (_, tree) = self.commit_and_tree(commit)?;
        let files = self.files_below(commit, &tree, self.limits.ledger_files)?;
        self.ledger_of(commit, files)
    }

    /// The paths of all files in the ledger of a commit, `format` among them, in the order in which Git has them. Only
    /// names are read, and what is at a path was not looked at: each is one that a record can have, and has a regular
    /// file.
    pub fn ledger_paths(&mut self, commit: &CommitId) -> Result<Vec<String>, StoreError> {
        let printed = self.ask(LS_TREE, &[LS_TREE, "-r", "-z", commit.as_str()], b"")?;
        let mut paths = Vec::new();
        for line in listed(&printed, commit, self.limits.ledger_files) {
            // `<mode> <kind> <id><tab><path>`
            let line = line?;
            let tab = line.iter().position(|byte| *byte == b'\t');
            let (facts, path) = tab
                .and_then(|tab| Some((line.get(..tab)?, line.get(tab + 1..)?)))
                .ok_or(unexpected(LS_TREE))?;
            let text = String::from_utf8_lossy(path);
            let is_record =
                names::parse_record_path(&text).is_some_and(|at| at.class != FORMAT_PATH);
            let problem = if !facts.starts_with(b"100644 blob ") {
                Some(TreeProblem::Mode)
            } else if text.as_bytes() != path || !(is_record || text == FORMAT_PATH) {
                Some(TreeProblem::Shape)
            } else if paths.last().is_some_and(|last| *last == text) {
                Some(TreeProblem::Repeated)
            } else {
                None
            };
            let path = text.into_owned();
            if let Some(problem) = problem {
                let error = TreeError { path, problem };
                let commit = commit.clone();
                return Err(StoreError::Ledger { commit, error });
            }
            paths.push(path);
        }
        Ok(paths)
    }

    /// The part of the ledger of a commit that is about `commits` and `sessions`. It reads the directories on the way
    /// to them and nothing else, so its cost does not follow the size of the ledger.
    pub fn read_ledger_part(
        &mut self,
        commit: &CommitId,
        commits: &[CommitId],
        sessions: &[SessionId],
    ) -> Result<LedgerPart, StoreError> {
        let wanted: BTreeSet<String> = commits
            .iter()
            .flat_map(directories_of_commit)
            .chain(sessions.iter().flat_map(directories_of_session))
            .collect();
        let mut on_the_way = BTreeSet::new();
        for directory in &wanted {
            let ends = directory.match_indices('/').map(|(end, _)| end);
            on_the_way.extend(ends.filter_map(|end| directory.get(..end)));
            on_the_way.insert(directory.as_str());
        }

        let directories = self.read_directories(commit, &on_the_way)?;
        let refuse = |path: &str, problem| {
            let path = path.to_string();
            let error = TreeError { path, problem };
            let commit = commit.clone();
            StoreError::Ledger { commit, error }
        };
        let root = directories.get("").map(Vec::as_slice).unwrap_or_default();
        let has_unknown_classes =
            check_top(root).map_err(|(path, problem)| refuse(&path, problem))?;
        for path in &on_the_way {
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
            let entries = directories.get(parent).into_iter().flatten();
            // A name twice is refused below when it is a record. Two directories of one name cannot both be found by
            // Git, so the second would be overlooked.
            let mut same = entries.filter(|entry| entry.name == name.as_bytes());
            let (first, second) = (same.next(), same.next());
            if second.is_some() {
                return Err(refuse(path, TreeProblem::Repeated));
            }
            match first {
                Some(entry) if entry.mode == MODE_FILE => {
                    return Err(refuse(path, TreeProblem::Shape));
                }
                Some(entry) if entry.mode != MODE_TREE => {
                    return Err(refuse(path, TreeProblem::Mode));
                }
                Some(entry) if !directories.contains_key(*path) => {
                    return Err(damaged(path, Some(&entry.id), Damage::Missing));
                }
                _ => {}
            }
        }

        let format = root
            .iter()
            .filter(|entry| entry.name == FORMAT_PATH.as_bytes());
        let mut found: Vec<(Vec<u8>, &TreeEntry)> =
            format.map(|entry| (entry.name.clone(), entry)).collect();
        for directory in &wanted {
            for entry in directories.get(directory).into_iter().flatten() {
                let path = [directory.as_bytes(), b"/", &entry.name].concat();
                found.push((path, entry));
            }
        }
        if found.len() > self.limits.ledger_files {
            return Err(StoreError::TooLarge {
                commit: commit.clone(),
                limit: self.limits.ledger_files as u64,
            });
        }
        let ids: Vec<String> = found.iter().map(|(_, entry)| entry.id.clone()).collect();
        let sizes = self.measure(&ids)?;
        let files = found.into_iter().zip(sizes).map(|((path, entry), object)| {
            let blob = object.filter(|object| object.kind == ObjectKind::Blob);
            TreeFile {
                path,
                mode: entry.mode,
                id: entry.id.clone(),
                size: blob.map(|blob| blob.size),
            }
        });
        let ledger = self.ledger_of(commit, files.collect())?;
        Ok(LedgerPart {
            ledger,
            has_unknown_classes,
        })
    }

    /// The top directory of a ledger under the name "", and those of `paths` that Git finds. Every path in `paths` comes
    /// with those above it.
    ///
    /// Git is asked in two rounds. The first is for the directories that many commits and sessions share, which are few
    /// however many are wanted. The second is for those of one commit or session, and only for what the first ones list:
    /// one that is not there costs nothing.
    fn read_directories(
        &mut self,
        commit: &CommitId,
        paths: &BTreeSet<&str>,
    ) -> Result<Directories, StoreError> {
        let is_shared = |path: &&str| path.matches('/').count() < SLASHES_OF_ONE;
        let (shared, of_one): (BTreeSet<&str>, BTreeSet<&str>) =
            paths.iter().copied().partition(is_shared);
        let mut names = vec![commit.as_str().to_string(), tree_of(commit)];
        names.extend(shared.iter().map(|path| at(commit, path)));
        let mut found = self.measure(&names)?.into_iter();
        let (_, top) = check_commit(commit, found.next().flatten(), found.next().flatten())?;
        let mut directories = Directories::new();
        let trees = [(String::new(), top)].into_iter();
        let trees = trees.chain(trees_among(&shared, found)).collect();
        let bytes = self.add_directories(commit, trees, 0, &mut directories)?;

        let listed: BTreeSet<&str> = directories
            .iter()
            .flat_map(|(path, entries)| entries.iter().map(move |entry| (path, entry)))
            .filter_map(|(path, entry)| listed_in(&of_one, path, entry))
            .collect();
        // By path and not by the ID in the list: Git does not find every entry of a tree that is not sorted, and one that
        // it does not find is damage.
        let names: Vec<String> = listed.iter().map(|path| at(commit, path)).collect();
        let found = self.measure(&names)?.into_iter();
        let trees = trees_among(&listed, found).collect();
        self.add_directories(commit, trees, bytes, &mut directories)?;
        Ok(directories)
    }

    /// Reads these trees, unless they and the `bytes` that were read before are more than a ledger may have. Gives the
    /// sum.
    fn add_directories(
        &mut self,
        commit: &CommitId,
        trees: Vec<(String, Object)>,
        bytes: u64,
        directories: &mut Directories,
    ) -> Result<u64, StoreError> {
        let sizes = trees.iter().map(|(_, tree)| tree.size);
        let bytes = sizes.fold(bytes, u64::saturating_add);
        self.check_bytes(commit, [bytes].into_iter())?;
        let (paths, trees): (Vec<String>, Vec<Object>) = trees.into_iter().unzip();
        let contents = self.load(&trees)?;
        for ((path, tree), content) in paths.into_iter().zip(&trees).zip(&contents) {
            directories.insert(path, read_tree(tree, content)?);
        }
        Ok(bytes)
    }

    /// The ledger in these files, whose kinds and sizes are known. Only the content of regular files that can be records
    /// is read; the core refuses the others by their mode or size.
    fn ledger_of(&mut self, commit: &CommitId, files: Vec<TreeFile>) -> Result<Ledger, StoreError> {
        let refuse = |error| {
            let commit = commit.clone();
            StoreError::Ledger { commit, error }
        };
        let mut found = Files::with_capacity(files.len());
        let mut paths = Vec::with_capacity(files.len());
        let mut wanted = Vec::with_capacity(files.len());
        for file in &files {
            let path = std::str::from_utf8(&file.path).map_err(|_| {
                let path = String::from_utf8_lossy(&file.path).into_owned();
                let problem = TreeProblem::Shape;
                refuse(TreeError { path, problem })
            })?;
            match readable(path, file, MAX_CANONICAL_BYTES as u64)? {
                Some(blob) => {
                    paths.push(path);
                    wanted.push(blob);
                }
                None => found.add(&Leaf {
                    path,
                    mode: file.mode,
                    content: NOT_READ,
                }),
            }
        }
        self.check_bytes(commit, wanted.iter().map(|blob| blob.size))?;
        if wanted.len() <= RECORDS_AT_ONCE {
            let printed = match wanted.as_slice() {
                [] => Vec::new(),
                wanted => self.print(wanted)?,
            };
            add_records(&mut found, &printed, &wanted, &paths)?;
        } else {
            found = self.add_many(found, &wanted, &paths)?;
        }
        found.ledger().map_err(refuse)
    }

    /// Adds many records. Git takes about as long to print them as the core takes to check them, so another thread checks
    /// them while Git prints the next ones.
    fn add_many(
        &mut self,
        mut files: Files,
        blobs: &[Object],
        paths: &[&str],
    ) -> Result<Files, StoreError> {
        thread::scope(|scope| {
            let (sender, printed) = sync_channel::<(Vec<u8>, &[Object], &[&str])>(PARTS_WAITING);
            let checker = Builder::new()
                .spawn_scoped(scope, move || {
                    for (printed, blobs, paths) in printed {
                        add_records(&mut files, &printed, blobs, paths)?;
                    }
                    Ok(files)
                })
                .map_err(HostError::io("start a thread for", "the ledger"))?;
            let paths = paths.chunks(RECORDS_AT_ONCE);
            let parts = blobs.chunks(RECORDS_AT_ONCE).zip(paths);
            // It owns the sender, so the checker comes to its end when this does.
            let ask = move || {
                for (blobs, paths) in parts {
                    if sender.send((self.print(blobs)?, blobs, paths)).is_err() {
                        break;
                    }
                }
                Ok(())
            };
            let asked: Result<(), StoreError> = ask();
            // The checker ends early only with an error. It has looked at everything that came before a question that
            // failed, so its error is the first one.
            let checked = checker.join().unwrap_or(Err(unexpected(CAT_FILE)));
            checked.and_then(|files| asked.map(|()| files))
        })
    }

    /// Refuses to read more bytes than a ledger may have.
    fn check_bytes(
        &self,
        commit: &CommitId,
        sizes: impl Iterator<Item = u64>,
    ) -> Result<(), StoreError> {
        let limit = self.limits.ledger_bytes;
        if sizes.fold(0, u64::saturating_add) > limit {
            let commit = commit.clone();
            return Err(StoreError::TooLarge { commit, limit });
        }
        Ok(())
    }
}

/// Adds the records at `paths`, whose content is in what Git printed for `blobs`.
fn add_records(
    files: &mut Files,
    printed: &[u8],
    blobs: &[Object],
    paths: &[&str],
) -> Result<(), StoreError> {
    for (path, content) in paths.iter().zip(contents_in(printed, blobs)) {
        files.add(&Leaf {
            path,
            mode: MODE_FILE,
            content: Content::Bytes(content?),
        });
    }
    Ok(())
}

/// Stands for content that was not read. The core refuses such a file by its mode or because it is large.
pub(super) const NOT_READ: Content<'static> = Content::Measured {
    bytes: u64::MAX,
    sha256: "",
};

/// The blob of a file whose content may be read: that of a regular file of at most `limit` bytes. The error is that it
/// is not in the store.
pub(super) fn readable(
    path: &str,
    file: &TreeFile,
    limit: u64,
) -> Result<Option<Object>, StoreError> {
    if file.mode != MODE_FILE {
        return Ok(None);
    }
    let Some(size) = file.size else {
        return Err(damaged(path, Some(&file.id), Damage::Missing));
    };
    Ok((size <= limit).then(|| Object {
        id: file.id.clone(),
        kind: ObjectKind::Blob,
        size,
    }))
}

/// The name of a path in the tree of a commit.
pub(super) fn at(commit: &CommitId, path: &str) -> String {
    format!("{}:{path}", commit.as_str())
}

/// Those of `paths` that Git found and that are directories.
fn trees_among(
    paths: &BTreeSet<&str>,
    found: impl Iterator<Item = Option<Object>>,
) -> impl Iterator<Item = (String, Object)> {
    let found = paths.iter().zip(found);
    found.filter_map(|(path, object)| {
        let tree = object.filter(|object| object.kind == ObjectKind::Tree)?;
        Some((path.to_string(), tree))
    })
}

/// The one of `paths` that `entry` of `directory` has, if any. None for an entry of the top directory: a name with a slash
/// is refused there.
fn listed_in<'p>(paths: &BTreeSet<&'p str>, directory: &str, entry: &TreeEntry) -> Option<&'p str> {
    let name = std::str::from_utf8(&entry.name).ok()?;
    paths.get(format!("{directory}/{name}").as_str()).copied()
}

/// Checks the top directory of a ledger. True when it has a class that this version does not know.
fn check_top(entries: &[TreeEntry]) -> Result<bool, (String, TreeProblem)> {
    let mut has_unknown = false;
    for entry in entries {
        let name = String::from_utf8_lossy(&entry.name).into_owned();
        // A name that is not UTF-8 is no class either.
        let is_directory = entry.mode == MODE_TREE && names::is_class(&name) && name != FORMAT_PATH;
        if is_directory {
            has_unknown |= !KNOWN_CLASSES.contains(&name.as_str());
        } else if !matches!(entry.mode, MODE_FILE | MODE_TREE) {
            return Err((name, TreeProblem::Mode));
        } else if entry.mode == MODE_TREE || name != FORMAT_PATH {
            return Err((name, TreeProblem::Shape));
        }
    }
    Ok(has_unknown)
}

/// Any record ID, for building the path of a directory of records.
const RECORD: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The directory of a path that the kernel built.
fn directory(path: LedgerPath<'_>) -> Option<String> {
    let path = names::ledger_path(path)?;
    path.rsplit_once('/')
        .map(|(directory, _)| directory.to_string())
}

fn directories_of_commit(commit: &CommitId) -> impl Iterator<Item = String> + use<> {
    let (commit, record) = (commit.as_str(), RECORD);
    let link = directory(LedgerPath::Link { commit, record });
    let void = directory(LedgerPath::Void { commit, record });
    link.into_iter().chain(void)
}

fn directories_of_session(session: &SessionId) -> impl Iterator<Item = String> + use<> {
    let (session, record) = (session.as_str(), RECORD);
    let entry = directory(LedgerPath::Session { session, record });
    let tombstone = directory(LedgerPath::Tombstone { session, record });
    entry.into_iter().chain(tombstone)
}
