//! News of the sessions that the markers of commits name, when no event tells of it (ARCHITECTURE section 5.2, "Decided
//! again"). All that this asks is the file system.

use std::collections::BTreeSet;

use register_core::drain::{Parsed, SessionState};
use register_core::ids::SessionKey;
use register_host::{HostError, Layout};

use super::files::{now, there};
use super::folders::answers;
use super::places::Places;
use super::queue::Queue;
use super::round::MAX_SESSION_STATE;
use crate::import::captured;
use crate::machine::Machine;
use crate::place;

/// Of the sessions that the markers of the commits in the queue name, those that this clone has captured without an event,
/// as after an `import`, and those that are silent and whose transcript is another one since its capture, or was never compared
/// with one. For each of them this looks at two state files and at how each file of the transcript is, and reads none but the
/// start of one of Antigravity.
pub fn news(
    machine: &mut impl Machine,
    layout: &Layout,
    queue: &Queue,
) -> Result<BTreeSet<SessionKey>, HostError> {
    let mut news = BTreeSet::new();
    let mut places = Places::default();
    for session in queue.named_sessions() {
        let id = session.id().as_str();
        let state = format!("{}/state/sessions/{id}", layout.register());
        let capture = format!("{}/state/captured/{id}", layout.register());
        let is_new = match machine.read_file(&state, MAX_SESSION_STATE) {
            Ok(bytes) => match SessionState::parse(&bytes) {
                Ok(Parsed::Known(state)) if state.is_silent() => {
                    has_changed(machine, &mut places, &state, &capture)
                }
                // Events say what is new of it, or nobody can say.
                _ => false,
            },
            Err(error) if error.is_not_found() => {
                place::there(machine.metadata(&capture))?.is_some()
            }
            // A round looks at it and says so.
            Err(_) => false,
        };
        if is_new {
            news.insert(session);
        }
    }
    Ok(news)
}

/// Whether the transcript is another one than that of the last capture. Without a file that says what that was, it counts as
/// another one: a drain can have ended before it wrote the file, or could not write it, and nobody else tells that the session
/// went on. A transcript that is gone says nothing more.
fn has_changed(
    machine: &mut impl Machine,
    places: &mut Places,
    state: &SessionState,
    capture: &str,
) -> bool {
    let captured = captured(machine, capture);
    let transcript = state.transcript().as_str();
    // One that does not answer says nothing either.
    if answers(machine, transcript).is_err() {
        return false;
    }
    let files = places.parts(machine, state.session(), transcript);
    let found = files.and_then(|files| {
        let found = files.into_iter().map(|path| {
            let there = there(machine, &path)?;
            Ok((path, there))
        });
        found.collect::<Result<Vec<_>, _>>()
    });
    found.is_ok_and(|found| match captured {
        Some(Parsed::Known(captured)) => captured.has_changed(&now(&found)),
        // This version knows no more of what a newer one wrote.
        Some(Parsed::Newer) | None => true,
    })
}
