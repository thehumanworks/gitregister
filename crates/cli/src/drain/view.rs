//! What the store knows of the sessions and the commits of a round. The ledger is asked for many sessions at once, because
//! each question costs a start of Git.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::Fault;
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use register_core::ledger::{Ledger, SessionState};
use register_core::session_tree::SessionTreeProblem;
use register_host::{Host, Layout, SnapshotFiles, StoreError};

use super::pieces::in_pieces;
use crate::import::tree::Tree;
use crate::place::open;

/// The most sessions of one question, so that its answer stays within what a program may print.
const AT_ONCE: usize = 10_000;

/// The most sessions below others that are looked for among those of the ledger, and the most levels (ARCHITECTURE section 5.3).
const MAX_BELOW: usize = 1000;
const MAX_LEVELS: usize = 16;

pub struct View {
    /// The commit of the ledger, which is what everything here was read from.
    pub head: Option<CommitId>,
    /// The commit of each session that has a ref.
    refs: BTreeMap<SessionId, CommitId>,
    /// What was found of the snapshots in the trees of their sessions.
    found: BTreeMap<SnapshotId, SnapshotFiles>,
    /// The answers of the ledger, one for each question.
    parts: Vec<Ledger>,
    /// The sessions that were asked about, with the number of the answer.
    known: BTreeMap<SessionId, (usize, Option<SessionState>)>,
    /// Of those that it knows, the sessions that each one started.
    started: BTreeMap<SessionKey, BTreeSet<SessionKey>>,
}

impl View {
    pub fn new(
        host: &mut impl Host,
        layout: &Layout,
        head: Option<CommitId>,
    ) -> Result<View, StoreError> {
        let refs = open(host, layout).session_refs()?;
        Ok(View {
            head,
            refs,
            found: BTreeMap::new(),
            parts: Vec::new(),
            known: BTreeMap::new(),
            started: BTreeMap::new(),
        })
    }

