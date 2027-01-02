//! The ledger commit that a remote gets, signed when the user's Git signs commits (ARCHITECTURE section 5.5, "Signing";
//! DECISIONS D99).
//!
//! A key can wait for a person. Nobody has the lock of the store meanwhile, so whatever this commit rests on can change: it is
//! pushed only after one more look ([`Run::still_open`]).

use std::io::Write;

use register_core::ids::CommitId;
use register_core::plan::Draft;
use register_core::sync::sign::{Key, ToSign};
use register_core::sync::{Reason, Success};
use register_host::{Locked, NotSigned, Signed, StoreError};
use register_render::terminal::Safe;

use super::gate::ToSignWith;
use super::receive::{By, Outcome, Run};
use super::stop::Stop;
use super::synced::{Ended, Published, Signatures};
use crate::machine::Machine;
use crate::place::open;

/// What a hold of the lock came to.
enum Made {
    /// The commit can go as it is in the store.
    Ready(CommitId),
    /// The user's Git has to make it, in a directory that has all that it needs.
    ToSign(ToSign),
    /// Nothing: a run that nobody typed is not to ask the key.
    Back(Published),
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
        let made = self.draft_or_prepare(machine, draft, key, signatures.last.as_ref(), lock);
        let _ = machine.unlock(&self.layout.lock());
        let wanted = match made.map_err(Ended::here)? {
            Made::Ready(commit) => return Ok(commit),
            Made::ToSign(wanted) => wanted,
            Made::Back(published) => {
                signatures.back = Some(published);
                return Err(Ended::Back(published));
            }
        };
        // A key can wait for a person, whom nothing else tells: what Git and its programs say is shown when they have ended.
        let mut said = machine.messages();
        let line = Safe::escape(&format!(
            "gitregister: {}: waiting for your key to sign the ledger commit",
            self.remote.as_str()
        ));
        let line = format!("{}\n", line.as_str());
        // When standard error is closed, there is nobody to tell.
        let is_told = self.asked.by != By::Nobody;
        let mut waits = || {
            if is_told {
                drop(said.write_all(line.as_bytes()));
            }
        };
        match open(machine, self.layout).sign(&wanted, &mut waits) {
            Ok(new) => {
                let commit = self.bring_in(machine, &wanted, &new);
                signatures.last = Some(new);
                commit
            }
            Err(error) => {
                let ended = self.leave_unsigned(machine, &wanted, self.not_signed(error));
                if let Ended::Stop(_, stop) = &ended {
                    signatures.refused = Some(stop.clone());
                }
                Err(ended)
            }
        }
    }

    /// Makes the tree, and what Git needs to sign a commit with it in the same hold of the lock: nothing leads to either, so
    /// after it another command can take them away.
    fn draft_or_prepare(
        &self,
        machine: &mut impl Machine,
        draft: &Draft<'_>,
        key: Option<&Key>,
        signed: Option<&Signed>,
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
        let parent = draft.parent();
        if let Some(signed) = signed.filter(|signed| signed.is_of(&tree, parent)) {
            // It can have been removed with the tree that was made again just now.
            let commit = store.bring_in(signed, lock).map_err(of_store)?;
            return Ok(Made::Ready(commit));
        }
        if let Some(published) = self.steps_back(machine)? {
            return Ok(Made::Back(published));
        }
        let mut store = open(machine, self.layout);
        let wanted = store.prepare_to_sign(tree, parent.cloned(), at, key.clone(), lock);
        let wanted = wanted.map_err(of_store)?;
        // A run that steps back for this one leaves its push to it, so only one that looks for pushes at its end says that it
        // waits.
        if self.asked.by != By::OtherCommand {
            let named = store.name_remote(&wanted, self.remote);
            named.map_err(of_store)?;
        }
        Ok(Made::ToSign(wanted))
    }

    /// Writes a commit that was just signed into the store. In the same hold of the lock the directory goes that says that the run
    /// waits for the key, and a No that was remembered: no other run finds one without the other (model `AutoSync`, rule 8).
    fn bring_in(
        &self,
        machine: &mut impl Machine,
        wanted: &ToSign,
        signed: &Signed,
    ) -> Result<CommitId, Ended> {
        let lock = match self.lock(machine) {
            Ok(lock) => lock,
            Err(stop) => {
                open(machine, self.layout).leave(wanted);
                return Err(Ended::here(match stop.outcome {
                    Outcome::Busy => self.signed_in_vain(),
                    _ => stop,
                }));
            }
        };
        let commit = open(machine, self.layout).bring_in(signed, lock);
        let disproved = self.disproved(machine, &Success::Signed);
        open(machine, self.layout).leave(wanted);
        let _ = machine.unlock(&self.layout.lock());
        let commit = commit.map_err(|error| match error {
            StoreError::Busy => Ended::here(self.signed_in_vain()),
            error => Ended::here(self.of_store(error)),
        })?;
        disproved.map_err(Ended::here)?;
        Ok(commit)
    }

    /// Notes that there is no signature, and takes away the directory that says that the run waits, both in one hold of the lock.
    /// Without the lock the note still comes first: a run that found neither would ask the key again (model `AutoSync`, rule 8).
    fn leave_unsigned(&self, machine: &mut impl Machine, wanted: &ToSign, ended: Ended) -> Ended {
        let mut ended = ended;
        let mut is_locked = false;
        if let Ended::Stop(_, stop) = &mut ended
            && stop.reason.is_some()
        {
            is_locked = self.lock(machine).is_ok();
            self.remember_locked(machine, stop);
        }
        open(machine, self.layout).leave(wanted);
        if is_locked {
            let _ = machine.unlock(&self.layout.lock());
        }
        ended
    }

    fn signed_in_vain(&self) -> Stop {
        Stop::for_now(
            Outcome::Busy,
            format!(
                "its ledger commit was signed, but another gitregister command kept the register busy, so it was not sent and the signature is lost. Run '{} sync {}' again, which asks for a new one.",
                self.asked.program,
                self.remote.as_str()
            ),
        )
    }

    /// The end of a run whose commit has no signature. A failure of the key is remembered, so that no automatic run asks for it
    /// again, and it ends the run whatever else has changed meanwhile.
    fn not_signed(&self, error: NotSigned) -> Ended {
        let problem = format!(
            "its ledger commit has to be signed and was not, so it was not sent. {error} Then run '{} sync {}' again.",
            self.asked.program,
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
