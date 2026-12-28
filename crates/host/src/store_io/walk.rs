//! Going through trees of any size and with any damage, a part at a time. `git ls-tree -r` would be one command, but it
//! stops at the first tree that is missing, does not say which one that is, and never ends for a few trees that are made
//! to contain each other thousands of times.

use std::collections::BTreeMap;

use register_core::ids::CommitId;
use register_core::verify::Lost;

use super::objects::{MODE_TREE, Object, read_tree, tree_of};
use super::refs::damaged;
use super::{Damage, ObjectKind, Store, StoreError};
use crate::Host;

/// The most directories that are read at once.
const DIRECTORIES: usize = 65_536;

/// The most bytes of tree objects that are read at once. What is made of them takes several times as much room.
const BYTES: u64 = 16 * 1024 * 1024;

/// The most bytes of a commit that are read. One of the ledger or of a session has a few hundred.
pub(super) const COMMIT_BYTES: u64 = 1024 * 1024;

/// A commit whose tree is there.
#[derive(Debug, Clone)]
pub(super) struct Top {
    /// The content of the commit.
    pub(super) text: Vec<u8>,
    pub(super) tree: Object,
}

impl<H: Host> Store<'_, H> {
    /// Each of the commits with its tree, or what is wrong with it. Git could find the tree by its name, but it ends at the
    /// first commit or tree that is damaged.
    pub(super) fn tops(
        &mut self,
        commits: &[&CommitId],
    ) -> Result<Vec<Result<Top, StoreError>>, StoreError> {
        let ids: Vec<String> = commits.iter().map(|id| id.as_str().to_string()).collect();
        let found = self.measure(&ids)?;
        let is_read =
            |object: &Object| object.kind == ObjectKind::Commit && object.size <= COMMIT_BYTES;
        let readable: Vec<Object> = found
            .iter()
            .flatten()
            .filter(|one| is_read(one))
            .cloned()
            .collect();
        let mut texts = Vec::with_capacity(readable.len());
        self.each(&readable, &mut |_, content| {
            texts.push(content.map(<[u8]>::to_vec))
        })?;
        let mut texts = texts.into_iter();
        let texts = found.iter().zip(commits).map(|(object, commit)| {
            let id = commit.as_str();
            let damage = match object {
                None => Damage::Missing,
                Some(object) if is_read(object) => {
                    let text = texts.next().flatten();
                    return text.ok_or(damaged(id, None, Damage::Missing));
                }
                Some(object) if object.kind == ObjectKind::Commit => {
                    let (commit, limit) = ((*commit).clone(), COMMIT_BYTES);
                    return Err(StoreError::TooLarge { commit, limit });
                }
                Some(object) => Damage::Kind {
                    found: object.kind,
                    expected: ObjectKind::Commit,
                },
            };
            Err(damaged(id, None, damage))
        });
        let texts: Vec<Result<Vec<u8>, StoreError>> = texts.collect();

        let trees = texts.iter().map(|text| tree_in(text.as_ref().ok()?));
        let trees: Vec<Option<String>> = trees.collect();
        let ids: Vec<String> = trees.iter().flatten().cloned().collect();
        let mut found = self.measure(&ids)?.into_iter();
        let tops = texts
            .into_iter()
            .zip(trees)
            .zip(commits)
            .map(|((text, id), commit)| {
                let text = text?;
                let object = id.and_then(|_| found.next().flatten());
                let tree = object.filter(|object| object.kind == ObjectKind::Tree);
                let tree = tree.ok_or(damaged(&tree_of(commit), None, Damage::Missing))?;
                Ok(Top { text, tree })
            });
        Ok(tops.collect())
    }
}

/// The ID of the tree, which the first line of a commit names.
fn tree_in(text: &[u8]) -> Option<String> {
    let line = text.split(|byte| *byte == b'\n').next()?;
    let id = std::str::from_utf8(line.strip_prefix(b"tree ")?).ok()?;
    // An ID, and not another name that Git would look up.
    Some(CommitId::new(id)?.as_str().to_string())
}

/// Something in a tree. `root` is the number of the tree that it is in.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) root: usize,
    pub(super) path: Vec<u8>,
    pub(super) mode: u32,
    pub(super) id: String,
    /// Whether the earlier tree had the same thing at this path, for a walk that compares with one.
    pub(super) is_unchanged: bool,
}

/// What decides where a walk goes.
pub(super) trait Visitor {
    /// Whether to go into a directory.
    fn enters(&mut self, directory: &Entry) -> bool;
    /// Takes note of a directory that cannot be read.
    fn lost(&mut self, directory: &Entry, why: Lost);
    /// Takes note of a directory that is the same as in the earlier tree. The walk does not go into it.
    fn unchanged(&mut self, _: &Entry) {}
}

/// A directory that is to be read.
struct Next {
    entry: Entry,
    /// The tree that was there earlier, if this one is compared with one.
    before: Option<String>,
}

