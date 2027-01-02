//! What goes from this clone with a purged session (ARCHITECTURE section 5.6): the refs that lead to its content, the state
//! files, the events that wait, and the objects. `purge` takes it away, and so does a clone that receives the tombstone.
//!
//! The file of the session is written first, and says `here` until a removal ended without a failure and the store, asked
//! afterwards, had nothing that no ref of gitregister reaches. Whatever a run was cut short by, the next `purge`, `sync` or
//! `fetch` goes on from the file: the tombstone, if it is not there yet, and the whole removal again.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::Parsed;
use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId, SessionKey, Time};
use register_core::plan::{StorePlan, Word};
use register_core::record::{Body, Record, Tombstone};
use register_core::sync::purge::{Kind, Purging, Waiting};
use register_host::{Applied, Host, Layout, Locked, Overview, StoreError, TEMPORARY, Unreached};

use super::copies::Copies;
use super::cut_short::{self, Before};
use super::purging;
use crate::advice;
use crate::machine::Machine;
use crate::named::short;
use crate::place::{open, take_lock, there};
use crate::purge::events;

/// How often a change is planned, when other writers without a lock move the refs meanwhile.
const TRIES: usize = 3;

/// The directories below `state/` with a file for each session that is worked out from its transcript or its events. What the
/// user decided about sharing the session stays: it holds no content, and it only ever holds something back.
const STATE: [&str; 3] = ["captured", "facts", "sessions"];

/// A session that goes from this clone.
pub struct Leaving {
    pub session: SessionKey,
    /// What its file says.
    pub note: Purging,
}

impl Leaving {
    /// A session that goes, with the remotes that may hold something of it and what an earlier run noted.
    pub fn new(
        session: &SessionKey,
        at: Time,
        remotes: Vec<Waiting>,
        earlier: Option<Purging>,
    ) -> Leaving {
        Leaving {
            session: session.clone(),
            note: Purging::purge(session, at, remotes, earlier),
        }
    }

    /// Writes the file, or removes it when nothing is left to do.
    pub fn write(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        program: &str,
    ) -> Result<(), String> {
        purging::write(machine, layout, self.session.id(), &self.note, program)
    }

    /// Writes the tombstone into the ledger of this clone, unless one is there. The file is there before, so what went wrong
    /// is not the end of it.
    pub fn bury(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        lock: Locked,
        program: &str,
    ) -> Result<(), String> {
        let buried = self.try_to_bury(machine, layout, lock, program);
        buried.map_err(|problem| {
            let session = self.session.as_str();
            format!(
                "{session} is not purged yet: {problem} The deletion is noted, and '{program} purge {session}', or the next 'sync' or 'fetch', goes on from there."
            )
        })
    }

    fn try_to_bury(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        lock: Locked,
        program: &str,
    ) -> Result<(), String> {
        let of_store = |error| advice::of_store(&error, program);
        let ids = std::slice::from_ref(self.session.id());
        for _ in 0..TRIES {
            let head = open(machine, layout).ledger_head().map_err(of_store)?;
            let purged = purged_in(machine, layout, head.as_ref(), ids).map_err(of_store)?;
            if !purged.is_empty() {
                return Ok(());
            }
            let at = self.note.at();
            let tombstone = Tombstone::new(self.session.clone(), None, at);
            let record =
                Record::new(Body::Tombstone(tombstone)).map_err(|error| error.to_string())?;
            let plan = StorePlan::records(head, at, Word::Purge, vec![record]);
            let applied = open(machine, layout).apply(&plan, lock);
            if applied.map_err(of_store)? != Applied::Moved {
                return Ok(());
            }
        }
        Err(format!(
            "the register was changed {TRIES} times by others meanwhile."
        ))
    }
}

/// The refs of the store that lead to content of a session, by the remote that they are kept of, or none for the own one.
pub fn refs(
    host: &mut impl Host,
    layout: &Layout,
    session: &SessionId,
) -> Result<Vec<(Option<RemoteName>, CommitId)>, StoreError> {
    let overview = open(host, layout).overview()?;
    Ok(refs_in(&overview, session))
}

fn refs_in(overview: &Overview, session: &SessionId) -> Vec<(Option<RemoteName>, CommitId)> {
    let own = overview.sessions.get(session).cloned();
    let mut refs: Vec<_> = own.into_iter().map(|commit| (None, commit)).collect();
    for (name, kept) in &overview.remotes {
        if let (Some(remote), Some(commit)) = (RemoteName::new(name), kept.sessions.get(session)) {
            refs.push((Some(remote), commit.clone()));
        }
    }
    refs
}

