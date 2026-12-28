//! The sessions that `export` looks at, and their transcripts.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionKey};
use register_core::written::Call;
use register_host::StoreError;

use super::private::private_of;
use super::{Export, Stop};
use crate::content::Content;
use crate::machine::Machine;
use crate::show::Sessions;
use crate::why::sessions::{Looked, MAX_RESTARTS, Register, call_of, entries};

impl<M: Machine> Export<'_, '_, '_, M> {
    /// Reads the ledger, whole if it can be. That it cannot is found out once in a run. The one that was read before is not
    /// held beside it.
    fn register(&mut self, sessions: &BTreeSet<SessionKey>) -> Result<Register, StoreError> {
        self.register = None;
        let (machine, layout) = (self.code.machine(), self.layout);
        let register = Register::read(machine, layout, sessions, self.is_too_large)?;
        self.is_too_large |= !register.is_whole;
        Ok(register)
    }

    /// The sessions to look at for each of these commits, and what is known of all of them. As in `why`, what somebody writes
    /// meanwhile is read again. What is private here is left out.
    pub(super) fn look(
        &mut self,
        commits: &[&Sessions],
    ) -> Result<(Vec<BTreeSet<SessionKey>>, Vec<Looked>), StoreError> {
        let commits = commits.iter().map(|one| {
            let linked = one.answer.sessions.iter();
            let linked = linked.map(|one| one.facts.key.clone());
            (&one.answer.commit, linked.collect())
        });
        let commits: Vec<(&CommitId, BTreeSet<SessionKey>)> = commits.collect();
        let linked = commits.iter().flat_map(|(_, linked)| linked);
        let linked: BTreeSet<SessionKey> = linked.cloned().collect();
        let layout = self.layout;
        let mut restarts = 0;
        loop {
            let register = match self.register.take() {
                Some(register)
                    if register.is_whole && register.is_current(self.code.machine(), layout)? =>
                {
                    register
                }
                old => {
                    drop(old);
                    self.register(&linked)?
                }
            };
            let looked_at = |without: &BTreeSet<SessionKey>| {
                let mut at = register.looked_at(&commits, without);
                // A link that the record has keeps its session, also when somebody withdrew it since.
                for (keys, (_, linked)) in at.iter_mut().zip(&commits) {
                    keys.extend(linked.difference(without).cloned());
                }
                at
            };
            let mut at = looked_at(&BTreeSet::new());
            let mut keys: BTreeSet<SessionKey> = at.iter().flatten().cloned().collect();
            let machine = self.code.machine();
            // Also one that a person withdrew from a commit: what it started is still looked at, and its record would name it.
            let private = private_of(machine, layout, &register, &register.reached(&linked))?;
            let mut left_out = BTreeSet::new();
            if !private.is_empty() {
                at = looked_at(&private);
                let kept = at.iter().flatten().cloned().collect();
                left_out = keys.difference(&kept).cloned().collect();
                keys = kept;
            }
            let looked = register.look(machine, layout, &keys, |key| linked.contains(key))?;
            if restarts < MAX_RESTARTS && register.has_moved(machine, layout, &looked)? {
                restarts += 1;
                continue;
            }
            self.notes.left_out.extend(left_out);
            self.notes.without_started |= !register.is_whole;
            self.notes.has_unknown_classes |= register.ledger.unknown_format() > 0;
            self.register = Some(register);
            return Ok((at, looked));
        }
    }

    /// Looks whether a session became private after a record was written that names it. That record cannot be taken back.
    pub(super) fn look_again(&mut self) -> Result<(), Stop> {
        let Some(register) = &self.register else {
            return Ok(());
        };
        let private = private_of(self.code.machine(), self.layout, register, &self.named);
        self.notes.too_late = private.map_err(|error| self.of_store(&error))?.len();
        Ok(())
    }

    /// Gives each tool call of a session to `take`, and says whether its transcript could be read. One that was here when it was
    /// looked at and is not any more is looked at again when somebody wrote meanwhile: a capture can have taken its place.
    pub(super) fn calls(
        &mut self,
        session: &Looked,
        mut take: impl FnMut(&Call<'_>),
    ) -> Result<bool, StoreError> {
        let layout = self.layout;
        let mut again: Option<Looked> = None;
        for _ in 0..=MAX_RESTARTS {
            let looked = again.as_ref().unwrap_or(session);
            let machine = self.code.machine();
            let read = entries(machine, layout, looked, |entries| {
                for entry in entries {
                    if let Some(tool) = &entry.tool {
                        take(&call_of(&entry.files, tool, entry.at));
                    }
                }
            })?;
            if read.is_ok() || !matches!(looked.content, Content::Here(_)) {
                return Ok(read.is_ok());
            }
            if let Some(register) = &self.register
                && register.is_current(machine, layout)?
            {
                return Ok(false);
            }
            let key = BTreeSet::from([session.facts.key.clone()]);
            let register = self.register(&key)?;
            let machine = self.code.machine();
            let found = register.look(machine, layout, &key, |_| session.is_linked)?;
            again = found.into_iter().next();
            self.register = Some(register);
        }
        Ok(false)
    }
}
