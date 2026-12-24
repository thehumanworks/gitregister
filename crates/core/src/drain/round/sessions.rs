//! The first steps of a round: what the sessions said, and which of them are captured.

use std::collections::{BTreeMap, BTreeSet};

use super::{About, Captured, Fate, Found, LookAt, Round, States};
use crate::drain::{Family, Kind, Operation, Parsed, SessionState};
use crate::event::Phase;
use crate::ids::{SessionId, SessionKey};

/// A round that knows its events.
#[derive(Debug, Clone)]
pub struct Begun {
    pub(super) round: Round,
}

impl Begun {
    /// The state files that the shell reads.
    pub fn states(&self) -> States {
        let batch = &self.round.batch;
        if !batch.commits.is_empty() {
            return States::All;
        }
        let sessions = batch.sessions.iter();
        States::Of(
            sessions
                .map(|queued| queued.event.session.id().clone())
                .collect(),
        )
    }

    /// Takes the state files, by the names that they have.
    pub fn answer(self, files: BTreeMap<SessionId, Found>) -> Folded {
        let mut round = self.round;
        let mut unreadable = BTreeSet::new();
        for (id, found) in files {
            match found {
                Found::Bytes(Ok(Parsed::Known(state))) if *state.session().id() == id => {
                    round.states.insert(state.session().clone(), state);
                }
                // A damaged one counts as none, and the next event writes it again.
                Found::Bytes(Ok(Parsed::Known(_)) | Err(_)) => {}
                Found::Bytes(Ok(Parsed::Newer)) => {
                    round.barred.insert(id);
                }
                Found::Unreadable => {
                    unreadable.insert(id.clone());
                    round.barred.insert(id);
                }
            }
        }
        let mut to_capture = BTreeSet::new();
        for queued in std::mem::take(&mut round.batch.sessions) {
            let session = &queued.event.session;
            if round.barred.contains(session.id()) {
                if unreadable.contains(session.id()) && !round.is_paused {
                    let about = Some(About::Session(session.id().clone()));
                    round.fail(queued.name, (Operation::Capture, Kind::State, about));
                    round.has_unread_state = true;
                } else {
                    round.fates.insert(queued.name, Fate::Kept);
                }
                continue;
            }
            let old = round.states.remove(session);
            if let Some(new) = SessionState::fold(old.clone(), [&queued.event]) {
                if old.as_ref() != Some(&new) {
                    round.changed.insert(session.clone());
                }
                round.states.insert(session.clone(), new);
            }
            if queued.event.phase != Phase::Start && !round.is_paused {
                to_capture.insert(session.clone());
            }
            round.batch.sessions.push(queued);
        }
        round.to_store.clone_from(&to_capture);
        Folded { round }
    }
}

/// A round that knows the states of the sessions.
#[derive(Debug, Clone)]
pub struct Folded {
    round: Round,
}

impl Folded {
    /// The transcripts of the sessions to capture: those that stopped or ended.
    pub fn sessions(&self) -> Vec<LookAt<'_>> {
        let sessions = self.round.to_store.iter().enumerate();
        sessions
            .filter_map(|(index, session)| self.round.look_at(session, index == 0))
            .collect()
    }

    /// Takes what the shell found, by session.
    pub fn answer(self, mut families: BTreeMap<SessionKey, Family>) -> Captured {
        let mut round = self.round;
        for session in round.to_store.clone() {
            let family = families.remove(&session);
            round.admit(&session, family);
        }
        Captured { round }
    }
}
