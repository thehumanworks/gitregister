//! Which session wrote each run of added lines: the rules of `why` for a block of lines, for all runs of a commit at once.

use std::collections::{BTreeMap, BTreeSet};

use crate::json::Json;
use crate::patch::{self, Added};
use crate::written::{Block, Call, Ends, LEAST_BYTES, Wanted};

/// How many bytes are compared for a commit. The runs of a hostile commit in the calls of a hostile transcript would be
/// compared for hours, and an honest one of a hundred files takes a small part of this.
pub const MOST_WORK: u64 = 4 << 30;

/// For each run of each file the session that wrote it, by the number that [`Search::call`] was given.
pub type Writers = Vec<Vec<Option<usize>>>;

/// What has to be asked about the repository, for each file and each session with a call that has lines of it, by their numbers.
/// Each session has its own question, because one has room for few directories: twenty sessions that each worked in a worktree of
/// their own would leave none for the others.
pub type Questions = BTreeMap<(usize, usize), Ends>;

/// The search for the sessions that wrote the added lines of a commit, call by call.
#[derive(Debug, Clone)]
pub struct Search<'s> {
    files: Vec<File<'s>>,
    /// The files by the last part of their paths.
    by_name: BTreeMap<&'s str, Vec<usize>>,
    committed: u64,
    work: u64,
    is_cut_off: bool,
}

#[derive(Debug, Clone)]
struct File<'s> {
    /// None when it is no text. A transcript is text, so no call of one names the file then.
    path: Option<&'s str>,
    runs: Vec<Run<'s>>,
    /// The sessions with a call that has all lines of a run, each with a path by which that call wrote them, and the number that
    /// stands for the two in the runs. A path can be long and stand for many runs.
    places: BTreeMap<(usize, String), usize>,
}

#[derive(Debug, Clone)]
struct Run<'s> {
    added: &'s patch::Run<'s>,
    /// Whether it is long enough to say who wrote it.
    can_tell: bool,
    /// The sessions with a call that has all of the lines, each with the number of a place.
    places: BTreeSet<(usize, usize)>,
    /// Whether a call was not looked at. That one could be of a later session, so nobody is named then.
    is_open: bool,
}

impl<'s> Search<'s> {
    /// A search for the lines that a commit of this time adds to these files.
    pub fn new(files: &'s [Added<'s>], committed: u64) -> Search<'s> {
        let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut searched = Vec::new();
        for (at, file) in files.iter().enumerate() {
            let path = std::str::from_utf8(&file.path).ok();
            if let Some(path) = path {
                by_name.entry(name(path)).or_default().push(at);
            }
            let runs = file.runs.iter().map(|added| Run {
                added,
                can_tell: can_tell(added),
                places: BTreeSet::new(),
                is_open: false,
            });
            searched.push(File {
                path,
                runs: runs.collect(),
                places: BTreeMap::new(),
            });
        }
        Search {
            files: searched,
            by_name,
            committed,
            work: MOST_WORK,
            is_cut_off: false,
        }
    }

    /// The same with another limit than [`MOST_WORK`].
    pub fn with_work(self, most: u64) -> Search<'s> {
        Search { work: most, ..self }
    }

    /// Looks for the runs in a call of a session. Of two sessions that wrote a run, the one with the higher number is named.
    pub fn call(&mut self, session: usize, call: &Call<'_>) {
        let is_late = call.at.is_some_and(|at| at > self.committed);
        let Some(args) = call.args.filter(|_| !is_late && !call.has_failed) else {
            return;
        };
        let mut touched = BTreeSet::new();
        for place in call.files {
            let same = self.by_name.get(name(place)).into_iter().flatten();
            let is_end = |at: &&usize| {
                let path = self.files.get(**at).and_then(|file| file.path);
                path.is_some_and(|path| place.ends_with(path))
            };
            touched.extend(same.filter(is_end).copied());
        }
        if touched.is_empty() {
            return;
        }
        let texts = Texts::of(args);
        for at in touched {
            let Some(file) = self.files.get_mut(at) else {
                continue;
            };
            let Some(path) = file.path else {
                continue;
            };
            for run in file.runs.iter_mut().filter(|run| run.can_tell) {
                let Some(found) = texts.have_start(run.added, &mut self.work) else {
                    run.is_open = true;
                    self.is_cut_off = true;
                    continue;
                };
                if !found {
                    continue;
                }
                let wanted = Wanted {
                    path,
                    block: &Block::of(run.added.lines()),
                    committed: self.committed,
                };
                for place in call.places(&wanted) {
                    let next = file.places.len();
                    let number = file.places.entry((session, place.to_string()));
                    run.places.insert((session, *number.or_insert(next)));
                }
            }
        }
    }

    /// Whether the limit was reached, so that some runs were not looked for in every call.
    pub fn is_cut_off(&self) -> bool {
        self.is_cut_off
    }

    /// What has to be asked about the repository before anybody is named.
    pub fn questions(&self) -> Questions {
        let mut questions = Questions::new();
        for (at, file) in self.files.iter().enumerate() {
            for (session, place) in file.places.keys() {
                let ends = questions.entry((at, *session)).or_default();
                ends.ask(place, file.path.unwrap_or_default());
            }
        }
        questions
    }

    /// Who wrote each run, given the answers to all [`Search::questions`]. Without an answer nobody did.
    pub fn writers(&self, answered: &Questions) -> Writers {
        let files = self.files.iter().enumerate().map(|(at, file)| {
            let is_named = |session: usize, place: &str| {
                let ends = answered.get(&(at, session));
                ends.is_some_and(|ends| ends.name(place, file.path.unwrap_or_default()))
            };
            let places = file.places.iter();
            let named = places.filter(|((session, place), _)| is_named(*session, place));
            let named: BTreeSet<usize> = named.map(|(_, number)| *number).collect();
            let writer = |run: &Run<'_>| {
                let mut places = run.places.iter().rev().filter(|_| !run.is_open);
                let last = places.find(|(_, number)| named.contains(number));
                last.map(|(session, _)| *session)
            };
            file.runs.iter().map(writer).collect()
        });
        files.collect()
    }
}

