//! What a purge has to do at the remotes (ARCHITECTURE section 5.6): which of them it visits, what one of them gets, how it
//! ends there, and the state file `purging/<session id>` with what is not finished yet, there and in this clone (FORMATS
//! section 6).
//!
//! What becomes of the ref of a purged session, here and on a remote, is decided where it is for every other session.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::canonical::Value;

use super::file::{self, FileError, Parsed, field, text};
use super::select::session_of;
use super::{RecordPath, Selection};
use crate::event::{EventName, RemoteName};
use crate::ids::{CommitId, SessionKey, SnapshotId, Time};
use crate::ledger::{Ledger, Stored};
use crate::record::{Body, Record};

/// The type of the state file.
const TYPE: &str = "purging";

/// Which command has not finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Purge,
    Scrub,
}

impl Kind {
    /// The word in the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Purge => "purge",
            Kind::Scrub => "scrub",
        }
    }

    fn parse(word: &str) -> Option<Kind> {
        [Kind::Purge, Kind::Scrub]
            .into_iter()
            .find(|kind| kind.as_str() == word)
    }
}

/// Why a remote is not done yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfinished {
    /// The remote did not take a push.
    Refused,
    /// It gave no answer.
    Unreachable,
    /// It moved at each of the tries.
    KeptMoving,
    /// The tombstones have to be signed for it and could not be.
    NotSigned,
    /// A setting, or what the remote has, makes a push unsafe or impossible.
    Unfit,
}

impl Unfinished {
    const ALL: [Unfinished; 5] = [
        Unfinished::Refused,
        Unfinished::Unreachable,
        Unfinished::KeptMoving,
        Unfinished::NotSigned,
        Unfinished::Unfit,
    ];

    /// The word in the file and in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Unfinished::Refused => "refused",
            Unfinished::Unreachable => "unreachable",
            Unfinished::KeptMoving => "kept moving",
            Unfinished::NotSigned => "not signed",
            Unfinished::Unfit => "unfit",
        }
    }

    fn parse(word: &str) -> Option<Unfinished> {
        Unfinished::ALL.into_iter().find(|one| one.as_str() == word)
    }
}

/// How a purge ended at a remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The remote has the tombstones and no ref of the session.
    Done,
    /// Its ledger does not know the session, and it has no ref of it.
    NothingThere,
    /// The user does not want it to be tried any more. What it holds stays there.
    GivenUp,
    Not(Unfinished),
}

impl Ending {
    /// The word for it in every output (FORMATS section 8, `purge`).
    pub fn as_str(self) -> &'static str {
        match self {
            Ending::Done => "done",
            Ending::NothingThere => "nothing there",
            Ending::GivenUp => "given up",
            Ending::Not(why) => why.as_str(),
        }
    }

    /// Whether nothing is left to do there.
    pub fn is_over(self) -> bool {
        !matches!(self, Ending::Not(_))
    }
}

/// Whether the ref of the session goes, given what became of publishing the tombstones. It goes after them, but for a
/// signature that could not be made (DECISIONS D57): to take the content away matters more then.
pub fn deletes_content(tombstones: Result<(), Unfinished>) -> bool {
    matches!(tombstones, Ok(()) | Err(Unfinished::NotSigned))
}

/// Whether a record of the ledger names the session, whatever it says of it.
pub fn knows(session: &SessionKey, ledger: &Ledger) -> bool {
    let mut records = ledger.records_under("");
    records.any(|(_, stored)| session_of(stored) == Some(session))
}

/// The remote as one to visit, when it may hold something of the session: `ledger` is the ledger that the store keeps of it,
/// or none when that cannot be read, and `commit` what the store keeps as its ref of the session.
pub fn waiting(
    session: &SessionKey,
    remote: &RemoteName,
    ledger: Option<&Ledger>,
    commit: Option<CommitId>,
    noted: EventName,
) -> Option<Waiting> {
    let may_hold = commit.is_some() || ledger.is_none_or(|ledger| knows(session, ledger));
    may_hold.then(|| Waiting::new(remote, commit, noted))
}

/// Those of the purged sessions that this ledger names and that it does not say to be purged.
pub fn unburied<'a>(
    purged: &BTreeSet<&'a SessionKey>,
    ledger: &Ledger,
) -> BTreeSet<&'a SessionKey> {
    let mut unburied = BTreeSet::new();
    let mut buried = BTreeSet::new();
    for (_, stored) in ledger.records_under("") {
        let session = session_of(stored).and_then(|session| purged.get(session));
        if let Some(session) = session {
            unburied.insert(*session);
            if let Some(Body::Tombstone(tombstone)) = stored.known().map(Record::body)
                && tombstone.snapshot().is_none()
            {
                buried.insert(*session);
            }
        }
    }
    unburied.retain(|session| !buried.contains(session));
    unburied
}

