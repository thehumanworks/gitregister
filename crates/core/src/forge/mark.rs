//! The two hidden lines at the start of gitregister's comment on a request (ARCHITECTURE section 5.11, "The protocol").
//!
//! The first says whose the comment is and never changes, in any version. The second says what the text was made from, so that
//! a run with an older ledger can see that it has nothing newer to say.

use std::collections::BTreeSet;

use register_kernel::limits::MAX_INT;
use register_kernel::sha256;

use super::comments::Listed;
use crate::ids::{CommitId, SessionId};
use crate::ledger::Ledger;
use crate::record::Body;

/// The first line of every comment that gitregister writes.
pub const FIRST_LINE: &str = "<!-- gitregister:comment -->";

/// The format of the comments that this version writes.
pub const FORMAT: u64 = 1;

/// How many digits stand for a list of commits.
const DIGITS: usize = 16;

/// What a text was made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    commits: String,
    records: u64,
}

impl Stamp {
    /// For the commits of a request, in the order of the forge, and what a ledger has about them. `held` are the sessions that
    /// this clone holds back from every remote.
    pub fn new(ledger: &Ledger, commits: &[Listed], held: &BTreeSet<SessionId>) -> Stamp {
        Stamp {
            commits: digest(commits),
            records: count(ledger, commits, held),
        }
    }

    /// The number of records.
    pub fn records(&self) -> u64 {
        self.records
    }

    /// The second line of a comment.
    pub fn line(&self) -> String {
        format!(
            "<!-- format={FORMAT} commits={} records={} -->",
            self.commits, self.records
        )
    }
}

/// The first digits of the SHA-256 of the commit IDs, each with a line feed after it.
fn digest(commits: &[Listed]) -> String {
    let mut lines = String::new();
    for commit in commits {
        lines.push_str(commit.id.as_str());
        lines.push('\n');
    }
    let digest = sha256::hex_digest(lines.as_bytes());
    digest.chars().take(DIGITS).collect()
}

/// How many records there are about the commits and their sessions. A ledger only grows, and so does this number.
///
/// Those of a session that is held back do not count: no other clone can ever have them, and a text made from them would stand
/// in the way of every clone that has more to say (DECISIONS D81).
///
/// The sessions are those that any record of the commits names, and those that the messages name, whether the comment shows
/// them or not: if a withdrawn session did not count, a withdrawal would make the number smaller.
fn count(ledger: &Ledger, commits: &[Listed], held: &BTreeSet<SessionId>) -> u64 {
    let ids: BTreeSet<&CommitId> = commits.iter().map(|commit| &commit.id).collect();
    let named = commits.iter().flat_map(|commit| &commit.said.sessions);
    let mut sessions: BTreeSet<&SessionId> = named.map(|key| key.id()).collect();
    let mut records: u64 = 0;
    for class in ["links", "voids"] {
        for id in &ids {
            for (_, stored) in ledger.records_under(&directory(class, id.as_str())) {
                let session = match stored.known().map(|record| record.body()) {
                    Some(Body::Link(link)) => Some(link.session().id()),
                    Some(Body::Void(void)) => Some(void.session().id()),
                    // What a newer version wrote does not say here whose it is.
                    Some(Body::Session(_) | Body::Tombstone(_)) | None => None,
                };
                if session.is_none_or(|session| !held.contains(session)) {
                    records = records.saturating_add(1);
                }
                sessions.extend(session);
            }
        }
    }
    sessions.retain(|session| !held.contains(session));
    for class in ["sessions", "tombstones"] {
        for id in &sessions {
            for _ in ledger.records_under(&directory(class, id.as_str())) {
                records = records.saturating_add(1);
            }
        }
    }
    records
}

/// Where the ledger has the records of a class about a commit or a session (FORMATS section 3).
fn directory(class: &str, id: &str) -> String {
    format!("{class}/{}/{id}/", id.get(..2).unwrap_or_default())
}

/// What the second line of a comment says, as far as it can be read. A person can have changed it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mark {
    /// None when the line says none.
    pub format: Option<u64>,
    /// What the text was made from. None when the format is not that of this version.
    pub stamp: Option<Stamp>,
}

impl Mark {
    /// Reads the second line of a comment.
    pub fn read(body: &str) -> Mark {
        let line = body.split('\n').nth(1).unwrap_or_default().trim_end();
        let members = line.strip_prefix("<!-- format=");
        let members = members.and_then(|rest| rest.strip_suffix(" -->"));
        let Some(members) = members else {
            return Mark::default();
        };
        let (format, rest) = members.split_once(' ').unwrap_or((members, ""));
        let format = number(format);
        let stamp = match format {
            Some(FORMAT) => stamp(rest),
            _ => None,
        };
        Mark { format, stamp }
    }

    /// Whether a text made from `own` would take something back that is there: the text there is of a newer format, or it was
    /// made for the same commits from more records.
    pub fn is_newer_than(&self, own: &Stamp) -> bool {
        let has_more = |there: &Stamp| there.commits == own.commits && there.records > own.records;
        self.is_of_newer_format() || self.stamp.as_ref().is_some_and(has_more)
    }

    /// Whether a newer version wrote the comment.
    pub fn is_of_newer_format(&self) -> bool {
        self.format.is_some_and(|format| format > FORMAT)
    }
}

/// `commits=<16 hex digits> records=<n>`.
fn stamp(members: &str) -> Option<Stamp> {
    let (commits, records) = members.split_once(' ')?;
    let commits = commits.strip_prefix("commits=")?;
    let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    if commits.len() != DIGITS || !commits.bytes().all(is_digit) {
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
