//! What `git blame --porcelain` prints: the commit, the place and the text of each line of a file (ARCHITECTURE section 5.7,
//! REQ-QUERY-003).
//!
//! The commits, paths and texts in it come from whoever wrote the history, so nothing is assumed of them. There is no limit
//! here but the one that the caller has for the whole answer: a subject or a name can have any length, and the lines that are
//! not needed are passed over whatever they hold. Git says a path once for a commit, and here each path is held once, however
//! many hunks have it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

use crate::ids::CommitId;

/// The lines of a file, or the part of them that was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Blame<'a> {
    /// The runs of lines of one commit, in the order of the file.
    pub hunks: Vec<Hunk>,
    /// The text of each line of these hunks, without its line feed.
    pub lines: Vec<&'a [u8]>,
}

/// Lines that stand together in the file and stood together in the commit that Git blames for them. Numbers are from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// The number of its first line in the file.
    pub start: u64,
    /// How many lines it has.
    pub lines: u64,
    /// The commit. None for lines that are not committed.
    pub commit: Option<CommitId>,
    /// The number of its first line in the file of that commit.
    pub original_start: u64,
    /// The path of that file. Bytes that are not UTF-8 are replaced. Hunks with the same path share it.
    pub original_path: Rc<str>,
}

/// Why an answer cannot be read. A line of it is named by its number, because its text is that of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// The line does not say a commit and the numbers of a line.
    NoPlace { line: u64 },
    /// Its numbers do not follow from those before it.
    NoGroup { line: u64 },
    /// It is not known which file the lines were in.
    NoPath { line: u64 },
    /// The answer ends before its end.
    CutOff,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unreadable::NoPlace { line } => write!(f, "line {line} names no commit and place"),
            Unreadable::NoGroup { line } => write!(
                f,
                "line {line} has numbers that do not follow from those before"
            ),
            Unreadable::NoPath { line } => write!(f, "line {line} comes without a path"),
            Unreadable::CutOff => write!(f, "it ends too early"),
        }
    }
}

/// Reads what Git printed: for each line of the file a line that says where it comes from, then lines about the commit when
/// it is a new one, then a tab and the text.
pub fn parse(printed: &[u8]) -> Result<Blame<'_>, Unreadable> {
    let mut blame = Blame::default();
    // Git repeats the path only for a commit that has more than one.
    let mut paths: BTreeMap<Option<CommitId>, Rc<str>> = BTreeMap::new();
    let mut known: BTreeSet<Rc<str>> = BTreeSet::new();
    let mut group: Option<Group> = None;
    // The place whose text did not come yet.
    let mut open: Option<Place> = None;
    let mut free = 1;
    for (number, line) in (1..).zip(printed.split_inclusive(|byte| *byte == b'\n')) {
        let line = line.strip_suffix(b"\n").ok_or(Unreadable::CutOff)?;
        let Some(place) = &open else {
            let place = Place::read(line).ok_or(Unreadable::NoPlace { line: number })?;
            let next = Group::next(group.as_ref(), &place, free);
            let next = next.ok_or(Unreadable::NoGroup { line: number })?;
            free = next.free;
            group = Some(next);
            open = Some(place);
            continue;
        };
        if let Some(text) = line.strip_prefix(b"\t") {
            if let Some(lines) = place.count {
                let path = paths.get(&place.commit);
                let path = path.ok_or(Unreadable::NoPath { line: number })?;
                blame.add(place, lines, path);
            }
            blame.lines.push(text);
            open = None;
        } else if let Some(path) = line.strip_prefix(b"filename ") {
            let path = read_path(path).ok_or(Unreadable::NoPath { line: number })?;
            let path = match known.get(path.as_str()) {
                Some(path) => Rc::clone(path),
                None => Rc::from(path),
            };
            known.insert(Rc::clone(&path));
            paths.insert(place.commit.clone(), path);
        }
    }
    let is_whole = open.is_none() && group.is_none_or(|group| group.left == 0);
    is_whole.then_some(blame).ok_or(Unreadable::CutOff)
}

