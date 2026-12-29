//! Captures of which only the content arrived (DECISIONS D29), and sessions that are not valid.
//!
//! `core::capture::decide` completes a capture too, but it starts from a transcript file that was read and redacted again.
//! Here there is only what the store has, and one question is left: does the ledger name the snapshot? What an entry is has
//! one rule, and this uses it: the manifest gives its own entry.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SnapshotId, Time};
use register_core::ledger::{Ledger, SessionState};
use register_core::plan::{StorePlan, Word};
use register_core::record::{Body, Record};
use register_core::session_tree::SessionTreeProblem;
use register_core::verify::{Fault, Lost};
use register_host::{Applied, Damage, Heads, Host, SessionManifests, Store, StoreError};
use register_kernel::names::{self, LEDGER_REF, LedgerPath, SessionPath};

use super::damaged::{Below, Losses};
use super::strangers::moved_out;
use super::{DAMAGED_PACK_FIRST, FILE_FIRST, PACK_FIRST, Place, Remaining, Step};
use crate::machine::Machine;
use crate::shell;
use crate::words::things;

/// How often the ledger is read again when other writers without a lock move it.
const TRIES: usize = 3;

/// What is known of the captures and the sessions without the refs.
const NO_REFS: &str = "not looked at, because the refs of the store cannot be read";

/// What the later steps want to know.
pub struct Seen {
    /// The refs, or none when they cannot be read.
    pub heads: Option<Heads>,
    /// Whether every object that a ref needs was found, as far as this looked.
    pub is_whole: bool,
}

/// What one reading of the sessions and the ledger found out and did.
#[derive(Default)]
pub struct Found {
    /// The refs, or none when they cannot be read.
    heads: Option<Heads>,
    completed: u64,
    /// Snapshots that a tombstone covers.
    covered: u64,
    /// Sessions of a newer version.
    newer: u64,
    /// Sessions of which something can be in a pack without its index.
    waiting: u64,
    /// Whether the same is so of the ledger.
    is_ledger_waiting: bool,
    /// What keeps a capture from being completed.
    captures: Vec<Told>,
    /// The sessions that are not valid.
    sessions: Vec<Told>,
    is_broken: bool,
}

/// Something to be said, unless it is right after the store was packed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Told {
    remaining: Remaining,
    /// Whether an object that cannot be read is the reason, or can be. What there is to do then depends on what is left of it.
    is_loss: bool,
    /// The commit of the session that it is about, when it has one.
    commit: Option<CommitId>,
}

impl Told {
    fn new(remaining: Remaining, is_loss: bool) -> Told {
        Told {
            remaining,
            is_loss,
            commit: None,
        }
    }

    /// As long as a damaged file is in its place, or the damaged copy is in a pack, nothing is to be given up (DECISIONS D96,
    /// point 8).
    fn said(self, machine: &mut impl Machine, place: &Place<'_>, losses: &Losses) -> Remaining {
        // About a pack that has no index something else was said.
        if !self.is_loss || place.has_unindexed {
            return self.remaining;
        }
        let is_in_pack = |machine| match &self.commit {
            Some(commit) => !matches!(
                losses.below(machine, place, commit),
                Ok(Below::Whole | Below::Unknown(_) | Below::Lost(_))
            ),
            // Which one it is nobody knows.
            None => losses.has_pack(),
        };
        let first = match losses.first(place) {
            Some(first) => first,
            None if losses.has_file() => FILE_FIRST,
            None if is_in_pack(machine) => DAMAGED_PACK_FIRST,
            None => return self.remaining,
        };
        Remaining::new(self.remaining.what, first)
    }
}

impl Found {
    /// Whether an object could not be read that a ref needs, as far as this looked.
    pub fn has_met_loss(&self) -> bool {
        let mut told = self.captures.iter().chain(&self.sessions);
        self.is_broken || told.any(|told| told.is_loss)
    }

    /// Whether one of the refs of the register leads to nothing that can be right.
    pub fn has_damaged_ref(&self) -> bool {
        let is_damaged = |heads: &Heads| {
            let is_missing = matches!(heads.ledger, Ok(_) | Err(Lost::Missing));
            !is_missing || !heads.broken.is_empty()
        };
        self.heads.as_ref().is_none_or(is_damaged)
    }

    /// What the other steps want to know.
    pub fn seen(&self) -> Seen {
        Seen {
            heads: self.heads.clone(),
            is_whole: !self.is_broken,
        }
    }

