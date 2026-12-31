//! The refs of sessions during a merge: what a tombstone removes from the store, from the sessions that were captured here
//! and from what the store keeps of remotes (ARCHITECTURE section 5.5, step 4).

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::{Ledger, SessionState};
use register_core::plan::StorePlan;
use register_core::session_tree::SessionTreeProblem;
use register_core::sync::{
    Cleanup, Tree, Trees, kept_older, local_cleanup, removed_by_tombstones, to_look_at,
};
use register_core::verify::Fault;
use register_host::{SessionManifests, Store, StoreError};

use super::receive::{Outcome, Run};
use super::stop::Stop;
use crate::machine::Machine;

/// What some session refs hold, and the manifests of those that this version can read.
#[derive(Default)]
pub(super) struct Read {
    pub trees: Trees,
    pub manifests: BTreeMap<SessionId, SessionManifests>,
}

/// Reads the trees of these commits. The store has them.
pub(super) fn read<M: Machine>(
    store: &mut Store<'_, M>,
    sessions: &[(SessionId, CommitId)],
) -> Result<Read, StoreError> {
    let mut found = Read::default();
    let mut rest = sessions;
    while !rest.is_empty() {
        let read = store.read_sessions(rest)?;
        let (now, later) = rest.split_at(read.len().min(rest.len()));
        rest = later;
        for ((id, commit), read) in now.iter().zip(read) {
            let tree = match read {
                Ok(manifests) => {
                    let snapshots = manifests.snapshots().into_iter().cloned().collect();
                    found.manifests.insert(id.clone(), manifests);
                    Tree::Holds(snapshots)
                }
                Err(error) => match error.in_session(commit) {
                    Some((_, Fault::Session(SessionTreeProblem::Newer))) => Tree::Newer,
                    Some(_) => Tree::Invalid,
                    None => return Err(error),
                },
            };
            found.trees.insert(id.clone(), tree);
        }
    }
    Ok(found)
}

/// Whether the store may keep such a tree of a remote: it can be read, and no tombstone removes anything in it.
pub(super) fn is_clean(merged: &Ledger, trees: &Trees, id: &SessionId) -> bool {
    let Some(Tree::Holds(held)) = trees.get(id) else {
        return false;
    };
    let one = BTreeMap::from([(id.clone(), Tree::Holds(held.clone()))]);
    local_cleanup(merged, &one).get(id) == Some(&Cleanup::Keep)
}

/// The keys of the sessions that a ledger knows, by ID.
fn keys(sessions: &[SessionState]) -> BTreeMap<&SessionId, &SessionKey> {
    let keys = sessions.iter().map(SessionState::session);
    keys.map(|session| (session.id(), session)).collect()
}

/// What a merge does with the sessions here.
#[derive(Default)]
pub(super) struct Cleaned {
    /// What the refs of the sessions here held before.
    pub trees: Trees,
    /// How many are kept although the merge made them older ones.
    pub kept_older: usize,
    /// The commits that no ref names afterwards because of a tombstone, each with its session.
    pub dropped: Vec<(SessionId, CommitId)>,
}

impl Cleaned {
    /// How many snapshots went for a tombstone. Those of the sessions in `left` are still there.
    pub fn removed(&self, merged: &Ledger, left: &BTreeSet<SessionId>) -> usize {
        let trees = self.trees.iter().filter(|(id, _)| !left.contains(*id));
        let trees = trees.map(|(id, tree)| (id.clone(), tree.clone())).collect();
        removed_by_tombstones(merged, &trees)
    }
}

impl Run<'_> {
    /// Adds to the plan what becomes of the sessions here of which a tombstone removes something.
    pub(super) fn clean<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        plan: &mut StorePlan<'_>,
        before: &Ledger,
        merged: &Ledger,
    ) -> Result<Cleaned, Stop> {
        let of_store = |error| self.of_store(error);
        let refs = store.session_refs().map_err(of_store)?;
        let here: BTreeSet<SessionId> = refs.keys().cloned().collect();
        let wanted = to_look_at(before, merged, &here);
        let sessions = refs.into_iter().filter(|(id, _)| wanted.contains(id));
        let sessions: Vec<(SessionId, CommitId)> = sessions.collect();
        let Read { trees, manifests } = read(store, &sessions).map_err(of_store)?;
        let cleanups = local_cleanup(merged, &trees);
        let states = merged.sessions();
        let keys = keys(&states);
        let mut dropped = Vec::new();
        for (id, old) in sessions {
            let (Some(cleanup), Some(key)) = (cleanups.get(&id), keys.get(&id)) else {
                continue;
            };
            // A snapshot whose transcript was lost has nothing to keep.
            let kept = match cleanup {
                Cleanup::Keep => continue,
                Cleanup::DeleteRef => Vec::new(),
                Cleanup::Rewrite(kept) => {
                    let manifests = manifests.get(&id);
                    let kept = kept.iter();
                    kept.filter_map(|snapshot| manifests?.kept(snapshot))
                        .collect()
                }
            };
            dropped.push((id.clone(), old.clone()));
            let planned = match kept.is_empty() {
                true => plan.delete_session(key, old),
                false => plan.replace_session(key, Some(old), kept),
            };
            planned.map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
        }
        Ok(Cleaned {
            kept_older: kept_older(before, merged, &trees),
            trees,
            dropped,
        })
    }

    /// Adds to the plan that the store forgets each session ref of any remote that has something which a tombstone removes.
    /// The next visit of that remote fetches its ref again, rewritten.
    pub(super) fn clean_remotes<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        plan: &mut StorePlan<'_>,
        merged: &Ledger,
        cleaned: &mut Cleaned,
    ) -> Result<(), Stop> {
        let states = merged.sessions();
        let removes = |state: &&SessionState| state.purged() || !state.scrubbed().is_empty();
        let removed = states.iter().filter(removes);
        let removed: BTreeSet<&SessionId> = removed.map(|state| state.session().id()).collect();
        if removed.is_empty() {
            return Ok(());
        }
        let of_store = |error| self.of_store(error);
        for (name, kept) in store.remotes().map_err(of_store)? {
            let Some(remote) = RemoteName::new(&name) else {
                continue;
            };
            let sessions = kept.sessions.into_iter();
            let sessions = sessions.filter(|(id, _)| removed.contains(id));
            let sessions: Vec<(SessionId, CommitId)> = sessions.collect();
            let trees = read(store, &sessions).map_err(of_store)?.trees;
            for (id, commit) in sessions {
                if !is_clean(merged, &trees, &id) {
                    // A session fetched on demand may have only this ref here.
                    // A snapshot named by two refs is still just one removal.
                    if let Some(Tree::Holds(snapshots)) = trees.get(&id) {
                        match cleaned.trees.get_mut(&id) {
                            Some(Tree::Holds(held)) => held.extend(snapshots.iter().cloned()),
                            _ => {
                                cleaned
                                    .trees
                                    .insert(id.clone(), Tree::Holds(snapshots.clone()));
                            }
                        }
                    }
                    cleaned.dropped.push((id.clone(), commit.clone()));
                    let planned = plan.keep_remote_session(&remote, &id, Some(commit), None);
                    planned
                        .map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
                }
            }
        }
        Ok(())
    }
}
