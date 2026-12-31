//! What a scan captures (ARCHITECTURE section 5.10): the sessions that it found worked in this repository, by the drain's own look at
//! transcripts, in rounds that each hold the lock once.
//!
//! What was read before the lock was taken says only where to look. Each round asks the pause, the state files and the store anew.

use std::collections::{BTreeMap, BTreeSet};

use register_core::capture::{Decision, Writing};
use register_core::drain::round::{Directory, Found, LookAt};
use register_core::drain::{Looked, Parsed, Refused, Remembered, SessionFacts, SessionState};
use register_core::event::AbsolutePath;
use register_core::ids::{SessionId, SessionKey, Time};
use register_core::record::{Manifest, Record};
use register_core::scan::{Notes, plan_captures};
use register_host::{Applied, Layout, Locked};

use super::arena::Arena;
use super::look::{Known, Looker};
use super::round::{Around, states};
use super::{is_paused, ledger_head, tell_commits};
use crate::advice;
use crate::link::now;
use crate::machine::Machine;
use crate::place::open;
use crate::scan::hold::hold;

/// A session to capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub session: SessionKey,
    pub transcript: AbsolutePath,
    /// When the file was changed last.
    pub modified: Time,
}

/// What became of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The store had nothing of it.
    Captured,
    /// The store had another state of it.
    Grown,
    Unchanged,
    Purged,
    Excluded,
    TooLarge,
    /// A newer version wrote what there is of it.
    Newer,
    Unreadable,
}

/// What the rounds did.
#[derive(Default)]
pub struct Captures {
    pub sessions: BTreeMap<SessionKey, What>,
    pub is_paused: bool,
    /// What a dry run would have stored.
    pub planned: Planned,
}

#[derive(Default)]
pub struct Planned {
    pub facts: BTreeMap<SessionKey, SessionFacts>,
    pub records: Vec<Record>,
    pub manifests: BTreeMap<SessionKey, Manifest>,
}

impl Planned {
    /// Adds what a session would have had written. A session is planned once: a dry run finds the same in each round.
    fn add(&mut self, session: &SessionKey, writing: &Writing, looked: Option<&&Looked>) {
        if self.manifests.contains_key(session) {
            return;
        }
        let manifest = writing.manifest.clone();
        self.manifests.insert(session.clone(), manifest);
        self.records.extend(writing.record.clone());
        if let Some(Looked::Read { facts, .. }) = looked {
            self.facts.insert(session.clone(), facts.clone());
        }
    }
}

impl Captures {
    /// How many sessions this became of.
    pub fn count(&self, what: What) -> u64 {
        self.sessions.values().filter(|one| **one == what).count() as u64
    }

    /// The sessions that were captured, or would be.
    pub fn captured(&self) -> BTreeSet<SessionKey> {
        let sessions = self.sessions.iter();
        let is_captured = |what: &What| matches!(what, What::Captured | What::Grown);
        let captured = sessions.filter(|(_, what)| is_captured(what));
        captured.map(|(session, _)| session.clone()).collect()
    }

    /// The first thing that is said of a session stands: a later round sees it as it left it.
    fn note(&mut self, session: &SessionKey, what: What) {
        self.sessions.entry(session.clone()).or_insert(what);
    }
}

/// Those of the sessions that the register knows, and perhaps others that it knows: it has a capture of them, or somebody purged what it
/// had. Asked without the lock, because it only says what to look at.
pub fn recorded(
    machine: &mut impl Machine,
    layout: &Layout,
    sessions: &BTreeSet<&SessionKey>,
    program: &str,
) -> Result<BTreeSet<SessionKey>, String> {
    let of_store = |error| advice::of_store(&error, program);
    let mut store = open(machine, layout);
    let head = match sessions.is_empty() {
        true => None,
        false => store.ledger_head().map_err(of_store)?,
    };
    let Some(head) = head else {
        return Ok(BTreeSet::new());
    };
    let ids: Vec<SessionId> = sessions.iter().map(|one| one.id().clone()).collect();
    let part = store.read_ledger_part(&head, &[], &ids);
    let known = part.map_err(of_store)?.ledger.sessions().into_iter();
    Ok(known.map(|state| state.session().clone()).collect())
}

