//! The transcripts that can be of this repository (ARCHITECTURE section 5.10, "Where it looks"). The adapters say where they can
//! lie, and this module looks there. It opens no file, and names none that lies outside the folders of its agent (section 7.2).

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use register_adapters::{Candidate, Format, Moment, places};
use register_core::ids::Time;
use register_core::scan::Bound;
use register_host::{EntryKind, Host};

use crate::drain::folders::resolved;
use crate::drain::places::{Places, directories};

/// The agents whose transcripts are looked for. The adapters name no place for the others.
const FORMATS: [Format; 2] = [Format::ClaudeCodeJsonl, Format::CodexJsonl];

/// A file that can be a transcript of a session of this repository. Only what is in it can say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub path: String,
    /// The format of the agent in whose folder it lies.
    pub format: Format,
    /// How many bytes it has on the disk.
    pub size: u64,
    /// When it was changed last, in nanoseconds since 1970.
    pub modified: u64,
}

impl Transcript {
    /// Whether something in it can be from the bound on, as far as the time of its last change says. If not, it need not be opened.
    pub fn can_be_within(&self, bound: Bound) -> bool {
        // A time that no record can have is far in the future.
        Time::new(self.modified / 1_000_000_000).is_none_or(|at| bound.takes(at))
    }
}

/// What there is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// By agent and path. A file that has several names is here once. When Codex has compressed a file and the plain one is still
    /// there, both are here.
    pub files: Vec<Transcript>,
    /// How many names lead out of the folders of the agent. They are not looked at any further.
    pub outside: usize,
    /// How many directories and files could not be looked at.
    pub unreadable: usize,
}

/// Looks for the transcripts of the sessions that can have worked in one of these worktrees from the bound on. The bound is only
/// used to choose directories, so files are among them that were changed last before it.
pub fn find(host: &mut impl Host, worktrees: &[String], bound: Bound) -> Found {
    let mut all = Found::default();
    let Some(today) = Moment::from_seconds(host.now() / 1_000_000_000) else {
        return all;
    };
    let mut known = Places::default();
    for format in FORMATS {
        let folders = known.folders.of(host, format).iter();
        // An agent with two folders has them in the same directory.
        let homes: BTreeSet<String> = folders.map(|folder| folder.home.clone()).collect();
        let homes = Vec::from_iter(homes);
        let mut looked = Looked::default();
        for place in places(format, worktrees, &homes, bound, today) {
            looked.at(host, &mut known, format, place);
        }
        all.outside += looked.outside.len();
        all.unreadable += looked.unreadable.len();
        // By where each file really is.
        let mut files: BTreeMap<String, Transcript> = BTreeMap::new();
        for path in looked.files {
            if !known.folders.have(host, format, &path) {
                all.outside += 1;
                continue;
            }
            let found = match host.target_metadata(&path) {
                Ok(found) if found.kind == EntryKind::File => found,
                // It went since it was listed.
                Err(error) if error.is_not_found() => continue,
                Ok(_) | Err(_) => {
                    all.unreadable += 1;
                    continue;
                }
            };
            let real = resolved(host, &path);
            let file = Transcript {
                path,
                format,
                size: found.size,
                modified: found.modified,
            };
            // A link is no good name: it can lead to another file tomorrow.
            if file.path == real {
                files.insert(real, file);
            } else {
                files.entry(real).or_insert(file);
            }
        }
        let mut files = Vec::from_iter(files.into_values());
        files.sort_by(|one, other| one.path.cmp(&other.path));
        all.files.append(&mut files);
    }
    all
}

/// The names at the places of an agent. Several places can have the same.
#[derive(Default)]
struct Looked {
    files: BTreeSet<String>,
    /// Directories that lead out of the folders of the agent.
    outside: BTreeSet<String>,
    /// Directories that could not be listed. Only what is in them is lost.
    unreadable: BTreeSet<String>,
}

impl Looked {
    fn at(&mut self, host: &mut impl Host, known: &mut Places, format: Format, place: Candidate) {
        let Some((file, steps)) = place.names.split_last() else {
            return;
        };
        let mut within = vec![place.directory];
        for step in steps {
            let mut next = Vec::new();
            for directory in within {
                match directories(host, directory.clone(), from_ref(step)) {
                    Ok(found) => next.extend(found),
                    Err(_) => {
                        self.unreadable.insert(directory);
                    }
                }
            }
            within = next;
        }
        for directory in within {
            if !known.folders.have_directory(host, format, &directory) {
                self.outside.insert(directory);
                continue;
            }
            let names = vec![file.clone()];
            let candidate = Candidate {
                directory: directory.clone(),
                names,
            };
            match known.files_of_days(host, candidate) {
                Ok((found, _)) => self.files.extend(found),
                Err(_) => {
                    self.unreadable.insert(directory);
                }
            }
        }
    }
}
