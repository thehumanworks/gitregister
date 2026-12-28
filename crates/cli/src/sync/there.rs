//! What is known before a selection: what the user set for each session, what the refs of the sessions on the remote hold, and
//! what this clone captured.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use register_core::ledger::{Ledger, SessionState};
use register_core::sync::transport::RemoteRef;
use register_core::sync::{
    Held, Item, Level, Selection, Snapshots, StateFile, States, Tree, Trees, Visit, Why,
    sessions_to_visit,
};
use register_host::transport::{Fetched, Transport, TransportError, Wanted};
use register_host::{EntryKind, Locked, SessionManifests, StoreError};

use super::receive::Run;
use super::stop::Stop;
use super::synced::{Base, Ended};
use super::trees::{Read, is_clean, keys, read};
use crate::machine::Machine;
use crate::place::{list, open, there};

/// The most that is read of a state file.
const MOST_READ: u64 = 1024 * 1024;

/// What the refs of the sessions on the remote hold, of those that were looked at.
#[derive(Default)]
pub(super) struct There {
    pub trees: Trees,
    pub manifests: BTreeMap<SessionId, SessionManifests>,
    /// Those whose commit the store does not have, because it is not a whole one. Git can replace none of them safely.
    not_here: BTreeSet<SessionId>,
}

impl There {
    /// Holds back what was selected for a ref whose old value could not be fetched.
    pub(super) fn hold_unread(&self, selection: &mut Selection) {
        let is_unread = |session: &SessionKey| self.not_here.contains(session.id());
        let unread = selection.snapshots.iter();
        let unread = unread.filter(|one| is_unread(&one.session));
        let held: Vec<Held> = unread
            .map(|one| Held {
                what: Item::Snapshot(one.session.clone(), one.snapshot.clone()),
                why: Why::InvalidTree,
            })
            .collect();
        if !held.is_empty() {
            selection.snapshots.retain(|one| !is_unread(&one.session));
            selection.held.extend(held);
            selection.held.sort_by(|a, b| a.what.cmp(&b.what));
        }
    }
}

/// What this clone captured, of the sessions that the remote lacks something of.
#[derive(Default)]
pub(super) struct Own {
    /// The snapshots that may be used.
    pub used: Snapshots,
    pub manifests: BTreeMap<SessionId, SessionManifests>,
}

