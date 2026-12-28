//! Asking Git for objects: first their kinds and sizes, then the content of those that are wanted.

use register_core::ids::CommitId;

use super::refs::damaged;
use super::{Damage, ObjectKind, Store, StoreError};
use crate::reader::{CONTENT, FACTS};
use crate::{Host, MAX_OUTPUT_BYTES, Repo};

pub(super) const CAT_FILE: &str = "cat-file";
pub(super) const LS_TREE: &str = "ls-tree";

/// The mode that Git has for a directory.
pub(super) const MODE_TREE: u32 = 0o040000;

/// How many bytes of content one command is asked for, unless one object alone is larger. It is well below what the
/// host takes from a program.
const BYTES_AT_ONCE: u64 = 64 * 1024 * 1024;

/// The most bytes of an object that can be read: an answer of Git, without the line before the content.
pub(super) const MAX_CONTENT: u64 = MAX_OUTPUT_BYTES - 1024;

/// An object that is in the store, before its content is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    pub id: String,
    pub kind: ObjectKind,
    /// How many bytes its content has.
    pub size: u64,
}

/// A file of a tree, before its content is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TreeFile {
    /// The path from the top of the tree. In a tree from a remote it can be anything.
    pub(super) path: Vec<u8>,
    pub(super) mode: u32,
    pub(super) id: String,
    /// The size of the object, or none when it is not a blob or not there.
    pub(super) size: Option<u64>,
}

/// An entry of one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TreeEntry {
    pub(super) name: Vec<u8>,
    pub(super) mode: u32,
    pub(super) id: String,
}

pub(super) fn unexpected(operation: &'static str) -> StoreError {
    StoreError::Unexpected { operation }
}

impl<H: Host> Store<'_, H> {
    /// What each name stands for: an object ID, or the ID of a commit or tree, a colon and a path in it. None for an
    /// object that is not there.
    pub fn measure(&mut self, names: &[String]) -> Result<Vec<Option<Object>>, StoreError> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let printed = self.ask(CAT_FILE, &FACTS, &lines(names))?;
        let text = std::str::from_utf8(&printed).map_err(|_| unexpected(CAT_FILE))?;
        // An entry for a submodule names a commit of another repository, so it is not here either.
        let is_absent = |line: &str| line.ends_with(" missing") || line.ends_with(" submodule");
        let one = |line: &str| match read_object(line) {
            None if !is_absent(line) => Err(unexpected(CAT_FILE)),
            object => Ok(object),
        };
        let found: Vec<Option<Object>> = text.lines().map(one).collect::<Result<_, _>>()?;
        if found.len() != names.len() {
            return Err(unexpected(CAT_FILE));
        }
        Ok(found)
    }

    /// The content of objects whose kind and size were looked at before.
    pub(super) fn load(&mut self, objects: &[Object]) -> Result<Vec<Vec<u8>>, StoreError> {
        let mut contents = Vec::with_capacity(objects.len());
        let mut rest = objects;
        while !rest.is_empty() {
            let (now, later) = rest.split_at(how_many(rest));
            let printed = self.print(now)?;
            for content in contents_in(&printed, now) {
                contents.push(content?.to_vec());
            }
            rest = later;
        }
        Ok(contents)
    }

    /// What Git prints for the content of these objects, all of it at once.
    pub(super) fn print(&mut self, objects: &[Object]) -> Result<Vec<u8>, StoreError> {
        let ids: Vec<&str> = objects.iter().map(|object| object.id.as_str()).collect();
        self.ask(CAT_FILE, &CONTENT, &lines(&ids))
    }

    /// Shows `see` the content of each of the objects, by its number among them, or none for one that Git cannot read. The
    /// store may be damaged at any place, and this goes on after each.
    pub(super) fn each(
        &mut self,
        objects: &[Object],
        see: &mut dyn FnMut(usize, Option<&[u8]>),
    ) -> Result<(), StoreError> {
        self.each_of(Repo::Store, objects, see)
    }

    /// The same for a part of the store alone.
    pub(super) fn each_of(
        &mut self,
        repo: Repo,
        objects: &[Object],
        see: &mut dyn FnMut(usize, Option<&[u8]>),
    ) -> Result<(), StoreError> {
        let mut done = 0;
        while let Some(rest) = objects.get(done..).filter(|rest| !rest.is_empty()) {
            let now = rest.get(..how_many(rest)).unwrap_or(rest);
            let ids: Vec<&str> = now.iter().map(|object| object.id.as_str()).collect();
            let output = self.host.git(repo, &CONTENT, &lines(&ids))?;
            let has_ended_early = output.status != 0;
            let mut printed = output.stdout.as_slice();
            for object in now {
                match read_content(&mut printed, object) {
                    Ok(content) => see(done, Some(content)),
                    Err(StoreError::Damaged { .. }) => see(done, None),
                    // Git stops at an object whose content is damaged. The ones before it were printed whole.
                    Err(_) if has_ended_early => {
                        see(done, None);
                        done += 1;
                        break;
                    }
                    Err(error) => return Err(error),
                }
                done += 1;
            }
        }
        Ok(())
    }

    /// Checks that `commit` is a commit whose tree is there, and gives the commit and the tree.
    pub(super) fn commit_and_tree(
        &mut self,
        commit: &CommitId,
    ) -> Result<(Object, Object), StoreError> {
        let names = [commit.as_str().to_string(), tree_of(commit)];
        let mut found = self.measure(&names)?.into_iter();
        check_commit(commit, found.next().flatten(), found.next().flatten())
    }

    /// Every file below a tree, unless there are more than `limit`.
    pub(super) fn files_below(
        &mut self,
        commit: &CommitId,
        tree: &Object,
        limit: usize,
    ) -> Result<Vec<TreeFile>, StoreError> {
        let args = [LS_TREE, "-r", "-z", "-l", &tree.id];
        let printed = self.ask(LS_TREE, &args, b"")?;
        let mut files = Vec::new();
        for line in listed(&printed, commit, limit) {
            files.push(read_file(line?).ok_or(unexpected(LS_TREE))?);
        }
        Ok(files)
    }
}

