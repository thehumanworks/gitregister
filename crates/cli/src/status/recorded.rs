//! What the ledger holds, counted, and what of it is in this store (REQ-QUERY-009, REQ-NFR-005).

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{TreeError, TreeProblem};
use register_core::sync::demand::places;
use register_core::tally::{ByName, ByRecord};
use register_host::{Host, Layout, Limits, Object, ObjectKind, Overview, Store, StoreError};
use register_kernel::names::{SessionPath, session_path};

use crate::content::older_states;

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
        /// How many of those have an older state here (FORMATS section 3.3). None when the store never stood still.
        with_older: Option<usize>,
        /// Whether the first of the two is exact. It is a lower bound when the store never stood still.
        is_settled: bool,
    },
    /// No record was opened.
    Named {
        tally: ByName,
        /// How many of the sessions that an entry names have a ref in this store, of this clone or of a remote.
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
            with_older: Some(0),
            is_settled: true,
        }
    }
}

impl Recorded {
    /// How many sessions have an older state here, when there are any.
    pub fn older(&self) -> Option<usize> {
        match self {
            Recorded::Opened { with_older, .. } => with_older.filter(|number| *number > 0),
            Recorded::Named { .. } => None,
        }
    }
}

/// Counts what the ledger holds now. It opens every record when there are at most `limit`, and none otherwise.
pub fn read<H: Host>(host: &mut H, layout: &Layout, limit: usize) -> Result<Recorded, StoreError> {
    read_for(host, layout, limit, &mut [])
}

/// Read the local paths and the kept remote refs once, even with several remotes.
pub(super) fn read_for<H: Host>(
    host: &mut H,
    layout: &Layout,
    limit: usize,
    remotes: &mut [super::remotes::Row],
) -> Result<Recorded, StoreError> {
    let mut store = Store::new(host, layout, Limits::default());
    let Some((head, refs, is_settled)) = refs(&mut store)? else {
        return Ok(Recorded::default());
    };
    // From here on only commits are read, and they do not change.
    let paths = store.ledger_paths(&head)?;
    for row in remotes {
        row.compare(&mut store, &refs, &paths);
    }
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
        let is_here = |session: &&SessionId| has_any(&refs, session);
        return Ok(Recorded::Named {
            with_content: names.sessions.iter().filter(is_here).count(),
            tally: names,
            is_settled,
        });
    }
    let tally = ByRecord::of(&store.read_ledger(&head)?);
    let (without_transcript, with_older) = match is_settled {
        true => {
            let lacking = without_transcript(&mut store, &refs, &tally)?;
            let older = with_older(&mut store, &head, &refs, &lacking)?;
            (lacking.len(), Some(older))
        }
        // A session that has a ref can have moved since the ledger was read. One without a ref has nothing here.
        false => {
            let sessions = tally.sessions.keys();
            let without = sessions.filter(|session| !has_any(&refs, session));
            (without.count(), None)
        }
    };
    Ok(Recorded::Opened {
        tally,
        without_transcript,
        with_older,
        is_settled,
    })
}

/// Whether a ref of this clone or one that is kept of a remote leads to something of a session.
fn has_any(refs: &Overview, session: &SessionId) -> bool {
    let mut remotes = refs.remotes.values();
    refs.sessions.contains_key(session) || remotes.any(|one| one.sessions.contains_key(session))
}

/// The commit of the ledger and those of the sessions, or none when nothing was recorded yet. The two are read one after
/// the other, and a capture between them would make a session look incomplete that never was. So the ledger is asked for
/// again: when it is where it was, both are of one state, because it never goes back to an earlier commit. The last value
/// is false when it moved every time.
fn refs<H: Host>(
    store: &mut Store<'_, H>,
) -> Result<Option<(CommitId, Overview, bool)>, StoreError> {
    let Some(mut head) = store.ledger_head()? else {
        return Ok(None);
    };
    let mut restarts = 0;
    loop {
        let refs = store.overview()?;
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

/// The sessions that lack the transcript of the snapshot that a reader shows.
fn without_transcript<'t, H: Host>(
    store: &mut Store<'_, H>,
    refs: &Overview,
    tally: &'t ByRecord,
) -> Result<Vec<&'t SessionId>, StoreError> {
    // Two for each place that may have it: a commit, and the transcript in it.
    let mut names = Vec::new();
    let mut of = Vec::new();
    for (session, snapshot) in &tally.sessions {
        let snapshot = snapshot.as_str();
        let Some(path) = session_path(SessionPath::Transcript { snapshot }) else {
            continue;
        };
        let kept = refs.remotes.iter();
        let kept = kept.filter_map(|(name, one)| Some((name.as_str(), one.sessions.get(session)?)));
        for commit in places(refs.sessions.get(session), kept) {
            let commit = commit.as_str();
            names.extend([commit.to_string(), format!("{commit}:{path}")]);
            of.push(session);
        }
    }
    let objects = store.measure(&names)?;
    let is_whole = |pair: &[Option<Object>; 2]| {
        let kinds = pair
            .each_ref()
            .map(|object| object.as_ref().map(|object| object.kind));
        kinds == [Some(ObjectKind::Commit), Some(ObjectKind::Blob)]
    };
    let (pairs, _) = objects.as_chunks::<2>();
    let whole = of.into_iter().zip(pairs);
    let whole = whole.filter(|(_, pair)| is_whole(pair));
    let whole: BTreeSet<&SessionId> = whole.map(|(session, _)| session).collect();
    let sessions = tally.sessions.keys();
    Ok(sessions
        .filter(|session| !whole.contains(session))
        .collect())
}

/// How many of these sessions have an older state in this clone's own ref.
fn with_older<H: Host>(
    store: &mut Store<'_, H>,
    head: &CommitId,
    refs: &Overview,
    lacking: &[&SessionId],
) -> Result<usize, StoreError> {
    let own = lacking.iter();
    let own: Vec<(&SessionId, &CommitId)> = own
        .filter_map(|session| Some((*session, refs.sessions.get(session)?)))
        .collect();
    let older = older_states(store, Some(head), &own)?;
    Ok(older.iter().flatten().count())
}