impl Run<'_> {
    /// What the user set for each session.
    pub(super) fn states(&self, machine: &mut impl Machine) -> Result<States, Stop> {
        let of_host = |error| self.of_host(error);
        let directory = format!("{}/state/sharing", self.layout.register());
        let entries = list(machine, &directory).map_err(of_host)?;
        let entries = entries.map_or(Vec::new(), |listing| listing.entries);
        let mut states = States::new();
        for entry in entries {
            let Some(session) = SessionId::new(&entry.name) else {
                continue;
            };
            // What cannot be read counts as private, a link too: nothing is used through one.
            let bytes = match entry.kind {
                EntryKind::File => {
                    let path = format!("{directory}/{}", entry.name);
                    match there(machine.read_file(&path, MOST_READ)) {
                        Ok(None) => continue,
                        read => read.ok().flatten().unwrap_or_default(),
                    }
                }
                _ => Vec::new(),
            };
            states.insert(session, StateFile::state_in(&bytes));
        }
        Ok(states)
    }

    /// Reads the refs of the sessions that matter for the selection, and fetches those that the store does not have: each
    /// with the level `all`, otherwise those that may hold what is no longer current.
    pub(super) fn look_at_sessions<M: Machine>(
        &self,
        machine: &mut M,
        level: Level,
        base: &Base,
    ) -> Result<There, Ended> {
        let states = base.merged.sessions();
        let known = keys(&states);
        let wanted: BTreeSet<SessionId> = match level {
            Level::All => known.keys().map(|id| (*id).clone()).collect(),
            Level::None | Level::Ledger => {
                let refs = base.sessions.keys().map(|id| (id.clone(), None));
                let visits = sessions_to_visit(&Visit {
                    ledger: &base.merged,
                    known: &base.merged,
                    selection: &Selection::default(),
                    refs: &refs.collect(),
                });
                visits.iter().map(|session| session.id().clone()).collect()
            }
        };
        let mut found = There::default();
        let purged = states.iter().filter(|state| state.purged());
        for state in purged {
            // It goes whatever it holds, so it is not fetched any more.
            let id = state.session().id();
            if base.sessions.contains_key(id) {
                found.trees.insert(id.clone(), Tree::Holds(BTreeSet::new()));
            }
        }
        self.add_sessions(machine, base, &wanted, &mut found)?;
        Ok(found)
    }

    /// Adds what the refs of these sessions hold.
    pub(super) fn add_sessions<M: Machine>(
        &self,
        machine: &mut M,
        base: &Base,
        wanted: &BTreeSet<SessionId>,
        found: &mut There,
    ) -> Result<(), Ended> {
        let of_store = |error| Ended::here(self.of_store(error));
        let refs = base.sessions.iter();
        let refs = refs.filter(|(id, _)| wanted.contains(*id) && !found.trees.contains_key(*id));
        let refs: Vec<(SessionId, CommitId)> = refs
            .map(|(id, commit)| (id.clone(), commit.clone()))
            .collect();
        if refs.is_empty() {
            return Ok(());
        }
        let mut store = open(machine, self.layout);
        let kept = store.remotes().map_err(of_store)?;
        let kept = kept.get(self.remote.as_str()).cloned().unwrap_or_default();
        let own = store.session_refs().map_err(of_store)?;
        let states = base.merged.sessions();
        let states = states.iter().map(|state| (state.session().id(), state));
        let states: BTreeMap<&SessionId, &SessionState> = states.collect();
        let mut here = Vec::new();
        for (id, commit) in refs {
            // What a ref of the store names was whole when it was written.
            let is_here = kept.sessions.get(&id) == Some(&commit) || own.get(&id) == Some(&commit);
            if is_here {
                here.push((id, commit));
                continue;
            }
            match self.bring(machine, base, &states, &id, &commit)? {
                Some(read) => {
                    found.trees.extend(read.trees);
                    found.manifests.extend(read.manifests);
                }
                None => {
                    found.trees.insert(id.clone(), Tree::Invalid);
                    found.not_here.insert(id);
                }
            }
        }
        let read = read(&mut open(machine, self.layout), &here).map_err(of_store)?;
        let now = here.iter();
        let now = now.filter(|(id, _)| may_keep(&base.merged, &states, &read.trees, id));
        let now = now.map(|(id, commit)| (id.clone(), Some(commit.clone())));
        let known = base.head.as_ref();
        let kept = self.keep_sessions(machine, known, &now.collect(), &BTreeMap::new());
        if kept.map_err(Ended::here)?.was_purged {
            return Err(Ended::Moved);
        }
        found.trees.extend(read.trees);
        found.manifests.extend(read.manifests);
        Ok(())
    }

    /// Gets the commit of a session into the store, reads it, and keeps it under a ref, all in one hold of the lock: a purge
    /// comes before it, and then nothing is fetched, or after it, and then it finds the ref. None when it is not a whole one.
    fn bring<M: Machine>(
        &self,
        machine: &mut M,
        base: &Base,
        states: &BTreeMap<&SessionId, &SessionState>,
        id: &SessionId,
        commit: &CommitId,
    ) -> Result<Option<Read>, Ended> {
        let lock = self.lock(machine).map_err(Ended::here)?;
        let brought = self.bring_locked(machine, base, states, (id, commit), lock);
        let _ = machine.unlock(&self.layout.lock());
        brought
    }

    fn bring_locked<M: Machine>(
        &self,
        machine: &mut M,
        base: &Base,
        states: &BTreeMap<&SessionId, &SessionState>,
        (id, commit): (&SessionId, &CommitId),
        lock: Locked,
    ) -> Result<Option<Read>, Ended> {
        let of_store = |error| Ended::here(self.of_store(error));
        let known = base.head.as_ref();
        let head = open(machine, self.layout).ledger_head().map_err(of_store)?;
        let ids = std::slice::from_ref(id);
        let purged = self.purged_since(machine, known, head.as_ref(), ids);
        if !purged.map_err(Ended::here)?.is_empty() {
            return Err(Ended::Moved);
        }
        if !self.fetch_session(machine, id, commit, lock)? {
            return Ok(None);
        }
        let one = [(id.clone(), commit.clone())];
        let read = read(&mut open(machine, self.layout), &one).map_err(of_store)?;
        if may_keep(&base.merged, states, &read.trees, id) {
            let now = BTreeMap::from([(id.clone(), Some(commit.clone()))]);
            let kept = self.keep_locked(machine, known, &now, &BTreeMap::new(), lock);
            if kept.map_err(Ended::here)?.was_purged {
                return Err(Ended::Moved);
            }
        }
        Ok(Some(read))
    }

    /// Gets the commit of a session into the store. False when it is not a whole one.
    fn fetch_session(
        &self,
        machine: &mut impl Machine,
        session: &SessionId,
        commit: &CommitId,
        lock: Locked,
    ) -> Result<bool, Ended> {
        let Some(name) = RemoteRef::session(session) else {
            return Ok(false);
        };
        let wanted = Wanted {
            name: &name,
            commit,
            tip: None,
        };
        let mut transport = Transport::new(machine, self.layout);
        let fetched = transport.fetch(self.remote, wanted, lock, self.asked.limits);
        match fetched {
            Ok(Fetched::Whole) => Ok(true),
            Ok(Fetched::Moved | Fetched::Missing) => Err(Ended::Moved),
            Err(
                TransportError::NotCommit { .. }
                | TransportError::NotWhole { .. }
                | TransportError::Store(StoreError::TooLarge { .. }),
            ) => Ok(false),
            Err(error) => {
                let stop = self.of_transport(error);
                Err(Ended::here(Stop {
                    about: name,
                    ..stop
                }))
            }
        }
    }

    /// The content that is here, of the sessions with a current snapshot that the remote does not hold.
    pub(super) fn own_sessions<M: Machine>(
        &self,
        machine: &mut M,
        level: Level,
        base: &Base,
        there: &There,
    ) -> Result<Own, Stop> {
        if level != Level::All {
            return Ok(Own::default());
        }
        let of_store = |error| self.of_store(error);
        let states = base.merged.sessions();
        let lacks = |state: &&SessionState| {
            let held = match there.trees.get(state.session().id()) {
                Some(Tree::Holds(held)) => Some(held),
                _ => None,
            };
            let mut current = state.current().iter();
            current.any(|snapshot| !held.is_some_and(|held| held.contains(snapshot)))
        };
        let lacking: BTreeSet<&SessionId> = states
            .iter()
            .filter(lacks)
            .map(|state| state.session().id())
            .collect();
        let mut store = open(machine, self.layout);
        let refs = store.session_refs().map_err(of_store)?.into_iter();
        let refs: Vec<(SessionId, CommitId)> =
            refs.filter(|(id, _)| lacking.contains(id)).collect();
        let manifests = read(&mut store, &refs).map_err(of_store)?.manifests;
        let used = manifests.iter().map(|(id, manifests)| {
            let used = manifests.judge(&base.merged).used;
            (id.clone(), used.into_iter().collect())
        });
        Ok(Own {
            used: used.collect(),
            manifests,
        })
    }
}

/// Whether the store may keep what a ref of the remote names. A tree with a snapshot that the ledger does not describe is not
/// kept: the ledger may say that it was removed.
fn may_keep(
    merged: &Ledger,
    states: &BTreeMap<&SessionId, &SessionState>,
    trees: &Trees,
    id: &SessionId,
) -> bool {
    let is_described = |snapshot: &SnapshotId| {
        let state = states.get(id);
        state.is_some_and(|state| !state.entries(snapshot).is_empty())
    };
    let held = trees.get(id);
    is_clean(merged, trees, id)
        && matches!(held, Some(Tree::Holds(held)) if held.iter().all(is_described))
}