    /// Takes over what an earlier reading of the same run did. What that one could not read is of no interest any more.
    pub fn after(mut self, earlier: Found) -> Found {
        self.completed = self.completed.saturating_add(earlier.completed);
        self
    }
}

/// Reads the sessions and the ledger, and completes the captures. Of a transcript this sees whether it is there and its size, which
/// one that was cut has too. So `lost` has the IDs of the objects that cannot be read, from [`Losses::look`].
pub fn read(
    machine: &mut impl Machine,
    place: &Place<'_>,
    at: Time,
    lost: &BTreeSet<String>,
) -> Found {
    let mut store = place.open(machine);
    let mut found = Found::default();
    match store.heads() {
        Ok(heads) => {
            look(&mut store, place, at, lost, &heads, &mut found);
            found.heads = Some(heads);
        }
        Err(error) => {
            let what = "the refs of the store cannot be read";
            let failed = Remaining::failed(what, &error, place.program);
            found.captures.push(Told::new(failed, true));
            found.is_broken = true;
        }
    }
    found
}

/// The steps "captures" and "sessions". Both come from one reading.
pub fn steps(
    mut found: Found,
    machine: &mut impl Machine,
    place: &Place<'_>,
    losses: &Losses,
) -> (Step, Step) {
    let has_refs = found.heads.is_some();
    let mut done = match found.completed {
        0 if !has_refs => NO_REFS.to_string(),
        0 if !found.captures.is_empty() => "could not check or complete all captures".to_string(),
        0 => "none was half done".to_string(),
        completed => format!(
            "completed {}, which had no entry in the ledger",
            things(completed, "capture")
        ),
    };
    if found.covered > 0 {
        let covered = things(found.covered, "transcript");
        done.push_str(&format!(
            "; {covered} of a purged or scrubbed capture still here"
        ));
        let still_here = Remaining::new(
            format!("{covered} that a tombstone covers still here"),
            format!(
                "'{} purge <session>' removes what is left of a purged session; what is left of a scrubbed one waits for 'scrub', which a later version of gitregister has",
                place.program
            ),
        );
        found.captures.push(Told::new(still_here, false));
    }
    if found.is_ledger_waiting {
        done.push_str("; the ledger cannot be read whole while a pack has no index");
    }
    let mut said = |told: Vec<Told>| {
        let told = told.into_iter();
        told.map(|told| told.said(machine, place, losses))
            .collect::<Vec<Remaining>>()
    };
    let invalid = found.sessions.len();
    let captures = Step {
        name: "captures",
        done,
        remaining: said(found.captures),
    };
    let mut done = match invalid {
        0 if !has_refs => NO_REFS.to_string(),
        0 if found.waiting > 0 => "none is known to be wrong".to_string(),
        0 => "all valid".to_string(),
        invalid => format!(
            "{} not valid",
            things(u64::try_from(invalid).unwrap_or(u64::MAX), "session")
        ),
    };
    if found.newer > 0 {
        let newer = things(found.newer, "session");
        done.push_str(&format!("; {newer} of a newer gitregister not looked at"));
    }
    if found.waiting > 0 {
        let waiting = things(found.waiting, "session");
        done.push_str(&format!(
            "; {waiting} cannot be read while a pack has no index"
        ));
    }
    let sessions = Step {
        name: "sessions",
        done,
        remaining: said(found.sessions),
    };
    (captures, sessions)
}