/// Whether the ledger of a remote has a record about the session that `before` lacks: what the store has as the ledger of the
/// remote, or none when that cannot be read.
pub fn brings(session: &SessionKey, theirs: &Ledger, before: Option<&Ledger>) -> bool {
    let is_new = |path: &str| before.is_none_or(|before| before.get(path).is_none());
    let mut records = theirs.records_under("");
    records.any(|(path, stored)| session_of(stored) == Some(session) && is_new(path))
}

/// The time of the tombstone that removes the whole session, or none when the ledger has none. Several clones can have written
/// one each; the earliest counts, so that every clone names the same.
pub fn purged_at(session: &SessionKey, ledger: &Ledger) -> Option<Time> {
    let records = ledger.records_under("").filter_map(|(_, one)| one.known());
    let times = records.filter_map(|record| match record.body() {
        Body::Tombstone(tombstone)
            if tombstone.session() == session && tombstone.snapshot().is_none() =>
        {
            Some(tombstone.at())
        }
        _ => None,
    });
    times.min()
}

/// What a purge sends to a remote: the tombstones of the session that its ledger lacks, and nothing else.
pub fn selection(session: &SessionKey, local: &Ledger, remote: &Ledger) -> Selection {
    let is_wanted = |stored: &Stored| match stored.known().map(Record::body) {
        Some(Body::Tombstone(tombstone)) => tombstone.session() == session,
        _ => false,
    };
    let records = local.records_under("");
    let records = records.filter(|(path, stored)| is_wanted(stored) && remote.get(path).is_none());
    Selection {
        records: records.map(|(path, _)| RecordPath::of(path)).collect(),
        ..Selection::default()
    }
}

/// A remote where a purge or a scrub is not finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub remote: RemoteName,
    /// New whenever the remote is put into the file and whenever a `sync` notes a push there, so that no entry is ever one that it
    /// was before (DECISIONS D75). None in a file from before that rule, and no entry gets there again.
    pub noted: Option<EventName>,
    /// What the store knew as its ref of the session when this was written, or what a `sync` of this clone sent there since.
    pub commit: Option<CommitId>,
    /// How the last try ended.
    pub last: Option<Unfinished>,
    /// Whether a person ordered the deletion in this clone. Otherwise a tombstone brought it, and only a consent carries it to
    /// the remote.
    pub is_ordered: bool,
}

impl Waiting {
    /// One that nobody has tried yet, and that nobody ordered here.
    pub fn new(remote: &RemoteName, commit: Option<CommitId>, noted: EventName) -> Waiting {
        Waiting {
            remote: remote.clone(),
            noted: Some(noted),
            commit,
            last: None,
            is_ordered: false,
        }
    }
}

/// What the state file of a session says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purging {
    /// None in a file of an earlier version of this format, which was written after the tombstone.
    session: Option<SessionKey>,
    at: Time,
    kind: Kind,
    /// In the order of their names, each once.
    remotes: Vec<Waiting>,
    /// Whether the removal in this clone is not known to be finished.
    is_open_here: bool,
    /// The snapshots that this clone has only to send them.
    held: BTreeSet<SnapshotId>,
}

impl Purging {
    /// What a purge has to do: the removal here, and the deletion at these remotes and at those that waited already. `at` is the
    /// time that the tombstone carries; a purge that was begun before keeps its own, so that every run writes the same record. A
    /// scrub that waited is over with it, because nothing of the session is kept.
    pub fn purge(
        session: &SessionKey,
        at: Time,
        remotes: Vec<Waiting>,
        earlier: Option<Purging>,
    ) -> Purging {
        let (at, earlier) = match earlier {
            Some(earlier) if earlier.kind == Kind::Purge => (earlier.at, earlier.remotes),
            Some(earlier) => (at, earlier.remotes),
            None => (at, Vec::new()),
        };
        let mut purging = Purging {
            session: Some(session.clone()),
            at,
            kind: Kind::Purge,
            remotes: Vec::new(),
            is_open_here: true,
            held: BTreeSet::new(),
        };
        purging.add(earlier);
        purging.add(remotes);
        purging
    }