/// Captures these sessions with those that they started. With `is_dry` nothing is written and no lock is taken. When a round cannot be
/// done the others are not begun, and the words say why. What the rounds before it stored is in the captures.
pub fn capture(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    wanted: &[Wanted],
    is_dry: bool,
    program: &str,
) -> (Captures, Option<String>) {
    let mut captures = Captures::default();
    let mut left: Vec<&Wanted> = wanted.iter().collect();
    let mut is_required = false;
    let layout = around.layout;
    while let [first, ..] = left[..] {
        let known = captures.sessions.len();
        // One that a round has no room for is alone in the next, and is taken whole.
        let asked = if is_required {
            vec![first]
        } else {
            left.clone()
        };
        let postponed = hold(machine, layout, is_dry, program, |machine, lock| {
            round(
                machine,
                around,
                &asked,
                is_required,
                lock,
                program,
                &mut captures,
            )
        });
        let postponed = match postponed {
            Ok(postponed) => postponed,
            Err(problem) => return (captures, Some(problem)),
        };
        let count = left.len();
        let was_asked = |one: &Wanted| !is_required || one.session == first.session;
        left.retain(|one| !was_asked(one) || postponed.contains(&one.session));
        is_required = left.len() == count && captures.sessions.len() == known;
    }
    (captures, None)
}

