//! What a query answers about commits and sessions, as values (ARCHITECTURE section 5.7).
//!
//! The rules are here, once: which links count, which snapshot is shown, what a purge leaves. Every output is made from
//! these values. What only a store or a transcript can tell, such as a title, is not among them.
//!
//! An answer is about the records given. For a commit it needs those of the commit and of the sessions that it names.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use crate::ledger::{Ledger, LogicalLink, Pair, SessionState, Stored};
use crate::message::Said;
use crate::record::{Body, EnvelopeKey, Manifest, Record, SessionEntry};

/// What the ledger says about a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitAnswer {
    pub commit: CommitId,
    /// By session key.
    pub sessions: Vec<LinkedSession>,
    /// Whether a record about the commit is of a format that this version does not know. The answer may then be
    /// incomplete.
    pub newer_format: bool,
}

/// A session of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedSession {
    pub facts: SessionFacts,
    /// The links that count, by kind, then by origin. None when the pair is withdrawn.
    pub links: Vec<LogicalLink>,
    /// When the pair was withdrawn, if it is: the earliest withdrawal that nobody answered.
    pub withdrawn: Option<Time>,
    /// Every withdrawal of the pair, the oldest first.
    pub withdrawals: Vec<Withdrawal>,
}

/// A person said that a session did not work on a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Withdrawal {
    pub at: Time,
    /// Whether a person linked the pair again afterwards (FORMATS section 3.2).
    pub answered: bool,
}

/// A session that the message of a commit names, and that no link of the commit records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedSession {
    pub key: SessionKey,
    /// Whether the ledger has a SessionEntry of it that this version can read.
    pub has_entry: bool,
}

/// What the ledger says about a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFacts {
    pub key: SessionKey,
    pub standing: Standing,
    /// The session that started this one, when its entries name one: [`SessionState::parent`].
    pub parent: Option<SessionKey>,
    /// Whether a record about the session is of a format that this version does not know.
    pub newer_format: bool,
}

/// What there is to show of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// The ledger has no snapshot of it. It is known by a link, or by a record of a newer format.
    NeverCaptured,
    /// It was removed for good.
    Purged {
        /// The earliest of the tombstones.
        at: Time,
    },
    /// It had snapshots, and each was scrubbed or replaced by one that was.
    NoSnapshot {
        scrubbed: Vec<SnapshotId>,
    },
    Current(Current),
}

/// The current snapshots of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    /// The one that a reader shows (FORMATS section 3.3).
    pub shown: SnapshotId,
    /// The other current ones, sorted.
    pub others: Vec<SnapshotId>,
    /// Those that were scrubbed, sorted.
    pub scrubbed: Vec<SnapshotId>,
    /// The entries of the one that is shown.
    entries: Vec<SessionEntry>,
}

impl Current {
    /// True when more than one snapshot is current.
    pub fn diverged(&self) -> bool {
        !self.others.is_empty()
    }

    /// What the ledger says about the snapshot that is shown. None when it has two entries that disagree: then only the
    /// manifest tells which one is right.
    pub fn entry(&self) -> Option<&SessionEntry> {
        match self.entries.as_slice() {
            [entry] => Some(entry),
            _ => None,
        }
    }

    /// Whether the ledger has the entry that describes this manifest. A reader uses no other manifest.
    pub fn is_described_by(&self, manifest: &Manifest) -> bool {
        self.entries.contains(manifest.entry())
    }
}

/// The sessions to list.
#[derive(Debug, Clone, Copy, Default)]
pub struct Filter<'a> {
    /// Those of this agent.
    pub provider: Option<&'a str>,
    /// Those that are linked to one of these commits. Links to other commits are then not counted.
    pub commits: Option<&'a BTreeSet<CommitId>>,
}

/// A session of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub facts: SessionFacts,
    /// How many commits it is linked to, by links that count.
    pub commits: usize,
    /// How many sessions it started, by [`started_sessions`] of the whole ledger given.
    pub started: u64,
}