/// The lines of a listing of the files below `commit`, and the error in the place of the first beyond `limit`.
pub(super) fn listed<'a>(
    printed: &'a [u8],
    commit: &CommitId,
    limit: usize,
) -> impl Iterator<Item = Result<&'a [u8], StoreError>> {
    let lines = printed
        .split(|byte| *byte == 0)
        .filter(|line| !line.is_empty());
    lines.enumerate().map(move |(number, line)| {
        if number >= limit {
            return Err(StoreError::TooLarge {
                commit: commit.clone(),
                limit: limit as u64,
            });
        }
        Ok(line)
    })
}

/// The name of the tree of a commit.
pub(super) fn tree_of(commit: &CommitId) -> String {
    format!("{}^{{tree}}", commit.as_str())
}

/// The commit and its tree, given what Git found under their names.
pub(super) fn check_commit(
    commit: &CommitId,
    found: Option<Object>,
    tree: Option<Object>,
) -> Result<(Object, Object), StoreError> {
    let id = commit.as_str();
    let expected = ObjectKind::Commit;
    match (found, tree) {
        (None, _) => Err(damaged(id, None, Damage::Missing)),
        (Some(object), _) if object.kind != expected => {
            let found = object.kind;
            Err(damaged(id, None, Damage::Kind { found, expected }))
        }
        (Some(_), None) => Err(damaged(&tree_of(commit), None, Damage::Missing)),
        (Some(object), Some(tree)) => Ok((object, tree)),
    }
}

pub(super) fn lines(names: &[impl AsRef<str>]) -> Vec<u8> {
    let mut lines = String::new();
    for name in names {
        lines.push_str(name.as_ref());
        lines.push('\n');
    }
    lines.into_bytes()
}

/// How many objects from the first one on are read together: at least one.
fn how_many(objects: &[Object]) -> usize {
    let mut bytes = 0u64;
    let fits = |object: &&Object| {
        bytes = bytes.saturating_add(object.size);
        bytes <= BYTES_AT_ONCE
    };
    objects.iter().take_while(fits).count().max(1)
}

