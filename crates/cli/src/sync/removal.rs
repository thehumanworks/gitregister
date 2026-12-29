//! What a purge does at a remote (ARCHITECTURE section 5.6): the tombstones of the session are published, and its ref is
//! deleted. `purge` does it for each remote that may hold something, and `sync` for what waits at the remote that it goes to.
//!
//! A deletion that the user asked for needs no consent, and one that a tombstone brought does ([`May`]). Everything else is as
//! for a remote that something is shared with: the steps 1 to 4, the push with its second try, and the start from the beginning
//! when the remote has moved.

mod scrub;

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::sync::purge::{
    Ending, Kind, Purging, Unfinished, deletes_content, knows, selection,
};
use register_core::sync::transport::{Remote, RemoteRef};
use register_core::sync::{Push, Tree, after, arrived};
use register_host::{Layout, Limits};

use super::gate::{Answer, Ordered, Rests};
use super::leaving;
use super::publish::TRIES;
use super::purging::{self, Look};
use super::receive::{Asked, Outcome, Received, Run, receive};
use super::sent::Sent;
use super::sessions::decide;
use super::state::Files;
use super::stop::Stop;
use super::synced::{Asking, Ended, Published, Signatures, Synced};
use super::there::{Own, There};
use crate::advice;
use crate::machine::Machine;
use crate::place::open;

/// What may be done at a remote beside a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum May {
    /// A person ordered the deletion in this clone. It needs no consent, because nothing but the ID of the session and a time
    /// is sent.
    DeleteAsOrdered,
    /// A tombstone brought the deletion, and whoever wrote it cannot make this clone write to a remote that its user never
    /// agreed to write to. So it is done only while a consent stands.
    DeleteWithConsent,
    /// Nothing is sent.
    Look,
}

/// What came of it.
pub struct Removed {
    pub session: SessionKey,
    pub ending: Ending,
    /// Whether the remote was looked at, still has something of the session, and nothing may be deleted there. The ending is no
    /// answer then.
    pub is_held: bool,
    /// This clone had the replacement only to finish the scrub.
    pub(super) was_held: bool,
    /// Where the remote is, the last problem, and what the remote or Git said.
    pub done: Synced,
    /// Why the end could not be noted in the file of the session.
    pub not_noted: Option<String>,
    /// What is remembered of why it is not finished, unless the receiving half has noted that already.
    stop: Option<Stop>,
}

/// What waits for `sync` at a remote.
pub enum Waited {
    /// A dry run finishes nothing.
    Left(SessionKey),
    Tried(Box<Removed>),
    /// It was not done, and why.
    Not(String),
}

/// How one try ended.
enum Came {
    /// With what the store has as the ledger of the remote after it.
    Over(Ending, Option<CommitId>),
    Held,
}

/// Removes a session from a remote and notes how that ended. The store is there and has the tombstone. What went wrong is in the
/// answer and is remembered, so that the other remotes go on. `signatures` is what the key answered for this remote before.
pub fn remove(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    session: &SessionKey,
    may: May,
    signatures: &mut Signatures,
    asking: &Asking<'_>,
) -> Removed {
    let asked = asked(asking);
    let mut removed = Removed {
        session: session.clone(),
        ending: Ending::Not(Unfinished::Unreachable),
        is_held: false,
        was_held: false,
        done: Synced::new(remote),
        not_noted: None,
        stop: None,
    };
    let run = match run_of(machine, layout, remote, &asked) {
        Ok(run) => run,
        Err(stop) => {
            removed.done.stop(Published::NotTried, stop);
            note_failure(machine, layout, remote, &mut removed, asking.program);
            return removed;
        }
    };
    removed.done.signatures = std::mem::take(signatures);
    let ended = run.remove(machine, may, &mut removed);
    *signatures = std::mem::take(&mut removed.done.signatures);
    if let Err((why, stop)) = ended {
        removed.ending = Ending::Not(why);
        // The deletion can have ended for a reason of its own after a key that gave no signature, which stays to be remembered.
        let of_key = signatures.refused.clone();
        let remembered = match stop.reason {
            Some(_) => stop.clone(),
            None => of_key.unwrap_or_else(|| stop.clone()),
        };
        // A look that did not come to its end says nothing of the deletion.
        let is_try = may != May::Look;
        if is_try {
            run.remember(machine, &remembered);
        }
        removed.done.stop(removed.done.published, stop);
        removed.stop = Some(remembered);
        if is_try {
            note_failure(machine, layout, remote, &mut removed, asking.program);
        }
    }
    if may != May::Look
        && let Err(problem) = super::scrubbing::after_push(machine, layout, asking.program)
    {
        removed.not_noted.get_or_insert(problem);
    }
    removed
}

