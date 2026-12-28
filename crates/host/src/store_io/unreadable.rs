//! Which of the objects that the refs need cannot be read, and what is left of each (ARCHITECTURE section 5.1, "Leftovers";
//! DECISIONS D96, points 7 and 8). Git's own walk ends at the first of them. This one goes on after each and reads everything to
//! its end, so it is for a store that something is wrong with.

use std::collections::BTreeSet;

use register_core::ids::CommitId;

use super::loose::Answer;
use super::objects::{MAX_CONTENT, Object, read_tree};
use super::pack::PACKS;
use super::unreached::entries_of;
use super::{ObjectKind, Store, StoreError};
use crate::{EntryKind, Host, MAX_OUTPUT_BYTES, Repo};

/// The mode of an entry that names a commit of another repository.
const MODE_OTHER_REPOSITORY: u32 = 0o160000;

/// An object that a ref needs and that Git cannot read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub id: String,
    /// Where the file is in the store that has the name of the single object, if there is one.
    pub file: Option<String>,
    /// Whether Git takes that file for the object until it reads it to its end. A `git gc` stops at any other one.
    pub is_taken: bool,
    /// Where the packs are in the store whose index names it. While one is there Git can take the object for one that the store
    /// has, and then nobody writes it again.
    pub packs: Vec<String>,
}

/// What cannot be read of all that the refs of the store and its `HEAD` lead to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unread {
    /// Whether one of them holds no object ID.
    pub has_broken_ref: bool,
    pub objects: Vec<Unreadable>,
    /// Where the indexes are in the store that Git cannot read. Nobody knows what is in their packs, which can be whole. They are
    /// asked for only when there is an object that cannot be read.
    pub indexes: Vec<String>,
}