/// Removes the refs of these sessions. What a killed writer left goes with everything else that such a one leaves.
fn forget(
    machine: &mut impl Machine,
    layout: &Layout,
    all: &[Leaving],
    lock: Locked,
    program: &str,
) -> Result<(), String> {
    let of_store = |error| advice::of_store(&error, program);
    let Some(first) = all.first() else {
        return Ok(());
    };
    for _ in 0..TRIES {
        let overview = open(machine, layout).overview().map_err(of_store)?;
        let head = overview.ledger.clone();
        let mut plan = StorePlan::records(head, first.note.at(), Word::Purge, vec![]);
        for one in all {
            for (remote, commit) in refs_in(&overview, one.session.id()) {
                let _ = match remote {
                    None => plan.delete_session(&one.session, commit),
                    Some(remote) => {
                        plan.keep_remote_session(&remote, one.session.id(), Some(commit), None)
                    }
                };
            }
        }
        if plan.is_empty() {
            return Ok(());
        }
        let applied = open(machine, layout).apply(&plan, lock);
        if applied.map_err(of_store)? != Applied::Moved {
            return Ok(());
        }
    }
    Err(of_store(StoreError::Busy))
}

pub fn state_file(layout: &Layout, directory: &str, session: &SessionKey) -> String {
    let id = session.id().as_str();
    format!("{}/state/{directory}/{id}", layout.register())
}

