//! Whether `register.exclude` covers a session that the store has (REQ-PRIV-004, ARCHITECTURE section 5.3). Somebody can have set it
//! after the session was recorded, and then no commit is linked to it any more, whatever became of its transcript.

use std::collections::{BTreeMap, BTreeSet};

use register_adapters::{Format, Known};
use register_core::capture::Decision;
use register_core::drain::round::{Found, LookAt};
use register_core::drain::{Fault, Looked, Parsed, SessionFacts, SessionState};
use register_core::event::AbsolutePath;
use register_core::ids::{SessionKey, SnapshotId};

use super::Looker;
use crate::drain::places::format_of;
use crate::drain::round::states;
use crate::import::read;
use crate::machine::Machine;
use crate::place::open;

impl<M: Machine> Looker<'_, '_, '_, '_, M> {
    /// What a look at a session gave, unless `register.exclude` covers what the store has of it. A transcript that was read and gave
    /// something new was asked itself.
    pub fn unless_withheld(
        &mut self,
        ask: &LookAt<'_>,
        session: &SessionKey,
        looked: Looked,
    ) -> Looked {
        let is_settled = match &looked {
            Looked::Read { decision, .. } => !matches!(decision, Decision::Unchanged { .. }),
            Looked::Purged
            | Looked::Excluded
            | Looked::Withheld(_)
            | Looked::Remembered(_)
            | Looked::NoRoom => true,
            Looked::AsCaptured(_) | Looked::Paused | Looked::Refused(_) | Looked::Failed(_) => {
                false
            }
        };
        if is_settled {
            return looked;
        }
        // A failed look still admits a named marker. Only a conclusive check may do that.
        match self.is_withheld(session, &ask.directories) {
            Ok(false) => looked,
            Ok(true) => Looked::Excluded,
            Err(fault) => Looked::Withheld(fault),
        }
    }

    /// Whether `register.exclude` covers the session by what the store has of it. `directories` are those that are known of it beside
    /// those in its state file. No current snapshot is different from one whose bytes cannot be checked.
    pub fn is_withheld(
        &mut self,
        session: &SessionKey,
        directories: &[&AbsolutePath],
    ) -> Result<bool, Fault> {
        if self.around.config.exclude.is_empty() {
            return Ok(false);
        }
        if let Some(known) = self.withheld.get(session) {
            return Ok(*known);
        }
        // A batch read can have failed. Require an answer from the ledger before assuming absence.
        let view = self.view.as_mut().ok_or(Fault::Git)?;
        view.learn(self.machine, self.around.layout, [session])?;
        let is_withheld = match self.stored_snapshot(session) {
            Some(snapshot) => self.covers(session, &snapshot, directories)?,
            None => false,
        };
        self.withheld.insert(session.clone(), is_withheld);
        Ok(is_withheld)
    }

    fn covers(
        &mut self,
        session: &SessionKey,
        snapshot: &SnapshotId,
        directories: &[&AbsolutePath],
    ) -> Result<bool, Fault> {
        let format = format_of(session);
        let facts = self.facts(session);
        if let Some(facts) = facts.filter(|facts| facts.snapshot() == snapshot) {
            if self.names_excluded(format, &facts) {
                return Ok(true);
            }
            // Only generic entries name all attempts in their link facts. The other readers also
            // check calls without a successful result against the saved text (FORMATS sections 5.3–5.5).
            if !facts.is_partial() && format == Format::GenericJsonl {
                return Ok(false);
            }
        }
        let stated = self.directories(session)?;
        let directories = directories.iter().copied().chain(&stated);
        let directories: BTreeSet<&str> = directories.map(AbsolutePath::as_str).collect();
        let directories = Vec::from_iter(directories);
        let mut store = open(self.machine, self.around.layout);
        let content = store.read_session_content(session, Some(snapshot));
        let content = content.map_err(|_| Fault::Git)?;
        let Some(transcript) = content.as_ref().and_then(|content| content.transcript()) else {
            return Err(Fault::Missing);
        };
        let known = Known {
            session: Some(session.native()),
            path: None,
            directory: directories.first().copied(),
        };
        Ok(read::is_excluded_known(
            self.machine,
            (transcript, format, known),
            &directories,
            &self.around.config.exclude,
            &self.around.worktrees,
            &mut self.around.paths,
        ))
    }

    fn names_excluded(&mut self, format: Format, facts: &SessionFacts) -> bool {
        read::are_excluded(
            self.machine,
            format,
            facts.edited().map(|path| (path.to_string(), None)),
            &[],
            &self.around.config.exclude,
            &self.around.worktrees,
            &mut self.around.paths,
        )
    }

    /// The directories that the hooks named for the session. A state that is damaged counts as none.
    fn directories(&mut self, session: &SessionKey) -> Result<Vec<AbsolutePath>, Fault> {
        let id = session.id();
        let ids = BTreeSet::from([id.clone()]);
        let mut found: BTreeMap<_, _> = states(self.machine, self.around.layout, ids);
        match found.remove(id) {
            Some(Found::Bytes(Ok(Parsed::Known(state)))) => {
                Ok(SessionState::directories(&state).cloned().collect())
            }
            Some(Found::Bytes(Ok(Parsed::Newer)) | Found::Unreadable) => Err(Fault::Unreadable),
            Some(Found::Bytes(Err(_))) | None => Ok(Vec::new()),
        }
    }
}
