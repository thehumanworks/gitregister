//! The sessions that started a session, on every level: what is news of it is news for their commits too (ARCHITECTURE section 5.2,
//! "Decided again"). All that this asks is the file system.

use register_core::drain::{Parsed, SessionFacts, SessionState};
use register_core::ids::SessionKey;
use register_host::Layout;

use super::look::MAX_FACTS;
use super::places::{Places, STARTS, format_of, started};
use super::round::MAX_SESSION_STATE;
use crate::import::captured;
use crate::machine::Machine;

/// The most levels of sessions that started each other (ARCHITECTURE section 5.3).
const MAX_LEVELS: usize = 16;

/// The line from the parent of a session up to the last one that is known. In a circle nobody comes twice.
pub fn line(
    session: &SessionKey,
    mut parent_of: impl FnMut(&SessionKey) -> Option<SessionKey>,
) -> Vec<SessionKey> {
    let mut above: Vec<SessionKey> = Vec::new();
    while above.len() < MAX_LEVELS
        && let Some(parent) = parent_of(above.last().unwrap_or(session))
        && parent != *session
        && !above.contains(&parent)
    {
        above.push(parent);
    }
    above
}

/// The session that started one: what the start of its transcript says, or what `state/facts` has when that is not there. The
/// transcript is the one of the last capture, or the one that an event named.
pub fn parent(
    machine: &mut impl Machine,
    layout: &Layout,
    places: &mut Places,
    session: &SessionKey,
) -> Option<SessionKey> {
    let id = session.id().as_str();
    let state = |directory: &str| format!("{}/state/{directory}/{id}", layout.register());
    let path = match captured(machine, &state("captured")) {
        Some(Parsed::Known(captured)) => Some(captured.path),
        _ => {
            let bytes = machine.read_file(&state("sessions"), MAX_SESSION_STATE);
            let known = bytes
                .ok()
                .and_then(|bytes| SessionState::parse(&bytes).ok());
            match known {
                Some(Parsed::Known(known)) => Some(known.transcript().as_str().to_string()),
                _ => None,
            }
        }
    };
    let format = format_of(session);
    if let Some(path) = path
        && places.folders.have(machine, format, &path)
        && let Ok(Some(started)) = started(machine, format, &path, STARTS[1])
        && started.session == *session
    {
        return started.parent;
    }
    let bytes = machine.read_file(&state("facts"), MAX_FACTS).ok()?;
    match SessionFacts::parse(&bytes).ok()? {
        Parsed::Known(facts) => facts.parent().cloned(),
        Parsed::Newer => None,
    }
}
