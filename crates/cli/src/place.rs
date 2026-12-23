//! The state of the store and of the small files beside it, as far as looking at them tells.

use register_host::{EntryKind, Host, HostError, Layout, Listing};

use crate::advice;
use crate::machine::Machine;

/// Whether there is a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreState {
    Absent,
    /// Something has that name, and is no directory with a repository in it.
    Broken,
    Present,
}

/// Finds the repository of a command that uses the register, and stops the command when the register would be reached
/// through a symbolic link (ARCHITECTURE section 7.2). The error says what to do.
pub fn enter(machine: &mut impl Machine, program: &str) -> Result<Layout, String> {
    let of_host = |error| advice::of_host(&error, program);
    let layout = machine.discover().map_err(of_host)?;
    match machine.link_in_register(&layout).map_err(of_host)? {
        None => Ok(layout),
        Some(link) => Err(advice::of_link(&link)),
    }
}

/// Looks whether the store is there, by the rule that the host has for it.
pub fn store_state(host: &mut impl Host, layout: &Layout) -> Result<StoreState, HostError> {
    let store = layout.store();
    let Some(found) = there(host.metadata(&store))? else {
        return Ok(StoreState::Absent);
    };
    if found.kind != EntryKind::Dir {
        return Ok(StoreState::Broken);
    }
    let head = there(host.metadata(&format!("{store}/HEAD")))?;
    Ok(match head.map(|head| head.kind) {
        Some(EntryKind::File) => StoreState::Present,
        _ => StoreState::Broken,
    })
}

/// None for what is not there.
pub fn there<T>(answer: Result<T, HostError>) -> Result<Option<T>, HostError> {
    match answer {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(error),
    }
}

/// What a directory holds, or none when it is not there.
pub fn list(host: &mut impl Host, path: &str) -> Result<Option<Listing>, HostError> {
    there(host.list_dir(path))
}
