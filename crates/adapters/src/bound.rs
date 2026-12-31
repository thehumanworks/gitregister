//! How a person says how far back a scan goes (ARCHITECTURE section 5.10, "The bound").

use std::fmt;

use register_core::scan::Bound;

use crate::Moment;

/// A value that says no bound. It does not hold the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoBound;

impl fmt::Display for NoBound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "--since takes a day of 1970 or later, such as 2026-12-01 (from 00:00 UTC of it), a time as RFC 3339 writes it, such as 2026-12-01T09:30:00+01:00, or the word all"
        )
    }
}

impl std::error::Error for NoBound {}

/// The bound that the value of `--since` says: a day, a time, or `all`. Of a time the whole second counts, also when it has a
/// fraction, because no record has more of a time than that.
pub fn bound(text: &str) -> Result<Bound, NoBound> {
    if text == "all" {
        return Ok(Bound::All);
    }
    // Neither of the two forms is the beginning of the other.
    let moment = Moment::parse(text).or_else(|| Moment::parse(&[text, "T00:00:00Z"].concat()));
    let time = moment.and_then(Moment::time);
    time.map(Bound::From).ok_or(NoBound)
}