    /// Asks the ledger about those of the sessions that it was not asked about.
    pub fn learn<'s>(
        &mut self,
        host: &mut impl Host,
        layout: &Layout,
        sessions: impl IntoIterator<Item = &'s SessionKey>,
    ) -> Result<(), Fault> {
        let ids = sessions.into_iter().map(|session| session.id().clone());
        self.learn_ids(host, layout, ids)
    }

    /// The same, and about every session that the store has: an entry of a session says who started it, and nothing says whom it
    /// started. Gives those whose entries could not be read. All the others are known then, however many there are. It fails when the
    /// ledger itself does not answer.
    pub fn learn_all<'s>(
        &mut self,
        host: &mut impl Host,
        layout: &Layout,
        sessions: impl IntoIterator<Item = &'s SessionKey>,
    ) -> Result<BTreeSet<SessionId>, Fault> {
        let ids = sessions.into_iter().map(|session| session.id().clone());
        let ids = self.unknown(self.refs.keys().cloned().chain(ids));
        let damaged = in_pieces(&ids, AT_ONCE, |ids| self.ask(host, layout, ids).is_ok())?;
        Ok(damaged.into_iter().cloned().collect())
    }

    fn learn_ids(
        &mut self,
        host: &mut impl Host,
        layout: &Layout,
        ids: impl IntoIterator<Item = SessionId>,
    ) -> Result<(), Fault> {
        let ids = self.unknown(ids);
        ids.chunks(AT_ONCE)
            .try_for_each(|ids| self.ask(host, layout, ids))
    }

    /// Those that the ledger was not asked about, each once and sorted.
    fn unknown(&self, ids: impl IntoIterator<Item = SessionId>) -> Vec<SessionId> {
        let ids = ids.into_iter();
        let ids: BTreeSet<SessionId> = ids.filter(|id| !self.known.contains_key(id)).collect();
        ids.into_iter().collect()
    }

    /// Asks one question.
    fn ask(
        &mut self,
        host: &mut impl Host,
        layout: &Layout,
        ids: &[SessionId],
    ) -> Result<(), Fault> {
        let part = match &self.head {
            Some(head) => {
                let part = open(host, layout).read_ledger_part(head, &[], ids);
                part.map_err(|_| Fault::Git)?.ledger
            }
            None => Ledger::new(),
        };
        let states = part.sessions().into_iter();
        let mut states: BTreeMap<SessionId, SessionState> = states
            .map(|state| (state.session().id().clone(), state))
            .collect();
        let number = self.parts.len();
        for id in ids {
            let state = states.remove(id);
            if let Some(state) = &state
                && let Some(parent) = state.parent()
            {
                let started = self.started.entry(parent.clone()).or_default();
                started.insert(state.session().clone());
            }
            self.known.insert(id.clone(), (number, state));
        }
        self.parts.push(part);
        Ok(())
    }

    /// What the ledger has of these commits.
    pub fn links(
        &self,
        host: &mut impl Host,
        layout: &Layout,
        commits: &[CommitId],
    ) -> Result<Ledger, Fault> {
        let Some(head) = &self.head else {
            return Ok(Ledger::new());
        };
        let part = open(host, layout).read_ledger_part(head, commits, &[]);
        Ok(part.map_err(|_| Fault::Git)?.ledger)
    }

    /// The sessions below these on every level, as far as it was asked about them, without these themselves.
    pub fn below(&self, sessions: &BTreeSet<&SessionKey>) -> BTreeSet<SessionKey> {
        let mut below = BTreeSet::new();
        let mut level: Vec<&SessionKey> = sessions.iter().copied().collect();
        for _ in 0..MAX_LEVELS {
            let started = level.iter().filter_map(|session| self.started.get(session));
            let room = MAX_BELOW.saturating_sub(below.len());
            let new = started
                .flatten()
                .filter(|one| !sessions.contains(one) && !below.contains(*one));
            let new: BTreeSet<&SessionKey> = new.take(room).collect();
            if new.is_empty() {
                break;
            }
            below.extend(new.iter().copied().cloned());
            level = new.into_iter().collect();
        }
        below
    }

    /// What the ledger says of a session that it was asked about.
    pub fn state(&self, session: &SessionKey) -> Option<&SessionState> {
        self.known.get(session.id())?.1.as_ref()
    }

    /// Looks for a snapshot of each of these sessions, with two questions to Git. Of one that is not current it is not
    /// asked: a file that gave it is looked at anyway. When Git fails, none is known to be here.
    pub fn look_for<'s>(
        &mut self,
        host: &mut impl Host,
        layout: &Layout,
        snapshots: impl IntoIterator<Item = (&'s SessionKey, &'s SnapshotId)>,
    ) {
        let place = |(session, snapshot): (&SessionKey, &SnapshotId)| {
            let is_current = self.state(session)?.current().contains(snapshot);
            let commit = self.refs.get(session.id()).filter(|_| is_current)?;
            Some((commit.clone(), snapshot.clone()))
        };
        let wanted: Vec<_> = snapshots.into_iter().filter_map(place).collect();
        if let Ok(found) = open(host, layout).have_snapshots(&wanted) {
            let snapshots = wanted.into_iter().map(|(_, snapshot)| snapshot);
            self.found.extend(snapshots.zip(found));
        }
    }

    /// What there is of a snapshot, as far as it is current and was looked for.
    pub fn files(&self, snapshot: &SnapshotId) -> SnapshotFiles {
        let found = self.found.get(snapshot).copied();
        found.unwrap_or(SnapshotFiles::Absent)
    }

    /// What the store has of a session, or none when a newer version of the program wrote it.
    pub fn tree(
        &self,
        host: &mut impl Host,
        layout: &Layout,
        session: &SessionKey,
    ) -> Result<Option<Tree>, Fault> {
        let number = self.known.get(session.id()).map(|(number, _)| *number);
        let ledger = number.and_then(|number| self.parts.get(number));
        let ledger = ledger.ok_or(Fault::Git)?;
        if !self.refs.contains_key(session.id()) {
            return Ok(Some(Tree::default()));
        }
        match Tree::read(&mut open(host, layout), session, ledger) {
            Ok(tree) => Ok(Some(tree)),
            Err(StoreError::Session { error, .. })
                if error.problem == SessionTreeProblem::Newer =>
            {
                Ok(None)
            }
            Err(_) => Err(Fault::Git),
        }
    }
}