impl Blame<'_> {
    /// Adds a group of lines, to the last hunk when they go on from it.
    fn add(&mut self, place: &Place, lines: u64, path: &Rc<str>) {
        if let Some(last) = self.hunks.last_mut()
            && last.commit == place.commit
            // Equal paths are one, and to compare long ones for each hunk would take long.
            && Rc::ptr_eq(&last.original_path, path)
            && last.start.checked_add(last.lines) == Some(place.line)
            && last.original_start.checked_add(last.lines) == Some(place.original)
        {
            last.lines = last.lines.saturating_add(lines);
            return;
        }
        self.hunks.push(Hunk {
            start: place.line,
            lines,
            commit: place.commit.clone(),
            original_start: place.original,
            original_path: Rc::clone(path),
        });
    }
}

/// `<commit> <line there> <line here>`, and in the first line of a group how many lines it has.
struct Place {
    commit: Option<CommitId>,
    original: u64,
    line: u64,
    count: Option<u64>,
}

impl Place {
    fn read(line: &[u8]) -> Option<Place> {
        let mut words = std::str::from_utf8(line).ok()?.split(' ');
        let commit = CommitId::new(words.next()?)?;
        let is_commit = commit.as_str().bytes().any(|digit| digit != b'0');
        let place = Place {
            commit: is_commit.then_some(commit),
            original: number(words.next()?)?,
            line: number(words.next()?)?,
            count: match words.next() {
                Some(count) => Some(number(count)?),
                None => None,
            },
        };
        words.next().is_none().then_some(place)
    }
}

/// A number from 1, in digits alone.
fn number(digits: &str) -> Option<u64> {
    let is_plain = digits.bytes().all(|byte| byte.is_ascii_digit());
    let number = digits.parse().ok()?;
    (is_plain && number > 0).then_some(number)
}

/// The lines that Git gives together, as far as they came.
struct Group {
    commit: Option<CommitId>,
    /// What the next line has to say.
    original: u64,
    line: u64,
    /// How many lines are still to come.
    left: u64,
    /// The first number behind the group.
    free: u64,
}

impl Group {
    /// The group with one more line, or a new one. None when the line is not the next one. `free` is the first number that
    /// no line before had.
    fn next(group: Option<&Group>, place: &Place, free: u64) -> Option<Group> {
        let (left, free) = match (place.count, group) {
            (Some(count), group) => {
                let is_new = group.is_none_or(|group| group.left == 0) && place.line >= free;
                // So that no number of the group is too large.
                place.original.checked_add(count)?;
                (count, place.line.checked_add(count).filter(|_| is_new)?)
            }
            (None, Some(group)) => {
                let is_next = group.commit == place.commit
                    && group.original == place.original
                    && group.line == place.line;
                (group.left, is_next.then_some(group.free)?)
            }
            (None, None) => return None,
        };
        Some(Group {
            commit: place.commit.clone(),
            original: place.original.checked_add(1)?,
            line: place.line.checked_add(1)?,
            left: left.checked_sub(1)?,
            free,
        })
    }
}

/// A path as Git prints it: as it is, or in the quotes of C when it has a special sign.
fn read_path(printed: &[u8]) -> Option<String> {
    let path = match printed.strip_prefix(b"\"") {
        Some(quoted) => unquote(quoted)?,
        None => printed.to_vec(),
    };
    (!path.is_empty()).then(|| String::from_utf8_lossy(&path).into_owned())
}

/// The bytes that stand for others after a backslash.
const ESCAPES: [(u8, u8); 9] = [
    (b'a', 0x07),
    (b'b', 0x08),
    (b't', b'\t'),
    (b'n', b'\n'),
    (b'v', 0x0b),
    (b'f', 0x0c),
    (b'r', b'\r'),
    (b'"', b'"'),
    (b'\\', b'\\'),
];

/// What stands before the closing quote, which has to be the end.
fn unquote(quoted: &[u8]) -> Option<Vec<u8>> {
    let mut path = Vec::new();
    let mut bytes = quoted.iter().copied();
    while let Some(byte) = bytes.next() {
        path.push(match byte {
            b'"' => return bytes.next().is_none().then_some(path),
            b'\\' => match bytes.next()? {
                high @ b'0'..=b'3' => {
                    let digits = [high, bytes.next()?, bytes.next()?];
                    u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 8).ok()?
                }
                sign => ESCAPES.iter().find(|(of, _)| *of == sign)?.1,
            },
            byte => byte,
        });
    }
    None
}
