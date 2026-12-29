//! Files that have the name of a single object and are none (ARCHITECTURE section 5.1, "Leftovers"; DECISIONS D96, point 7).
//!
//! Beside one a `git gc` of Git 2.56 can end with an error, and no Git writes a blob or a tree again whose name it has. Every other
//! damaged copy of what a ref needs a `git gc` puts right by itself.
//!
//! Git says which files these are: shown the single objects alone, it calls their objects missing. Neither the first bytes of a
//! file nor what Git says about its own failure decides anything. Such a file goes only when nothing is lost with it. A drain asks
//! this only when it packs with locks. Without locks only repair on the person's word can retire a fixed name.

use std::collections::BTreeSet;

use super::objects::{CAT_FILE, Object, lines, read_object, unexpected};
use super::{Store, StoreError, failed};
use crate::reader::FACTS;
use crate::store::is_fan;
use crate::{EntryKind, Host, ObjectFormat, Repo};

/// What follows the two digits of the directory in a loose object's name.
pub(super) fn is_rest(name: &str, format: ObjectFormat) -> bool {
    let digits = match format {
        ObjectFormat::Sha1 => 38,
        ObjectFormat::Sha256 => 62,
    };
    let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    name.len() == digits && name.bytes().all(is_digit)
}

/// The status of a Git that stops.
const STOPS: i32 = 128;

/// A damaged file of a single object that stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damaged {
    /// Where it is in the store.
    pub path: String,
    pub why: Why,
}

/// Why it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It is no object, no pack has that object whole, and a ref needs it, as far as that can be known.
    LastTrace,
    /// Git ended with an error at it, which is no proof of anything.
    GitStops,
    /// This program cannot read it. It can be whole, because Git calls it missing then as well.
    Unopened,
}

/// What became of the files that are no object.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoObjects {
    pub removed: usize,
    pub stay: Vec<Damaged>,
}

/// What Git says about an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Answer {
    Object(Object),
    Missing,
    /// It ended with an error.
    Stops,
}

/// The file of a single object.
struct Single {
    /// Where it is in the store.
    path: String,
    id: String,
}

/// The files in which Git finds no object.
#[derive(Default)]
struct Found {
    empty: Vec<Single>,
    others: Vec<Single>,
    stay: Vec<Damaged>,
}