    /// The work of a scrub, including a transfer that can bring scrubbed content back into this clone. A purge always wins.
    pub fn scrub(
        session: &SessionKey,
        at: Time,
        remotes: Vec<Waiting>,
        earlier: Option<Purging>,
        held: BTreeSet<SnapshotId>,
    ) -> Option<Purging> {
        let mut note = earlier.unwrap_or_else(|| Purging {
            session: Some(session.clone()),
            at,
            kind: Kind::Scrub,
            remotes: Vec::new(),
            is_open_here: true,
            held: BTreeSet::new(),
        });
        if note.kind == Kind::Purge {
            return None;
        }
        note.name(session);
        note.at = at;
        note.is_open_here = true;
        note.add(remotes);
        note.held.extend(held);
        Some(note)
    }

    /// What this scrub holds only to send it to the remotes.
    pub fn held(&self) -> &BTreeSet<SnapshotId> {
        &self.held
    }

    /// Adds remotes. What is known already of one of them stays, unless the new says it better. Its stamp is the new one, so whoever
    /// has looked there before has to look again.
    pub fn add(&mut self, remotes: impl IntoIterator<Item = Waiting>) {
        let mut all: BTreeMap<String, Waiting> = BTreeMap::new();
        for mut one in std::mem::take(&mut self.remotes).into_iter().chain(remotes) {
            let name = one.remote.as_str().to_string();
            if let Some(before) = all.remove(&name) {
                one.commit = one.commit.or(before.commit);
                one.noted = one.noted.or(before.noted);
                one.last = one.last.or(before.last);
                one.is_ordered |= before.is_ordered;
            }
            all.insert(name, one);
        }
        self.remotes = all.into_values().collect();
    }

    /// The session, when the file names it.
    pub fn session(&self) -> Option<&SessionKey> {
        self.session.as_ref()
    }

    /// Names the session of a file that does not.
    pub fn name(&mut self, session: &SessionKey) {
        self.session.get_or_insert_with(|| session.clone());
    }

    /// The time of the tombstone.
    pub fn at(&self) -> Time {
        self.at
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The remotes that are not done, in the order of their names.
    pub fn remotes(&self) -> &[Waiting] {
        &self.remotes
    }

    /// What waits at this remote.
    pub fn at_remote(&self, remote: &RemoteName) -> Option<&Waiting> {
        self.remotes.iter().find(|one| &one.remote == remote)
    }

    /// Whether the removal in this clone is not known to be finished.
    pub fn is_open_here(&self) -> bool {
        self.is_open_here
    }

    /// Takes in that the removal here ended without a failure, and that the store had nothing after it that no ref of the
    /// register reaches.
    pub fn finish_here(&mut self) {
        self.is_open_here = false;
    }

    /// Orders the deletion for every remote of the file: a person named the session in this clone.
    pub fn order(&mut self) {
        for one in &mut self.remotes {
            one.is_ordered = true;
        }
    }

    /// Whether a person ordered the deletion in this clone, so that a remote which is added is ordered too. One that a tombstone
    /// brought names the remote that this came from, so a file without a remote and without its tombstone is of a command.
    pub fn is_ordered(&self, has_tombstone: bool) -> bool {
        let is_begun = !has_tombstone && self.remotes.is_empty();
        is_begun || self.remotes.iter().any(|one| one.is_ordered)
    }

    /// Takes in that a `sync` of this clone, which began before the purge, sent this commit to the remote. It can be the one that
    /// the entry names already, because a commit of a session has fixed bytes: the stamp alone says that it was sent again.
    pub fn sent(&mut self, remote: &RemoteName, commit: CommitId, noted: EventName) {
        let is_ordered = self.is_ordered(true);
        self.add([Waiting {
            is_ordered,
            ..Waiting::new(remote, Some(commit), noted)
        }]);
    }

    /// Takes in how a try at a remote ended.
    pub fn end(&mut self, remote: &RemoteName, ending: Ending) {
        match ending {
            Ending::Done | Ending::NothingThere | Ending::GivenUp => {
                self.remotes.retain(|one| &one.remote != remote)
            }
            Ending::Not(why) => {
                for one in &mut self.remotes {
                    if &one.remote == remote {
                        one.last = Some(why);
                    }
                }
            }
        }
    }

    /// Reads the bytes of a state file.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Purging>, FileError> {
        let Some(value) = file::read(bytes, TYPE)? else {
            return Ok(Parsed::Newer);
        };
        let session = match value.get("session") {
            None => None,
            Some(_) => Some(field(&value, "session", |key| {
                SessionKey::new(key.as_str()?)
            })?),
        };
        let kind = field(&value, "kind", |kind| Kind::parse(kind.as_str()?))?;
        // Before `session` was in the file, this was a list of commits, and the removal was open while it had one.
        let here = match value.get("here") {
            None => None,
            Some(here) => Some(field(&value, "here", |value| {
                let commits = |here: &Value| {
                    let mut here = here.as_array()?.iter();
                    let is_commit = |id: &Value| id.as_str().and_then(CommitId::new).is_some();
                    (here.len() > 0 && here.all(is_commit)).then_some(())
                };
                match session {
                    Some(_) => value.as_bool().filter(|here| *here).map(|_| ())?,
                    None => commits(value)?,
                }
                Some(here.clone())
            })?),
        };
        let remotes: Vec<Waiting> = field(&value, "remotes", |remotes| {
            let remotes = remotes.as_array()?;
            let remotes = Some(remotes).filter(|remotes| !remotes.is_empty() || here.is_some());
            remotes?.iter().map(read_waiting).collect()
        })?;
        let held = match value.get("held") {
            None => BTreeSet::new(),
            Some(_) => field(&value, "held", |held| {
                let held = held.as_array()?.iter();
                held.map(|id| SnapshotId::new(id.as_str()?)).collect()
            })?,
        };
        let mut purging = Purging {
            session,
            at: file::at(&value)?,
            kind,
            remotes: Vec::new(),
            is_open_here: here.is_some(),
            held: match kind {
                Kind::Purge => BTreeSet::new(),
                Kind::Scrub => held,
            },
        };
        // It puts them in order.
        purging.add(remotes);
        // A value has one encoding, so an unknown key and a list in another order show here.
        if purging.write(here)? != bytes {
            return Err(FileError::NotExact);
        }
        Ok(Parsed::Known(purging))
    }