fn look<H: Host>(
    store: &mut Store<'_, H>,
    place: &Place<'_>,
    at: Time,
    lost: &BTreeSet<String>,
    heads: &Heads,
    found: &mut Found,
) {
    if place.has_unindexed && heads.ledger == Err(Lost::Missing) {
        found.is_broken = true;
        found.is_ledger_waiting = true;
    } else if let Err(lost) = &heads.ledger {
        found.is_broken = true;
        let copy = format!(
            "get it back from a copy of the register, then run '{} verify'",
            place.program
        );
        let advice = match lost {
            Lost::Missing => format!("{}; else {copy}", moved_out(place)),
            _ => copy,
        };
        let damaged = Remaining::new(format!("{LEDGER_REF}: {lost}"), advice);
        found.captures.push(Told::new(damaged, true));
    }
    for session in &heads.broken {
        found.is_broken = true;
        let name = names::session_ref(session.as_str()).unwrap_or_default();
        let file = format!("{}/{name}", place.layout.store());
        let damaged = Remaining::new(
            format!("{name}: not a readable ref"),
            format!(
                "remove the file {file:?}, and import the session again if you have its transcript file"
            ),
        );
        // An import writes nothing where a damaged file has the name of what it writes.
        found.sessions.push(Told::new(damaged, true));
    }
    let sessions: Vec<(SessionId, CommitId)> = heads
        .sessions
        .iter()
        .map(|(session, commit)| (session.clone(), commit.clone()))
        .collect();
    let mut rest = sessions.as_slice();
    while !rest.is_empty() {
        let read = match store.read_sessions(rest) {
            Ok(read) => read,
            Err(error) => {
                let what = "the sessions cannot be read";
                let failed = Remaining::failed(what, &error, place.program);
                found.sessions.push(Told::new(failed, true));
                found.is_broken = true;
                return;
            }
        };
        let (now, later) = rest.split_at(read.len().min(rest.len()));
        rest = later;
        let mut good = Vec::new();
        for ((session, commit), read) in now.iter().zip(read) {
            match read.and_then(|manifests| whole(manifests, lost)) {
                Ok(manifests) => good.push((session, manifests)),
                Err(error) => invalid(place, session, commit, &error, found),
            }
        }
        if heads.ledger.is_ok()
            && let Err(remaining) = complete(store, place, at, &good, found)
        {
            let Some(remaining) = remaining else {
                found.is_broken = true;
                found.is_ledger_waiting = true;
                continue;
            };
            // It would be the same for the sessions that are left. Those are still looked at.
            if !found.captures.contains(&remaining) {
                found.captures.push(remaining);
            }
        }
    }
}

/// Refuses a session of which a transcript is missing or among those that are `lost`, or has another size than its manifest states.
fn whole(
    manifests: SessionManifests,
    lost: &BTreeSet<String>,
) -> Result<SessionManifests, StoreError> {
    for snapshot in manifests.snapshots() {
        let stated = manifests.manifest(snapshot);
        let stated = stated.map(|manifest| manifest.body().transcript().bytes());
        let blob = manifests.check_size(snapshot, stated.unwrap_or_default())?;
        if lost.contains(&blob.id) {
            let snapshot = snapshot.as_str();
            let path = SessionPath::Transcript { snapshot };
            return Err(StoreError::Damaged {
                name: names::session_path(path).unwrap_or_default(),
                id: None,
                damage: Damage::Missing,
            });
        }
    }
    Ok(manifests)
}

/// Notes a session that is not valid. It stays: a capture replaces it (FORMATS section 4).
fn invalid(
    place: &Place<'_>,
    session: &SessionId,
    commit: &CommitId,
    error: &StoreError,
    found: &mut Found,
) {
    if place.can_wait(error) {
        found.waiting += 1;
        found.is_broken = true;
        return;
    }
    let name = names::session_ref(session.as_str()).unwrap_or_default();
    let Some((file, fault)) = error.in_session(commit) else {
        let failed = Remaining::failed(&name, error, place.program);
        found.sessions.push(Told::new(failed, true));
        found.is_broken = true;
        return;
    };
    if fault == Fault::Session(SessionTreeProblem::Newer) {
        found.newer += 1;
        return;
    }
    let advice = match fault {
        Fault::Lost(_) if place.has_unindexed => {
            found.is_broken = true;
            PACK_FIRST.to_string()
        }
        Fault::Lost(_) => {
            found.is_broken = true;
            format!(
                "{}; else if you have its transcript file, run '{} update-ref --no-deref -d {name}' and import the file again",
                moved_out(place),
                shell::git(place.layout)
            )
        }
        _ => "its next capture replaces it; import its transcript file again if you have it"
            .to_string(),
    };
    let file = file.map_or(String::new(), |file| format!(" {file}"));
    let what = format!("{name} (commit {}){file}: {fault}", commit.as_str());
    let is_loss = matches!(fault, Fault::Lost(_));
    found.sessions.push(Told {
        commit: Some(commit.clone()),
        ..Told::new(Remaining::new(what, advice), is_loss)
    });
}

