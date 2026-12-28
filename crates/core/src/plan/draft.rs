//! Commits that are made for a remote (ARCHITECTURE section 5.5, steps 6 and 7). No ref of the store ever names one before
//! the remote took it, so a draft is not a plan, and nothing can apply it.

use std::collections::BTreeSet;

use super::{Import, PlanError, Run, Snapshot, StorePlan};
use crate::ids::{CommitId, SessionKey, Time};
use crate::record::Record;

/// The message of the commit that is pushed as the ledger of a remote (FORMATS section 3, "The commit").
pub(crate) const PUBLISH: &str = "publish";

/// Commits to make for a remote: one for its ledger, or one for each of some sessions.
#[derive(Clone)]
pub struct Draft<'a>(StorePlan<'a>);

impl<'a> Draft<'a> {
    /// The ledger commit at `at` that has every record of `parent`, which is the ledger of the remote, and these.
    pub fn ledger(
        parent: Option<CommitId>,
        at: Time,
        records: impl IntoIterator<Item = Record>,
    ) -> Draft<'a> {
        Draft(StorePlan::adding(parent, at, PUBLISH, records))
    }

    /// Commits for sessions, of which there are none yet.
    pub fn sessions(at: Time) -> Draft<'a> {
        // Without records there is no ledger commit, and the time of a session commit is that of its snapshots.
        Draft(StorePlan::adding(None, at, PUBLISH, []))
    }

    /// Adds the commit of `session` with exactly these snapshots. The errors are those of [`StorePlan::replace_session`].
    pub fn add_session(
        &mut self,
        session: &SessionKey,
        snapshots: Vec<Snapshot<'a>>,
    ) -> Result<(), PlanError> {
        self.0.replace_session(session, None, snapshots)
    }

    /// The commit that the ledger commit adds to.
    pub fn parent(&self) -> Option<&CommitId> {
        self.0.base()
    }

    /// The objects to write under the temporary refs of `run`.
    pub fn import(&self, run: Run) -> Import<'_> {
        self.0.import(run, &BTreeSet::new())
    }
}