/// The directories that are still to be read. The next one is the last.
pub(super) struct Walk(Vec<Next>);

impl Walk {
    /// A walk through these trees, given by their IDs.
    pub(super) fn new(trees: impl DoubleEndedIterator<Item = (usize, String)>) -> Walk {
        let next = |(root, id)| Next {
            entry: top(root, id),
            before: None,
        };
        Walk(trees.rev().map(next).collect())
    }

    /// A walk through what a tree has and an earlier one had not at the same place. A tree is read only when it is not the
    /// same as before. An earlier tree that cannot be read counts as empty, so more is looked at and not less.
    pub(super) fn since(before: String, tree: String) -> Walk {
        Walk(vec![Next {
            entry: top(0, tree),
            before: Some(before),
        }])
    }

    /// Reads the next directories, and gives what is in them and is no directory. None at the end.
    pub(super) fn next<H: Host>(
        &mut self,
        store: &mut Store<'_, H>,
        visitor: &mut impl Visitor,
    ) -> Result<Option<Vec<Entry>>, StoreError> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let mut now = self.0.split_off(self.0.len().saturating_sub(DIRECTORIES));
        now.reverse();
        let ids = now
            .iter()
            .flat_map(|next| [Some(&next.entry.id), next.before.as_ref()]);
        let ids: Vec<String> = ids.flatten().cloned().collect();
        let mut sizes = store.measure(&ids)?.into_iter();
        let mut bytes = 0u64;
        // What is read, in this order: a tree with its directory, and before it the earlier tree, if there is one.
        let mut wanted: Vec<(Option<Entry>, Object)> = Vec::new();
        let mut directories = now.into_iter();
        while let (Some(directory), Some(object)) = (directories.next(), sizes.next()) {
            let is_readable =
                |object: &Object| object.kind == ObjectKind::Tree && object.size <= BYTES;
            let before = directory.before.as_ref().and_then(|_| sizes.next()?);
            let before = before.filter(is_readable);
            let object = match object {
                None => Err(Lost::Missing),
                Some(object) if object.kind != ObjectKind::Tree => Err(Lost::Kind),
                Some(object) if object.size > BYTES => Err(Lost::TooLarge),
                Some(object) => Ok(object),
            };
            match object {
                Ok(object) => {
                    let is_first = bytes == 0;
                    bytes = bytes.saturating_add(object.size);
                    bytes = bytes.saturating_add(before.as_ref().map_or(0, |tree| tree.size));
                    if bytes > BYTES && !is_first {
                        // This one and those after it wait for the next time.
                        self.0.extend(directories.rev());
                        self.0.push(directory);
                        break;
                    }
                    wanted.extend(before.map(|before| (None, before)));
                    wanted.push((Some(directory.entry), object));
                }
                Err(why) => visitor.lost(&directory.entry, why),
            }
        }

        let (directories, objects): (Vec<Option<Entry>>, Vec<Object>) = wanted.into_iter().unzip();
        let mut files = Vec::new();
        let mut below = Vec::new();
        let mut earlier: BTreeMap<Vec<u8>, (u32, String)> = BTreeMap::new();
        store.each(&objects, &mut |number, content| {
            let (Some(directory), Some(tree)) = (directories.get(number), objects.get(number))
            else {
                return;
            };
            let entries = content.and_then(|content| read_tree(tree, content).ok());
            let Some(directory) = directory else {
                let entries = entries.into_iter().flatten();
                earlier = entries
                    .map(|entry| (entry.name, (entry.mode, entry.id)))
                    .collect();
                return;
            };
            let earlier = std::mem::take(&mut earlier);
            let Some(entries) = entries else {
                return visitor.lost(directory, Lost::Missing);
            };
            for entry in entries {
                let before = earlier.get(&entry.name);
                let slash: &[u8] = if directory.path.is_empty() { b"" } else { b"/" };
                let found = Entry {
                    root: directory.root,
                    path: [&directory.path, slash, &entry.name].concat(),
                    is_unchanged: before
                        .is_some_and(|(mode, id)| (*mode, id) == (entry.mode, &entry.id)),
                    mode: entry.mode,
                    id: entry.id,
                };
                if found.mode != MODE_TREE {
                    files.push(found);
                } else if found.is_unchanged {
                    visitor.unchanged(&found);
                } else if visitor.enters(&found) {
                    let before = before.filter(|(mode, _)| *mode == MODE_TREE);
                    below.push(Next {
                        entry: found,
                        before: before.map(|(_, id)| id.clone()),
                    });
                }
            }
        })?;
        self.0.extend(below.into_iter().rev());
        Ok(Some(files))
    }
}

fn top(root: usize, id: String) -> Entry {
    Entry {
        root,
        path: Vec::new(),
        mode: MODE_TREE,
        id,
        is_unchanged: false,
    }
}