impl<H: Host> Store<'_, H> {
    /// Removes the files that have the name of a single object and are none, where nothing is lost with them: there is nothing in
    /// the file, a pack has the object whole, or neither a ref nor `HEAD` leads to it. The others stay, and so does each at which
    /// Git ends with an error.
    ///
    /// The caller has the lock, the packs have their indexes, and nothing was read for a plan yet. An error is that Git could not be
    /// asked or that such a file could not be removed. Then the caller must not write.
    pub fn remove_no_objects(&mut self) -> Result<NoObjects, StoreError> {
        let Found {
            empty: mut goes,
            others,
            mut stay,
        } = self.find_no_objects()?;
        let ids: Vec<String> = others.iter().map(|one| one.id.clone()).collect();
        let whole = self.whole_in_packs(&ids)?;
        let (packed, others): (Vec<Single>, Vec<Single>) =
            others.into_iter().partition(|one| whole.contains(&one.id));
        goes.extend(packed);
        if !others.is_empty() {
            let needed = match self.everything_named()? {
                Some(named) => self.reached(&named)?,
                None => None,
            };
            // Where Git cannot follow the refs to the end nobody knows what they need.
            let needed: Option<BTreeSet<String>> = needed.map(|ids| ids.into_iter().collect());
            for one in others {
                match needed.as_ref().is_some_and(|ids| !ids.contains(&one.id)) {
                    true => goes.push(one),
                    false => stay.push(Damaged {
                        path: one.path,
                        why: Why::LastTrace,
                    }),
                }
            }
        }
        for one in &goes {
            self.host.remove_file(&self.path(&one.path))?;
        }
        stay.sort_unstable_by(|one, other| one.path.cmp(&other.path));
        Ok(NoObjects {
            removed: goes.len(),
            stay,
        })
    }

    /// The paths in the store of the files in which Git finds no object, and of those at which it ends with an error. Nothing is
    /// removed.
    pub fn no_objects(&mut self) -> Result<Vec<String>, StoreError> {
        let found = self.find_no_objects()?;
        let files = found.empty.into_iter().chain(found.others);
        let mut paths: Vec<String> = files.map(|one| one.path).collect();
        paths.extend(found.stay.into_iter().map(|one| one.path));
        paths.sort_unstable();
        Ok(paths)
    }

    fn find_no_objects(&mut self) -> Result<Found, StoreError> {
        let mut found = Found::default();
        let singles = self.singles()?;
        let ids: Vec<String> = singles.iter().map(|one| one.id.clone()).collect();
        let answers = self.answers(Repo::Loose, &ids)?;
        for (one, answer) in singles.into_iter().zip(answers) {
            let why = match answer {
                Answer::Object(_) => continue,
                Answer::Stops => Why::GitStops,
                // Git says the same of a file that it may not open, or for which it has no number left.
                Answer::Missing => match self.host.read_start(&self.path(&one.path), 1) {
                    Ok(start) => {
                        match start.is_empty() {
                            true => found.empty.push(one),
                            false => found.others.push(one),
                        }
                        continue;
                    }
                    Err(error) if error.is_not_found() => continue,
                    Err(_) => Why::Unopened,
                },
            };
            found.stay.push(Damaged {
                path: one.path,
                why,
            });
        }
        Ok(found)
    }

    /// Every file that has the place and the name of a single object, whatever is in it.
    fn singles(&mut self) -> Result<Vec<Single>, StoreError> {
        let mut singles = Vec::new();
        let directories = self.host.list_dir(&self.path("objects"))?.entries;
        for directory in directories {
            let first = directory.name;
            if directory.kind != EntryKind::Dir || !is_fan(&first) {
                continue;
            }
            let files = match self.host.list_dir(&self.path(&format!("objects/{first}"))) {
                Ok(listing) => listing.entries,
                Err(error) if error.is_not_found() => continue,
                Err(error) => return Err(error.into()),
            };
            for file in files {
                if file.kind == EntryKind::File && is_rest(&file.name, self.object_format) {
                    singles.push(Single {
                        path: format!("objects/{first}/{}", file.name),
                        id: format!("{first}{}", file.name),
                    });
                }
            }
        }
        Ok(singles)
    }

    /// Those of the objects that a pack of the store has, each read to its end. No single object helps, and no other repository.
    pub fn whole_in_packs(&mut self, ids: &[String]) -> Result<BTreeSet<String>, StoreError> {
        let answers = self.answers(Repo::Packs, ids)?;
        let objects: Vec<Object> = answers
            .into_iter()
            .filter_map(|answer| match answer {
                Answer::Object(object) => Some(object),
                Answer::Missing | Answer::Stops => None,
            })
            .collect();
        let mut whole = BTreeSet::new();
        self.each_of(Repo::Packs, &objects, &mut |number, content| {
            if let Some(object) = objects.get(number).filter(|_| content.is_some()) {
                whole.insert(object.id.clone());
            }
        })?;
        Ok(whole)
    }

    /// What Git says about each of these objects in this part of the store. It answers for every name before the one at which it
    /// ends, so the number of its answers says which that is, and it is asked again for those after it.
    ///
    /// Each time it is asked first for an object that nobody has. Without that answer it did not get as far as the objects.
    pub(super) fn answers(
        &mut self,
        repo: Repo,
        ids: &[String],
    ) -> Result<Vec<Answer>, StoreError> {
        let nobody = match self.object_format {
            ObjectFormat::Sha1 => "0".repeat(40),
            ObjectFormat::Sha256 => "0".repeat(64),
        };
        let mut answers: Vec<Answer> = Vec::with_capacity(ids.len());
        while let Some(rest) = ids.get(answers.len()..).filter(|rest| !rest.is_empty()) {
            let names: Vec<&str> = [nobody.as_str()]
                .into_iter()
                .chain(rest.iter().map(String::as_str))
                .collect();
            let output = self.host.git(repo, &FACTS, &lines(&names))?;
            let text = std::str::from_utf8(&output.stdout).map_err(|_| unexpected(CAT_FILE))?;
            let mut said = text.split_inclusive('\n').zip(&names);
            let is_missing = |line: &str, name: &str| line.strip_prefix(name) == Some(" missing\n");
            match said.next() {
                Some((line, name)) if is_missing(line, name) => {}
                _ if output.status != 0 => return Err(failed(CAT_FILE, output.status)),
                _ => return Err(unexpected(CAT_FILE)),
            }
            let before = answers.len();
            for (line, name) in said {
                if is_missing(line, name) {
                    answers.push(Answer::Missing);
                    continue;
                }
                let object = line.strip_suffix('\n').and_then(read_object);
                let object = object.filter(|object| object.id == *name);
                answers.push(Answer::Object(object.ok_or(unexpected(CAT_FILE))?));
            }
            let is_all = answers.len() - before == rest.len();
            match output.status {
                0 if is_all => {}
                0 => return Err(unexpected(CAT_FILE)),
                STOPS if !is_all => answers.push(Answer::Stops),
                status => return Err(failed(CAT_FILE, status)),
            }
        }
        Ok(answers)
    }
}
