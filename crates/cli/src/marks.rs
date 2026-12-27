//! What the user set for each session with `private` and `allow`. `sync` and `forge comment` both read it here, so that no
//! session is held back from the one and shown by the other.

use register_core::ids::SessionId;
use register_core::sync::{StateFile, States};
use register_host::{EntryKind, HostError, Layout};

use crate::machine::Machine;
use crate::place::{list, there};

/// The most that is read of a state file.
const MOST_READ: u64 = 1024 * 1024;

/// What the user set for each session.
pub fn states(machine: &mut impl Machine, layout: &Layout) -> Result<States, HostError> {
    let directory = format!("{}/state/sharing", layout.register());
    let entries = list(machine, &directory)?;
    let entries = entries.map_or(Vec::new(), |listing| listing.entries);
    let mut states = States::new();
    for entry in entries {
        let Some(session) = SessionId::new(&entry.name) else {
            continue;
        };
        // What cannot be read counts as private, a link too: nothing is used through one.
        let bytes = match entry.kind {
            EntryKind::File => {
                let path = format!("{directory}/{}", entry.name);
                match there(machine.read_file(&path, MOST_READ)) {
                    Ok(None) => continue,
                    read => read.ok().flatten().unwrap_or_default(),
                }
            }
            _ => Vec::new(),
        };
        states.insert(session, StateFile::state_in(&bytes));
    }
    Ok(states)
}
