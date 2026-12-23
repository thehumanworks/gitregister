//! Whether a session may be shared: what the user set for it or for a session above it, and the default (REQ-PRIV-004).

use std::collections::{BTreeMap, BTreeSet};

use super::file::{self, FileError, Parsed, field, text};
use super::view::entries;
use crate::ids::{SessionId, SessionKey, Time};
use crate::ledger::Ledger;
use crate::record::Scope;

/// The type of the state file.
const TYPE: &str = "sharing";

/// What the user set for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// `private`: nothing of it is ever sent.
    Never,
    /// `allow`: it is shared although the default would hold it back.
    Allow,
}

/// What the user set, for each session with a state file.
pub type States = BTreeMap<SessionId, State>;

/// The state file `sharing/<session id>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateFile {
    /// When the user set it.
    pub at: Time,
    /// What the user set.
    pub state: State,
}

impl StateFile {
    /// The bytes of the file.
    pub fn encode(&self) -> Result<Vec<u8>, FileError> {
        let state = match self.state {
            State::Never => "never",
            State::Allow => "allow",
        };
        file::write(TYPE, self.at, [("state", text(state))])
    }

    /// What the bytes of a file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<StateFile>, FileError> {
        let Some(value) = file::read(bytes, TYPE)? else {
            return Ok(Parsed::Newer);
        };
        let state = field(&value, "state", |state| match state.as_str()? {
            "never" => Some(State::Never),
            "allow" => Some(State::Allow),
            _ => None,
        })?;
        let at = file::at(&value)?;
        let file = StateFile { at, state };
        // A value has one encoding, so an unknown key shows here.
        if file.encode()? != bytes {
            return Err(FileError::NotExact);
        }
        Ok(Parsed::Known(file))
    }

    /// The state that a session with this file has. A file that this version cannot read counts as `Never`: the user set
    /// something, and it can have been that.
    pub fn state_in(bytes: &[u8]) -> State {
        let file = StateFile::parse(bytes).ok().and_then(Parsed::known);
        file.map_or(State::Never, |file| file.state)
    }
}

/// Whether a session may be shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sharing {
    /// The user keeps it private, or a session above it.
    Never,
    /// The user allowed it, or a session above it.
    Allow,
    /// The user said nothing. `shared` is false for a session of mixed scope.
    Default { shared: bool },
}

/// Whether `session` may be shared, by its own state, or else by that of the nearest session above it that has one, or
/// else by the scope that its entries and those of the sessions above it state.
///
/// Where entries disagree about the session above, the most private of the answers counts.
pub fn effective(session: &SessionKey, ledger: &Ledger, states: &States) -> Sharing {
    let state_of = |session: &SessionKey| states.get(session.id()).copied();
    match state_of(session) {
        Some(State::Never) => return Sharing::Never,
        Some(State::Allow) => return Sharing::Allow,
        None => {}
    }
    // What is above a session with a state does not matter: that state covers what is below it.
    let above = Above::of(session, ledger, |above| state_of(above).is_none());
    let is_never = |session: &SessionKey| state_of(session) == Some(State::Never);
    if above.sessions.iter().any(is_never) {
        return Sharing::Never;
    }
    let line = ledger.ancestors(session);
    let nearest = line.into_iter().find_map(state_of);
    if above.agreed && nearest == Some(State::Allow) {
        return Sharing::Allow;
    }
    let is_mixed = |session: &SessionKey| {
        let mut entries = entries(ledger, session);
        entries.any(|entry| entry.body().scope() == Scope::Mixed)
    };
    Sharing::Default {
        shared: !is_mixed(session) && !above.sessions.iter().any(is_mixed),
    }
}

/// The sessions that started a session, those that started them, and so on, by every entry there is.
///
/// `Ledger::ancestors` settles entries that disagree by one of them, and ends where a session has no entry. That is right
/// for showing a family. Here one false entry could free a session from a private one that way, so whatever makes a
/// session more private is looked for in all of these.
pub(super) struct Above {
    /// All of them, without the session itself.
    pub(super) sessions: Vec<SessionKey>,
    /// True when no session on the way has entries that disagree.
    pub(super) agreed: bool,
}

impl Above {
    /// What is above `session`. The search does not go on above a session for which `goes_on` is false.
    pub(super) fn of(
        session: &SessionKey,
        ledger: &Ledger,
        goes_on: impl Fn(&SessionKey) -> bool,
    ) -> Above {
        let mut above = Above {
            sessions: Vec::new(),
            agreed: true,
        };
        let mut seen = BTreeSet::from([session.clone()]);
        let mut waiting = vec![session.clone()];
        // A session waits once at most, so the loop ends.
        while let Some(session) = waiting.pop() {
            let parents = entries(ledger, &session).map(|entry| entry.body().parent().cloned());
            let parents: BTreeSet<Option<SessionKey>> = parents.collect();
            above.agreed &= parents.len() < 2;
            for parent in parents.into_iter().flatten() {
                if !seen.insert(parent.clone()) {
                    continue;
                }
                if goes_on(&parent) {
                    waiting.push(parent.clone());
                }
                above.sessions.push(parent);
            }
        }
        above
    }
}
