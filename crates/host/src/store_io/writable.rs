//! Whether Git can write to the store. That is tried and not read from what Git says.

use crate::{Host, HostError};

/// The name of the file that is made to see it. It has this name from the start, so that `git prune` removes it, as every
/// file here that begins with `tmp_`, when a look at the store was ended in between.
const PROBE: &str = "tmp_gitregister";

/// Makes a file in this directory of the store and removes it, after a Git that writes there has failed. A disk that is full
/// can still take an empty file, and is not noticed here.
pub(crate) fn probe(host: &mut impl Host, directory: &str) -> Result<(), HostError> {
    probe_with(host, directory, b"")
}

/// The same with a file that has a content, for which a full disk has no room.
pub(crate) fn probe_with(
    host: &mut impl Host,
    directory: &str,
    content: &[u8],
) -> Result<(), HostError> {
    let probe = format!("{directory}/{PROBE}");
    // One that was left behind would hide that a new one cannot be made.
    host.remove_file(&probe)?;
    // To append makes the file at once under its name, and no directory for it.
    let made = host.append(&probe, content);
    // One that cannot be removed, or that somebody else has removed, was made all the same.
    drop(host.remove_file(&probe));
    made
}
