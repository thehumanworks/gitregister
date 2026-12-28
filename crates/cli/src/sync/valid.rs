//! Whether a ledger can be merged (ARCHITECTURE section 5.5, step 3): it can be read, it only grew, and it stays under the limits.

use register_core::ids::CommitId;
use register_core::ledger::{Ledger, TreeProblem};
use register_host::{Damage, HostError, Store, StoreError};
use register_kernel::names::FORMAT_PATH;

use super::receive::Run;
use super::stop::{NOT_VALID, Stop, invalid, not_valid};
use crate::machine::Machine;
use crate::place::open;
use crate::words::digits;

/// What stands in a message for a file in the ledger of a remote. Whoever wrote the ledger chose its name (DECISIONS D93).
const ONE_FILE: &str = "one of its files";

impl Run<'_> {
    /// The ledger in a commit that was accepted, when the store has it.
    pub(super) fn accepted(
        &self,
        machine: &mut impl Machine,
        commit: &CommitId,
    ) -> Result<Option<Ledger>, Stop> {
        let mut store = open(machine, self.layout);
        let of_store = |error| self.of_store(error);
        if !store.has_commit(commit).map_err(of_store)? {
            return Ok(None);
        }
        store.read_ledger(commit).map(Some).map_err(of_store)
    }

    /// Reads the ledger of a commit, and checks that the commits since `since` only added to it. Every record that one of
    /// them added is in the last one then, where each is checked. The inner error says what is wrong with the ledger.
    pub(super) fn read<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        commit: &CommitId,
        since: Option<&CommitId>,
    ) -> Result<Result<Ledger, String>, Stop> {
        let ledger = match store.read_ledger(commit) {
            Ok(ledger) => ledger,
            Err(error) => return self.of_ledger(store, commit, error).map(Err),
        };
        let history = store.check_history(commit, since);
        let history = history.map_err(|error| self.of_store(error))?;
        Ok(match history.problems().first().first() {
            None => Ok(ledger),
            Some(problem) => Err(format!(
                "its ledger does not only grow, and nothing was merged. Commit {}, {ONE_FILE}: {}. {NOT_VALID}",
                problem.commit.as_ref().map_or("", CommitId::as_str),
                problem.fault
            )),
        })
    }

    /// What is wrong with a ledger that cannot be read, when that is the fault of whoever wrote it.
    fn of_ledger<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        commit: &CommitId,
        error: StoreError,
    ) -> Result<String, Stop> {
        let is_newer = matches!(
            &error,
            StoreError::Ledger { error, .. } if error.problem == TreeProblem::BadFormat
        );
        if is_newer && store.is_ledger_newer(commit).unwrap_or(false) {
            return Ok(
                "its ledger was written by a newer gitregister, and nothing was merged. Update gitregister, then run the command again."
                    .to_string(),
            );
        }
        let is_theirs = match &error {
            StoreError::Ledger { .. } | StoreError::TooLarge { .. } => true,
            // The ref leads to something that is no ledger commit.
            StoreError::Damaged { damage, .. } => matches!(damage, Damage::Kind { .. }),
            StoreError::Host(HostError::OutputTooLarge { .. }) => true,
            _ => false,
        };
        if !is_theirs {
            return Err(self.of_store(error));
        }
        let error = match error {
            // An ID: for a file there is an error of its own.
            StoreError::Damaged { name, .. } => {
                format!("{} is not what a ledger has there", name.escape_debug())
            }
            StoreError::Ledger { commit, mut error } => {
                if error.path != FORMAT_PATH {
                    error.path = ONE_FILE.to_string();
                }
                format!("{}: {error}", commit.as_str())
            }
            error => error.to_string(),
        };
        Ok(not_valid(&error))
    }

    /// Refuses a merge that this clone could not read any more: its ledger has the limits of one from a remote.
    pub(super) fn check_size(&self, merged: &Ledger) -> Result<(), Stop> {
        let limits = self.asked.limits;
        let bytes = merged.files().map(|(_, content)| content.len() as u64);
        let bytes = bytes.fold(0, u64::saturating_add);
        let limit = if merged.files().count() > limits.ledger_files {
            format!("{} files", digits(limits.ledger_files as u64))
        } else if bytes > limits.ledger_bytes {
            format!("{} bytes", digits(limits.ledger_bytes))
        } else {
            return Ok(());
        };
        Err(invalid(format!(
            "its ledger and the one of this clone are together over the limit of {limit} for one ledger, and nothing was merged. Each of them is good by itself, and what is recorded here stays as it is. Look for a newer gitregister, which can have a higher limit."
        )))
    }
}
