//! Which tool calls wrote a block of lines, and which sessions can have made them (ARCHITECTURE section 5.7, `why`;
//! REQ-QUERY-004, REQ-CAPTURE-010).
//!
//! That a call wrote lines is read off what its transcript says of it: the file is among those that it wrote, and the lines
//! stand together in one of its arguments. No agent's tools are known by name (DECISIONS D53). Five rules keep the answer from
//! being more certain than that (D74, D79, D84): which file of the commit a path means, which of several files a text is for, what a
//! call takes away, when it was made and whether it failed. The first of them needs the commit, so there are two steps: the
//! [`Call::places`] by which a call would be one that wrote the lines, and [`Ends`], which holds what has to be asked about them
//! and decides with the answer.
//!
//! The arguments are what an agent chose to write, so they can have any shape: they are walked with a list of what is left to
//! see, not by recursion, and each line of them is compared with at most as many lines as the block has.

use std::collections::{BTreeMap, BTreeSet};

use crate::blame::{Blame, Hunk};
use crate::ids::SessionKey;
use crate::json::Json;

/// The fewest bytes that are not blanks with which a block says who wrote it. `}` or `else {` stand in a thousand files.
pub const LEAST_BYTES: usize = 12;

/// How many lines before a short line, and how many after it, are looked at with it.
pub const NEIGHBOURS: usize = 2;

/// How far from a linked session the sessions are looked at: those that it started, those that they started, and once more.
const LEVELS: usize = 3;

/// The names under which editing tools have the text that they take away, in lower case and without underscores.
const OLD_TEXT: [&str; 4] = ["oldstring", "oldstr", "oldtext", "targetcontent"];

/// The member of an argument that says what happened to a file, and the value for one that is gone.
const DELETED: (&str, &str) = ("type", "delete");

/// The most ends of a path that are asked about, and the most bytes of one.
const MOST_ENDS: usize = 64;
const LONGEST_END: usize = 4_096;

/// The most bytes of all the names that are asked about at once, so that they fit on a command line.
const MOST_ASKED: usize = 65_536;

/// What a transcript says of a tool call.
#[derive(Debug, Clone, Copy)]
pub struct Call<'c> {
    /// The files that it wrote.
    pub files: &'c [String],
    /// Its arguments, as they are stored: a secret in them was replaced, so a line that held one is not found.
    pub args: Option<&'c Json>,
    /// When it was made, in seconds since 1970.
    pub at: Option<u64>,
    /// Whether it failed or was stopped.
    pub has_failed: bool,
}

/// The lines whose writer is looked for, in the commit that Git blames for them.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'w> {
    /// The path of the file in that commit, from the top of the repository.
    pub path: &'w str,
    /// How long the block is does not matter here.
    pub block: &'w Block<'w>,
    /// The time of the committer, in seconds since 1970.
    pub committed: u64,
}

/// Lines that stand together in a file, without their line feeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block<'a> {
    lines: Vec<&'a [u8]>,
}