/// Notes that a try did not end well.
fn note_failure(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    removed: &mut Removed,
    program: &str,
) {
    let look = Look {
        noted: None,
        copy: None,
    };
    let (id, ending) = (removed.session.id(), removed.ending);
    let noted = purging::settle(machine, layout, id, remote, ending, &look, program);
    removed.not_noted = noted.err();
}

/// Tries what waits at a remote, but for the sessions of `tried`, which gets those that this call takes. A key that gave no
/// signature for one of them is not asked for the others.
pub(super) fn finish(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    tried: &mut BTreeSet<SessionId>,
    signatures: &mut Signatures,
    asking: &Asking<'_>,
) -> Result<Vec<Waited>, String> {
    let program = asking.program;
    let notes = purging::all(machine, layout).map_err(|error| advice::of_host(&error, program))?;
    let mut waited = Vec::new();
    for (id, note) in notes.known {
        let Some(entry) = note.at_remote(remote) else {
            continue;
        };
        if !tried.insert(id.clone()) {
            continue;
        }
        if let (true, Some(session)) = (asking.is_dry, note.session()) {
            waited.push(Waited::Left(session.clone()));
            continue;
        }
        let purged = leaving::purged(machine, layout, std::slice::from_ref(&id), program)?;
        let session = match (purged.get(&id), note.kind(), note.session()) {
            (Some(session), _, _) => session.clone(),
            (None, Kind::Scrub, Some(session)) => {
                if !super::scrubbing::written(machine, layout, &note, program)? {
                    waited.push(Waited::Not(super::scrubbing::repeat(session, program)));
                    continue;
                }
                session.clone()
            }
            _ => {
                waited.push(Waited::Not(format!(
                    "a deletion of the session {} waits there, and the register does not say yet that it is purged. '{program} purge {}' goes on with it.",
                    short(&id),
                    note.session().map_or(short(&id), SessionKey::as_str)
                )));
                continue;
            }
        };
        if asking.is_dry {
            waited.push(Waited::Left(session));
            continue;
        }
        let may = match entry.is_ordered {
            true => May::DeleteAsOrdered,
            false => May::DeleteWithConsent,
        };
        let mut removed = remove(machine, layout, remote, &session, may, signatures, asking);
        removed.was_held = !note.held().is_empty();
        if let Some(problem) = removed.not_noted {
            return Err(problem);
        }
        waited.push(match removed.is_held {
            true if note.kind()==Kind::Scrub=>Waited::Not(format!(
                "A scrub of {key} is unfinished on this remote. Nobody agreed to share with it here. To remove old snapshots from it too, run '{program} scrub {key}'.",
                key=session.as_str()
            )),
            true => Waited::Not(format!(
                "{key} is purged, and this remote still has something of it. Nobody agreed to share with this remote in this clone, so nothing was deleted there: '{program} purge {key}' deletes it there too.",
                key = session.as_str()
            )),
            false => Waited::Tried(Box::new(removed)),
        });
    }
    Ok(waited)
}

