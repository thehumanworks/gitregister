//! The selection: what goes to a remote, and what is held back and why (ARCHITECTURE section 5.5, step 5).

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Standing;
use super::push::tree_of;
use super::view::{View, has_unknown_format, known, pair_of};
use super::{Level, States};
use crate::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use crate::ledger::{Ledger, MergeError, SessionState, Stored};
use crate::record::{Body, EnvelopeKey, Record, SessionEntry};

/// The snapshots that a place holds, by session.
pub type Snapshots = BTreeMap<SessionId, BTreeSet<SnapshotId>>;

/// What the selection depends on.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The local ledger.
    pub local: &'a Ledger,
    /// The remote's ledger, as fetched in this run.
    pub remote: &'a Ledger,
    /// The level of `consent::Standing::Good`.
    pub level: Level,
    /// What the user set for sessions.
    pub states: &'a States,
    /// The answers for the commits of `commits_to_ask`. A commit without one counts as `Local`.
    pub commits: &'a BTreeMap<CommitId, Standing>,
    /// The snapshots whose content is in the store: `Judged::used` of the session trees there.
    pub here: &'a Snapshots,
    /// The snapshots that the session refs of the remote hold.
    pub there: &'a Snapshots,
}

/// The path of a record in a ledger: a class, IDs, and nothing else. Only `select` makes one, from a ledger.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RecordPath(String);

impl RecordPath {
    /// The path.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A snapshot to send.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sending {
    pub session: SessionKey,
    pub snapshot: SnapshotId,
    /// The size of the transcript.
    pub bytes: u64,
    /// How many secrets were redacted in it.
    pub redactions: u64,
}

/// Something that is held back. A session stands for its entries, its tombstones and its content together.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
    /// A link, a void, or a record of unknown format.
    Record(RecordPath),
    /// What the remote lacks of a session, beside links and voids.
    Session(SessionKey),
    /// The content of one snapshot.
    Snapshot(SessionKey, SnapshotId),
}

/// Why something is held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// The user keeps the session private, or a session above it. A tombstone goes all the same to a remote that has a
    /// record of the session.
    Private,
    /// The session, or one above it, did not work in this repository alone, and the user has not allowed it.
    MixedScope,
    /// This many commits that it is about are not published for the remote, and none that is.
    Unpublished(usize),
    /// The session has this many other commits that are only local.
    PendingWork(usize),
    /// The session was purged, or one above it.
    Purged,
    /// A newer version wrote the record, or a record of the session.
    UnknownFormat,
    /// The snapshot has more than one entry, and at least one is false.
    Conflict,
    /// The ref of the session would hold more snapshots than a session tree may, and those with smaller IDs come first.
    OverLimit,
    /// The store does not have the content.
    NoContentHere,
    /// The session has no link that counts and that the remote has or gets.
    NoLinkShared,
}

/// Something held back, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub what: Item,
    pub why: Why,
}

/// What goes to a remote and what does not. It names things by IDs, numbers and fixed words: no part of it can hold
/// text of a transcript, a title or a URL.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Selection {
    /// The records to send, sorted by path.
    pub records: Vec<RecordPath>,
    /// The snapshots to send, sorted by session key, then by ID.
    pub snapshots: Vec<Sending>,
    /// What is held back: records by path, then sessions by key, then snapshots by session key and ID.
    pub held: Vec<Held>,
}

/// Selects what goes to a remote: the records that it lacks and may have, and with the level `All` the content of the
/// snapshots that are current. The rest is held back, each part with one reason.
pub fn select(input: &Input<'_>) -> Selection {
    if input.level == Level::None {
        return Selection::default();
    }
    let known = known(input.local, input.remote);
    let view = View::new(&known, input.remote, input.states);
    let standing = |commit: &CommitId| {
        let answer = input.commits.get(commit).copied();
        answer.unwrap_or(Standing::Local)
    };
    let mut found = Found::default();
    for (_, stored) in input.remote.records_under("") {
        found.present.extend(session_of(stored).cloned());
    }
    let mut lacking: BTreeMap<&SessionKey, Lacking> = BTreeMap::new();
    for (path, stored) in known.records_under("") {
        if input.remote.get(path).is_some() {
            continue;
        }
        let path = RecordPath(path.to_string());
        match stored.known().map(Record::body) {
            Some(Body::Session(entry)) => {
                let of_session = lacking.entry(entry.body().session()).or_default();
                of_session.entries.push(path);
            }
            Some(Body::Tombstone(tombstone)) => {
                let of_session = lacking.entry(tombstone.session()).or_default();
                of_session.tombstones.push(path);
            }
            Some(Body::Link(_) | Body::Void(_)) | None => match may_go(stored, &view, standing) {
                Ok(session) => found.send([path], session),
                Err(why) => found.hold(Item::Record(path), why),
            },
        }
    }
    for state in known.sessions() {
        let gate = view.gate(state.session(), standing);
        let lacking = lacking.remove(state.session()).unwrap_or_default();
        found.session(input, &known, &state, gate, lacking);
    }
    let held = found.held.into_iter();
    Selection {
        records: found.records.into_iter().collect(),
        snapshots: found.snapshots.into_iter().collect(),
        held: held.map(|(what, why)| Held { what, why }).collect(),
    }
}