impl<H: Host> Store<'_, H> {
    /// Reads everything that the refs of the store and its `HEAD` lead to, and gives what cannot be read. What only such an object
    /// leads to nobody can name.
    ///
    /// Transcripts are nearly all that is there to read. `whole` has the IDs of the blobs that this process has read whole before.
    /// Of those this asks only whether they are there, and it adds each that it reads. So the first call can be made without the
    /// lock of the store, and the second, with the lock, is quick and gives the answer: what a purge took away between the two no
    /// ref leads to any more, and what a writer brought is read then. A blob that is too large to be read at all is passed over
    /// (`SessionManifests::check_size` refuses it).
    pub fn unreadable(&mut self, whole: &mut BTreeSet<String>) -> Result<Unread, StoreError> {
        let (named, has_broken_ref) = self.named()?;
        let mut read = Vec::new();
        let lost = self.go_through(&named, &|id| !whole.contains(id), &mut read);
        // What was read before an error was read all the same.
        whole.extend(read);
        let lost = lost?;
        let mut found = Vec::new();
        for id in lost {
            let file = self.file_of(&id)?;
            found.push((id, file));
        }
        let with_file = found.iter().filter(|(_, file)| file.is_some());
        let with_file: Vec<String> = with_file.map(|(id, _)| id.clone()).collect();
        let answers = self.answers(Repo::Loose, &with_file)?;
        let taken: BTreeSet<&String> = with_file
            .iter()
            .zip(&answers)
            .filter(|(_, answer)| matches!(answer, Answer::Object(_)))
            .map(|(id, _)| id)
            .collect();
        let objects = found.into_iter().map(|(id, file)| Unreadable {
            is_taken: taken.contains(&id),
            id,
            file,
            packs: Vec::new(),
        });
        let mut objects: Vec<Unreadable> = objects.collect();
        let indexes = match objects.is_empty() {
            true => Vec::new(),
            false => self.name_packs(&mut objects)?,
        };
        Ok(Unread {
            has_broken_ref,
            objects,
            indexes,
        })
    }

    /// Those of the `lost` objects, which are known to be unreadable, that this one leads to. No other blob is read.
    pub fn lost_below(
        &mut self,
        id: &CommitId,
        lost: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, StoreError> {
        let found = self.go_through(
            std::slice::from_ref(id),
            &|id| lost.contains(id),
            &mut Vec::new(),
        )?;
        Ok(found.into_iter().filter(|id| lost.contains(id)).collect())
    }

    /// Goes through everything that these objects lead to, and gives the IDs of what cannot be read. The content of a blob is read
    /// only when `has_to_be_read` says so of its ID, and goes into `read` when it is whole.
    fn go_through(
        &mut self,
        from: &[CommitId],
        has_to_be_read: &dyn Fn(&str) -> bool,
        read: &mut Vec<String>,
    ) -> Result<Vec<String>, StoreError> {
        let mut seen = BTreeSet::new();
        let mut lost = Vec::new();
        let mut next = from.iter().map(|id| id.as_str().to_string()).collect();
        loop {
            let mut now: Vec<String> = next;
            now.retain(|id| seen.insert(id.clone()));
            if now.is_empty() {
                return Ok(lost);
            }
            let answers = self.answers(Repo::Store, &now)?;
            let mut objects = Vec::new();
            for (id, answer) in now.into_iter().zip(answers) {
                match answer {
                    Answer::Object(object) => objects.push(object),
                    Answer::Missing | Answer::Stops => lost.push(id),
                }
            }
            objects.retain(|object| {
                let is_blob = object.kind == ObjectKind::Blob;
                !is_blob || (object.size <= MAX_CONTENT && has_to_be_read(&object.id))
            });
            next = Vec::new();
            self.each(&objects, &mut |number, content| {
                let Some(object) = objects.get(number) else {
                    return;
                };
                match content.and_then(|content| leads_to(object, content)) {
                    Some(ids) => {
                        next.extend(ids);
                        if object.kind == ObjectKind::Blob {
                            read.push(object.id.clone());
                        }
                    }
                    None => lost.push(object.id.clone()),
                }
            })?;
        }
    }

    /// Notes for each of the objects which packs name it, and gives the indexes that Git cannot read.
    fn name_packs(&mut self, objects: &mut [Unreadable]) -> Result<Vec<String>, StoreError> {
        let format = format!("--object-format={}", self.object_format.as_str());
        let entries = entries_of(self.host.list_dir(&self.path(PACKS)))?;
        let mut unread = Vec::new();
        for entry in &entries {
            let pack = entry.name.strip_suffix(".idx");
            let pack = pack.map(|pack| format!("{pack}.pack"));
            // Git asks for no index that has no pack.
            let pack = pack.filter(|pack| entries.iter().any(|entry| entry.name == *pack));
            let Some(pack) = pack else { continue };
            let path = format!("{PACKS}/{}", entry.name);
            let index = match self.host.read_file(&self.path(&path), MAX_OUTPUT_BYTES) {
                Err(error) if error.is_not_found() => continue,
                index => index?,
            };
            let output = self.git(&["show-index", &format], &index)?;
            let text = std::str::from_utf8(&output.stdout).ok();
            let Some(text) = text.filter(|_| output.status == 0) else {
                unread.push(path);
                continue;
            };
            // `<offset> <id>`, and more in a newer index.
            let ids = text.lines().filter_map(|line| line.split(' ').nth(1));
            let ids: BTreeSet<&str> = ids.collect();
            let named = objects
                .iter_mut()
                .filter(|one| ids.contains(one.id.as_str()));
            named.for_each(|one| one.packs.push(format!("{PACKS}/{pack}")));
        }
        Ok(unread)
    }

    /// The path in the store of the file that has the name of a single object.
    fn file_of(&mut self, id: &str) -> Result<Option<String>, StoreError> {
        let Some((first, rest)) = id.split_at_checked(2) else {
            return Ok(None);
        };
        let path = format!("objects/{first}/{rest}");
        match self.host.metadata(&self.path(&path)) {
            Ok(found) => Ok((found.kind != EntryKind::Dir).then_some(path)),
            Err(error) if error.is_not_found() => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

/// The IDs in an object of those that belong to it. None for a tree that nobody can read.
fn leads_to(object: &Object, content: &[u8]) -> Option<Vec<String>> {
    let words: &[&[u8]] = match object.kind {
        ObjectKind::Blob => return Some(Vec::new()),
        ObjectKind::Tree => {
            let entries = read_tree(object, content).ok()?.into_iter();
            let entries = entries.filter(|entry| entry.mode != MODE_OTHER_REPOSITORY);
            return Some(entries.map(|entry| entry.id).collect());
        }
        ObjectKind::Commit => &[b"tree ", b"parent "],
        ObjectKind::Tag => &[b"object "],
    };
    let head = content.split(|byte| *byte == b'\n');
    let head = head.take_while(|line| !line.is_empty());
    let ids = head.filter_map(|line| words.iter().find_map(|word| line.strip_prefix(*word)));
    // Anybody can have written it. What is no ID would be asked for as some other name.
    let ids = ids.filter_map(|id| CommitId::new(std::str::from_utf8(id).ok()?));
    Some(ids.map(|id| id.as_str().to_string()).collect())
}