/// What the ledger says about a commit. `with_withdrawn` adds the sessions that somebody withdrew from it.
pub fn commit_sessions(ledger: &Ledger, commit: &CommitId, with_withdrawn: bool) -> CommitAnswer {
    let pairs = ledger.pairs_of_commit(commit);
    let mut withdrawals = withdrawals(voids_of(ledger, commit), &pairs);
    let shown = pairs.iter();
    let shown = shown.filter(|pair| !pair.links().is_empty() || with_withdrawn);
    let sessions = shown.map(|pair| {
        let withdrawals = withdrawals.remove(&pair.session()).unwrap_or_default();
        let mut open = withdrawals.iter().filter(|one| !one.answered);
        LinkedSession {
            facts: session_facts(ledger, pair.session()),
            links: pair.links().to_vec(),
            withdrawn: open.next().map(|first| first.at),
            withdrawals,
        }
    });
    CommitAnswer {
        commit: commit.clone(),
        sessions: sessions.collect(),
        newer_format: ledger.has_unknown_format_of_commit(commit),
    }
}

/// The sessions that the message of a commit names and that the commit has no link to that counts, in the order of the
/// message. Those that a person withdrew from the commit are left out. When the message names more than were read, there
/// may be more of them.
pub fn named_sessions(ledger: &Ledger, commit: &CommitId, said: &Said) -> Vec<NamedSession> {
    // A pair that has records has a link that counts or is withdrawn: when each of its voids is answered, a manual link
    // answers them, and that one counts.
    let pairs = ledger.pairs_of_commit(commit);
    let decided: BTreeSet<&SessionKey> = pairs.iter().map(Pair::session).collect();
    let keys = said.sessions.iter().filter(|key| !decided.contains(key));
    let named = keys.map(|key| NamedSession {
        key: key.clone(),
        has_entry: has_entry(ledger, key),
    });
    named.collect()
}

fn has_entry(ledger: &Ledger, session: &SessionKey) -> bool {
    let id = session.id().as_str();
    let fan_out = id.get(..2).unwrap_or_default();
    let directory = format!("sessions/{fan_out}/{id}/");
    let mut records = ledger.records_under(&directory);
    records.any(|(_, stored)| stored.known().is_some())
}

/// How many sessions each session started (REQ-CAPTURE-010): each session is counted once, for its [`SessionState::parent`]. One
/// that started none is not there.
pub fn started_sessions(ledger: &Ledger) -> BTreeMap<SessionKey, u64> {
    count_started(&ledger.sessions())
}

fn count_started(states: &[SessionState]) -> BTreeMap<SessionKey, u64> {
    let mut started: BTreeMap<SessionKey, u64> = BTreeMap::new();
    for parent in states.iter().filter_map(SessionState::parent) {
        let count = started.entry(parent.clone()).or_default();
        *count = count.saturating_add(1);
    }
    started
}

/// What the ledger says about a session, which can be one that it does not know.
pub fn session_facts(ledger: &Ledger, session: &SessionKey) -> SessionFacts {
    facts_of(ledger, session, ledger.session(session))
}

/// The current snapshots of a session with `chosen` as the one to show, or none when that is not a current one.
pub fn showing(ledger: &Ledger, session: &SessionKey, chosen: &SnapshotId) -> Option<Current> {
    let Standing::Current(_) = session_facts(ledger, session).standing else {
        return None;
    };
    let state = ledger.session(session)?;
    let is_current = state.current().contains(chosen);
    is_current.then(|| current(&state, chosen))
}

/// The sessions that a ledger knows by an entry, a tombstone, a link that counts or a record of a newer format, as
/// [`sort_rows`] sorts them.
pub fn session_list(ledger: &Ledger, filter: &Filter<'_>) -> Vec<SessionRow> {
    let mut found: BTreeMap<SessionKey, (Option<SessionState>, usize)> = BTreeMap::new();
    for pair in ledger.pairs() {
        let is_asked_for = filter
            .commits
            .is_none_or(|commits| commits.contains(pair.commit()));
        if is_asked_for && !pair.links().is_empty() {
            let (_, commits) = found.entry(pair.session().clone()).or_default();
            *commits = commits.saturating_add(1);
        }
    }
    let states = ledger.sessions();
    let started = count_started(&states);
    for state in states {
        let key = state.session().clone();
        found.entry(key).or_default().0 = Some(state);
    }
    for (_, stored) in ledger.records_under("") {
        if let Stored::Unknown {
            key: Some(EnvelopeKey::Session(key)),
            ..
        } = stored
        {
            found.entry(key.clone()).or_default();
        }
    }
    let mut rows: Vec<SessionRow> = found
        .into_iter()
        .filter(|(key, _)| filter.provider.is_none_or(|name| name == key.provider()))
        .filter(|(_, (_, commits))| filter.commits.is_none() || *commits > 0)
        .map(|(key, (state, commits))| SessionRow {
            started: started.get(&key).copied().unwrap_or_default(),
            facts: facts_of(ledger, &key, state),
            commits,
        })
        .collect();
    sort_rows(&mut rows);
    rows
}

