//! What the ledger says, counted (REQ-QUERY-009, REQ-NFR-005).

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{Ledger, TreeError, TreeProblem};
use register_host::{Host, Layout, Limits, Object, ObjectKind, Store, StoreError};
use register_kernel::names::{SessionPath, session_path};

use crate::tally::{Opening, Paths, Tally};

/// The most records that are opened. A larger ledger is counted by the paths of its records.
pub const MAX_OPENED: usize = 10_000;

/// What is recorded, and what of it is here.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Recorded {
    pub tally: Tally,
    /// How many of the sessions have no transcript in this store.
    pub without_transcript: usize,
    /// True when there can be more of them.
    pub more_without_transcript: bool,
}

/// Counts what the ledger holds now, and opens at most `limit` of its records.
pub fn read<H: Host>(host: &mut H, layout: &Layout, limit: usize) -> Result<Recorded, StoreError> {
    let mut store = Store::new(host, layout, Limits::default());
    let Some(head) = store.ledger_head()? else {
        return Ok(Recorded::default());
    };
    // Right after the ledger, so that another writer hardly comes between the two. From here on only commits are read,
    // and they do not change.
    let refs = store.session_refs()?;
    let listing = store.ledger_paths(&head)?.join("\0");
    let paths = Paths::read(listing.as_bytes()).map_err(|path| StoreError::Ledger {
        commit: head.clone(),
        error: TreeError {
            path,
            problem: TreeProblem::Shape,
        },
    })?;
    let opening = paths.opening(limit);
    // The second also checks the format of the ledger when there is nothing to open.
    let opened: Ledger = match &opening {
        Opening::All => store.read_ledger(&head)?,
        Opening::Some(groups) => {
            let (commits, sessions) = paths.members(*groups);
            store.read_ledger_part(&head, &commits, &sessions)?.ledger
        }
    };
    let tally = paths.tally(&opening, &opened);
    let (without_transcript, is_exact) = without_transcript(&mut store, &refs, &tally)?;
    Ok(Recorded {
        without_transcript,
        more_without_transcript: !is_exact || tally.more_sessions,
        tally,
    })
}

/// How many sessions lack the transcript of the snapshot that a reader shows. Where the ledger was not opened that
/// snapshot is not known. Any content of the session counts then, and the number is a lower bound (false).
fn without_transcript<H: Host>(
    store: &mut Store<'_, H>,
    refs: &BTreeMap<SessionId, CommitId>,
    tally: &Tally,
) -> Result<(usize, bool), StoreError> {
    // Two for each session: its commit, and the transcript in it. Where that is not known, the commit stands for it.
    let mut names = Vec::new();
    for (session, shown) in &tally.sessions {
        if let Some(commit) = refs.get(session) {
            let commit = commit.as_str();
            let path = shown.as_ref().and_then(|snapshot| {
                let snapshot = snapshot.as_str();
                session_path(SessionPath::Transcript { snapshot })
            });
            let content = path.map_or(commit.to_string(), |path| format!("{commit}:{path}"));
            names.extend([commit.to_string(), content]);
        }
    }
    let objects = store.measure(&names)?;
    let mut objects = objects.as_chunks::<2>().0.iter();
    let (mut missing, mut is_exact) = (0, true);
    for (session, shown) in &tally.sessions {
        let found = refs.get(session).and_then(|_| objects.next());
        let kinds = found.map(|pair| {
            let kind = |object: &Option<Object>| object.as_ref().map(|object| object.kind);
            pair.iter().map(kind).collect::<Option<Vec<_>>>()
        });
        let content = shown
            .as_ref()
            .map_or(ObjectKind::Commit, |_| ObjectKind::Blob);
        if kinds.flatten() == Some(vec![ObjectKind::Commit, content]) {
            is_exact &= shown.is_some();
        } else {
            missing += 1;
        }
    }
    Ok((missing, is_exact))
}
