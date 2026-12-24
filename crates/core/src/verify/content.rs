//! The result `content`: the transcripts that are in this store, their manifests, and what the ledger says of them.

use std::collections::BTreeSet;

use register_kernel::names::{self, SessionPath};

use super::{Fault, Lost, Outcome, Problem, Problems, Reason, Structure, name_of, outcome};
use crate::ids::{CommitId, SessionId, SnapshotId};
use crate::record::{Body, Manifest, Record};
use crate::session_tree::SessionTreeProblem;

/// What was found where a transcript has to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transcript {
    /// Its size and the SHA-256 of its bytes, as lowercase hex.
    Read { bytes: u64, sha256: String },
    /// Its size, which is not the one that the manifest states, so it was not read.
    OtherSize,
    /// It cannot be read.
    Lost(Lost),
}

/// The report about the sessions of a store. `ledger` is the report about the ledger that they belong to, finished.
#[derive(Debug, Clone)]
pub struct Contents<'l> {
    ledger: &'l Structure,
    /// The sessions that have a ref here.
    here: BTreeSet<SessionId>,
    transcripts: u64,
    newer: u64,
    problems: Problems,
}

impl<'l> Contents<'l> {
    /// The report about a store of which nothing was looked at yet.
    pub fn new(ledger: &'l Structure) -> Contents<'l> {
        Contents {
            ledger,
            here: BTreeSet::new(),
            transcripts: 0,
            newer: 0,
            problems: Problems::default(),
        }
    }

    /// Whether the session is one to look at. A report about what is new since an earlier check is about the sessions of
    /// the new entries.
    pub fn has_session(&self, session: &SessionId) -> bool {
        let known = self.ledger.sessions().get(session);
        !self.ledger.is_since() || known.is_some_and(|known| !known.named().is_empty())
    }

    /// The same for a snapshot of such a session.
    pub fn has_snapshot(&self, session: &SessionId, snapshot: &SnapshotId) -> bool {
        let known = self.ledger.sessions().get(session);
        !self.ledger.is_since() || known.is_some_and(|known| known.named().contains(snapshot))
    }

    /// Notes a session whose ref holds no object ID.
    pub fn broken_ref(&mut self, session: &SessionId) {
        self.here.insert(session.clone());
        self.add(session, None, None, Fault::Lost(Lost::Ref));
    }

    /// Notes a session whose commit or tree is not valid. `file` is the path in the tree, when one is to blame.
    pub fn invalid(
        &mut self,
        session: &SessionId,
        commit: &CommitId,
        file: Option<&str>,
        fault: Fault,
    ) {
        self.here.insert(session.clone());
        if fault == Fault::Session(SessionTreeProblem::Newer) {
            // Not damage, and nothing that this version can judge.
            self.newer = self.newer.saturating_add(1);
            return;
        }
        self.add(session, Some(commit), file.map(name_of), fault);
    }

    /// Judges a snapshot of a valid tree.
    pub fn snapshot(
        &mut self,
        session: &SessionId,
        commit: &CommitId,
        manifest: &Manifest,
        transcript: &Transcript,
    ) {
        self.here.insert(session.clone());
        self.transcripts = self.transcripts.saturating_add(1);
        let snapshot = manifest.snapshot_id();
        let id = snapshot.as_str();
        if let Some(fault) = compare(manifest, transcript) {
            let path = names::session_path(SessionPath::Transcript { snapshot: id });
            self.add(session, Some(commit), path, fault);
        }
        if self.ledger.without() == Some(Reason::NoLedger) {
            return;
        }
        let known = self.ledger.sessions().get(session);
        let entries = known.map_or(&[][..], |known| known.entries(snapshot));
        let mut faults = Vec::new();
        if entries.is_empty() && !known.is_some_and(|known| known.has_newer()) {
            faults.push(Fault::NoEntry);
        }
        if !entries.is_empty() {
            // The same entry that a capture writes. A manifest that was parsed always has one.
            let own = Record::new(Body::Session(manifest.entry().clone())).ok();
            let own = own.as_ref().map(Record::id);
            let others = entries.iter().filter(|entry| Some(*entry) != own);
            faults.extend(others.cloned().map(Fault::OtherEntry));
        }
        for fault in faults {
            let path = names::session_path(SessionPath::Manifest { snapshot: id });
            self.add(session, Some(commit), path, fault);
        }
    }

    /// How many transcripts were looked at.
    pub fn transcripts(&self) -> u64 {
        self.transcripts
    }

    /// How many sessions a newer version wrote.
    pub fn newer(&self) -> u64 {
        self.newer
    }

    /// How many sessions of the ledger have no content in this store. A purged session has none anywhere.
    pub fn without_transcript(&self) -> u64 {
        let sessions = self.ledger.sessions().iter();
        let away = sessions.filter(|(id, known)| known.has_content() && !self.here.contains(*id));
        u64::try_from(away.count()).unwrap_or(u64::MAX)
    }

    /// What is wrong.
    pub fn problems(&self) -> &Problems {
        &self.problems
    }

    /// The word for the result.
    pub fn outcome(&self) -> Outcome {
        let not_checked = match self.ledger.without() {
            // The transcripts were compared with their manifests, and nothing says that these are the right ones.
            Some(Reason::NoLedger) => Some(Reason::NoLedger),
            _ if self.transcripts > 0 => None,
            _ if self.newer > 0 => Some(Reason::Newer),
            Some(reason) => Some(reason),
            None if self.ledger.is_since() && !self.ledger.has_entries() => {
                Some(Reason::NothingNew)
            }
            None => Some(Reason::NoTranscript),
        };
        outcome(&self.problems, not_checked)
    }

    fn add(
        &mut self,
        session: &SessionId,
        commit: Option<&CommitId>,
        file: Option<String>,
        fault: Fault,
    ) {
        self.problems.add(Problem {
            name: names::session_ref(session.as_str()).unwrap_or_default(),
            commit: commit.cloned(),
            file,
            fault,
        });
    }
}

/// How a transcript differs from what its manifest states, if it does.
fn compare(manifest: &Manifest, transcript: &Transcript) -> Option<Fault> {
    let stated = manifest.body().transcript();
    match transcript {
        Transcript::Lost(lost) => Some(Fault::Lost(*lost)),
        Transcript::OtherSize => Some(Fault::Session(SessionTreeProblem::Size)),
        Transcript::Read { bytes, .. } if *bytes != stated.bytes() => {
            Some(Fault::Session(SessionTreeProblem::Size))
        }
        Transcript::Read { sha256, .. } if sha256 != stated.sha256() => {
            Some(Fault::Session(SessionTreeProblem::Hash))
        }
        Transcript::Read { .. } => None,
    }
}
