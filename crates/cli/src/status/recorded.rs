//! What the ledger holds, counted, and what of it is in this store (REQ-QUERY-009, REQ-NFR-005).

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{TreeError, TreeProblem};
use register_core::tally::{ByName, ByRecord};
use register_host::{Host, Layout, Limits, Object, ObjectKind, Store, StoreError};
use register_kernel::names::{SessionPath, session_path};

/// The most records that are opened. A ledger with more is counted by the names of its records.
pub const MAX_OPENED: usize = 10_000;

/// How often the refs are read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

/// What is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// Every record was opened.
    Opened {
        tally: ByRecord,
        /// How many of the sessions have no transcript in this store.
        without_transcript: usize,
        /// Whether that number is exact. It is a lower bound when the store never stood still.
        is_settled: bool,
    },
    /// No record was opened.
    Named {
        tally: ByName,
        /// How many of the sessions that an entry names have a ref in this store.
        with_content: usize,
        /// As above.
        is_settled: bool,
    },
}

impl Default for Recorded {
    fn default() -> Recorded {
        Recorded::Opened {
            tally: ByRecord::default(),
            without_transcript: 0,
            is_settled: true,
        }
    }
}

/// The commits of the sessions, by the refs of the store.
type SessionRefs = BTreeMap<SessionId, CommitId>;

/// Counts what the ledger holds now. It opens every record when there are at most `limit`, and none otherwise.
pub fn read<H: Host>(host: &mut H, layout: &Layout, limit: usize) -> Result<Recorded, StoreError> {
    let mut store = Store::new(host, layout, Limits::default());
    let Some((head, refs, is_settled)) = refs(&mut store)? else {
        return Ok(Recorded::default());
    };
    // From here on only commits are read, and they do not change.
    let paths = store.ledger_paths(&head)?;
    let names = ByName::read(paths.iter().map(String::as_str));
    let names = names.map_err(|path| StoreError::Ledger {
        commit: head.clone(),
        error: TreeError {
            path,
            problem: TreeProblem::Shape,
        },
    })?;
    if names.records() > limit {
        // Without a record to open this still checks the format of the ledger.
        store.read_ledger_part(&head, &[], &[])?;
        let is_here = |session: &&SessionId| refs.contains_key(*session);
        return Ok(Recorded::Named {
            with_content: names.sessions.iter().filter(is_here).count(),
            tally: names,
            is_settled,
        });
    }
    let tally = ByRecord::of(&store.read_ledger(&head)?);
    let without_transcript = match is_settled {
        true => without_transcript(&mut store, &refs, &tally)?,
        // A session that has a ref can have moved since the ledger was read. One without a ref has nothing here.
        false => {
            let sessions = tally.sessions.keys();
            sessions
                .filter(|session| !refs.contains_key(*session))
                .count()
        }
    };
    Ok(Recorded::Opened {
        tally,
        without_transcript,
        is_settled,
    })
}

/// The commit of the ledger and those of the sessions, or none when nothing was recorded yet. The two are read one after
/// the other, and a capture between them would make a session look incomplete that never was. So the ledger is asked for
/// again: when it is where it was, both are of one state, because it never goes back to an earlier commit. The last value
/// is false when it moved every time.
fn refs<H: Host>(
    store: &mut Store<'_, H>,
) -> Result<Option<(CommitId, SessionRefs, bool)>, StoreError> {
    let Some(mut head) = store.ledger_head()? else {
        return Ok(None);
    };
    let mut restarts = 0;
    loop {
        let refs = store.session_refs()?;
        let now = store.ledger_head()?;
        // A ledger that is gone is not one that moved: then the store was taken away, and what follows says so.
        let is_settled = now.as_ref() == Some(&head);
        match now {
            Some(now) if !is_settled && restarts < MAX_RESTARTS => head = now,
            _ => return Ok(Some((head, refs, is_settled))),
        }
        restarts += 1;
    }
}

/// How many sessions lack the transcript of the snapshot that a reader shows.
fn without_transcript<H: Host>(
    store: &mut Store<'_, H>,
    refs: &SessionRefs,
    tally: &ByRecord,
) -> Result<usize, StoreError> {
    // Two for each session that has a ref: its commit, and the transcript in it.
    let mut names = Vec::new();
    for (session, snapshot) in &tally.sessions {
        let snapshot = snapshot.as_str();
        let path = session_path(SessionPath::Transcript { snapshot });
        if let (Some(commit), Some(path)) = (refs.get(session), path) {
            let commit = commit.as_str();
            names.extend([commit.to_string(), format!("{commit}:{path}")]);
        }
    }
    let objects = store.measure(&names)?;
    let is_whole = |pair: &&[Option<Object>; 2]| {
        let kinds = pair
            .each_ref()
            .map(|object| object.as_ref().map(|object| object.kind));
        kinds == [Some(ObjectKind::Commit), Some(ObjectKind::Blob)]
    };
    let whole = objects.as_chunks::<2>().0.iter().filter(is_whole).count();
    Ok(tally.sessions.len().saturating_sub(whole))
}