impl<'a> Block<'a> {
    pub fn of(lines: impl IntoIterator<Item = &'a [u8]>) -> Block<'a> {
        Block {
            lines: lines.into_iter().collect(),
        }
    }

    pub fn lines(&self) -> &[&'a [u8]] {
        &self.lines
    }

    /// Whether the block is long enough to tell who wrote it.
    pub fn can_tell(&self) -> bool {
        let bytes = self.lines.iter().copied().flatten();
        let written = bytes.filter(|byte| !byte.is_ascii_whitespace());
        written.take(LEAST_BYTES).count() == LEAST_BYTES
    }
}

/// The block by which the writer of a line is looked for: the line, or when it is too short to tell, the line with its
/// neighbours in the same hunk, which are of the same commit and stood beside it there. The hunk is given too. None when the
/// line is not in the blame.
pub fn line_block<'b, 'a>(blame: &'b Blame<'a>, line: u64) -> Option<(&'b Hunk, Block<'a>)> {
    let mut texts = blame.lines.as_slice();
    for hunk in &blame.hunks {
        let (own, rest) = texts.split_at_checked(usize::try_from(hunk.lines).ok()?)?;
        let at = line.checked_sub(hunk.start);
        let at = at.and_then(|at| usize::try_from(at).ok());
        if let Some((at, text)) = at.and_then(|at| Some((at, own.get(at)?))) {
            let alone = Block::of([*text]);
            if alone.can_tell() {
                return Some((hunk, alone));
            }
            let first = at.saturating_sub(NEIGHBOURS);
            let end = at.saturating_add(NEIGHBOURS);
            let near = own.iter().take(end.saturating_add(1)).skip(first);
            return Some((hunk, Block::of(near.copied())));
        }
        texts = rest;
    }
    None
}

impl<'c> Call<'c> {
    /// The paths of files by which this call wrote the lines, if one of them is that of the file: [`Ends::name`] says that.
    ///
    /// There is none when the call failed or was made after the commit, and none when the lines stand in a text that it took
    /// away. Of a call that wrote several files only what stands below the name of a file is evidence for this file.
    pub fn places(&self, wanted: &Wanted<'_>) -> Vec<&'c str> {
        let is_late = self.at.is_some_and(|at| at > wanted.committed);
        let Some(args) = self.args.filter(|_| !is_late && !self.has_failed) else {
            return Vec::new();
        };
        let files: BTreeSet<&str> = self.files.iter().map(String::as_str).collect();
        let is_place = |file: &&str| longer_ends(file, wanted.path).is_some();
        let places: BTreeSet<&str> = files.iter().copied().filter(is_place).collect();
        if places.is_empty() {
            return Vec::new();
        }
        let only = files.first().copied().filter(|_| files.len() == 1);
        let mut found = BTreeSet::new();
        // The members named by a place that the walk went into, each with the one that it stands below.
        let mut entered: Vec<(&str, Option<usize>)> = Vec::new();
        let mut left = vec![Part {
            value: args,
            is_old: false,
            below: None,
        }];
        while let Some(part) = left.pop() {
            match part.value {
                Json::String(text) => {
                    if !has_lines(text, &wanted.block.lines) {
                        continue;
                    }
                    if part.is_old {
                        return Vec::new();
                    }
                    found.extend(only);
                    let mut below = part.below;
                    while let Some((place, above)) = below.and_then(|at| entered.get(at)) {
                        found.insert(*place);
                        below = *above;
                    }
                }
                Json::Array(items) => left.extend(items.iter().map(|value| Part { value, ..part })),
                Json::Object(members) => {
                    let is_old = part.is_old || is_deleted(members);
                    for (name, value) in members {
                        let mut below = part.below;
                        if let Some(place) = places.get(name.as_str()) {
                            entered.push((place, below));
                            below = entered.len().checked_sub(1);
                        }
                        left.push(Part {
                            value,
                            is_old: is_old || is_old_text(name),
                            below,
                        });
                    }
                }
                Json::Null | Json::Bool(_) | Json::Number(_) => {}
            }
        }
        found.into_iter().collect()
    }
}

/// A part of the arguments that is still to be seen.
#[derive(Clone, Copy)]
struct Part<'j> {
    value: &'j Json,
    /// Whether the call takes it away.
    is_old: bool,
    /// The innermost member named by a place that it stands below.
    below: Option<usize>,
}

/// Whether an object says of a file that it was deleted. What stands in it is what the file held.
fn is_deleted(members: &[(String, Json)]) -> bool {
    let (kind, delete) = DELETED;
    let mut members = members.iter();
    members.any(|(name, value)| name == kind && value.as_str() == Some(delete))
}

/// Whether an argument with this name is the text that a call takes away.
fn is_old_text(name: &str) -> bool {
    let letters = || {
        let letters = name.bytes().filter(|byte| *byte != b'_');
        letters.map(|byte| byte.to_ascii_lowercase())
    };
    OLD_TEXT.iter().any(|old| letters().eq(old.bytes()))
}

/// What a tree of the repository has under a name, when it is no directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InTree {
    File,
    /// A symbolic link.
    Link,
    Submodule,
}

/// What the tree of a commit has, by paths from the top of the repository.
pub type Tree<'t> = BTreeMap<&'t str, InTree>;

/// The files of the repository whose paths end like the one that is looked for, as far as the paths of calls need them.
///
/// Where the repository stood when a session ran is not known, so a path means the file with the longest end of it that the
/// repository has. Which ends those are is asked once for all calls. Until there is an answer, and for an end that was not
/// asked, there is taken to be such a file, because then nothing is claimed.
#[derive(Debug, Clone, Default)]
pub struct Ends {
    /// The ends, and every directory that one of them goes through.
    are_files: BTreeMap<String, bool>,
    bytes: usize,
}

impl Ends {
    /// Adds what has to be known of a path that a call says, unless that is too much with what is there.
    pub fn ask(&mut self, place: &str, path: &str) {
        let mut bytes = self.bytes;
        let mut names = BTreeSet::new();
        for end in longer_ends(place, path).unwrap_or_default() {
            for name in directories(end).chain([end]) {
                if self.are_files.contains_key(name) || !names.insert(name) {
                    continue;
                }
                bytes = bytes.saturating_add(name.len());
                if bytes > MOST_ASKED {
                    return;
                }
            }
        }
        self.bytes = bytes;
        let names = names.into_iter().map(|name| (name.to_string(), true));
        self.are_files.extend(names);
    }