/// Looks at these sessions and stores what is new of them, and says for which there was no room. None when somebody without a lock
/// changed the store meanwhile, and nothing was stored.
fn round(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    wanted: &[&Wanted],
    is_required: bool,
    lock: Option<Locked>,
    program: &str,
    captures: &mut Captures,
) -> Result<Option<BTreeSet<SessionKey>>, String> {
    let layout = around.layout;
    let of_host = |error| advice::of_host(&error, program);
    captures.is_paused |= is_paused(machine, layout).map_err(of_host)?;
    let at = now(machine)?;
    let head = ledger_head(machine, layout).map_err(|stopped| stopped.words(layout, program))?;
    let (known, unknown) = states_of(machine, layout, wanted, captures);
    let asks = wanted.iter().filter(|one| !unknown.contains(&one.session));
    let asks = asks.map(|one| {
        let state = known.get(&one.session);
        let mut directories: Vec<&AbsolutePath> = Vec::new();
        directories.extend(state.into_iter().flat_map(SessionState::directories));
        LookAt {
            session: &one.session,
            transcript: &one.transcript,
            directories,
            workspaces_missing: state.is_some_and(SessionState::workspaces_missing),
            is_outside: state.is_some_and(SessionState::is_outside),
            last: state.map_or(one.modified, SessionState::last),
            is_required,
        }
    });
    let asks: Vec<LookAt<'_>> = asks.collect();

    // What is read of the transcripts lives as long as the plan that borrows it.
    let (taken, prepared) = (Arena::new(), Arena::new());
    let base = head.clone().ok().flatten();
    let mut looker = Looker::new(machine, around, head, &taken, &prepared);
    looker.places.unpacks = true;
    let families = looker.families(&asks);
    let mut postponed = BTreeSet::new();
    let mut members: BTreeMap<&SessionKey, &Looked> = BTreeMap::new();
    for (main, family) in &families {
        let all = [(main, &family.main)].into_iter().chain(family.subs.iter());
        for (session, looked) in all {
            if matches!(looked, Looked::NoRoom | Looked::Remembered(_)) {
                postponed.insert(main.clone());
            }
            members.insert(session, looked);
        }
    }
    let writings: BTreeMap<&SessionKey, &Writing> = members
        .iter()
        .filter_map(|(session, looked)| Some((*session, writing(looked)?)))
        .collect();
    let Looker {
        stock,
        newer,
        read,
        mut seen,
        ..
    } = looker;
    let (plan, stored) = plan_captures(base, at, writings, &stock);
    let mut notes: Vec<(&SessionKey, Notes<'_>)> = Vec::new();
    for (session, looked) in &members {
        if (writing(looked).is_none() || stored.contains_key(session))
            && let Some(note) = Notes::of(looked)
        {
            notes.push((session, note));
        }
    }

    // Without locks a purge that is at work would leave these files behind (DECISIONS D89).
    let has_lock = lock == Some(Locked::Held);
    if has_lock && notes.iter().any(|(_, note)| note.is_news) {
        // `captured/` says next that the session is known, and then no drain finds the news any more.
        let told = tell_commits(machine, layout, |machine, path, bytes| {
            machine.write_unsynced(path, bytes)
        });
        told.map_err(|error| {
            let error = advice::of_host(&error, program);
            format!("the commits that wait for these sessions could not be told of them, and the scan ended there: {error}")
        })?;
    }
    if let Some(lock) = lock.filter(|_| !plan.is_empty()) {
        let applied = open(machine, layout).apply(&plan, lock);
        match applied.map_err(|error| advice::of_store(&error, program))? {
            Applied::Moved => return Ok(None),
            Applied::Done(_) => {}
        }
    }
    if has_lock {
        write_notes(machine, layout, &notes, &newer);
    }

    for (session, looked) in &members {
        let is_stored = stored.contains_key(session);
        let was_there = stock.get(*session).is_some_and(|one| one.old.is_some());
        if let Some(what) = what(looked, is_stored, was_there) {
            captures.note(session, what);
        }
        captures.is_paused |= matches!(looked, Looked::Paused);
    }
    if lock.is_none() {
        for (session, writing) in &stored {
            captures.planned.add(session, writing, members.get(session));
        }
    }
    let is_stored = |session: &SessionKey| lock.is_some() && stored.contains_key(session);
    let written: BTreeSet<SessionKey> = seen.keys().filter(|one| is_stored(one)).cloned().collect();
    drop((notes, stored, members, stock));
    // What was read need not be read again, also not by the drain that follows.
    for (session, (files, is_outside)) in read {
        let looked = seen.remove(&session);
        let looked = looked.and_then(|looked| Remembered::of(looked, written.contains(&session)));
        if let Some(looked) = looked {
            let known = Known {
                files,
                is_outside,
                looked,
            };
            around.known.insert(session, known);
        }
    }
    Ok(Some(postponed))
}

/// What the state files say of these sessions, and those that cannot be captured because nobody can read theirs.
fn states_of<'w>(
    machine: &mut impl Machine,
    layout: &Layout,
    wanted: &[&'w Wanted],
    captures: &mut Captures,
) -> (BTreeMap<SessionKey, SessionState>, BTreeSet<&'w SessionKey>) {
    let ids = wanted.iter().map(|one| one.session.id().clone()).collect();
    let mut states = states(machine, layout, ids);
    let (mut known, mut unknown) = (BTreeMap::new(), BTreeSet::new());
    for one in wanted {
        let what = match states.remove(one.session.id()) {
            Some(Found::Bytes(Ok(Parsed::Known(state)))) => {
                known.insert(one.session.clone(), state);
                continue;
            }
            // One that is damaged is made again at the next event of its session.
            Some(Found::Bytes(Err(_))) | None => continue,
            Some(Found::Bytes(Ok(Parsed::Newer))) => What::Newer,
            Some(Found::Unreadable) => What::Unreadable,
        };
        // It can say that the session was outside, so without it nothing is stored.
        captures.note(&one.session, what);
        unknown.insert(&one.session);
    }
    (known, unknown)
}

fn writing(looked: &Looked) -> Option<&Writing> {
    match looked {
        Looked::Read {
            decision: Decision::Write(writing),
            ..
        } => Some(writing),
        _ => None,
    }
}

/// What a look says of a session. None for one that has only begun, and for one that another round looks at.
fn what(looked: &Looked, is_stored: bool, was_there: bool) -> Option<What> {
    Some(match looked {
        Looked::Read {
            decision: Decision::Write(_),
            ..
        } => match (is_stored, was_there) {
            (false, _) => What::Unreadable,
            (true, true) => What::Grown,
            (true, false) => What::Captured,
        },
        Looked::Read {
            decision: Decision::Purged,
            ..
        }
        | Looked::Purged => What::Purged,
        Looked::Read { .. } | Looked::AsCaptured(_) => What::Unchanged,
        Looked::Excluded => What::Excluded,
        Looked::Refused(Refused::TooLarge | Refused::Limit) => What::TooLarge,
        Looked::Refused(Refused::Newer) => What::Newer,
        Looked::Refused(Refused::OtherSession | Refused::Outside)
        | Looked::Failed(_)
        | Looked::Withheld(_) => What::Unreadable,
        Looked::Refused(Refused::Begun)
        | Looked::Paused
        | Looked::Remembered(_)
        | Looked::NoRoom => return None,
    })
}

/// Writes what is known of the transcripts from now on. Without one of these files the transcript is read once more.
fn write_notes(
    machine: &mut impl Machine,
    layout: &Layout,
    notes: &[(&SessionKey, Notes<'_>)],
    newer: &BTreeSet<(Directory, SessionId)>,
) {
    for (session, note) in notes {
        let files = [
            (
                Directory::Captured,
                note.captured.and_then(|one| one.encode()),
            ),
            (Directory::Facts, note.facts.encode()),
        ];
        for (directory, bytes) in files {
            let is_newer = newer.contains(&(directory, session.id().clone()));
            if let Some(bytes) = bytes.filter(|_| !is_newer) {
                let (name, id) = (directory.as_str(), session.id().as_str());
                let path = format!("{}/state/{name}/{id}", layout.register());
                let _ = machine.write_unsynced(&path, &bytes);
            }
        }
    }
}