/// Gives each snapshot of these sessions its entry when the ledger has none. An error without words is that something of the
/// ledger can be in a pack without its index.
fn complete<H: Host>(
    store: &mut Store<'_, H>,
    place: &Place<'_>,
    at: Time,
    sessions: &[(&SessionId, SessionManifests)],
    found: &mut Found,
) -> Result<(), Option<Told>> {
    let failed = |error: &StoreError| {
        let what = "captures cannot be compared with the ledger, or completed in it";
        if place.can_wait(error) {
            return None;
        }
        Some(match error {
            StoreError::LockedByGit { .. } => {
                let locked = Remaining::new(error.to_string(), "then run this again");
                Told::new(locked, false)
            }
            error => Told::new(Remaining::failed(what, error, place.program), true),
        })
    };
    let ids: Vec<SessionId> = sessions.iter().map(|(id, _)| (*id).clone()).collect();
    for _ in 0..TRIES {
        let head = store.ledger_head().map_err(|error| failed(&error))?;
        let ledger = match &head {
            Some(head) => {
                let part = store.read_ledger_part(head, &[], &ids);
                part.map_err(|error| failed(&error))?.ledger
            }
            None => Ledger::new(),
        };
        let mut covered = 0;
        let mut records = Vec::new();
        let mut damaged = Vec::new();
        let states = ledger.sessions();
        for (session, manifests) in sessions {
            if place.unfinished.contains(*session) {
                continue;
            }
            let state = states.iter().find(|state| state.session().id() == *session);
            let (without, tombstoned) = sort(&ledger, session, state, manifests);
            covered += tombstoned;
            for snapshot in without {
                match store.read_transcript(manifests, snapshot) {
                    Ok(_) => records.extend(entry(manifests, snapshot)),
                    Err(error) => damaged.push((*session, manifests.commit(), error)),
                }
            }
        }
        let count = u64::try_from(records.len()).unwrap_or(u64::MAX);
        if !records.is_empty() {
            let plan = StorePlan::records(head, at, Word::Records, records);
            match store.apply(&plan, place.lock) {
                Ok(Applied::Done(_)) => {}
                Ok(Applied::Moved) => continue,
                Err(error) => return Err(failed(&error)),
            }
        }
        found.completed += count;
        found.covered += covered;
        for (session, commit, error) in &damaged {
            invalid(place, session, commit, error, found);
        }
        return Ok(());
    }
    let changed = Remaining::new(
        format!("the register was changed {TRIES} times by others while captures were completed"),
        "run this again",
    );
    Err(Some(Told::new(changed, false)))
}

/// The snapshots that have no entry and could have one, and how many a tombstone covers.
fn sort<'m>(
    ledger: &Ledger,
    session: &SessionId,
    state: Option<&SessionState>,
    manifests: &'m SessionManifests,
) -> (Vec<&'m SnapshotId>, u64) {
    let snapshots = manifests.snapshots();
    let scrubbed: BTreeSet<&SnapshotId> = state.iter().flat_map(|state| state.scrubbed()).collect();
    let is_purged = state.is_some_and(SessionState::purged);
    let (covered, rest): (Vec<&SnapshotId>, Vec<&SnapshotId>) = snapshots
        .into_iter()
        .partition(|snapshot| is_purged || scrubbed.contains(snapshot));
    let covered = u64::try_from(covered.len()).unwrap_or(u64::MAX);
    if has_newer(ledger, session) {
        // One of them can be the entry that seems to be missing.
        return (Vec::new(), covered);
    }
    let has_entry =
        |snapshot: &SnapshotId| state.is_some_and(|state| !state.entries(snapshot).is_empty());
    let without = rest.into_iter().filter(|snapshot| !has_entry(snapshot));
    (without.collect(), covered)
}

/// Whether the ledger has a record about the session that this version does not understand.
fn has_newer(ledger: &Ledger, session: &SessionId) -> bool {
    let session = session.as_str();
    ledger.records_under("").any(|(path, stored)| {
        let of = match names::parse_ledger_path(path) {
            Some(LedgerPath::Session { session, .. } | LedgerPath::Tombstone { session, .. }) => {
                session
            }
            _ => return false,
        };
        of == session && stored.known().is_none()
    })
}

fn entry(manifests: &SessionManifests, snapshot: &SnapshotId) -> Option<Record> {
    let entry = manifests.manifest(snapshot)?.entry().clone();
    // The manifest was parsed, so it has an entry of a size that a record can have.
    Record::new(Body::Session(entry)).ok()
}
