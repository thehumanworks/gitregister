//! Commits that are made for a remote (ARCHITECTURE section 5.5, steps 6 and 7). No ref of the store ever names one before
//! the remote took it, so a draft is not a plan, and nothing can apply it.

use std::collections::BTreeSet;

use super::{Import, PlanError, Run, Snapshot, StorePlan};
use crate::ids::{CommitId, SessionKey, Time};
use crate::ledger::Ledger;
use crate::record::Record;

/// The message of the commit that is pushed as the ledger of a remote (FORMATS section 3, "The commit").
pub(crate) const PUBLISH: &str = "publish";

/// Commits to make for a remote: one for its ledger, or one for each of some sessions.
#[derive(Clone)]
pub struct Draft<'a> {
    plan: StorePlan<'a>,
    /// The paths of the records that the parent has already.
    present: BTreeSet<String>,
}

impl<'a> Draft<'a> {
    /// The ledger commit at `at` that has every record of `parent`, which is the ledger of the remote, and these.
    pub fn ledger(
        parent: Option<CommitId>,
        at: Time,
        records: impl IntoIterator<Item = Record>,
    ) -> Draft<'a> {
        Draft::of(StorePlan::adding(parent, at, PUBLISH, records))
    }

    fn of(plan: StorePlan<'a>) -> Draft<'a> {
        Draft {
            plan,
            present: BTreeSet::new(),
        }
    }

    /// The commit that `sync --restore` pushes to a remote where somebody made a new start: at `at`, with every record of both,
    /// those of unknown format too. The ledger of the remote now, with its commit, is `theirs` and the first parent, and what was
    /// accepted last from the remote is `last` and the second. It is made also when the remote has every record already, because
    /// it is its history that goes on from both.
    pub fn join(theirs: (CommitId, &Ledger), last: (CommitId, Ledger), at: Time) -> Draft<'a> {
        let (commit, there) = theirs;
        let (joined, ledger) = last;
        let present = ledger.records_under("").map(|(path, _)| path);
        let present = present.filter(|path| there.get(path).is_some());
        let present = present.map(str::to_string).collect();
        let plan = StorePlan::with_ledger(Some(commit), Some(joined), at, PUBLISH, ledger);
        Draft { plan, present }
    }

    /// Commits for sessions, of which there are none yet.
    pub fn sessions(at: Time) -> Draft<'a> {
        // Without records there is no ledger commit, and the time of a session commit is that of its snapshots.
        Draft::of(StorePlan::adding(None, at, PUBLISH, []))
    }

    /// Adds the commit of `session` with exactly these snapshots. The errors are those of [`StorePlan::replace_session`].
    pub fn add_session(
        &mut self,
        session: &SessionKey,
        snapshots: Vec<Snapshot<'a>>,
    ) -> Result<(), PlanError> {
        self.plan.replace_session(session, None, snapshots)
    }

    /// The commit that the ledger commit adds to.
    pub fn parent(&self) -> Option<&CommitId> {
        self.plan.base()
    }

    /// All its parents, that one first.
    pub fn parents(&self) -> Vec<CommitId> {
        let parents = [self.plan.base(), self.plan.second_parent()];
        parents.into_iter().flatten().cloned().collect()
    }

    /// The objects to write under the temporary refs of `run`.
    pub fn import(&self, run: Run) -> Import<'_> {
        let present = self.present.iter().map(String::as_str).collect();
        self.plan.import(run, &present)
    }
}
