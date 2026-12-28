//! The two hidden lines at the start of gitregister's comment on a request (ARCHITECTURE section 5.11, "The protocol").
//!
//! The first says whose the comment is and never changes, in any version. The second says what the text was made from, so that
//! a run with an older ledger can see that it has nothing newer to say.

use std::collections::BTreeSet;

use register_kernel::limits::MAX_INT;
use register_kernel::sha256;

use super::comments::Listed;
use super::held::{Holding, directory};
use crate::ids::{CommitId, SessionId};
use crate::ledger::{Ledger, Stored};
use crate::record::Body;

/// The first line of every comment that gitregister writes.
pub const FIRST_LINE: &str = "<!-- gitregister:comment -->";

/// The format of the comments that this version writes.
pub const FORMAT: u64 = 1;

/// How many digits stand for a list of commits, and for a text.
const DIGITS: usize = 16;

/// What a text was made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    commits: String,
    records: u64,
}

impl Stamp {
    /// For the commits of a request, in the order of the forge, and what a ledger has about them. Only records that other clones
    /// can have count: a text made from others would stand in the way of every clone that has more to say (DECISIONS D91).
    pub fn new(ledger: &Ledger, commits: &[Listed], holding: &Holding<'_>) -> Stamp {
        let counts = |path: &str, stored: &Stored| holding.counts(path, stored);
        Stamp {
            commits: of_commits(commits),
            records: count(ledger, commits, counts).0,
        }
    }

    /// The number of records.
    pub fn records(&self) -> u64 {
        self.records
    }

    /// Whether both texts were made for the same list of commits.
    pub fn is_for_the_commits_of(&self, other: &Stamp) -> bool {
        self.commits == other.commits
    }

    /// The second line of a comment. `text` is everything after it.
    pub fn line(&self, text: &str) -> String {
        format!(
            "<!-- format={FORMAT} commits={} records={} text={} -->",
            self.commits,
            self.records,
            of_text(text)
        )
    }
}

/// The first digits of the SHA-256 of a text, whatever a forge does to it.
fn of_text(text: &str) -> String {
    digest(plain(text).as_bytes())
}

fn digest(bytes: &[u8]) -> String {
    sha256::hex_digest(bytes).chars().take(DIGITS).collect()
}

/// The first digits of the SHA-256 of the commit IDs, each with a line feed after it.
fn of_commits(commits: &[Listed]) -> String {
    let mut lines = String::new();
    for commit in commits {
        lines.push_str(commit.id.as_str());
        lines.push('\n');
    }
    digest(lines.as_bytes())
}

/// How many of the records about the commits and their sessions count, and which sessions these are. A ledger only grows, and so
/// does this number.
///
/// The sessions are those that such a record of the commits names, and those that the messages name, whether the comment shows
/// them or not: if a withdrawn session did not count, a withdrawal would make the number smaller. One that is named by nothing
/// that counts is not among them: its entry can be at a remote for the sake of another commit, and no other clone would count
/// it here.
pub(super) fn count<'a>(
    ledger: &'a Ledger,
    commits: &'a [Listed],
    counts: impl Fn(&str, &Stored) -> bool,
) -> (u64, BTreeSet<&'a SessionId>) {
    let ids: BTreeSet<&CommitId> = commits.iter().map(|commit| &commit.id).collect();
    let named = commits.iter().flat_map(|commit| &commit.said.sessions);
    let mut sessions: BTreeSet<&SessionId> = named.map(|key| key.id()).collect();
    let mut records: u64 = 0;
    for class in ["links", "voids"] {
        for id in &ids {
            for (path, stored) in ledger.records_under(&directory(class, id.as_str())) {
                if !counts(path, stored) {
                    continue;
                }
                records = records.saturating_add(1);
                sessions.extend(match stored.known().map(|record| record.body()) {
                    Some(Body::Link(link)) => Some(link.session().id()),
                    Some(Body::Void(void)) => Some(void.session().id()),
                    // What a newer version wrote does not say here whose it is.
                    Some(Body::Session(_) | Body::Tombstone(_)) | None => None,
                });
            }
        }
    }
    for class in ["sessions", "tombstones"] {
        for id in &sessions {
            for (path, stored) in ledger.records_under(&directory(class, id.as_str())) {
                records = records.saturating_add(counts(path, stored).into());
            }
        }
    }
    (records, sessions)
}

/// What the second line of a comment says, as far as it can be read. A person can have changed it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mark {
    /// None when the line says none.
    pub format: Option<u64>,
    /// What the text was made from. None when the format is not that of this version, and when the text is not the one that the
    /// line was written for: somebody changed it by hand.
    pub stamp: Option<Stamp>,
}

impl Mark {
    /// Reads the second line of a comment.
    pub fn read(body: &str) -> Mark {
        let (_, below) = body.split_once('\n').unwrap_or_default();
        let (line, text) = below.split_once('\n').unwrap_or((below, ""));
        let line = line.trim_end();
        let members = line.strip_prefix("<!-- format=");
        let members = members.and_then(|rest| rest.strip_suffix(" -->"));
        let Some(members) = members else {
            return Mark::default();
        };
        let (format, rest) = members.split_once(' ').unwrap_or((members, ""));
        let format = number(format);
        let stamp = match format {
            Some(FORMAT) => stamp(rest, text),
            _ => None,
        };
        Mark { format, stamp }
    }

    /// Whether a newer version wrote the comment.
    pub fn is_of_newer_format(&self) -> bool {
        self.format.is_some_and(|format| format > FORMAT)
    }

    /// Whether the text is not one that this version or an older one wrote: a person changed it, or its second line.
    pub fn is_changed(&self) -> bool {
        self.stamp.is_none() && !self.is_of_newer_format()
    }
}

/// `commits=<16 hex digits> records=<n> text=<16 hex digits>`, when the last are those of the text.
fn stamp(members: &str, text: &str) -> Option<Stamp> {
    let (commits, rest) = members.split_once(' ')?;
    let (records, of_this) = rest.split_once(' ')?;
    let commits = commits.strip_prefix("commits=")?;
    let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    if commits.len() != DIGITS || !commits.bytes().all(is_digit) {
        return None;
    }
    if of_this.strip_prefix("text=")? != of_text(text) {
        return None;
    }
    Some(Stamp {
        commits: commits.to_string(),
        records: number(records.strip_prefix("records=")?)?,
    })
}

/// A number of decimal digits alone that a record can hold. `parse` would also take a sign.
pub(super) fn number(digits: &str) -> Option<u64> {
    let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    let number = digits.parse().ok().filter(|_| is_number);
    number.filter(|number| *number <= MAX_INT)
}

/// Whether a comment begins with the first line.
pub fn is_marked(body: &str) -> bool {
    body.split('\n').next().map(str::trim_end) == Some(FIRST_LINE)
}

/// Whether two texts say the same. A forge can store other line ends than it was given, and take white space at the end of a
/// line and line feeds at the end of the text away.
pub fn is_equal(one: &str, other: &str) -> bool {
    plain(one) == plain(other)
}

fn plain(body: &str) -> String {
    let body = body.replace('\r', "");
    let lines: Vec<&str> = body.split('\n').map(str::trim_end).collect();
    lines.join("\n").trim_end().to_string()
}
