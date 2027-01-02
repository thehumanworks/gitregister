//! A merge that was interrupted, as found by doctor and ended by repair (D76).
//! The two trees are looked at. Either commit alone can have moved since.

use register_core::event::RemoteName;
use register_core::sync::receive::is_cut_short;
use register_host::{Host, HostError, Layout, Limits, Locked, StoreError};

use super::receive::{Asked, Run};
use super::state::Files;
use crate::advice;
use crate::machine::Machine;
use crate::place::open;

pub fn pending(host: &mut impl Host, layout: &Layout) -> Result<Vec<RemoteName>, StoreError> {
    let mut store = open(host, layout);
    let overview = store.overview()?;
    let mut own = None;
    let mut pending = Vec::new();
    for (name, kept) in overview.remotes {
        let Some(commit) = kept.ledger else { continue };
        if Some(&commit) == overview.ledger.as_ref() {
            continue;
        }
        let Some(remote) = RemoteName::new(&name) else {
            continue;
        };
        // As for fetch: a copy that Git cannot list, or that is no ledger, has nothing to give.
        // The check of what each ref needs names one whose objects are gone, and says what helps.
        let copy = match store.ledger_paths(&commit) {
            Ok(paths) => paths,
            Err(
                StoreError::Damaged { .. }
                | StoreError::Ledger { .. }
                | StoreError::Host(HostError::GitFailed { .. }),
            ) => continue,
            Err(error) => return Err(error),
        };
        if own.is_none() {
            own = Some(match &overview.ledger {
                Some(head) => store.ledger_paths(head)?,
                None => Vec::new(),
            });
        }
        let paths = own.as_deref().unwrap_or_default();
        if is_cut_short(
            copy.iter().map(String::as_str),
            paths.iter().map(String::as_str),
        ) {
            pending.push(remote);
        }
    }
    Ok(pending)
}

/// Step 4 only, in the caller's hold of the lock. No look at a remote and no
/// change of trust. In particular the usual purge file precedes its tombstone.
pub fn finish(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    lock: Locked,
    program: &str,
) -> Result<bool, String> {
    let files =
        Files::find(machine, layout, remote).map_err(|error| advice::of_host(&error, program))?;
    let asked = Asked {
        accept: false,
        with_heads: false,
        with_sessions: false,
        is_dry: false,
        limits: Limits::default(),
        program,
        before: None,
    };
    let run = Run {
        layout,
        remote,
        files,
        asked: &asked,
    };
    run.may_use_files(machine).map_err(|stop| stop.problem)?;
    run.end_locked(machine, lock)
        .map(|merge| merge.is_some())
        .map_err(|stop| stop.problem)
}
