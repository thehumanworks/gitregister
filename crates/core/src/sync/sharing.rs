//! Whether a session may be shared: what the user set for it or for a session above it, and the default (REQ-PRIV-004).

use std::collections::{BTreeMap, BTreeSet};

use super::ancestry::Ancestry;
use super::file::{self, FileError, Parsed, field, text};
use crate::ids::{SessionId, SessionKey, Time};
use crate::ledger::Ledger;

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

impl Sharing {
    /// Whether nothing of the session may be sent: it is kept private, or of mixed scope and not allowed.
    pub fn is_held(self) -> bool {
        matches!(self, Sharing::Never | Sharing::Default { shared: false })
    }
}

/// Whether `session` may be shared, by its own state, or else by that of the nearest session above it that has one, or
/// else by the scope that its entries and those of the sessions above it state.
///
/// Where entries disagree about the session above, the most private of the answers counts. This reads the whole ledger, so
/// it is for a question about one session.
pub fn effective(session: &SessionKey, ledger: &Ledger, states: &States) -> Sharing {
    Sharings::new(ledger, &Ancestry::new(ledger), states).of(session)
}

/// Whether each session of a ledger may be shared. All of them take about as long as one.
pub(super) struct Sharings<'a> {
    ledger: &'a Ledger,
    states: &'a States,
    /// The sessions without a state of their own that get `Never` from above.
    private: BTreeSet<&'a SessionKey>,
    /// Those that are of mixed scope, or have a session of mixed scope above them.
    mixed: BTreeSet<&'a SessionKey>,
    /// Those whose entries disagree about what is above them, or those of a session above.
    disputed: BTreeSet<&'a SessionKey>,
}

impl<'a> Sharings<'a> {
    pub(super) fn new(
        ledger: &'a Ledger,
        ancestry: &Ancestry<'a>,
        states: &'a States,
    ) -> Sharings<'a> {
        let state_of = |session: &SessionKey| states.get(session.id()).copied();
        // What is above a session with a state does not matter: that state covers what is below it.
        let is_open = |session: &SessionKey| state_of(session).is_none();
        let private = ancestry.parents();
        let private = private.filter(|session| state_of(session) == Some(State::Never));
        let mut mixed = ancestry.below(ancestry.mixed().iter().copied(), is_open);
        mixed.extend(ancestry.mixed());
        let own: Vec<_> = ancestry.disputed().filter(|one| is_open(one)).collect();
        let mut disputed = ancestry.below(own.iter().copied(), is_open);
        disputed.extend(own);
        Sharings {
            ledger,
            states,
            private: ancestry.below(private, is_open),
            mixed,
            disputed,
        }
    }

    pub(super) fn of(&self, session: &SessionKey) -> Sharing {
        let state_of = |session: &SessionKey| self.states.get(session.id()).copied();
        match state_of(session) {
            Some(State::Never) => return Sharing::Never,
            Some(State::Allow) => return Sharing::Allow,
            None => {}
        }
        if self.private.contains(session) {
            return Sharing::Never;
        }
        // The line of ancestors has 16 steps at most.
        let line = self.ledger.ancestors(session);
        let nearest = line.into_iter().find_map(state_of);
        if nearest == Some(State::Allow) && !self.disputed.contains(session) {
            return Sharing::Allow;
        }
        Sharing::Default {
            shared: !self.mixed.contains(session),
        }
    }
}
