//! News of sessions named by markers or queued events (ARCHITECTURE section 5.2, "Decided
//! again"). All that this asks is the file system.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{Parsed, SessionState};
use register_core::ids::SessionKey;
use register_host::{HostError, Layout};

use super::above::{line, parent};
use super::files::{now, there};
use super::places::Places;
use super::queue::Queue;
use super::round::MAX_SESSION_STATE;
use crate::import::captured;
use crate::machine::Machine;
use crate::place;

/// Sessions with news of which no event tells, and those above them.
#[derive(Debug, Default)]
pub struct News {
    /// As in [`Opening::news`](register_core::drain::round::Opening).
    pub sessions: BTreeSet<SessionKey>,
    /// What the state files say of them, which is where they work. So it is known for which commits it is news, beside those whose
    /// markers name them.
    pub states: BTreeMap<SessionKey, SessionState>,
}

/// Of the sessions named by markers or events, those that this clone has captured without an event,
/// as after an `import`, and those that are silent and whose transcript is another one since its capture, or was never compared
/// with one. For each of them this looks at two state files and at how each file of the transcript is, and reads none but the
/// start of one of Antigravity. Of those with news it reads the start as well: a commit that waits for a sub-session can know only
/// the session that started it.
pub fn news(machine: &mut impl Machine, layout: &Layout, queue: &Queue) -> Result<News, HostError> {
    let mut news = News::default();
    let mut places = Places::default();
    let (markers, events) = queue.named_sessions();
    for session in markers.union(&events) {
        let id = session.id().as_str();
        let state = format!("{}/state/sessions/{id}", layout.register());
        let capture = format!("{}/state/captured/{id}", layout.register());
        // An event can place a previously imported session in this worktree for the first time.
        // For one no marker names, no transcript or session state needs reading to tell.
        let is_new = if !markers.contains(session) {
            matches!(machine.metadata(&state), Err(error) if error.is_not_found())
                && place::there(machine.metadata(&capture))?.is_some()
        } else {
            match machine.read_file(&state, MAX_SESSION_STATE) {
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
            }
        };
        if is_new {
            let above = line(session, |one| parent(machine, layout, &mut places, one));
            news.sessions.extend(above);
            news.sessions.insert(session.clone());
        }
    }
    for session in &news.sessions {
        let id = session.id().as_str();
        let state = format!("{}/state/sessions/{id}", layout.register());
        let state = machine.read_file(&state, MAX_SESSION_STATE).ok();
        let state = state.and_then(|bytes| SessionState::parse(&bytes).ok());
        if let Some(Parsed::Known(state)) = state {
            news.states.insert(session.clone(), state);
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
