//! A remote whose name got other letters, on a file system that takes the two names for one. The user renames or removes the
//! directory with its state files, as [`crate::advice::of_other_name`] says; what the store keeps under the old name
//! follows it here. Until it does, Git can make no ref with the new name.

use register_core::event::RemoteName;
use register_core::ids::Time;
use register_core::plan::{StorePlan, Word};
use register_host::{Applied, Layout, Locked, OfRemote, StoreError};

use crate::machine::Machine;
use crate::place::{open, there};

/// What the store keeps under names that this file system takes for that of `remote`. Nearly always there is none.
pub fn others(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
) -> Result<Vec<(RemoteName, OfRemote)>, StoreError> {
    // Every repository has the file `HEAD`, and none has one that is called like this. Where the two are two, so are the
    // names of the remotes.
    let probe = format!("{}/head", layout.store());
    if there(machine.metadata(&probe))?.is_none() {
        return Ok(Vec::new());
    }
    let name = remote.as_str();
    let all = open(machine, layout).remotes()?.into_iter();
    let others = all.filter(|(other, _)| other != name && other.eq_ignore_ascii_case(name));
    let others = others.filter_map(|(other, kept)| Some((RemoteName::new(&other)?, kept)));
    Ok(others.collect())
}

/// Removes what the store keeps under those names, and with `is_same` keeps the first of them under the name of `remote`.
/// `lock` is what was answered for the lock of the store. False when somebody else changed a ref meanwhile.
pub fn follow(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    others: &[(RemoteName, OfRemote)],
    is_same: bool,
    at: Time,
    lock: Locked,
) -> Result<bool, StoreError> {
    // The new refs cannot be made while the old ones are there, so they are written in a transaction of their own. After
    // an end between the two the state file still has the commit that was accepted, and the fetch writes the ref again.
    for (other, kept) in others {
        if !write(machine, layout, (other, kept), false, at, lock)? {
            return Ok(false);
        }
    }
    match others.first().filter(|_| is_same) {
        Some((_, kept)) => write(machine, layout, (remote, kept), true, at, lock),
        None => Ok(true),
    }
}

/// Makes or removes the refs for what is kept of a remote.
fn write(
    machine: &mut impl Machine,
    layout: &Layout,
    (remote, kept): (&RemoteName, &OfRemote),
    makes: bool,
    at: Time,
    lock: Locked,
) -> Result<bool, StoreError> {
    let mut store = open(machine, layout);
    let mut plan = StorePlan::records(store.ledger_head()?, at, Word::Records, []);
    let change = |commit| match makes {
        true => (None, Some(commit)),
        false => (Some(commit), None),
    };
    let mut is_planned = true;
    if let Some(commit) = &kept.ledger {
        let (old, new) = change(commit.clone());
        is_planned &= plan.keep_remote_ledger(remote, old, new).is_ok();
    }
    for (session, commit) in &kept.sessions {
        let (old, new) = change(commit.clone());
        let planned = plan.keep_remote_session(remote, session, old, new);
        is_planned &= planned.is_ok();
    }
    Ok(is_planned && store.apply(&plan, lock)? != Applied::Moved)
}