    /// The bytes of the state file, or none when nothing is left to do and it goes.
    pub fn encode(&self) -> Result<Option<Vec<u8>>, FileError> {
        if self.remotes.is_empty() && !self.is_open_here {
            return Ok(None);
        }
        let here = self.is_open_here.then_some(Value::Bool(true));
        self.write(here).map(Some)
    }

    fn write(&self, here: Option<Value>) -> Result<Vec<u8>, FileError> {
        let session = self.session.as_ref();
        let session = session.map(|session| ("session", text(session.as_str())));
        let remotes = Value::Array(self.remotes.iter().map(write_waiting).collect());
        let held = self.held.iter().map(|id| text(id.as_str())).collect();
        let held = (!self.held.is_empty()).then_some(("held", Value::Array(held)));
        let fields = [("kind", text(self.kind.as_str())), ("remotes", remotes)];
        let fields = fields.into_iter().chain(session).chain(held);
        let fields = fields.chain(here.map(|here| ("here", here)));
        file::write(TYPE, self.at, fields)
    }
}

/// One element of `remotes`. An unknown key shows when the whole is written again.
fn read_waiting(value: &Value) -> Option<Waiting> {
    let remote = RemoteName::new(value.get("remote")?.as_str()?)?;
    let noted = match value.get("noted") {
        Some(noted) => Some(EventName::parse(noted.as_str()?)?),
        None => None,
    };
    let commit = match value.get("ref") {
        Some(commit) => Some(CommitId::new(commit.as_str()?)?),
        None => None,
    };
    let last = match value.get("last") {
        Some(last) => Some(Unfinished::parse(last.as_str()?)?),
        None => None,
    };
    // It is left out when it is not so.
    let is_ordered = match value.get("isOrdered") {
        Some(is_ordered) => is_ordered.as_bool().filter(|is_ordered| *is_ordered)?,
        None => false,
    };
    Some(Waiting {
        remote,
        noted,
        commit,
        last,
        is_ordered,
    })
}

fn write_waiting(one: &Waiting) -> Value {
    let commit = one.commit.as_ref();
    let noted = one.noted.as_ref();
    let fields = [
        noted.map(|noted| ("noted", text(&noted.to_string()))),
        Some(("remote", text(one.remote.as_str()))),
        commit.map(|commit| ("ref", text(commit.as_str()))),
        one.last.map(|last| ("last", text(last.as_str()))),
        one.is_ordered.then_some(("isOrdered", Value::Bool(true))),
    ];
    let fields = fields.into_iter().flatten();
    let fields = fields.map(|(key, value)| (key.to_string(), value));
    Value::Object(fields.collect())
}
