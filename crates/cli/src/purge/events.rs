//! The events that wait for a session (ARCHITECTURE section 5.1).

use std::collections::BTreeSet;

use register_core::drain::FAILED;
use register_core::event::{self, Body, Parsed};
use register_core::ids::SessionKey;
use register_host::{HostError, Layout};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::machine::Machine;
use crate::place::there;

/// Removes the events of these sessions from the queue and from those that were set aside. Every other event stays.
///
/// The caller has the lock of the store, so no drain is reading them. Without locks one can be, and it moves events from the
/// queue to the others. So the queue comes first: an event that is moved meanwhile is found where it went (DECISIONS D89).
pub fn remove(
    machine: &mut impl Machine,
    layout: &Layout,
    sessions: &BTreeSet<SessionKey>,
) -> Result<(), HostError> {
    let queue = format!("{}/events", layout.register());
    for directory in [queue.clone(), format!("{queue}/{FAILED}")] {
        let mut names = Vec::new();
        // There can be more of them than a listing gives.
        let visited = machine.visit_dir(&directory, &mut |name, _| {
            names.extend(name.map(str::to_string));
            true
        });
        there(visited)?;
        for name in names {
            let path = format!("{directory}/{name}");
            if is_of(machine, &path, sessions) {
                there(machine.remove_file(&path))?;
            }
        }
    }
    Ok(())
}

/// Whether a file is an event of one of the sessions. One that cannot be read says nothing about anybody.
fn is_of(machine: &mut impl Machine, path: &str, sessions: &BTreeSet<SessionKey>) -> bool {
    let Ok(bytes) = machine.read_file(path, MAX_CANONICAL_BYTES as u64) else {
        return false;
    };
    match event::parse(&bytes) {
        Ok(Parsed::Known(event)) => {
            matches!(event.body(), Body::Session(of) if sessions.contains(&of.session))
        }
        Ok(Parsed::Newer) | Err(_) => false,
    }
}