/// Sorts a list by the end of what is shown, the newest first, then by session key. Those of which nothing is shown come
/// last.
pub fn sort_rows(rows: &mut [SessionRow]) {
    rows.sort_by(|a, b| {
        let place = |row: &SessionRow| Reverse(ended(&row.facts));
        place(a)
            .cmp(&place(b))
            .then_with(|| a.facts.key.cmp(&b.facts.key))
    });
}

/// When a session was purged, or a snapshot of it scrubbed, if that was done: the earliest time that a tombstone says.
pub fn removed_at(
    ledger: &Ledger,
    session: &SessionKey,
    snapshot: Option<&SnapshotId>,
) -> Option<Time> {
    let id = session.id().as_str();
    let directory = format!("tombstones/{}/{id}/", id.get(..2)?);
    let records = ledger.records_under(&directory);
    let tombstones = records.filter_map(|(_, stored)| match stored.known()?.body() {
        Body::Tombstone(tombstone) => Some(tombstone),
        Body::Link(_) | Body::Void(_) | Body::Session(_) => None,
    });
    tombstones
        .filter(|tombstone| tombstone.snapshot() == snapshot)
        .map(|tombstone| tombstone.at())
        .min()
}

fn facts_of(ledger: &Ledger, session: &SessionKey, state: Option<SessionState>) -> SessionFacts {
    SessionFacts {
        key: session.clone(),
        parent: state.as_ref().and_then(SessionState::parent).cloned(),
        standing: standing(ledger, session, state),
        newer_format: ledger.has_unknown_format_of_session(session.id()),
    }
}

fn standing(ledger: &Ledger, session: &SessionKey, state: Option<SessionState>) -> Standing {
    let Some(state) = state else {
        return Standing::NeverCaptured;
    };
    if let Some(at) = removed_at(ledger, session, None) {
        return Standing::Purged { at };
    }
    let Some(shown) = state.shown() else {
        let scrubbed = state.scrubbed().to_vec();
        return Standing::NoSnapshot { scrubbed };
    };
    Standing::Current(current(&state, shown))
}

fn current(state: &SessionState, shown: &SnapshotId) -> Current {
    let others = state.current().iter().filter(|id| *id != shown);
    Current {
        shown: shown.clone(),
        others: others.cloned().collect(),
        scrubbed: state.scrubbed().to_vec(),
        entries: state.entries(shown).to_vec(),
    }
}

/// The end of the snapshot that is shown, as far as the ledger alone tells it.
fn ended(facts: &SessionFacts) -> Option<Time> {
    match &facts.standing {
        Standing::Current(current) => Some(current.entry()?.body().ended()),
        Standing::NeverCaptured | Standing::Purged { .. } | Standing::NoSnapshot { .. } => None,
    }
}

/// The withdrawals of a commit, whichever session they are of.
fn voids_of<'a>(
    ledger: &'a Ledger,
    commit: &CommitId,
) -> impl Iterator<Item = &'a Record> + use<'a> {
    let commit = commit.as_str();
    let fan_out = commit.get(..2).unwrap_or_default();
    let directory = format!("voids/{fan_out}/{commit}/");
    let records = ledger.records_under(&directory);
    let known: Vec<&Record> = records.filter_map(|(_, stored)| stored.known()).collect();
    known.into_iter()
}

/// The withdrawals of each session that `voids` name, by time. `pairs` are those of the same commit, and tell which voids
/// are answered. A commit can have thousands of both, so each void is looked at once.
fn withdrawals<'a>(
    voids: impl Iterator<Item = &'a Record>,
    pairs: &[Pair],
) -> BTreeMap<&'a SessionKey, Vec<Withdrawal>> {
    // An ID is that of a record with its session, so the open ones of all pairs can be one set.
    let open: BTreeSet<&RecordId> = pairs.iter().flat_map(Pair::open_voids).collect();
    let mut found: BTreeMap<&SessionKey, Vec<Withdrawal>> = BTreeMap::new();
    for record in voids {
        if let Body::Void(void) = record.body() {
            found.entry(void.session()).or_default().push(Withdrawal {
                at: void.at(),
                answered: !open.contains(record.id()),
            });
        }
    }
    for withdrawals in found.values_mut() {
        withdrawals.sort_by_key(|one| one.at);
    }
    found
}

#[cfg(test)]
mod tests;