/// The session of a link or a void that may go, or why the record may not.
fn may_go<'a>(
    stored: &'a Stored,
    view: &View<'_>,
    standing: impl Fn(&CommitId) -> Standing,
) -> Result<&'a SessionKey, Why> {
    let (commit, session) = pair_of(stored).ok_or(Why::UnknownFormat)?;
    view.open(session)?;
    match standing(commit) {
        Standing::Published => Ok(session),
        Standing::Local | Standing::Other => Err(Why::Unpublished(1)),
    }
}

/// The session that a record is about, when the record says it.
fn session_of(stored: &Stored) -> Option<&SessionKey> {
    match stored {
        Stored::Known(record) => Some(match record.body() {
            Body::Link(link) => link.session(),
            Body::Void(void) => void.session(),
            Body::Session(entry) => entry.body().session(),
            Body::Tombstone(tombstone) => tombstone.session(),
        }),
        Stored::Unknown { key, .. } => match key {
            Some(EnvelopeKey::Session(session)) => Some(session),
            Some(EnvelopeKey::Commit(_)) | None => None,
        },
    }
}

/// The entries and tombstones of a session that the remote lacks.
#[derive(Default)]
struct Lacking {
    entries: Vec<RecordPath>,
    tombstones: Vec<RecordPath>,
}

/// The selection while it is made.
#[derive(Default)]
struct Found {
    records: BTreeSet<RecordPath>,
    snapshots: BTreeSet<Sending>,
    held: BTreeMap<Item, Why>,
    /// The sessions that the remote has a record of, or gets one.
    present: BTreeSet<SessionKey>,
}

impl Found {
    fn send(&mut self, paths: impl IntoIterator<Item = RecordPath>, session: &SessionKey) {
        for path in paths {
            self.records.insert(path);
            self.present.insert(session.clone());
        }
    }

    fn hold(&mut self, what: Item, why: Why) {
        self.held.insert(what, why);
    }

    /// Adds the entries, the tombstones and the content of a session, or why they are held back. The links and voids of
    /// all sessions were added before.
    fn session(
        &mut self,
        input: &Input<'_>,
        known: &Ledger,
        state: &SessionState,
        gate: Result<(), Why>,
        lacking: Lacking,
    ) {
        let session = state.session();
        let mut waiting = lacking.entries;
        if gate.is_ok() {
            self.send(waiting.drain(..), session);
        }
        // A tombstone asks for a removal and shares nothing: a remote that has a record of the session knows all that it
        // says. So it goes whatever the gate says, also for a session that is private by now.
        if self.present.contains(session) {
            self.send(lacking.tombstones, session);
        } else {
            waiting.extend(lacking.tombstones);
        }
        let there = input.there.get(session.id());
        let is_missing = |id: &&SnapshotId| {
            input.level == Level::All && !there.is_some_and(|there| there.contains(*id))
        };
        let missing: Vec<&SnapshotId> = state.current().iter().filter(is_missing).collect();
        if waiting.is_empty() && missing.is_empty() {
            return;
        }
        let why = match gate {
            Err(why) => Some(why),
            Ok(()) => has_unknown_format(known, session).then_some(Why::UnknownFormat),
        };
        if let Some(why) = why {
            return self.hold(Item::Session(session.clone()), why);
        }
        let here = input.here.get(session.id());
        let mut candidates: BTreeMap<&SnapshotId, &SessionEntry> = BTreeMap::new();
        for id in missing {
            let is_here = here.is_some_and(|here| here.contains(id));
            let why = match state.entries(id) {
                [entry] if is_here => {
                    candidates.insert(id, entry);
                    continue;
                }
                [_] => Why::NoContentHere,
                _ => Why::Conflict,
            };
            self.hold(Item::Snapshot(session.clone(), id.clone()), why);
        }
        let current = state.current().iter();
        let kept = current.filter(|id| there.is_some_and(|there| there.contains(*id)));
        let tree = tree_of(kept, candidates.keys().copied());
        for (id, entry) in candidates {
            if !tree.contains(id) {
                self.hold(Item::Snapshot(session.clone(), id.clone()), Why::OverLimit);
                continue;
            }
            self.snapshots.insert(Sending {
                session: session.clone(),
                snapshot: id.clone(),
                bytes: entry.body().transcript().bytes(),
                redactions: entry.body().stats().redactions(),
            });
        }
    }
}

/// The ledger of the remote after the selected records were added to it. The error cannot happen to ledgers that were
/// read or built by this crate.
pub fn after(remote: &Ledger, local: &Ledger, selection: &Selection) -> Result<Ledger, MergeError> {
    let mut selected = Ledger::new();
    for path in &selection.records {
        // A record of unknown format has no place in a selection, and none here if it had.
        if let Some(record) = local.get(path.as_str()).and_then(Stored::known) {
            selected.insert(record.clone());
        }
    }
    remote.merge(&selected)
}
