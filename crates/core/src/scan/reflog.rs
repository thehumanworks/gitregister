//! The commits that the reflog of the `HEAD` of a worktree says were made there (ARCHITECTURE section 5.10, "Which commits").

use super::Bound;
use crate::ids::{CommitId, Time};

/// The words with which the message of an entry begins when a command of that name made the commit in the worktree.
const MAKERS: [&[u8]; 3] = [b"commit", b"cherry-pick", b"revert"];

/// What `git commit --amend` writes before the colon.
const AMEND: &[u8] = b"commit (amend)";

/// `git cherry-pick --ff` writes this when it made no commit and went on to one that was there, which anybody can have made.
const NOT_MADE: &[u8] = b"cherry-pick: fast-forward";

/// A commit that was made in the worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub commit: CommitId,
    /// Its committer time. For a commit that was made here Git takes that and the time of the entry from the same clock, or
    /// from the same `GIT_COMMITTER_DATE`.
    pub at: Time,
    pub origin: Origin,
}

/// How a commit was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    New,
    /// It took the place of the commit on which `HEAD` stood before: that of the next older entry. None when the list has no such
    /// entry, or when nothing was changed.
    ///
    /// Git does not print which commit an entry left, and it can have dropped the entry between the two: entries go after a
    /// while, those of commits that no ref reaches sooner. An amend keeps the parents of the commit. So whoever uses the pair
    /// has to see first that its two commits have the same ones.
    Amend(Option<CommitId>),
}

/// What a scan needs of a reflog. No text of a message is kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reflog {
    /// The commits that were made from the bound on, the newest entry first. A commit is here once for each entry.
    pub made: Vec<Made>,
    /// Whether there can be more of them, because as many entries as were asked for do not go back to the bound.
    pub is_cut: bool,
}

impl Reflog {
    /// Reads what `git log -g --format=%H %ct %gs` prints: a line for each entry, the newest first, with the commit that `HEAD`
    /// came to, its committer time and the message. `asked` is the number of entries that Git was asked for at most.
    pub fn parse(printed: &[u8], bound: Bound, asked: usize) -> Reflog {
        let lines = printed.split(|byte| *byte == b'\n');
        let mut entries = lines.filter(|line| !line.is_empty()).map(Entry::read);
        let mut made = Vec::new();
        let mut count: usize = 0;
        // The times of other entries are those of commits that were made anywhere.
        let mut oldest = None;
        let mut next = entries.next();
        while let Some(entry) = next {
            next = entries.next();
            count = count.saturating_add(1);
            let Entry {
                commit: Some(commit),
                at: Some(at),
                message,
            } = entry
            else {
                continue;
            };
            let Some(is_amend) = is_amend(message) else {
                continue;
            };
            oldest = Some(at);
            if !bound.takes(at) {
                continue;
            }
            let before = next.as_ref().and_then(|older| older.commit.clone());
            let origin = match is_amend {
                true => Origin::Amend(before.filter(|before| *before != commit)),
                false => Origin::New,
            };
            made.push(Made { commit, at, origin });
        }
        let is_at_bound = oldest.is_some_and(|at| !bound.takes(at));
        Reflog {
            made,
            is_cut: count >= asked && !is_at_bound,
        }
    }
}

/// A line. What is not where it has to be is none.
struct Entry<'a> {
    commit: Option<CommitId>,
    at: Option<Time>,
    message: &'a [u8],
}

impl Entry<'_> {
    fn read(line: &[u8]) -> Entry<'_> {
        let mut parts = line.splitn(3, |byte| *byte == b' ');
        let mut text = || std::str::from_utf8(parts.next()?).ok();
        let commit = text().and_then(CommitId::new);
        let at = text().and_then(seconds);
        let message = parts.next().unwrap_or_default();
        Entry {
            commit,
            at,
            message,
        }
    }
}

/// A time in digits alone. A number can also be read with a sign before it.
fn seconds(digits: &str) -> Option<Time> {
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
    Time::new(digits.parse().ok().filter(|_| is_number)?)
}

/// Whether the entry is of an amend, or none when its commit was not made here. The command stands before the first colon, alone or
/// with more about it in brackets. The message of a commit without a subject ends with the colon.
fn is_amend(message: &[u8]) -> Option<bool> {
    let end = message.iter().position(|byte| *byte == b':')?;
    let action = message.get(..end)?;
    let is_maker = |maker: &&[u8]| {
        let rest = action.strip_prefix(*maker);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(b" ("))
    };
    let is_made = MAKERS.iter().any(is_maker) && message != NOT_MADE;
    is_made.then_some(action == AMEND)
}
