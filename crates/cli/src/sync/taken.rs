//! What a tombstone that arrives takes from this clone, and what is noted of it before (ARCHITECTURE section 5.6, "A clone that
//! a tombstone reaches").

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::{Ledger, SessionState};
use register_core::sync::purge::{Kind, Purging, Waiting, knows, purged_at, unburied};
use register_core::sync::scrub;
use register_core::sync::transport::{RemoteRef, Seen};
use register_host::Locked;

use super::copies::Copies;
use super::leaving::{self, Leaving};
use super::left::kept_by;
use super::purging::{self, Note};
use super::receive::Run;
use super::received::Outcome;
use super::stop::Stop;
use super::trees::Cleaned;
use crate::machine::Machine;
use crate::place::open;

/// The purges that arrive with a merge.
#[derive(Default)]
pub(super) struct Arriving {
    /// Those with a file: something of the session can be here or at a remote.
    pub all: Vec<Leaving>,
    scrubs: Vec<Purging>,
    /// Those of which this clone has nothing at all.
    unseen: BTreeSet<SessionKey>,
    /// What a person should know, a sentence each.
    pub notes: Vec<String>,
}

/// What the merge starts from and what it comes to.
pub(super) struct Merging<'a> {
    pub before: &'a Ledger,
    /// The ledger of the remote, and whether the store has another one of it.
    pub theirs: &'a Ledger,
    pub is_new: bool,
    /// Whether the user accepted this history in the place of the one before. The store's copy is of the old one then, so every
    /// record of the new one counts as one that the remote did not have.
    pub is_accepted: bool,
    pub merged: &'a Ledger,
    /// What the look at the remote saw.
    pub seen: &'a Seen,
    /// The commits that lose their ref because of a tombstone.
    pub dropped: &'a [(SessionId, CommitId)],
}

