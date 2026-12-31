//! What a remote may receive, as functions of values (ARCHITECTURE section 5.5): whether the consent for a remote still
//! stands, which records and transcripts are selected for it, what is held back and why, and what becomes of the refs of
//! sessions afterwards. The shell resolves URLs, asks Git which commits are published, and moves what is selected.
//!
//! What is sent cannot be taken back. So whatever is missing, damaged or in dispute here counts as a reason to send
//! less: a commit without an answer is unpublished work, and entries that disagree about where a session comes from
//! never make it less private.

mod ancestry;
mod cleanup;
pub mod commits;
pub mod consent;
pub mod demand;
mod file;
mod one_place;
pub mod purge;
mod push;
pub mod receive;
mod remote_error;
mod restore;
pub mod scrub;
mod select;
mod sharing;
pub mod sign;
pub mod transport;
mod trusted;
mod view;
pub mod words;

pub use cleanup::{
    Arrived, Cleanup, arrived, kept_older, local_cleanup, new_conflicts, removed_by_tombstones,
    to_look_at,
};
pub use file::{FileError, Parsed};
pub use one_place::{Places, SeveralPushUrls, check_one_push_url};
pub use push::{
    Left, Push, SessionPush, Tree, Visit, session_push, sessions_to_read, sessions_to_visit,
};
pub use remote_error::{MAX_WORDS_BYTES, Reason, RemoteError, cut_words};
pub use restore::{Back, Barred, barred, put_back, whole};
pub use select::{
    Held, Input, Item, RecordPath, Selection, Sending, Snapshots, Trees, Why, after, select,
};
pub use sharing::{Sharing, State, StateFile, States, effective};
pub use trusted::Trusted;

use std::fmt;

/// What may be sent to a remote: the value of `register.<remote>.share`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Nothing.
    None,
    /// Ledger records.
    Ledger,
    /// Ledger records and transcripts.
    All,
}

impl Level {
    /// The level that the configuration names. After an error nothing is sent.
    pub fn parse(text: &str) -> Result<Level, UnknownLevel> {
        match text {
            "none" => Ok(Level::None),
            "ledger" => Ok(Level::Ledger),
            "all" => Ok(Level::All),
            _ => Err(UnknownLevel),
        }
    }

    /// The word of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::None => "none",
            Level::Ledger => "ledger",
            Level::All => "all",
        }
    }
}

/// The configuration names a level that does not exist. The value is not repeated here: it can be anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownLevel;

impl fmt::Display for UnknownLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`register.<remote>.share` must be `none`, `ledger` or `all`; nothing is sent until it is"
        )
    }
}

impl std::error::Error for UnknownLevel {}
