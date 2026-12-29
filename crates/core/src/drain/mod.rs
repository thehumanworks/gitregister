//! What the drain decides, as functions of values (ARCHITECTURE sections 5.1 to 5.3).
//!
//! Hooks only queue events. The drain turns them into captured sessions and into links between commits and sessions.
//! The shell reads files, runs Git and writes; what it reads, asks and writes is said here. [`round::begin`] starts one
//! round, and each step of a round is a value that says what the next one needs to know.
//!
//! Nothing here can give text of a transcript away. The facts that are kept have a place for paths, times and hex words
//! only, a line of the log is made of words of closed sets, numbers and IDs, and no error holds what was read.

mod chains;
mod commits;
mod facts;
mod log;
mod look;
mod packed;
mod progress;
mod queue;
mod reflog;
mod rewrites;
pub mod round;
mod sessions;
mod since;
mod state;
mod tried;

pub use chains::{Around, Replacements, resting};
pub use commits::{
    Before, Candidates, Decided, History, Member, Presence, Standing, candidates, decide, is_due,
    is_over, paths, to_add,
};
pub use facts::{Reader, SessionFacts, Stated, StatedCall, StatedEdit};
pub use log::{About, Kind, LogLine, Operation};
pub use look::{Family, Fault, Looked, Refused, Remembered, SubSessions};
pub use packed::Packed;
pub use queue::{Batch, Carried, Content, FAILED, File, MAX_EVENTS, MAX_PAIRS, Queued, batch};
pub use reflog::Reflog;
pub use rewrites::{Copied, Replaced, Sessions, copy_links};
pub use sessions::SessionState;
pub use since::Since;
pub(crate) use state::envelope;
pub use state::{Parsed, StateError};
pub use tried::{FileStamp, Tried};