/// Looks at a remote for each purge whose file names it, and takes it out of the file where nothing is left to do. Nothing is
/// sent, and what the remote still has is said by `status`, and by a `sync`. What is wrong with the look was said by the fetch
/// before it.
pub fn look(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    asking: &Asking<'_>,
) -> Result<(), String> {
    let program = asking.program;
    let notes = purging::all(machine, layout).map_err(|error| advice::of_host(&error, program))?;
    let waits = |note: &Purging| note.at_remote(remote).is_some();
    let waiting = notes.known.into_iter().filter(|(_, note)| waits(note));
    let mut ids = Vec::new();
    let mut sessions = Vec::new();
    for (id, note) in waiting {
        if note.kind() == Kind::Purge {
            ids.push(id);
        } else if let Some(session) = note.session()
            && super::scrubbing::written(machine, layout, &note, program)?
        {
            sessions.push(session.clone());
        }
    }
    sessions.extend(leaving::purged(machine, layout, &ids, program)?.into_values());
    for session in &sessions {
        // A look publishes nothing, so no key is asked.
        let signatures = &mut Signatures::default();
        let removed = remove(
            machine,
            layout,
            remote,
            session,
            May::Look,
            signatures,
            asking,
        );
        if let Some(problem) = removed.not_noted {
            return Err(problem);
        }
    }
    Ok(())
}

fn short(id: &SessionId) -> &str {
    crate::named::short(id.as_str())
}

/// Where a remote is, or why nothing may be deleted there now. Nobody is asked.
pub type Place = (Option<Remote>, Option<String>);

/// Finds that out for a dry run.
pub fn place(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    program: &str,
) -> Place {
    let asked = Asked {
        accept: false,
        with_heads: false,
        with_sessions: false,
        is_dry: true,
        limits: Limits::default(),
        program,
        before: None,
    };
    let place = run_of(machine, layout, remote, &asked).and_then(|run| run.place(machine));
    match place {
        Ok(Ok(place)) => (Some(place), None),
        Ok(Err((place, refusal))) => (place, Some(refused(&refusal))),
        Err(stop) => (None, Some(stop.problem)),
    }
}

fn refused(refusal: &str) -> String {
    format!("{refusal}. Until then nothing is deleted there.")
}

fn asked<'a>(asking: &Asking<'a>) -> Asked<'a> {
    Asked {
        accept: false,
        with_heads: false,
        with_sessions: true,
        is_dry: false,
        limits: asking.limits,
        program: asking.program,
        before: asking.before,
    }
}

fn run_of<'a>(
    machine: &mut impl Machine,
    layout: &'a Layout,
    remote: &'a RemoteName,
    asked: &'a Asked<'a>,
) -> Result<Run<'a>, Stop> {
    let files = Files::find(machine, layout, remote).map_err(|error| {
        let problem = advice::of_host(&error, asked.program);
        Stop::for_now(Outcome::Incomplete, problem)
    })?;
    Ok(Run {
        layout,
        remote,
        files,
        asked,
    })
}

impl Removed {
    /// Adds to what a sync came to why this is not finished, unless the sync has a problem of its own. That one is the same
    /// then, or has to be solved first.
    pub(super) fn pass_on(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        asking: &Asking<'_>,
        done: &mut Synced,
    ) {
        if self.ending.is_over() || !done.is_done() {
            return;
        }
        done.received
            .problem
            .clone_from(&self.done.received.problem);
        done.received.words.clone_from(&self.done.received.words);
        // A sync that finished has forgotten what was remembered before it.
        let asked = asked(asking);
        if let Some(stop) = &self.stop
            && let Ok(run) = run_of(machine, layout, &self.done.received.remote, &asked)
        {
            run.remember(machine, stop);
        }
    }
}

/// The ending that says best why a try stopped.
fn unfinished(published: Published, outcome: Outcome) -> Unfinished {
    match published {
        Published::Refused => Unfinished::Refused,
        Published::KeptMoving => Unfinished::KeptMoving,
        Published::NotSigned => Unfinished::NotSigned,
        Published::Unfit => Unfinished::Unfit,
        Published::Unreachable => Unfinished::Unreachable,
        Published::Done
        | Published::NothingToSend
        | Published::NotSent
        | Published::NotShared
        | Published::ShareAgain(_)
        | Published::NotTried => match outcome {
            // What the remote has is in the way, or a setting.
            Outcome::Unfit | Outcome::Replaced | Outcome::Missing | Outcome::Invalid => {
                Unfinished::Unfit
            }
            Outcome::Merged
            | Outcome::Unchanged
            | Outcome::NoLedger
            | Outcome::Incomplete
            | Outcome::Unreachable
            | Outcome::Busy => Unfinished::Unreachable,
        },
    }
}

