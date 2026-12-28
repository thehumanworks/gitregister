//! `state/since`: when `init` first made the register here (FORMATS section 6). `init` writes it once, and nobody replaces it.

use register_core::drain::{Parsed, Since};
use register_core::ids::Time;
use register_host::{Host, HostError, Layout};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::place::there;

/// The permission bits of the file, as other files of the register have them.
const MODE: u32 = 0o600;

fn state(layout: &Layout) -> String {
    format!("{}/state", layout.register())
}

fn path(layout: &Layout) -> String {
    format!("{}/since", state(layout))
}

/// Whether nothing was ever noted in this register, so that `init` has to say when it began. One that an older version made has
/// notes, and nobody knows its time any more.
pub fn is_first(host: &mut impl Host, layout: &Layout) -> bool {
    matches!(there(host.metadata(&state(layout))), Ok(None))
}

/// Notes the time, in nanoseconds since 1970. What is there stays, whatever it says.
pub fn write(host: &mut impl Host, layout: &Layout, now: u64) -> Result<(), HostError> {
    let since = Time::new(now / 1_000_000_000).map(|at| Since { at });
    // No clock says a time that has none.
    let Some(bytes) = since.and_then(|since| since.encode()) else {
        return Ok(());
    };
    match host.exchange(&path(layout), None, &bytes, MODE) {
        // Somebody deleted the register at this moment. Whoever needs it next says so.
        Ok(_) | Err(HostError::NoStore) => Ok(()),
        Err(error) => Err(error),
    }
}

/// The time, or none when it is not known: the file is missing, damaged, or of a newer version.
pub fn read(host: &mut impl Host, layout: &Layout) -> Option<Time> {
    let limit = u64::try_from(MAX_CANONICAL_BYTES).unwrap_or(u64::MAX);
    let bytes = host.read_file(&path(layout), limit).ok()?;
    match Since::parse(&bytes) {
        Ok(Parsed::Known(since)) => Some(since.at),
        Ok(Parsed::Newer) | Err(_) => None,
    }
}
