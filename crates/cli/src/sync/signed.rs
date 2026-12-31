//! The ledger commit that a remote gets, signed when the user's Git signs commits (ARCHITECTURE section 5.5, "Signing";
//! DECISIONS D99).
//!
//! A key can wait for a person. Nobody has the lock of the store meanwhile, so whatever this commit rests on can change: it is
//! pushed only after one more look ([`Run::still_open`]).

use std::io::Write;

use register_core::ids::CommitId;
use register_core::plan::Draft;
use register_core::sync::Reason;
use register_core::sync::sign::{Key, ToSign};
use register_host::{Locked, NotSigned, Signed, StoreError};
use register_render::terminal::Safe;

use super::gate::ToSignWith;
use super::receive::{Outcome, Run};
use super::stop::Stop;
use super::synced::{Ended, Origin, Published, Signatures};
use crate::machine::Machine;
use crate::place::open;

/// What a hold of the lock came to.
enum Made {
    /// The commit can go as it is in the store.
    Ready(CommitId),
    /// The user's Git has to make it, in a directory that has all that it needs.
    ToSign(ToSign),
    /// A failure or another run waiting for the key intervened.
    SteppedBack,
}

impl Run<'_> {
    /// Makes the ledger commit of a draft in the store as the remote is to get it, signed with `key` if there is one.
    /// `signatures` keeps what the key answered, for a run that starts again.
    pub(super) fn make_ledger(
        &self,
        machine: &mut impl Machine,
        draft: &Draft<'_>,
        key: &ToSignWith,
        signatures: &mut Signatures,
    ) -> Result<CommitId, Ended> {
        let key = match key {
            Ok(key) => key.as_ref(),
            Err(problem) => {
                let stop = Stop::for_now(Outcome::Incomplete, problem.clone());
                return Err(Ended::Stop(Published::NotSigned, stop));
            }
        };
        if let (Some(_), Some(stop)) = (key, &signatures.refused) {
            return Err(Ended::Stop(Published::NotSigned, stop.clone()));
        }
        let lock = self.lock(machine).map_err(Ended::here)?;
        let made = self.draft_or_prepare(machine, draft, key, signatures, lock);
        let _ = machine.unlock(&self.layout.lock());
        let wanted = match made.map_err(Ended::here)? {
            Made::SteppedBack => {
                let stop = Stop::for_now(
                    Outcome::Incomplete,
                    "automatic sync stopped before signing.".to_string(),
                );
                return Err(Ended::Stop(Published::LeftToAnother, stop));
            }
            Made::Ready(commit) => return Ok(commit),
            Made::ToSign(wanted) => wanted,
        };
        // A key can wait for a person, whom nothing else tells: what Git and its programs say is shown when they have ended.
        let mut said = machine.messages();
        let line = Safe::escape(&format!(
            "gitregister: {}: waiting for your key to sign the ledger commit",
            self.remote.as_str()
        ));
        let line = format!("{}\n", line.as_str());
        // When standard error is closed, there is nobody to tell.
        let mut waits = || {
            if !matches!(signatures.origin, Origin::Automatic(_)) {
                let _ = said.write_all(line.as_bytes());
            }
        };
        let new = open(machine, self.layout).sign_in_own(&wanted, &mut waits);
        // A plain run would only say that the history was replaced.
        let again = match draft.parents().len() > 1 {
            true => format!("{} sync --restore", self.asked.program),
            false => format!("{} sync", self.asked.program),
        };
        // The directory is the sign that this run is still at work. A No has to be
        // visible before that sign goes, even when the wait for the store timed out.
        let lock = self.lock(machine);
        let held = lock.is_ok();
        let result = match new {
            Ok(new) => {
                let commit = match lock {
                    Ok(lock) => {
                        let commit = self.bring_in(machine, &new, &again, lock);
                        if commit.is_ok() && signatures.origin != Origin::Deletion {
                            self.proved(machine, |error| error.reason() == Reason::Unsigned);
                        }
                        commit
                    }
                    Err(stop) if stop.outcome == Outcome::Busy => {
                        Err(Ended::here(self.signed_in_vain(&again)))
                    }
                    Err(stop) => Err(Ended::here(stop)),
                };
                if commit.is_ok() {
                    signatures.last = Some(new);
                }
                commit
            }
            Err(error) => {
                let ended = self.not_signed(error, &again);
                if let Ended::Stop(_, stop) = &ended {
                    self.remember(machine, stop);
                    signatures.refused = Some(stop.clone());
                }
                Err(ended)
            }
        };
        open(machine, self.layout).leave(&wanted);
        if held {
            let _ = machine.unlock(&self.layout.lock());
        }
        result
    }

    /// Makes the tree, and what Git needs to sign a commit with it in the same hold of the lock: nothing leads to either, so
    /// after it another command can take them away.
    fn draft_or_prepare(
        &self,
        machine: &mut impl Machine,
        draft: &Draft<'_>,
        key: Option<&Key>,
        signatures: &Signatures,
        lock: Locked,
    ) -> Result<Made, Stop> {
        let of_store = |error| self.of_store(error);
        let made = open(machine, self.layout).draft(draft, lock);
        let made = made.map_err(of_store)?.ledger;
        let commit = made.ok_or_else(|| self.not_made())?;
        let Some(key) = key else {
            return Ok(Made::Ready(commit));
        };
        let at = self.now(machine)?;
        let mut store = open(machine, self.layout);
        let tree = store.tree_id(&commit).map_err(of_store)?;
        let parents = draft.parents();
        if let Some(signed) = signatures
            .last
            .as_ref()
            .filter(|signed| signed.is_of(&tree, &parents))
        {
            // It can have been removed with the tree that was made again just now.
            let commit = store.bring_in(signed, lock).map_err(of_store)?;
            return Ok(Made::Ready(commit));
        }
        if let Origin::Automatic(code) = &signatures.origin {
            let waiting =
                lock != Locked::Unsupported && store.waiting_for(self.remote).map_err(of_store)?;
            if waiting || !super::auto::enabled(machine, self.remote, &self.files, code) {
                return Ok(Made::SteppedBack);
            }
        }
        let mut store = open(machine, self.layout);
        let wanted = store
            .prepare_to_sign(tree, parents, at, key.clone(), lock)
            .map_err(of_store)?;
        if signatures.origin != Origin::Deletion
            && let Err(error) = store.mark_remote(&wanted, self.remote)
        {
            store.leave(&wanted);
            return Err(self.of_store(error));
        }
        Ok(Made::ToSign(wanted))
    }

    /// Writes a commit that was just signed into the store.
    fn bring_in(
        &self,
        machine: &mut impl Machine,
        signed: &Signed,
        again: &str,
        lock: Locked,
    ) -> Result<CommitId, Ended> {
        let commit = open(machine, self.layout).bring_in(signed, lock);
        commit.map_err(|error| match error {
            StoreError::Busy => Ended::here(self.signed_in_vain(again)),
            error => Ended::here(self.of_store(error)),
        })
    }

    fn signed_in_vain(&self, again: &str) -> Stop {
        Stop::for_now(
            Outcome::Busy,
            format!(
                "its ledger commit was signed, but another gitregister command kept the register busy, so it was not sent and the signature is lost. Run '{again} {}' again, which asks for a new one.",
                self.remote.as_str()
            ),
        )
    }

    /// The end of a run whose commit has no signature. A failure of the key is remembered, so that no automatic run asks for it
    /// again, and it ends the run whatever else has changed meanwhile. `again` is the command for the next try.
    fn not_signed(&self, error: NotSigned, again: &str) -> Ended {
        let problem = format!(
            "its ledger commit has to be signed and was not, so it was not sent. {error} Then run '{again} {}' again.",
            self.remote.as_str()
        );
        match error {
            NotSigned::ByGit { words } | NotSigned::Nothing { words } => {
                let mut stop = Stop::remembered(Outcome::Incomplete, Reason::Unsigned, problem);
                stop.words = Some(words);
                Ended::Stop(Published::NotSigned, stop)
            }
            // Nothing is known about the key, so the run starts again. The words are for the end of the last try.
            NotSigned::Gone => Ended::NotWhole(Stop::for_now(Outcome::Incomplete, problem)),
            NotSigned::Host(error) => Ended::Stop(Published::NotSigned, self.of_host(error)),
        }
    }
}