    /// The names to ask about, from the top of the repository. One can begin with any sign.
    pub fn asked(&self) -> impl Iterator<Item = &str> {
        self.are_files.keys().map(String::as_str)
    }

    /// Takes what each of the trees has of these names. A file in one of them is enough, and so is a submodule or a link in the
    /// way: what lies behind it is not known.
    pub fn answer(&mut self, trees: &[Tree<'_>]) {
        for (name, is_file) in &mut self.are_files {
            *is_file = trees.is_empty() || trees.iter().any(|tree| can_be_file(tree, name));
        }
    }

    /// Whether a path that a call says is that of the file with this path in the repository: it ends with it, and there is no
    /// file with a longer end of it.
    pub fn name(&self, place: &str, path: &str) -> bool {
        let is_no_file = |end: &&str| self.are_files.get(*end) == Some(&false);
        longer_ends(place, path).is_some_and(|ends| ends.iter().all(is_no_file))
    }
}

/// Whether a tree has a file with this name, or can have one behind something that it does not look into.
fn can_be_file(tree: &Tree<'_>, name: &str) -> bool {
    let is_closed =
        |directory| matches!(tree.get(directory), Some(InTree::Link | InTree::Submodule));
    matches!(tree.get(name), Some(InTree::File | InTree::Link)) || directories(name).any(is_closed)
}

/// The directories that a path from the top of the repository goes through, the outermost first.
fn directories(name: &str) -> impl Iterator<Item = &str> {
    let ends = name.match_indices('/');
    ends.filter_map(|(at, _)| name.get(..at))
}

/// The ends of a path that begin behind a `/` and are longer than the path of the file, which is an end of it too. None when it
/// is not, when there are too many, or when one is no path that a commit can have.
fn longer_ends<'p>(place: &'p str, path: &str) -> Option<Vec<&'p str>> {
    if place == path {
        return (!path.is_empty()).then(Vec::new);
    }
    let above = place.strip_suffix(path).filter(|_| !path.is_empty())?;
    // Those of a transcript are absolute, and of another one nobody knows what it is relative to.
    let above = above.strip_prefix('/')?;
    if above.is_empty() {
        return Some(Vec::new());
    }
    let directories = above.strip_suffix('/')?;
    let mut ends = Vec::new();
    let mut end = place.strip_prefix('/')?;
    for directory in directories.split('/') {
        let is_plain = !["", ".", ".."].contains(&directory) && !directory.contains('\0');
        if !is_plain || ends.len() >= MOST_ENDS || end.len() > LONGEST_END {
            return None;
        }
        ends.push(end);
        (_, end) = end.split_once('/')?;
    }
    Some(ends)
}

/// Whether the lines stand together in a text, all as they are or all behind a `+`.
fn has_lines(text: &str, lines: &[&[u8]]) -> bool {
    stand_in(text, lines, |given| Some(given))
        || stand_in(text, lines, |given| given.strip_prefix('+'))
}

/// The same for one way to read each line of the text.
fn stand_in(text: &str, lines: &[&[u8]], read: impl Fn(&str) -> Option<&str>) -> bool {
    let is_line = |given: &str, line: &[u8]| {
        read(given).is_some_and(|given| without_cr(given.as_bytes()) == without_cr(line))
    };
    let mut rest = text.split_terminator('\n');
    while !lines.is_empty() {
        let mut here = rest.clone();
        if lines
            .iter()
            .all(|line| here.next().is_some_and(|given| is_line(given, line)))
        {
            return true;
        }
        if rest.next().is_none() {
            return false;
        }
    }
    false
}

/// A line without the CR that a line of Windows ends with.
fn without_cr(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// The sessions in which a writing call is looked for: those that are linked, and as far as [`LEVELS`] goes the ones that they
/// started. `started` has each session that has a parent, with the parent.
pub fn with_started(
    linked: &BTreeSet<SessionKey>,
    started: impl IntoIterator<Item = (SessionKey, SessionKey)>,
) -> BTreeSet<SessionKey> {
    let mut children: BTreeMap<SessionKey, Vec<SessionKey>> = BTreeMap::new();
    for (session, parent) in started {
        children.entry(parent).or_default().push(session);
    }
    let mut found = linked.clone();
    let mut last: Vec<SessionKey> = linked.iter().cloned().collect();
    for _ in 0..LEVELS {
        // Those of a session are taken once, so that sessions that say that they started each other come to an end.
        let next = last.iter().filter_map(|parent| children.remove(parent));
        last = next.flatten().collect();
        last.retain(|session| found.insert(session.clone()));
    }
    found
}
