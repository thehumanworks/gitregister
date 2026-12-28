//! What the store keeps of remotes, and the commits that are made for one.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::plan::Draft;
use register_kernel::names::{parse_remote_session_ref, remote_ledger_ref};

use super::leftovers::Others;
use super::objects::unexpected;
use super::refs::{Found, REMOTE_REFS, warned};
use super::{Store, StoreError};
use crate::{Host, Locked};

/// What the store keeps of one remote. Whether it still has the commits was not looked at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OfRemote {
    /// The commit of the ledger that was accepted last.
    pub ledger: Option<CommitId>,
    /// The refs of the sessions as they were seen or written there last.
    pub sessions: BTreeMap<SessionId, CommitId>,
}

/// The commits that were made for a draft.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drafted {
    pub ledger: Option<CommitId>,
    pub sessions: BTreeMap<SessionId, CommitId>,
}

impl<H: Host> Store<'_, H> {
    /// What the store keeps of each remote that it keeps anything of, by the name of the remote and read at once. A ref that
    /// holds no object ID is not there.
    pub fn remotes(&mut self) -> Result<BTreeMap<String, OfRemote>, StoreError> {
        let mut remotes: BTreeMap<String, OfRemote> = BTreeMap::new();
        for (name, commit) in self.find(&[REMOTE_REFS])?.refs {
            let Some(remote) = remote_of(&name) else {
                continue;
            };
            if is_ledger_of(remote, &name) {
                remotes.entry(remote.to_string()).or_default().ledger = Some(commit);
            } else if let Some(session) = parse_remote_session_ref(remote, &name)
                && let Some(session) = SessionId::new(session)
            {
                let of_remote = remotes.entry(remote.to_string()).or_default();
                of_remote.sessions.insert(session, commit);
            }
        }
        Ok(remotes)
    }

    /// The commit of the ledger that the store keeps of each remote, by the name of the remote and read at once, or none
    /// where a ref holds no object ID. Such a ledger is damaged, and must not look like one that is not there.
    pub fn published_ledgers(&mut self) -> Result<BTreeMap<String, Option<CommitId>>, StoreError> {
        let output = self.find_some(&[REMOTE_REFS])?;
        let mut found = Found::default();
        found.add_all(&output)?;
        let broken = warned(&output).map(|name| (name, None));
        let found = found.refs.into_iter().map(|(name, id)| (name, Some(id)));
        let of_ledgers = broken.chain(found).filter_map(|(name, id)| {
            let remote = remote_of(&name).filter(|remote| is_ledger_of(remote, &name))?;
            Some((remote.to_string(), id))
        });
        Ok(of_ledgers.collect())
    }

    /// Makes the commits of a draft. No ref names them afterwards, so they are gone after some weeks unless a remote took
    /// them and the store keeps that. `lock` is what [`Host::try_lock`] answered for the lock of the store.
    pub fn draft(&mut self, draft: &Draft<'_>, lock: Locked) -> Result<Drafted, StoreError> {
        Others::with(lock)?;
        let import = draft.import(self.new_run());
        let Some(stream) = import.stream() else {
            return Ok(Drafted::default());
        };
        let printed = self.fast_import(stream)?;
        let written = import.written(&printed).ok_or(unexpected("fast-import"))?;
        let ledger = written.ledger_commit();
        let checked = match (draft.parent(), ledger) {
            (Some(parent), Some(new)) => {
                self.check_addition(parent, new, |paths| paths == written.added())
            }
            _ => Ok(()),
        };
        if let Some(input) = written.discard() {
            // Best effort: what stays is removed by a later write.
            let _ = self.update_refs(&input);
        }
        checked?;
        let sessions = written.session_commits();
        Ok(Drafted {
            ledger: ledger.cloned(),
            sessions: sessions
                .map(|(session, commit)| (session.clone(), commit.clone()))
                .collect(),
        })
    }
}

/// The part of the name of a ref that says which remote it is about.
fn remote_of(name: &str) -> Option<&str> {
    let below = name.strip_prefix(REMOTE_REFS)?.strip_prefix('/')?;
    Some(below.split_once('/')?.0)
}

fn is_ledger_of(remote: &str, name: &str) -> bool {
    remote_ledger_ref(remote).as_deref() == Some(name)
}