/// `<id> <kind> <size>`, or none for a line that says that there is no such object.
pub(super) fn read_object(line: &str) -> Option<Object> {
    let mut parts = line.split(' ');
    let id = parts.next()?.to_string();
    let kind = ObjectKind::parse(parts.next()?)?;
    let size = parts.next()?.parse().ok()?;
    Some(Object { id, kind, size })
}

/// The content of each of `objects` in what `print` gave for them.
pub(super) fn contents_in<'p>(
    mut printed: &'p [u8],
    objects: &[Object],
) -> impl Iterator<Item = Result<&'p [u8], StoreError>> {
    let objects = objects.iter();
    objects.map(move |object| read_content(&mut printed, object))
}

/// The content of `object` at the start of what `cat-file --batch` printed.
fn read_content<'p>(printed: &mut &'p [u8], object: &Object) -> Result<&'p [u8], StoreError> {
    let end = printed.iter().position(|byte| *byte == b'\n');
    let (line, rest) = end
        .and_then(|end| printed.split_at_checked(end))
        .ok_or(unexpected(CAT_FILE))?;
    let line = std::str::from_utf8(line).map_err(|_| unexpected(CAT_FILE))?;
    let Some(found) = read_object(line) else {
        return Err(damaged(&object.id, None, Damage::Missing));
    };
    if found.kind != object.kind {
        let (found, expected) = (found.kind, object.kind);
        let damage = Damage::Kind { found, expected };
        return Err(damaged(&object.id, None, damage));
    }
    let content = usize::try_from(found.size)
        .ok()
        .filter(|_| found == *object)
        .and_then(|size| rest.strip_prefix(b"\n")?.split_at_checked(size));
    let (content, rest) = content.ok_or(unexpected(CAT_FILE))?;
    *printed = rest.strip_prefix(b"\n").ok_or(unexpected(CAT_FILE))?;
    Ok(content)
}

/// `<mode> <kind> <id> <size><tab><path>`, where the size is padded, and a word when there is none.
pub(super) fn read_file(line: &[u8]) -> Option<TreeFile> {
    let tab = line.iter().position(|byte| *byte == b'\t')?;
    let (facts, path) = line.split_at_checked(tab)?;
    let mut facts = std::str::from_utf8(facts).ok()?.split_ascii_whitespace();
    let mode = u32::from_str_radix(facts.next()?, 8).ok()?;
    let _kind = facts.next()?;
    let id = facts.next()?.to_string();
    let size = facts.next()?.parse().ok();
    let path = path.strip_prefix(b"\t")?.to_vec();
    Some(TreeFile {
        path,
        mode,
        id,
        size,
    })
}

/// The entries of a tree object, as Git stores them: `<mode> <name><nul><id>`, where the ID is binary and as long as
/// that of the tree itself.
pub(super) fn read_tree(tree: &Object, mut content: &[u8]) -> Result<Vec<TreeEntry>, StoreError> {
    let id_bytes = tree.id.len() / 2;
    let mut entries = Vec::new();
    while !content.is_empty() {
        let entry = split_entry(content, id_bytes).ok_or(unexpected(CAT_FILE))?;
        entries.push(entry.0);
        content = entry.1;
    }
    Ok(entries)
}

fn split_entry(content: &[u8], id_bytes: usize) -> Option<(TreeEntry, &[u8])> {
    let end = content.iter().position(|byte| *byte == 0)?;
    let (head, rest) = content.split_at_checked(end)?;
    let space = head.iter().position(|byte| *byte == b' ')?;
    let (mode, name) = head.split_at_checked(space)?;
    let (id, rest) = rest.strip_prefix(b"\0")?.split_at_checked(id_bytes)?;
    let entry = TreeEntry {
        name: name.strip_prefix(b" ")?.to_vec(),
        mode: u32::from_str_radix(std::str::from_utf8(mode).ok()?, 8).ok()?,
        id: register_kernel::hex::encode(id),
    };
    Some((entry, rest))
}
