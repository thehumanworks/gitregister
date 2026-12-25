//! The verdicts of `check` (ARCHITECTURE section 5.7).
//!
//! A policy holds only when what was read establishes it. A violation is said only of what is certain; what something
//! unread could change is a gap.

mod input;
mod linked;
mod signed;
mod transcripts;
mod unread;
mod verdict;

pub use input::{History, Range, RangeCommit, RemoteLedger, Signature, SnapshotState, Transcript};
pub use linked::linked;
pub use signed::signed;
pub use transcripts::{linked_sessions, transcripts};
pub use verdict::{Gap, Item, Mark, Outcome, Policy, Verdict, Violation, outcome};
