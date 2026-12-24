//! What `push --porcelain` reports, and what became of a change.

use std::collections::BTreeMap;
use std::fmt;

use super::{Change, RemoteRef, at_tab, shown_url, shown_words, whole_lines};
use crate::ids::CommitId;

/// How a remote took a change of a ref.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// The ref is new.
    Created,
    /// The new commit has the old one among its ancestors.
    Forwarded,
    /// The new commit took the place of another.
    Replaced,
    /// The ref is gone.
    Deleted,
    /// The ref had this commit already.
    AlreadyThere,
}

/// What Git reports about one ref at one URL.
#[derive(Clone, PartialEq, Eq)]
pub enum Answer {
    Taken(Taken),
    /// Git's own words, for a person, with their URLs as [`shown_url`] has them. They come from the remote in part and can
    /// hold anything, so they are escaped before they are shown. Nothing is decided by them.
    NotTaken(String),
}

/// Without the words, which come from outside.
impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Answer::Taken(taken) => f.debug_tuple("Taken").field(taken).finish(),
            Answer::NotTaken(_) => f.write_str("NotTaken(..)"),
        }
    }
}

/// What Git reports about one URL.
#[derive(Clone, PartialEq, Eq)]
pub struct At {
    /// The URL as [`shown_url`] has it, without a user name and a password.
    pub url: String,
    /// The refs of the register that Git has a line about.
    pub refs: BTreeMap<RemoteRef, Answer>,
}

/// Without the URL.
impl fmt::Debug for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("At")
            .field("refs", &self.refs)
            .finish_non_exhaustive()
    }
}

impl At {
    fn has_taken(&self, change: &Change) -> bool {
        matches!(self.refs.get(change.name()), Some(Answer::Taken(_)))
    }
}

/// Why a change was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The ref has another value than the one that was expected. Start again from what the remote has now.
    Moved,
    /// The remote is as it was. When a second try ends like this too, it does not want the change.
    Refused,
}

/// Reads the output of `push --porcelain`, one block for each URL: `To <url>`, then for each ref
/// `<flag><tab><from>:<to><tab><summary>`. A line that is not whole, or that is about another ref, is passed over.
pub fn read_push(output: &[u8]) -> Vec<At> {
    let mut all: Vec<At> = Vec::new();
    for line in whole_lines(output) {
        if let Some(url) = line.strip_prefix(b"To ") {
            all.push(At {
                url: shown_url(&String::from_utf8_lossy(url)),
                refs: BTreeMap::new(),
            });
        } else if let Some((name, answer)) = read_line(line)
            && let Some(at) = all.last_mut()
        {
            // Of two lines about one ref the one that says no counts.
            if matches!(answer, Answer::NotTaken(_)) || !at.refs.contains_key(&name) {
                at.refs.insert(name, answer);
            }
        }
    }
    all
}

fn read_line(line: &[u8]) -> Option<(RemoteRef, Answer)> {
    let (flag, rest) = at_tab(line)?;
    let (refs, summary) = at_tab(rest)?;
    let (_, to) = std::str::from_utf8(refs).ok()?.split_once(':')?;
    let answer = match flag {
        b"*" => Answer::Taken(Taken::Created),
        b" " => Answer::Taken(Taken::Forwarded),
        b"+" => Answer::Taken(Taken::Replaced),
        b"-" => Answer::Taken(Taken::Deleted),
        b"=" => Answer::Taken(Taken::AlreadyThere),
        // `!`, and whatever a later Git may have.
        _ => Answer::NotTaken(shown_words(&String::from_utf8_lossy(summary), &[])),
    };
    Some((RemoteRef::parse(to)?, answer))
}

/// Whether every one of the `urls` that a push goes to took the change. One that Git reports nothing about did not.
pub fn is_taken(change: &Change, report: &[At], urls: usize) -> bool {
    urls > 0 && report.len() == urls && report.iter().all(|at| at.has_taken(change))
}

/// What a look at a ref after a push says that was not taken: `expected` is the value that the push named, and `now` the
/// one that the remote has. None stands for no ref.
pub fn moved_or_refused(expected: Option<&CommitId>, now: Option<&CommitId>) -> Ending {
    if expected == now {
        Ending::Refused
    } else {
        Ending::Moved
    }
}

/// Why a change was not taken at every URL, given what the remote has now.
///
/// A look goes to the URL for fetching alone. When a URL took the change, the new value there is our own doing and not a
/// move: another URL refuses.
pub fn ending(change: &Change, report: &[At], now: Option<&CommitId>) -> Ending {
    let is_ours = report.iter().any(|at| at.has_taken(change));
    let expected = if is_ours && now == change.new_value() {
        change.new_value()
    } else {
        change.expected()
    };
    moved_or_refused(expected, now)
}
