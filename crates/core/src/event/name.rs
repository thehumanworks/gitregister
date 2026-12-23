//! The names of event files.

use std::fmt;

/// The largest counter that six digits hold.
const MAX_COUNTER: u32 = 999_999;

/// The name of an event file: `<time>-<pid>-<n>`, each part with zeros to a fixed width. Names sort by time, then
/// process, then counter, and their texts sort as bytes in the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventName {
    // The derived order is that of the fields.
    nanoseconds: u64,
    process: u32,
    counter: u32,
}

impl EventName {
    /// The name for an event that `process` writes at `nanoseconds` since 1970, unless `counter` is above 999,999.
    pub fn new(nanoseconds: u64, process: u32, counter: u32) -> Option<EventName> {
        (counter <= MAX_COUNTER).then_some(EventName {
            nanoseconds,
            process,
            counter,
        })
    }

    /// The name that `text` is, if it is exactly what a name's `to_string` gives.
    pub fn parse(text: &str) -> Option<EventName> {
        let (nanoseconds, rest) = text.split_once('-')?;
        let (process, counter) = rest.split_once('-')?;
        let (nanoseconds, process) = (nanoseconds.parse().ok()?, process.parse().ok()?);
        let name = EventName::new(nanoseconds, process, counter.parse().ok()?)?;
        // The numbers alone would also be read from a text with a sign or another width.
        (name.to_string() == text).then_some(name)
    }
}

impl fmt::Display for EventName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let EventName {
            nanoseconds,
            process,
            counter,
        } = self;
        write!(f, "{nanoseconds:020}-{process:010}-{counter:06}")
    }
}