impl Run<'_> {
    /// Tries it until what the last look rests on still holds when its end is noted.
    fn remove<M: Machine>(
        &self,
        machine: &mut M,
        may: May,
        removed: &mut Removed,
    ) -> Result<(), (Unfinished, Stop)> {
        let session = removed.session.clone();
        let (id, program) = (session.id(), self.asked.program);
        let mut last = Ended::Moved;
        while removed.done.tries < TRIES {
            removed.done.tries = removed.done.tries.saturating_add(1);
            // It is read before the remote is asked. A `sync` that notes a push there meanwhile gives it another stamp.
            let noted = purging::noted(machine, self.layout, id, self.remote);
            let noted = noted.map_err(|error| (Unfinished::Unreachable, self.of_host(error)))?;
            let ended = self.remove_once(machine, &session, may, &mut removed.done);
            match self.or_moved(machine, ended, &mut removed.done) {
                Ok(Came::Held) => {
                    removed.is_held = true;
                    removed.ending = Ending::Not(Unfinished::Unfit);
                    return Ok(());
                }
                Ok(Came::Over(ending, copy)) => {
                    let look = Look { noted, copy };
                    let layout = self.layout;
                    match purging::settle(machine, layout, id, self.remote, ending, &look, program)
                    {
                        Ok(false) => last = Ended::Moved,
                        settled => {
                            removed.ending = ending;
                            removed.not_noted = settled.err();
                            return Ok(());
                        }
                    }
                }
                Err(Ended::Stop(published, stop)) => {
                    removed.done.published = published;
                    return Err((unfinished(published, stop.outcome), stop));
                }
                Err(again) => last = again,
            }
        }
        Err(match last {
            Ended::Busy => (Unfinished::Unreachable, Stop::busy()),
            // This clone could not make or keep the commit, and the remote is not at fault.
            Ended::NotWhole(stop) => (Unfinished::Unreachable, stop),
            Ended::Moved | Ended::Stop(..) => (Unfinished::KeptMoving, self.kept_moving()),
        })
    }

    /// One look, and what it says is to be done. A deletion that is taken is an end, and so is a look that finds nothing left.
    /// After anything else that was sent the remote is looked at again: a transcript can have come before the tombstone.
    fn remove_once<M: Machine>(
        &self,
        machine: &mut M,
        session: &SessionKey,
        may: May,
        done: &mut Synced,
    ) -> Result<Came, Ended> {
        let here = Ended::here;
        let mut basis = None;
        let mut ordered = None;
        match may {
            May::DeleteAsOrdered => {
                let place = match self.place(machine).map_err(here)? {
                    Ok(found) => found,
                    Err((found, refusal)) => {
                        done.place = found;
                        let stop = Stop::for_now(Outcome::Unfit, refused(&refusal));
                        return Err(Ended::Stop(Published::Unfit, stop));
                    }
                };
                done.place = Some(place.clone());
                let key = self.key(machine).map_err(here)?;
                ordered = Some(Ordered { place, key });
            }
            May::DeleteWithConsent => {
                let gate = self.consent(machine).map_err(here)?;
                done.place = gate.place;
                if let Answer::Open(open) = gate.answer {
                    basis = Some(open);
                }
            }
            May::Look => {}
        }
        // Of a remote that is another one now the copy stays as it was.
        let before = open(machine, self.layout).remote_ledger(self.remote);
        let before = before.map_err(|error| here(self.of_store(error)))?;
        let received = receive(machine, self.layout, self.remote, self.asked);
        let is_done = received.is_done();
        done.received = done.received.clone().then(received);
        if !is_done {
            if self.has_nothing_of(machine, session, &done.received)? {
                done.received.problem = None;
                done.received.words = None;
                return Ok(Came::Over(Ending::NothingThere, before));
            }
            let stop = Stop {
                words: done.received.words.clone(),
                ..Stop::for_now(
                    done.received.outcome,
                    done.received.problem.clone().unwrap_or_default(),
                )
            };
            return Err(here(stop));
        }
        let base = self.base(machine, &done.received).map_err(here)?;
        self.stand(&base, done);
        let has_ref = base.sessions.contains_key(session.id());
        if !has_ref {
            let state = base.theirs.session(session);
            if state.is_some_and(|state| state.purged()) {
                return Ok(Came::Over(Ending::Done, base.commit));
            }
            if !knows(session, &base.theirs) {
                return Ok(Came::Over(Ending::NothingThere, base.commit));
            }
        }
        if let Some(state) = base.merged.session(session)
            && !state.purged()
        {
            if state.scrubbed().is_empty() {
                return Ok(Came::Held);
            }
            return self.rewrite(machine, session, &base, (may, ordered.as_ref()), done);
        }
        if let Some(basis) = &mut basis {
            basis.ledger.clone_from(&base.head);
        }
        let rests = match (&ordered, &basis) {
            (Some(ordered), _) => Rests::Removal(ordered),
            (None, Some(basis)) => Rests::Consent(basis),
            (None, None) => return Ok(Came::Held),
        };
        let selection = selection(session, &base.merged, &base.theirs);
        let next = after(&base.theirs, &base.merged, &selection);
        let next = next.map_err(|error| {
            let problem = format!("{error}. Run '{} verify'.", self.asked.program);
            here(Stop::for_now(Outcome::Incomplete, problem))
        })?;
        // One that could not be signed (REQ-LEDGER-004) stops here too, and the ref goes all the same.
        let mut published = Ok(base.commit.clone());
        if !selection.records.is_empty() {
            let paths = selection.records.iter();
            let paths = paths.map(|path| path.as_str().to_string());
            let sent = Sent::of_records(paths, arrived(&base.theirs, &next));
            let pushed = self.publish_ledger(machine, rests, &base, &selection, &next, sent, done);
            published = pushed.map(Some);
        }
        let tombstones = match &published {
            Ok(_) => Ok(()),
            Err(Ended::Stop(published, stop)) => Err(unfinished(*published, stop.outcome)),
            Err(Ended::Moved | Ended::NotWhole(_) | Ended::Busy) => Ok(()),
        };
        let mut copy = match published {
            Err(again @ (Ended::Moved | Ended::NotWhole(_) | Ended::Busy)) => return Err(again),
            Ok(_) if !has_ref => return Err(Ended::Moved),
            published => published,
        };
        if deletes_content(tombstones) && has_ref {
            // The tree goes whatever it holds, so nobody looks into it.
            let mut there = There::default();
            let tree = Tree::Holds(BTreeSet::new());
            there.trees.insert(session.id().clone(), tree);
            let visits = std::slice::from_ref(session);
            let mut decided = decide(visits, &base, &selection, &base.merged, &there, true);
            decided.retain(|one| one.push() == &Push::Delete);
            let own = Own::default();
            if self.push_sessions(
                machine, rests, &decided, &base, &selection, &there, &own, done,
            )? {
                return Err(Ended::Moved);
            }
            if let Err(Ended::Stop(_, stop)) = &mut copy {
                stop.problem
                    .push_str(" The transcripts of the session are deleted there all the same.");
            }
        }
        copy.map(|copy| Came::Over(Ending::Done, copy))
    }

    /// Whether a remote that is not the one it was, by its ledger, knows nothing of the session: its name leads to another
    /// repository now, or it lost everything.
    fn has_nothing_of<M: Machine>(
        &self,
        machine: &mut M,
        session: &SessionKey,
        received: &Received,
    ) -> Result<bool, Ended> {
        let is_another = matches!(received.outcome, Outcome::Replaced | Outcome::Missing);
        let of_session = RemoteRef::session(session.id());
        let has_ref = of_session.is_some_and(|name| received.seen.at(&name).is_some());
        if !is_another || has_ref {
            return Ok(false);
        }
        let Some(ledger) = received.ledger() else {
            return Ok(true);
        };
        // The receiving half has fetched it, and merged nothing of it. One that cannot be read may name the session.
        let ledger = open(machine, self.layout).read_ledger(ledger);
        Ok(ledger.is_ok_and(|ledger| !knows(session, &ledger)))
    }
}