impl Run<'_> {
    /// Writes the file of each session whose purge arrives, and of each that is purged here already and whose records come back
    /// from a remote without its tombstone, before any ref moves. A run that is killed after it is gone on from there, and not from
    /// here: a purge that this clone had already does not arrive again. The error is that one of the files cannot be written, and
    /// then nothing is merged.
    pub(super) fn arriving<M: Machine>(
        &self,
        machine: &mut M,
        merging: &Merging<'_>,
    ) -> Result<Arriving, Stop> {
        let here = |problem| Stop::for_now(Outcome::Incomplete, problem);
        let has_dropped: BTreeSet<&SessionId> = merging.dropped.iter().map(|(id, _)| id).collect();
        let was_purged = |session: &SessionKey| {
            let before = merging.before.session(session);
            before.is_some_and(|state| state.purged())
        };
        let comes = |state: &SessionState| {
            let session = state.session();
            !was_purged(session) || has_dropped.contains(session.id())
        };
        let mut states = merging.merged.sessions();
        let scrubbed = states
            .iter()
            .filter(|state| !state.purged() && !state.scrubbed().is_empty());
        let scrubs: Vec<_> = scrubbed
            .filter(|state| {
                let session = state.session();
                let old = merging.before.session(session);
                let new = old.is_none_or(|before| before.scrubbed() != state.scrubbed());
                new || has_dropped.contains(session.id())
                    || merging.is_new && scrub::brings(state, merging.theirs, None)
            })
            .cloned()
            .collect();
        states.retain(SessionState::purged);
        // The remote had nothing of these when they were purged here, so nobody was told there. Or it did not take the tombstone.
        let unburied = match merging.is_new {
            true => unburied(
                &states.iter().map(SessionState::session).collect(),
                merging.theirs,
            ),
            false => BTreeSet::new(),
        };
        let unburied: BTreeSet<SessionKey> = unburied.into_iter().cloned().collect();
        states.retain(|state| comes(state) || unburied.contains(state.session()));
        let mut arriving = Arriving::default();
        if states.is_empty() && scrubs.is_empty() {
            return Ok(arriving);
        }
        let layout = self.layout;
        let overview = open(machine, layout).overview();
        let overview = overview.map_err(|error| self.of_store(error))?;
        let copies = Copies::read(&mut open(machine, layout), &overview.remotes);
        for state in &scrubs {
            let session = state.session();
            let id = session.id();
            let old = merging.before.session(session);
            let new = old.is_none_or(|before| before.scrubbed() != state.scrubbed())
                || has_dropped.contains(id);
            if !new
                && !merging.is_accepted
                && !copies.brings_scrubbed(self.remote, state, merging.theirs)
            {
                continue;
            }
            let note = purging::read(machine, layout, id).map_err(|e| self.of_host(e))?;
            let earlier = Note::earlier(note, layout, id).map_err(|path| {
                here(format!(
                    "A newer gitregister wrote {path:?}. Use that version to finish the scrub."
                ))
            })?;
            if earlier
                .as_ref()
                .is_some_and(|note| note.kind() == Kind::Purge)
            {
                continue;
            }
            let stamp = purging::stamp(machine);
            let mut remotes = if new {
                copies.may_hold(session, stamp)
            } else {
                vec![]
            };
            let name = RemoteRef::session(id);
            let commit = name
                .as_ref()
                .and_then(|name| merging.seen.at(name))
                .cloned();
            let absent = name.is_none_or(|name| merging.seen.lacks(&name));
            if new
                && absent
                && earlier.is_none()
                && remotes.is_empty()
                && !knows(session, merging.before)
                && !overview.sessions.contains_key(id)
                && overview.drafts_of(id).next().is_none()
                && !leaving::has_state(machine, layout, session).map_err(|e| self.of_host(e))?
            {
                continue;
            }
            remotes.push(Waiting::new(self.remote, commit, stamp));
            let Some(at) = scrub::latest(session, merging.merged) else {
                continue;
            };
            // Keep the time of an unfinished local scrub. An unrelated tombstone cannot finish that one.
            let at = earlier.as_ref().map_or(at, Purging::at);
            if let Some(note) = Purging::scrub(session, at, remotes, earlier, BTreeSet::new()) {
                purging::write(machine, layout, id, &note, self.asked.program).map_err(here)?;
                arriving.scrubs.push(note);
            }
        }
        for state in &states {
            let session = state.session();
            let id = session.id();
            let has_come = comes(state);
            let comes_back =
                || merging.is_accepted || copies.brings(self.remote, session, merging.theirs);
            if !has_come && !comes_back() {
                continue;
            }
            let of_host = |error| self.of_host(error);
            let note = purging::read(machine, layout, id).map_err(of_host)?;
            let stamp = purging::stamp(machine);
            let is_damaged = note == Some(Note::Damaged);
            // When the records come back, the purge here has visited the others, or its file names them.
            let mut remotes = match has_come || is_damaged {
                true => copies.may_hold(session, stamp),
                false => Vec::new(),
            };
            let name = RemoteRef::session(id);
            let there = name.as_ref();
            let there = there.and_then(|name| merging.seen.at(name).cloned());
            // A look that did not ask for the ref does not know that it is gone.
            let can_be_there = name.is_some_and(|name| !merging.seen.lacks(&name));
            let has_something = knows(session, merging.before)
                || !remotes.is_empty()
                || can_be_there
                || note.is_some()
                || overview.sessions.contains_key(id)
                || overview.drafts_of(id).next().is_some()
                || leaving::has_state(machine, layout, session).map_err(of_host)?;
            if !has_something {
                arriving.unseen.insert(session.clone());
                continue;
            }
            // This remote is always one, whatever is known of it.
            remotes.push(Waiting::new(self.remote, there, stamp));
            let what = match has_come {
                true => format!("{} was purged there", session.as_str()),
                false => format!("it has records of {}, which is purged", session.as_str()),
            };
            let earlier = Note::earlier(note, layout, id).map_err(|path| {
                here(format!(
                    "{what}, and what waits of that deletion here was written by a newer gitregister: {path:?}. Nothing was merged. Use that gitregister."
                ))
            })?;
            let is_ordered = earlier.as_ref();
            let is_ordered = is_ordered.is_some_and(|note| note.is_ordered(was_purged(session)));
            let at = match purged_at(session, merging.merged) {
                Some(at) => at,
                None => self.now(machine)?,
            };
            let mut leaving = Leaving::new(session, at, remotes, earlier);
            if is_ordered {
                leaving.note.order();
            }
            let written = leaving.write(machine, layout, self.asked.program);
            written.map_err(here)?;
            if is_damaged {
                arriving.notes.push(format!(
                    "{what}. What waited of its deletion in this clone could not be read, so it was written anew."
                ));
            }
            arriving.all.push(leaving);
        }
        Ok(arriving)
    }

    /// Takes away what is here of these sessions, now that no ref leads to it. Gives the sessions, purged or scrubbed, of
    /// which the store may still have something.
    pub(super) fn take_away<M: Machine>(
        &self,
        machine: &mut M,
        arriving: &mut Arriving,
        has_scrubbed: bool,
        cleaned: &Cleaned,
        lock: Locked,
    ) -> Result<BTreeSet<SessionId>, Stop> {
        let (layout, program) = (self.layout, self.asked.program);
        let all = &mut arriving.all;
        let mut problems = leaving::remove_state(machine, layout, &arriving.unseen, program);
        if !all.is_empty() {
            // What keeps something is said at the end of the command, for every file with a removal that is not finished. That
            // nothing was deleted for want of locks is said here, where it is known.
            let removed = leaving::remove(machine, layout, all, lock, program);
            problems.extend(removed.problems);
            if let (Locked::Unsupported, Some(unreached)) = (lock, removed.unreached) {
                let note = kept_by(layout, &unreached, lock, program);
                arriving.notes.push(note);
            }
        } else if arriving.scrubs.is_empty() && (has_scrubbed || !cleaned.dropped.is_empty()) {
            let removed = open(machine, layout).remove_unreferenced(lock);
            removed.map_err(|error| self.of_store(error))?;
        }
        for note in &mut arriving.scrubs {
            if let Err(problem) = super::scrubbing::finish(machine, layout, note, lock, program) {
                problems.push(problem);
            }
        }
        if let Some(problem) = problems.into_iter().next() {
            return Err(Stop::for_now(Outcome::Incomplete, problem));
        }
        let left = all.iter().filter(|one| one.note.is_open_here());
        let mut left: BTreeSet<SessionId> = left.map(|one| one.session.id().clone()).collect();
        if !cleaned.dropped.is_empty() {
            let commits = cleaned.dropped.iter().map(|(_, commit)| commit.clone());
            let still_here = open(machine, layout).still_here(&commits.collect());
            let still_here = still_here.map_err(|error| self.of_store(error))?;
            let dropped = cleaned.dropped.iter();
            let dropped = dropped.filter(|(_, commit)| still_here.contains(commit));
            left.extend(dropped.map(|(id, _)| id.clone()));
        }
        Ok(left)
    }
}
