//! A purge that left no file (ARCHITECTURE section 5.6): the ledger of this clone has the tombstone, a ref of the session is
//! still in the store, and no file says that something is left to do. The order of a purge cannot leave that; a store that an
//! earlier version wrote can, and so can a power loss. `sync` and `fetch` look for one before anything else.
//!
//! Nearly always there is none. What was read to find that out is what the first remote needs next, so it is kept for it, and
//! the look costs no call of Git then.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::sync::purge::purged_at;
use register_host::{Layout, OfRemote, Overview};

use super::copies::Copies;
use super::leaving::{Leaving, purged};
use super::purging::{self, Note};
use crate::advice;
use crate::machine::Machine;
use crate::place::open;

/// What the look read. Each part is given once, to the first who asks.
#[derive(Debug, Default)]
pub struct Before {
    /// What the store kept of the remotes. None when that may have changed since.
    kept: RefCell<Option<BTreeMap<String, OfRemote>>>,
    /// The ledger of this clone and its commit. What is in a commit never changes.
    own: RefCell<Option<(CommitId, Ledger)>>,
}

impl Before {
    /// The commit that the store kept as the ledger of the remote, or none when that has to be asked. A run takes it for its
    /// first look only, and asks the store again when it has the lock.
    pub(super) fn kept(&self, remote: &RemoteName) -> Option<Option<CommitId>> {
        let mut kept = self.kept.take()?;
        Some(kept.remove(remote.as_str()).and_then(|kept| kept.ledger))
    }

    /// The command changes a ref, so what was read is old.
    pub(super) fn forget_kept(&self) {
        self.kept.take();
    }

    /// The ledger in this commit, if it is the one that was read.
    pub(super) fn own(&self, head: &CommitId) -> Option<Ledger> {
        let mut own = self.own.borrow_mut();
        let own = own.take_if(|(commit, _)| commit == head);
        own.map(|(_, ledger)| ledger)
    }
}

/// What the look found.
#[derive(Default)]
pub(super) struct Found {
    pub sessions: BTreeMap<SessionId, SessionKey>,
    pub before: Before,
}

/// Looks for the sessions that are purged and have a ref here, but for those that `noted` has. The error is that this cannot be
/// told.
pub(super) fn look(
    machine: &mut impl Machine,
    layout: &Layout,
    noted: &BTreeSet<SessionId>,
    program: &str,
) -> Result<Found, String> {
    let overview = open(machine, layout).overview();
    let overview = overview.map_err(|error| advice::of_store(&error, program))?;
    let ids = candidates(&overview, noted);
    let mut found = Found::default();
    if let Some(head) = overview.ledger.filter(|_| !ids.is_empty()) {
        match open(machine, layout).read_ledger(&head) {
            Ok(ledger) => {
                let states = ledger.sessions().into_iter();
                let states = states.filter(|one| one.purged() && ids.contains(one.session().id()));
                let keys = states.map(|one| (one.session().id().clone(), one.session().clone()));
                found.sessions = keys.collect();
                found.before.own = RefCell::new(Some((head, ledger)));
            }
            // It can be too large to be read whole.
            Err(_) => {
                let ids: Vec<SessionId> = ids.into_iter().collect();
                found.sessions = purged(machine, layout, &ids, program)?;
            }
        }
    }
    found.before.kept = RefCell::new(Some(overview.remotes));
    Ok(found)
}

/// The sessions with a ref in the store, without those of a note.
fn candidates(overview: &Overview, noted: &BTreeSet<SessionId>) -> BTreeSet<SessionId> {
    let ids = overview.of_sessions().map(|(session, _)| session);
    ids.filter(|id| !noted.contains(id)).cloned().collect()
}

/// These sessions as they are to go, those that still have a ref: another command can have finished one before this one got the
/// lock. The file of each is written. What went wrong is a sentence each, and nothing goes then of the session. `told` gets what a
/// person should know beside that.
pub(super) fn leaving(
    machine: &mut impl Machine,
    layout: &Layout,
    sessions: BTreeMap<SessionId, SessionKey>,
    noted: &BTreeSet<SessionId>,
    told: &mut Vec<String>,
    program: &str,
) -> Result<(Vec<Leaving>, Vec<String>), String> {
    let of_store = |error| advice::of_store(&error, program);
    let overview = open(machine, layout).overview().map_err(of_store)?;
    let ids = candidates(&overview, noted);
    let copies = Copies::read(&mut open(machine, layout), &overview.remotes);
    let (mut all, mut problems) = (Vec::new(), Vec::new());
    for (id, session) in sessions {
        if !ids.contains(&id) {
            continue;
        }
        let part = match &overview.ledger {
            Some(head) => {
                open(machine, layout).read_ledger_part(head, &[], std::slice::from_ref(&id))
            }
            None => continue,
        };
        let Some(at) = purged_at(&session, &part.map_err(of_store)?.ledger) else {
            continue;
        };
        let note = purging::read(machine, layout, &id);
        let note = note.map_err(|error| advice::of_host(&error, program))?;
        let is_damaged = note == Some(Note::Damaged);
        let earlier = match Note::earlier(note, layout, &id) {
            Ok(earlier) => earlier,
            Err(path) => {
                problems.push(format!(
                    "{} is purged and still in this clone, and what waits of its deletion was written by a newer gitregister: {path:?}. Nothing of it was removed. Use that gitregister.",
                    session.as_str()
                ));
                continue;
            }
        };
        let is_ordered = earlier.as_ref().is_some_and(|note| note.is_ordered(true));
        let remotes = copies.may_hold(&session, purging::stamp(machine));
        let mut leaving = Leaving::new(&session, at, remotes, earlier);
        if is_ordered {
            leaving.note.order();
        }
        if let Err(problem) = leaving.write(machine, layout, program) {
            problems.push(problem);
            continue;
        }
        if is_damaged {
            told.push(format!(
                "what waited of the deletion of {} could not be read, so it was written anew.",
                session.as_str()
            ));
        }
        all.push(leaving);
    }
    Ok((all, problems))
}
