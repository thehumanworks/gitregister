//! The sessions that a clone holds back, in gitregister's comment on a request (ARCHITECTURE section 5.11, "The protocol";
//! DECISIONS D91 and D95): which of their records count, and what of theirs only this clone has, so that it has to go from a
//! comment that is there.

use std::collections::BTreeSet;

use crate::ids::{CommitId, SessionId, SessionKey};
use crate::ledger::{Ledger, Stored};
use crate::record::{Body, Link, SessionEntry};

/// What a clone holds back, and what the remotes have.
#[derive(Debug, Clone, Copy)]
pub struct Holding<'a> {
    /// The sessions that this clone holds back from every remote.
    pub sessions: &'a BTreeSet<SessionId>,
    /// The remotes of which the store has a copy.
    pub remotes: &'a [RemoteCopy],
}

/// What a clone knows of a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCopy {
    /// The store's copy of its ledger, or the part of it that is about the commits and sessions of the request, and about those of
    /// what is held back.
    pub ledger: Ledger,
    /// Whether this clone sends anything there (ARCHITECTURE section 5.5).
    pub is_shared_with: bool,
}

impl Holding<'_> {
    /// Whether another clone can have a record of this clone: a remote has it, or gets it at the next `sync`. A withdrawal and
    /// a tombstone of a session that is held back go to a remote that is shared with and knows what they are about
    /// (ARCHITECTURE section 5.5).
    pub fn counts(&self, path: &str, stored: &Stored) -> bool {
        let is_there = self.ledgers().any(|there| there.get(path).is_some());
        let Some(record) = stored.known() else {
            // What a newer version wrote is never sent by this one.
            return is_there;
        };
        is_there
            || match record.body() {
                Body::Link(link) => !self.holds(link.session()),
                Body::Session(entry) => !self.holds(entry.body().session()),
                Body::Void(void) => {
                    let (commit, session) = (void.commit(), void.session());
                    let has_link = |there| links(there, commit).any(|one| one.session() == session);
                    !self.holds(session) || self.receiving().any(has_link)
                }
                Body::Tombstone(tombstone) => {
                    let session = tombstone.session();
                    let knows = |there| knows(there, session);
                    !self.holds(session) || self.receiving().any(knows)
                }
            }
    }

    fn ledgers(&self) -> impl Iterator<Item = &Ledger> {
        self.remotes.iter().map(|remote| &remote.ledger)
    }

    /// Those of the remotes that get something from this clone.
    fn receiving(&self) -> impl Iterator<Item = &Ledger> {
        let remotes = self.remotes.iter().filter(|one| one.is_shared_with);
        remotes.map(|remote| &remote.ledger)
    }

    fn holds(&self, session: &SessionKey) -> bool {
        self.sessions.contains(session.id())
    }

    /// What this clone has of sessions that are held back and no remote has, of every commit in the ledger. Only this clone can
    /// have shown it. What would look the same as something that a remote has is not among it.
    pub fn alone<'l>(&self, ledger: &'l Ledger) -> Alone<'l> {
        let is_alone = |link: &&Link| {
            let is_same = |other: &Link| {
                (other.session(), other.kind(), other.at())
                    == (link.session(), link.kind(), link.at())
            };
            let has_it = |there| links(there, link.commit()).any(is_same);
            self.holds(link.session()) && !self.ledgers().any(has_it)
        };
        let is_alone_with = |entry: &&SessionEntry| {
            let session = entry.body().session();
            let below = directory("sessions", session.id().as_str());
            let is_same = |other: &SessionEntry| other.snapshot() == entry.snapshot();
            let has_it = |there| entries_under(there, &below).any(is_same);
            self.holds(session) && !self.ledgers().any(has_it)
        };
        Alone {
            links: links_under(ledger, "links/").filter(is_alone).collect(),
            entries: entries_under(ledger, "sessions/")
                .filter(is_alone_with)
                .collect(),
        }
    }
}

/// What only this clone has of the sessions that it holds back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Alone<'l> {
    pub links: Vec<&'l Link>,
    pub entries: Vec<&'l SessionEntry>,
}

/// The links of a commit in a ledger, whether they count or not.
fn links<'l>(ledger: &'l Ledger, commit: &CommitId) -> impl Iterator<Item = &'l Link> {
    links_under(ledger, &directory("links", commit.as_str()))
}

fn links_under<'l>(ledger: &'l Ledger, below: &str) -> impl Iterator<Item = &'l Link> + use<'l> {
    bodies_under(ledger, below)
        .into_iter()
        .filter_map(|body| match body {
            Body::Link(link) => Some(link),
            Body::Void(_) | Body::Session(_) | Body::Tombstone(_) => None,
        })
}

fn entries_under<'l>(
    ledger: &'l Ledger,
    below: &str,
) -> impl Iterator<Item = &'l SessionEntry> + use<'l> {
    bodies_under(ledger, below)
        .into_iter()
        .filter_map(|body| match body {
            Body::Session(entry) => Some(entry),
            Body::Link(_) | Body::Void(_) | Body::Tombstone(_) => None,
        })
}

/// The records of a directory that this version understands.
fn bodies_under<'l>(ledger: &'l Ledger, below: &str) -> Vec<&'l Body> {
    let records = ledger.records_under(below);
    let bodies = records.filter_map(|(_, stored)| Some(stored.known()?.body()));
    bodies.collect()
}

/// Whether a ledger has any record of a session.
fn knows(ledger: &Ledger, session: &SessionKey) -> bool {
    let has_own = |class| {
        let below = directory(class, session.id().as_str());
        ledger.records_under(&below).next().is_some()
    };
    let is_named = |(_, stored): (&str, &Stored)| {
        stored.known().is_some_and(|record| match record.body() {
            Body::Link(link) => link.session() == session,
            Body::Void(void) => void.session() == session,
            Body::Session(_) | Body::Tombstone(_) => false,
        })
    };
    has_own("sessions") || has_own("tombstones") || ledger.records_under("").any(is_named)
}

/// Where the ledger has the records of a class about a commit or a session (FORMATS section 3).
pub(super) fn directory(class: &str, id: &str) -> String {
    format!("{class}/{}/{id}/", id.get(..2).unwrap_or_default())
}
