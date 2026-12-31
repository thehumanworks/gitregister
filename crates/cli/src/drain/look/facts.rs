//! The facts of a session that are there without a look at its transcript: what `state/facts` has, and what the store says.

use register_core::capture::Given;
use register_core::drain::round::{Directory, Folded};
use register_core::drain::{Parsed, SessionFacts};
use register_core::event::AbsolutePath;
use register_core::ids::{SessionKey, SnapshotId};
use register_core::redaction::{Options, redact_transcript};
use register_host::{EntryKind, SnapshotFiles};

use super::Looker;
use crate::drain::places::format_of;
use crate::drain::stated::stated;
use crate::machine::Machine;
use crate::place::open;
use crate::redact::limits;

/// The most bytes of `state/facts/<session id>` (FORMATS section 6).
pub const MAX_FACTS: u64 = 32 * 1024 * 1024;

impl<M: Machine> Looker<'_, '_, '_, '_, M> {
    /// Nominate candidates for a second worktree from current, local redacted facts only. No transcript
    /// is opened or path from the transcript probed here. A possible exclusion needs the original text,
    /// so where exclusions are configured do not take this shortcut at all.
    pub fn work_elsewhere(&mut self, folded: &mut Folded) {
        if !self.around.config.exclude.is_empty() {
            return;
        }
        let candidates = folded.elsewhere();
        if candidates.is_empty() {
            return;
        }
        self.prepare(candidates.iter().map(|(session, _)| session));
        let Some(view) = &self.view else { return };
        let mut left = MAX_FACTS;
        let register = self.around.layout.register();
        for (session, transcript) in candidates {
            let Some(Some(last)) = self.captured.get(&session) else {
                continue;
            };
            if last.path != transcript.as_str()
                || view.files(&last.snapshot) != SnapshotFiles::Here
                || !view
                    .state(&session)
                    .is_some_and(|state| state.current().contains(&last.snapshot))
            {
                continue;
            }
            let path = format!("{register}/state/facts/{}", session.id().as_str());
            let Ok(file) = self.machine.metadata(&path) else {
                continue;
            };
            if file.kind != EntryKind::File || file.size > left {
                continue;
            }
            // Charge the full allowance even on a failed read. A file that grows cannot overrun it.
            left -= file.size;
            let Ok(bytes) = self.machine.read_file(&path, file.size) else {
                continue;
            };
            if let Ok(Parsed::Known(facts)) = SessionFacts::parse(&bytes)
                && facts.snapshot() == &last.snapshot
            {
                folded.saw_work(&session, &facts);
            }
        }
    }

    /// The file that this clone captured the session from.
    pub fn captured_from(&self, session: &SessionKey) -> Option<AbsolutePath> {
        AbsolutePath::new(&self.captured.get(session)?.as_ref()?.path)
    }

    /// The facts of a current snapshot of a session whose file cannot be used. The link decision is made from what is stored
    /// (ARCHITECTURE section 5.2), so it does not need the file. There are none of a session that `register.exclude` covers by now.
    pub fn stored_facts(
        &mut self,
        session: &SessionKey,
        directory: Option<&AbsolutePath>,
    ) -> Option<SessionFacts> {
        if self.is_withheld(session, directory.as_slice()).ok()? {
            return None;
        }
        let snapshot = self.stored_snapshot(session)?;
        if let Some(facts) = self.facts(session)
            && *facts.snapshot() == snapshot
        {
            return Some(facts);
        }
        let mut store = open(self.machine, self.around.layout);
        let content = store
            .read_session_content(session, Some(&snapshot))
            .ok()??;
        let given = Given {
            session,
            path: None,
            directory: directory.map(AbsolutePath::as_str),
        };
        self.facts_of(given, snapshot, content.transcript()?)
    }

    /// The current snapshot that counts of a session: that of the last capture of this clone, or else the first.
    pub(super) fn stored_snapshot(&mut self, session: &SessionKey) -> Option<SnapshotId> {
        self.learn_captured(session);
        let captured = self.captured.get(session).and_then(Option::as_ref);
        let captured = captured.map(|one| one.snapshot.clone());
        let current = self.view()?.state(session)?.current();
        let captured = captured.filter(|snapshot| current.contains(snapshot));
        captured.or_else(|| current.first().cloned())
    }

    /// The facts of a transcript that the store has. It is redacted, and only what the kernel redacted is read for facts,
    /// so it is redacted once more, which finds nothing new, or what the rules of today find.
    pub(super) fn facts_of(
        &self,
        given: Given<'_>,
        snapshot: SnapshotId,
        transcript: &[u8],
    ) -> Option<SessionFacts> {
        let options = Options {
            custom: self.around.config.rules.custom(),
            // It was within the limit when it was stored.
            max_bytes: usize::MAX,
            line: limits(&self.around.config).line,
        };
        let redacted = redact_transcript(transcript, &options).ok()?;
        let format = format_of(given.session).as_str();
        SessionFacts::read(snapshot, format, given, &redacted.transcript, stated)
    }

    /// What `facts/` has of the session. A file that is damaged or cannot be read counts as none.
    pub(super) fn facts(&mut self, session: &SessionKey) -> Option<SessionFacts> {
        let id = session.id();
        let register = self.around.layout.register();
        let path = format!("{register}/state/facts/{}", id.as_str());
        let bytes = self.machine.read_file(&path, MAX_FACTS).ok()?;
        match SessionFacts::parse(&bytes).ok()? {
            Parsed::Known(facts) => Some(facts),
            Parsed::Newer => {
                self.newer.insert((Directory::Facts, id.clone()));
                None
            }
        }
    }
}