/// Whether a local ref or state file is evidence of the session when a tombstone arrives.
pub(super) fn has_local(
    machine: &mut impl Machine,
    layout: &Layout,
    overview: &Overview,
    session: &SessionKey,
) -> Result<bool, register_host::HostError> {
    let id = session.id();
    // Read refs before the marker: without locks a writer can mark a draft and drop its ref between the two reads (D112).
    if overview.sessions.contains_key(id)
        || overview.drafts_of(id).next().is_some()
        || open(machine, layout).has_draft_marker(id)?
    {
        return Ok(true);
    }
    for directory in STATE {
        if there(machine.metadata(&state_file(layout, directory, session)))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Removes the state files of the sessions and the events that wait for them. What went wrong is a sentence each. The caller has the
/// lock of the store, where the file system has locks.
pub(super) fn remove_state(
    machine: &mut impl Machine,
    layout: &Layout,
    sessions: &BTreeSet<SessionKey>,
    lock: Locked,
    program: &str,
) -> Vec<String> {
    if sessions.is_empty() {
        return Vec::new();
    }
    let mut problems = Vec::new();
    // A removal without locks can run beside a drain. It must never replace the drain's failure counts.
    // Its next ordinary write of tried drops all old watches. Missing session state invalidates them meanwhile.
    if lock == Locked::Held
        && let Ok(Parsed::Known(tried)) = crate::drain::tried(machine, layout)
    {
        let ids = sessions
            .iter()
            .map(|session| session.id().clone())
            .collect();
        if let Some(bytes) = tried.without_watches(&ids).and_then(|after| after.encode()) {
            let path = format!("{}/state/tried", layout.register());
            problems.extend(machine.write_file_atomic(&path, &bytes).err());
        }
    }
    for directory in STATE {
        // What a killed writer left there can be of one of them, and no listing shows it.
        let unfinished = format!("{}/state/{directory}/{TEMPORARY}", layout.register());
        problems.extend(there(machine.remove_file(&unfinished)).err());
        for session in sessions {
            let path = state_file(layout, directory, session);
            problems.extend(there(machine.remove_file(&path)).err());
        }
    }
    problems.extend(events::remove(machine, layout, sessions).err());
    let problems = problems.iter();
    problems
        .map(|error| advice::of_host(error, program))
        .collect()
}

/// What a removal came to.
#[derive(Default)]
pub struct Removed {
    /// What could not be removed or found out, a sentence each.
    pub problems: Vec<String>,
    /// What keeps something that no ref of gitregister reaches. It is asked only when nothing went wrong.
    pub unreached: Option<Unreached>,
    /// The removal must wait for a repair on the person's word.
    pub deferred: Option<String>,
}

/// Takes the sessions out of this clone: their refs, state files and waiting events, and every object that no ref leads to.
/// Without locks no object goes and they stay open even if there is none right now (D94).
/// The files that say so are there. They lose their `here` only when nothing went wrong and the store, asked afterwards, has
/// nothing that is not gitregister's to keep.
pub fn remove(
    machine: &mut impl Machine,
    layout: &Layout,
    all: &mut [Leaving],
    lock: Locked,
    program: &str,
) -> Removed {
    let of_store = |error| advice::of_store(&error, program);
    let forgotten = forget(machine, layout, all, lock, program);
    let mut problems: Vec<String> = forgotten.err().into_iter().collect();
    let sessions = all.iter().map(|one| one.session.clone()).collect();
    problems.extend(remove_state(machine, layout, &sessions, lock, program));
    if lock == Locked::Unsupported {
        return Removed {
            problems,
            unreached: None,
            deferred: Some(super::left::deferred(program)),
        };
    }
    let removed = open(machine, layout).remove_unreferenced(lock);
    problems.extend(removed.err().map(of_store));
    let mut unreached = None;
    if problems.is_empty() {
        match open(machine, layout).unreached() {
            Ok(found) => unreached = found,
            Err(error) => problems.push(of_store(error)),
        }
    }
    if problems.is_empty() && unreached.is_none() {
        for one in all {
            let done = finish_here(machine, layout, one.session.id(), &mut one.note, program);
            problems.extend(done.err());
        }
    }
    Removed {
        problems,
        unreached,
        deferred: None,
    }
}

/// After the object check, retire this session's draft marker before clearing `here` (D112).
/// A failure or a kill between the two leaves the removal open for the next command.
pub fn finish_here(
    machine: &mut impl Machine,
    layout: &Layout,
    id: &SessionId,
    note: &mut Purging,
    program: &str,
) -> Result<(), String> {
    open(machine, layout)
        .clear_draft_marker(id)
        .map_err(|error| advice::of_host(&error, program))?;
    // The caller reports from this note. Keep `here` in it if the final write fails.
    let mut finished = note.clone();
    finished.finish_here();
    purging::write(machine, layout, id, &finished, program)?;
    *note = finished;
    Ok(())
}

/// The key of each of these sessions that the ledger in this commit says is purged.
pub fn purged_in(
    host: &mut impl Host,
    layout: &Layout,
    head: Option<&CommitId>,
    ids: &[SessionId],
) -> Result<BTreeMap<SessionId, SessionKey>, StoreError> {
    let Some(head) = head.filter(|_| !ids.is_empty()) else {
        return Ok(BTreeMap::new());
    };
    let part = open(host, layout).read_ledger_part(head, &[], ids)?;
    let states = part.ledger.sessions().into_iter();
    let states = states.filter(|state| state.purged() && ids.contains(state.session().id()));
    Ok(states
        .map(|state| (state.session().id().clone(), state.session().clone()))
        .collect())
}

/// The same for the ledger of this clone.
pub fn purged(
    host: &mut impl Host,
    layout: &Layout,
    ids: &[SessionId],
    program: &str,
) -> Result<BTreeMap<SessionId, SessionKey>, String> {
    let of_store = |error| advice::of_store(&error, program);
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let head = open(host, layout).ledger_head().map_err(of_store)?;
    purged_in(host, layout, head.as_ref(), ids).map_err(of_store)
}

/// What was done before a command goes to the remotes.
#[derive(Default)]
pub struct Again {
    /// What went wrong, a sentence each. What is left is found again by [`super::left::tell`].
    pub problems: Vec<String>,
    /// Why it could not be told whether a purge was cut short. The register cannot be read then, and every remote that the
    /// command goes to says that better.
    pub unknown: Option<String>,
    /// What a person should know, a sentence each.
    pub notes: Vec<String>,
    /// What was read for that and is needed again.
    pub before: Before,
}

/// Goes on with each purge that is not known to be finished in this clone, and with each that left no file. The command goes
/// on, whatever goes wrong.
pub fn again(machine: &mut impl Machine, layout: &Layout, program: &str) -> Again {
    let mut again = Again::default();
    let notes = match open_here(machine, layout, program) {
        Ok(notes) => notes,
        Err(problem) => {
            again.problems.push(problem);
            return again;
        }
    };
    let noted = notes.iter().map(|(id, _)| id.clone()).collect();
    let mut cut = BTreeMap::new();
    match cut_short::look(machine, layout, &noted, program) {
        Ok(found) => (cut, again.before) = (found.sessions, found.before),
        Err(problem) => again.unknown = Some(problem),
    }
    // Nearly always there is nothing to do, and then nobody has to wait for the lock.
    if notes.is_empty() && cut.is_empty() {
        return again;
    }
    // It moves refs, and what was read of them is old then.
    again.before.forget_kept();
    match take_lock(machine, layout, program) {
        Ok(lock) => {
            let done = again_locked(machine, layout, cut, &mut again.notes, lock, program);
            // The system releases it when this program ends, if this fails.
            let _ = machine.unlock(&layout.lock());
            again.problems = done.unwrap_or_else(|problem| vec![problem]);
        }
        Err(problem) => again.problems.push(problem),
    }
    again
}

/// The purges that are not known to be finished in this clone.
pub(super) fn open_here(
    host: &mut impl Host,
    layout: &Layout,
    program: &str,
) -> Result<Vec<(SessionId, Purging)>, String> {
    let notes = purging::all(host, layout);
    let mut notes = notes.map_err(|error| advice::of_host(&error, program))?;
    let is_open = |note: &Purging| note.is_open_here();
    notes.known.retain(|(_, note)| is_open(note));
    Ok(notes.known)
}

fn again_locked(
    machine: &mut impl Machine,
    layout: &Layout,
    cut: BTreeMap<SessionId, SessionKey>,
    told: &mut Vec<String>,
    lock: Locked,
    program: &str,
) -> Result<Vec<String>, String> {
    let notes = open_here(machine, layout, program)?;
    let ids: Vec<SessionId> = notes.iter().map(|(id, _)| id.clone()).collect();
    let purged = purged(machine, layout, &ids, program)?;
    let (mut all, mut problems) = (Vec::new(), Vec::new());
    if !cut.is_empty() {
        let noted = ids.into_iter().collect();
        (all, problems) = cut_short::leaving(machine, layout, cut, &noted, told, program)?;
    }
    for (id, mut note) in notes {
        if note.kind() == Kind::Scrub && !purged.contains_key(&id) {
            if let Err(problem) =
                super::scrubbing::finish(machine, layout, &mut note, lock, program)
            {
                problems.push(problem);
            }
            continue;
        }
        match resume(machine, layout, purged.get(&id), id, note, lock, program) {
            Ok(mut one) => {
                one.note.name(&one.session);
                all.push(one);
            }
            Err(problem) => problems.push(problem),
        }
    }
    if !all.is_empty() {
        let removed = remove(machine, layout, &mut all, lock, program);
        problems.extend(removed.problems);
        problems.extend(removed.deferred);
    }
    Ok(problems)
}

/// A tombstone can be missing after a kill between the file and the ledger change.
/// Look for copies again, because a sync could have sent the session in between.
fn resume(
    machine: &mut impl Machine,
    layout: &Layout,
    buried: Option<&SessionKey>,
    id: SessionId,
    mut note: Purging,
    lock: Locked,
    program: &str,
) -> Result<Leaving, String> {
    if let Some(session) = buried {
        return Ok(Leaving {
            session: session.clone(),
            note,
        });
    }
    let Some(session) = note.session().cloned() else {
        return Err(format!(
            "a deletion of the session {} is not finished, and nothing here says which session that is. Run '{program} purge <session>' with its whole key.",
            short(id.as_str())
        ));
    };
    let overview = open(machine, layout)
        .overview()
        .map_err(|error| advice::of_store(&error, program))?;
    let is_ordered = note.is_ordered(false);
    let stamp = purging::stamp(machine);
    let copies = Copies::read(&mut open(machine, layout), &overview.remotes);
    note.add(copies.may_hold(&session, stamp));
    if is_ordered {
        note.order();
    }
    let leaving = Leaving { session, note };
    leaving.write(machine, layout, program)?;
    leaving.bury(machine, layout, lock, program)?;
    Ok(leaving)
}

/// Step 4 of repair on the person's word. The files returned are exactly those whose removal was prepared,
/// as they were on disk. Nobody may finish a removal that started after those files were read.
pub fn for_repair(
    machine: &mut impl Machine,
    layout: &Layout,
    program: &str,
) -> Result<Vec<(SessionId, Purging)>, String> {
    let notes = purging::all(machine, layout).map_err(|error| advice::of_host(&error, program))?;
    if let Some(problem) = notes.unreadable(program).next() {
        return Err(problem);
    }
    let notes: Vec<_> = notes
        .known
        .into_iter()
        .filter(|(_, note)| note.is_open_here())
        .collect();
    let ids: Vec<_> = notes.iter().map(|(id, _)| id.clone()).collect();
    let buried = purged(machine, layout, &ids, program)?;
    let mut all = Vec::new();
    let mut expected = Vec::new();
    let lock = Locked::Unsupported;
    for (id, note) in notes {
        if note.kind() == Kind::Scrub && !buried.contains_key(&id) {
            super::scrubbing::prepare(machine, layout, &note, lock, program)?;
            expected.push((id, note));
        } else {
            let one = resume(
                machine,
                layout,
                buried.get(&id),
                id.clone(),
                note,
                lock,
                program,
            )?;
            expected.push((id, one.note.clone()));
            all.push(one);
        }
    }
    forget(machine, layout, &all, lock, program)?;
    let sessions = all.into_iter().map(|one| one.session).collect();
    let problems = remove_state(machine, layout, &sessions, lock, program);
    if !problems.is_empty() {
        return Err(problems.join(" "));
    }
    Ok(expected)
}
