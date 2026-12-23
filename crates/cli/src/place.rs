//! The state of the store and of the small files beside it, as far as looking at them tells.

use register_host::{EntryKind, Host, HostError, Layout, Listing};

/// Whether there is a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreState {
    Absent,
    /// There is a directory of that name without a repository in it.
    Broken,
    Present,
}

/// Looks whether the store is there, by the rule that the host has for it.
pub fn store_state(host: &mut impl Host, layout: &Layout) -> Result<StoreState, HostError> {
    let is_head = |name: &str, kind| name == "HEAD" && kind == EntryKind::File;
    Ok(match list(host, &layout.store())? {
        None => StoreState::Absent,
        Some(files)
            if files
                .entries
                .iter()
                .any(|file| is_head(&file.name, file.kind)) =>
        {
            StoreState::Present
        }
        Some(_) => StoreState::Broken,
    })
}

/// What a directory holds, or none when it is not there.
pub fn list(host: &mut impl Host, path: &str) -> Result<Option<Listing>, HostError> {
    match host.list_dir(path) {
        Ok(listing) => Ok(Some(listing)),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(error),
    }
}

/// How many files a directory holds: none when it is not there. The second value is false when there are more than
/// that.
pub fn count_files(host: &mut impl Host, path: &str) -> Result<(usize, bool), HostError> {
    match list(host, path) {
        Ok(listing) => {
            let entries = listing.into_iter().flat_map(|listing| listing.entries);
            let files = entries.filter(|entry| entry.kind == EntryKind::File);
            Ok((files.count(), true))
        }
        Err(HostError::TooManyEntries { limit, .. }) => Ok((limit, false)),
        Err(error) => Err(error),
    }
}
