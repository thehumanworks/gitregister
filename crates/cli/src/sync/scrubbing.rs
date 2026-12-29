//! The local part of a scrub (D71, D77). Once the ledger contains its tombstones, every step here can be repeated.
//! A fetch that can bring the old content back reopens this work before Git sees the session in the store.

use super::{
    leaving, left,
    purging::{self, Note},
};
use crate::advice;
use crate::machine::Machine;
use crate::place::{open, take_lock};
use register_core::ids::{SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::plan::{StorePlan, Word};
use register_core::sync::purge::{Kind, Purging};
use register_core::sync::scrub;
use register_host::{Applied, Layout, Locked, StoreError};
use std::collections::BTreeSet;

/// What a reader says when the run ended before its ledger commit.
pub fn repeat(session: &SessionKey, program: &str) -> String {
    format!(
        "A scrub stopped before it wrote the tombstones. Run '{program} scrub {}' again.",
        session.as_str()
    )
}

/// Mark the fetch under the lock. Returns true if this fetch opened the file here. A pending purge takes priority,
/// also between the file and the purge tombstone.
pub fn before_fetch(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionKey,
    ledger: &Ledger,
    program: &str,
) -> Result<bool, String> {
    let id = session.id();
    let earlier =
        match purging::read(machine, layout, id).map_err(|e| advice::of_host(&e, program))? {
            Some(Note::Known(note)) => Some(note),
            None => None,
            Some(Note::Newer | Note::Damaged) => {
                return Err(format!(
                    "A deletion of {} cannot be read. Check it with a newer gitregister.",
                    session.as_str()
                ));
            }
        };
    let purged = || {
        format!(
            "{} is being purged. Run '{program} purge {}' again.",
            session.as_str(),
            session.as_str()
        )
    };
    if earlier
        .as_ref()
        .is_some_and(|one| one.kind() == Kind::Purge)
    {
        return Err(purged());
    }
    let Some(at) = scrub::latest(session, ledger) else {
        return Ok(false);
    };
    if earlier.as_ref().is_some_and(Purging::is_open_here) {
        return Ok(false);
    }
    let at = earlier.as_ref().map_or(at, Purging::at);
    let note = Purging::scrub(session, at, vec![], earlier, BTreeSet::new()).ok_or_else(purged)?;
    purging::write(machine, layout, id, &note, program)?;
    Ok(true)
}

/// A fetch without a push, which checked that the objects were removed while still holding the lock.
pub fn after_fetch(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionKey,
    program: &str,
) -> Result<(), String> {
    let id = session.id();
    if let Some(Note::Known(mut note)) =
        purging::read(machine, layout, id).map_err(|e| advice::of_host(&e, program))?
        && note.kind() == Kind::Scrub
        && note.is_open_here()
    {
        note.finish_here();
        purging::write(machine, layout, id, &note, program)?;
    }
    Ok(())
}

/// What is known of the scrub, under the same lock that removes refs.
fn ledger(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionId,
    program: &str,
) -> Result<Ledger, String> {
    let mut store = open(machine, layout);
    let of_store = |error| advice::of_store(&error, program);
    let Some(head) = store.ledger_head().map_err(of_store)? else {
        return Ok(Ledger::new());
    };
    let part = store
        .read_ledger_part(&head, &[], std::slice::from_ref(session))
        .map_err(of_store)?;
    Ok(part.ledger)
}

/// Has the ledger reached the tombstones of this scrub?
pub(super) fn written(
    machine: &mut impl Machine,
    layout: &Layout,
    note: &Purging,
    program: &str,
) -> Result<bool, String> {
    let Some(session) = note.session() else {
        return Ok(false);
    };
    Ok(scrub::written(
        session,
        note.at(),
        &ledger(machine, layout, session.id(), program)?,
    ))
}

/// Check the tombstones and remove every ref of the scrub before the prune.
pub(super) fn prepare(
    machine: &mut impl Machine,
    layout: &Layout,
    note: &Purging,
    lock: Locked,
    program: &str,
) -> Result<SessionId, String> {
    let session = note
        .session()
        .cloned()
        .ok_or("The scrub's file has no session key. Run scrub again.")?;
    let here = ledger(machine, layout, session.id(), program)?;
    if !scrub::written(&session, note.at(), &here) {
        return Err(repeat(&session, program));
    }
    remove_refs(machine, layout, note, (&session, &here), lock, program)?;
    Ok(session.id().clone())
}

/// Finish here in a hold of the lock. Re-read the ledger under it. The file stays when any step fails.
pub fn finish(
    machine: &mut impl Machine,
    layout: &Layout,
    note: &mut Purging,
    lock: Locked,
    program: &str,
) -> Result<(), String> {
    let id = prepare(machine, layout, note, lock, program)?;
    if lock == Locked::Unsupported {
        return Err(left::deferred(program));
    }
    let mut store = open(machine, layout);
    let removed = store
        .remove_unreferenced(lock)
        .and_then(|()| store.unreached());
    if let Some(unreached) = removed.map_err(|e| advice::of_store(&e, program))? {
        return Err(left::kept_by(layout, &unreached));
    }
    note.finish_here();
    purging::write(machine, layout, &id, note, program)
}

/// Keep other snapshots in our own tree. A remote ref is a copy, never edited. When the last remote is done the
/// remote refs are also the receipts for sending a held snapshot. No receipt means that its only copy might be here.
fn remove_refs(
    machine: &mut impl Machine,
    layout: &Layout,
    note: &Purging,
    (session, ledger): (&SessionKey, &Ledger),
    lock: Locked,
    program: &str,
) -> Result<(), String> {
    let of_store = |error| advice::of_store(&error, program);
    let busy = || of_store(StoreError::Busy);
    let state = ledger.session(session).ok_or_else(busy)?;
    if state.purged() {
        return Err(busy());
    }
    let id = session.id();
    let refs = leaving::refs(machine, layout, id).map_err(of_store)?;
    let mut store = open(machine, layout);
    let mut trees = Vec::new();
    let mut gone: BTreeSet<_> = state.scrubbed().iter().cloned().collect();
    for (remote, commit) in refs {
        let tree = store.read_session_at(session, &commit).map_err(of_store)?;
        if note.remotes().is_empty() && remote.is_some() {
            gone.extend(
                tree.snapshots()
                    .into_iter()
                    .filter(|id| note.held().contains(*id))
                    .cloned(),
            );
        }
        trees.push((remote, tree));
    }
    let head = store.ledger_head().map_err(of_store)?;
    let mut plan = StorePlan::records(head, note.at(), Word::Scrub, []);
    let mut changed = false;
    for (remote, tree) in trees {
        let snapshots = tree.snapshots();
        if !snapshots.iter().any(|id| gone.contains(*id)) {
            continue;
        }
        changed = true;
        let old = tree.commit().clone();
        if let Some(remote) = remote {
            plan.keep_remote_session(&remote, id, Some(old), None)
                .map_err(|e| e.to_string())?;
        } else {
            let keep = snapshots.into_iter().filter(|id| !gone.contains(*id));
            let keep = keep
                .map(|id| tree.kept(id).ok_or_else(busy))
                .collect::<Result<Vec<_>, _>>()?;
            if keep.is_empty() {
                plan.delete_session(session, old)
                    .map_err(|e| e.to_string())?;
            } else {
                plan.replace_session(session, Some(old), keep)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    if changed && store.apply(&plan, lock).map_err(of_store)? == Applied::Moved {
        return Err(busy());
    }
    Ok(())
}

/// Finish what a push or a failed attempt could have brought back. The file may now be a purge's.
pub(super) fn after_push(
    machine: &mut impl Machine,
    layout: &Layout,
    program: &str,
) -> Result<(), String> {
    let waiting = |note: &Purging| note.kind() == Kind::Scrub && note.is_open_here();
    if !leaving::open_here(machine, layout, program)?
        .iter()
        .any(|(_, note)| waiting(note))
    {
        return Ok(());
    }
    let lock = take_lock(machine, layout, program)?;
    let mut again = || {
        for (_, mut note) in leaving::open_here(machine, layout, program)? {
            if waiting(&note) {
                finish(machine, layout, &mut note, lock, program)?;
            }
        }
        Ok(())
    };
    let done = again();
    let _ = machine.unlock(&layout.lock());
    done
}

/// Under the repair lock. An uncommitted replacement must not be taken for a capture that lost its entry.
pub fn repair(
    machine: &mut impl Machine,
    layout: &Layout,
    lock: Locked,
    program: &str,
) -> Result<Vec<(SessionId, String)>, String> {
    let mut left = Vec::new();
    for (id, mut note) in leaving::open_here(machine, layout, program)? {
        if note.kind() == Kind::Scrub
            && let Err(problem) = finish(machine, layout, &mut note, lock, program)
        {
            left.push((id, problem));
        }
    }
    Ok(left)
}
