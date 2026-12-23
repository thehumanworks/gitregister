//! What the store has of one session, for `import` and for the drain.

use register_core::capture::{Captured, Known, Prepared, Writing};
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::{Ledger, SessionState};
use register_core::plan::Snapshot;
use register_core::record::Manifest;
use register_core::session_tree::SessionTreeProblem;
use register_host::{Host, SessionManifests, Store, StoreError};

/// The tree of a session in the store.
#[derive(Default)]
pub struct Tree {
    /// The commit of the session ref, which can be one that is not valid.
    pub old: Option<CommitId>,
    /// The manifests, when the tree is valid.
    manifests: Option<SessionManifests>,
    /// Those of the current snapshots.
    local: Vec<Manifest>,
}

/// What came of looking for a stored transcript that begins with a new one.
pub enum Compared {
    /// This one does.
    Longer(SnapshotId, Vec<u8>),
    /// None does, or the tree holds nothing of use.
    None,
    /// The session has gone from the store meanwhile.
    Gone,
}

impl Tree {
    /// Reads it. `ledger` has the records of the session.
    pub fn read<H: Host>(
        store: &mut Store<'_, H>,
        session: &SessionKey,
        ledger: &Ledger,
    ) -> Result<Tree, StoreError> {
        match store.read_session(session) {
            Ok(Some(manifests)) => {
                let judged = manifests.judge(ledger);
                let current = judged.used.iter().chain(&judged.mismatched);
                let local = current.filter_map(|id| manifests.manifest(id));
                Ok(Tree {
                    local: local.cloned().collect(),
                    old: Some(manifests.commit().clone()),
                    manifests: Some(manifests),
                })
            }
            Ok(None) => Ok(Tree::default()),
            Err(error) => Tree::of_no_use(error),
        }
    }

    /// A session tree that holds nothing of use and is replaced by a tree that is written (FORMATS section 4, "Invalid
    /// trees"). Every other failure stays one.
    fn of_no_use(error: StoreError) -> Result<Tree, StoreError> {
        let commit = match error {
            StoreError::Session { commit, error } if error.problem != SessionTreeProblem::Newer => {
                commit
            }
            StoreError::SessionCommit { commit } => commit,
            error => return Err(error),
        };
        Ok(Tree {
            old: Some(commit),
            ..Tree::default()
        })
    }

    /// What a decision about the session starts from.
    pub fn known<'k>(
        &'k self,
        state: Option<&'k SessionState>,
        captured: Option<&'k Captured>,
    ) -> Known<'k> {
        Known {
            state,
            local: &self.local,
            captured,
        }
    }

    /// Looks for the first of the transcripts `wanted` that begins with the new one. When one of them is not what its
    /// manifest describes, the whole tree is of no use from then on.
    pub fn compare<H: Host>(
        &mut self,
        store: &mut Store<'_, H>,
        prepared: &Prepared<'_>,
        wanted: Vec<SnapshotId>,
    ) -> Result<Compared, StoreError> {
        for snapshot in wanted {
            match store.read_session_content(prepared.session(), Some(&snapshot)) {
                Ok(Some(content)) => {
                    let transcript = content.transcript().unwrap_or_default();
                    if transcript.starts_with(prepared.transcript().as_bytes()) {
                        return Ok(Compared::Longer(snapshot, transcript.to_vec()));
                    }
                }
                Ok(None) => return Ok(Compared::Gone),
                Err(error) => {
                    *self = Tree::of_no_use(error)?;
                    break;
                }
            }
        }
        Ok(Compared::None)
    }

    /// The snapshots that a capture keeps beside it. None when one of them is not here, which cannot be: the decision
    /// keeps only what it was given, and that came from the same manifests.
    pub fn kept(&self, writing: &Writing) -> Option<Vec<Snapshot<'static>>> {
        let kept = writing.kept.iter();
        kept.map(|id| self.manifests.as_ref()?.kept(id)).collect()
    }
}
