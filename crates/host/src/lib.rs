//! The shell: processes, the filesystem, the environment and the clock, with `git` plumbing and forge
//! helpers. It is the only crate that runs `git`.
//!
//! Everything above it talks to the trait [`Host`]. [`RealHost`] is the machine, [`fake::FakeHost`] is a
//! stand-in for tests.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod code_commands;
mod discover;
mod environment;
mod error;
pub mod fake;
mod files;
pub mod forge;
mod host;
pub mod log;
mod looks;
mod process;
mod random;
mod reader;
mod real;
mod store;
mod store_io;
pub mod transport;

pub use code_commands::{CODE_COMMANDS, CONFIG_READS, HOOK_PROBE, STORE_WRITERS};
pub use discover::{GitVersion, HookPlace, Layout, OLDEST_GIT, ObjectFormat};
pub use environment::{LOCAL_ENV_VARS, Mode, OWN_GIT};
pub use error::HostError;
pub use files::{MAX_DIR_ENTRIES, TEMPORARY};
pub use host::{
    DirEntry, EntryKind, Host, Listing, Locked, Look, Metadata, Output, PATIENCE, Repo, Waits,
};
pub use looks::{LOOK_AT_PATHS, answer_looks};
pub use process::MAX_OUTPUT_BYTES;
pub use random::random_bytes;
pub use real::RealHost;
pub use store::Removal;
pub use store_io::{
    Applied, BadPacks, Damage, Damaged, Drafted, Earlier, Heads, HeldSnapshot, Holds, LedgerPart,
    Leftover, Leftovers, Limits, MOST_KEEPERS, Needed, NoObjects, NotSigned, Object, ObjectKind,
    OfRemote, Overview, Packed, Published, ReadSession, SessionContent, SessionManifests, Signed,
    SnapshotFiles, Store, StoreError, Stranger, Tidied, Unindexed, Unreached, Unread, Unreadable,
    Why, WhyNot,
};