/// The last part of a path.
fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn add(sum: u64, len: usize) -> u64 {
    sum.saturating_add(u64::try_from(len).unwrap_or(u64::MAX))
}

/// The strings among the arguments of a call.
struct Texts<'j> {
    texts: Vec<&'j str>,
    bytes: u64,
}

impl<'j> Texts<'j> {
    fn of(args: &'j Json) -> Texts<'j> {
        let mut found = Texts {
            texts: Vec::new(),
            bytes: 0,
        };
        let mut left = vec![args];
        while let Some(value) = left.pop() {
            // Each value is looked at for each run, also when it is no text.
            found.bytes = add(found.bytes, 1);
            match value {
                Json::String(text) => {
                    found.bytes = add(found.bytes, text.len());
                    found.texts.push(text);
                }
                Json::Array(items) => left.extend(items),
                Json::Object(members) => left.extend(members.iter().map(|(_, value)| value)),
                Json::Null | Json::Bool(_) | Json::Number(_) => {}
            }
        }
        found
    }

    /// Whether one of these lines is the first one of a run, and the texts are long enough for all of it. None when finding out,
    /// or comparing the run at each such line, would take more work than is left.
    fn have_start(&self, run: &patch::Run<'_>, work: &mut u64) -> Option<bool> {
        *work = work.checked_sub(self.bytes)?;
        let first = without_cr(run.lines().next()?);
        let is_first = |line: &&str| {
            let line = without_cr(line.as_bytes());
            line == first || line.strip_prefix(b"+") == Some(first)
        };
        let lines = self.texts.iter().flat_map(|text| text.split('\n'));
        let count = u64::try_from(lines.filter(is_first).count()).unwrap_or(u64::MAX);
        *work = work.checked_sub(count.saturating_mul(add(0, run.size()).min(self.bytes)))?;
        // Each line but one has a line feed before it.
        let has_room = run.end().saturating_sub(run.start()) <= self.bytes;
        Some(count > 0 && has_room)
    }
}

/// Whether a run is long enough to say who wrote it, by the rule for a block. It has to look at a few lines alone, however long the
/// run is.
fn can_tell(run: &patch::Run<'_>) -> bool {
    let is_blank = |line: &[u8]| line.iter().all(u8::is_ascii_whitespace);
    let lines = run.lines().filter(|line| !is_blank(line));
    Block::of(lines.take(LEAST_BYTES)).can_tell()
}

/// A line without the CR that a line of Windows ends with.
fn without_cr(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\r").unwrap_or(line)
}
