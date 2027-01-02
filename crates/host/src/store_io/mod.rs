//! Reading the store as the values of the core, and writing a plan to it. This is the only code that reads or writes
//! objects of the register (ARCHITECTURE sections 4.2 to 4.4, 5.1 and 7.2).
//!
//! What is read is not trusted, because it can come from a remote: Git says of what kind and how large an object is
//! before its content is asked for, and the core checks the content. Reading changes nothing and takes no lock.

mod apply;
mod check;
pub(crate) mod config;
mod error;
mod held;
mod index;
mod ledger;
mod leftovers;
mod loose;
mod objects;
mod pack;
mod packs;
mod refs;
mod remotes;
mod session;
mod sessions;
mod shown;
mod sign;
mod signatures;
mod strangers;
mod unreached;
mod unreadable;
mod unreferenced;
mod walk;
pub(crate) mod writable;

pub use apply::Applied;
pub use check::{Earlier, Heads};
pub use error::{Damage, ObjectKind, StoreError};
pub use held::HeldSnapshot;
pub use index::{Needed, Unindexed, WhyNot};
pub use ledger::LedgerPart;
pub use leftovers::{Leftover, Leftovers, Tidied};
pub use loose::{Damaged, NoObjects, Why};
pub use objects::Object;
pub use pack::Packed;
pub use packs::BadPacks;
pub use remotes::{Drafted, OfRemote};
pub use session::{SessionContent, SessionManifests, SnapshotFiles};
pub use sessions::ReadSession;
pub use sign::{NotSigned, Signed};
pub use signatures::Published;
pub use strangers::{Holds, Overview, Stranger};
pub use unreached::{MOST_KEEPERS, Unreached};
pub use unreadable::{Unread, Unreadable};

use register_core::ids::SessionId;
use register_core::session_tree::MAX_SNAPSHOTS;

use crate::{Host, HostError, Layout, ObjectFormat, Output, Repo};

/// How much one read accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Files in the part of a ledger that is read. The default is 1,000,000.
    pub ledger_files: usize,
    /// Bytes in those files together. The default is 512 MiB.
    pub ledger_bytes: u64,
    /// Files in the tree of a session: two for each snapshot and one. The default is what a session tree can
    /// have, 1,023.
    pub session_files: usize,
    /// Bytes in a transcript: `register.maxTranscriptBytes`. The default is 128 MiB.
    pub transcript_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            ledger_files: 1_000_000,
            ledger_bytes: 512 * 1024 * 1024,
            session_files: 2 * MAX_SNAPSHOTS + 1,
            transcript_bytes: 128 * 1024 * 1024,
        }
    }
}

/// The store of a repository. It has to exist (`RealHost::ensure_store`).
pub struct Store<'h, H: Host> {
    host: &'h mut H,
    /// The directory of the store.
    directory: String,
    /// The hash function of the store.
    object_format: ObjectFormat,
    /// The directory beside it with those of the runs that wait for a signature.
    signing: String,
    /// Where abandoned session drafts leave evidence for a later purge or scrub.
    drafts: String,
    limits: Limits,
}

impl<'h, H: Host> Store<'h, H> {
    /// The store in `layout`.
    pub fn new(host: &'h mut H, layout: &Layout, limits: Limits) -> Store<'h, H> {
        Store {
            host,
            directory: layout.store(),
            object_format: layout.object_format,
            signing: layout.signing(),
            drafts: format!("{}/state/drafts", layout.register()),
            limits,
        }
    }

    fn draft_marker(&self, id: &SessionId) -> String {
        format!("{}/{}", self.drafts, id.as_str())
    }

    // Unlike the drain's caches, this may be the only evidence left after the ref goes (D112).
    fn mark_draft(&mut self, id: &SessionId) -> Result<(), HostError> {
        self.host.write_file_atomic(&self.draft_marker(id), b"")
    }

    /// Whether cleanup discarded a draft of this session. Check the refs first (D112).
    pub fn has_draft_marker(&mut self, id: &SessionId) -> Result<bool, HostError> {
        match self.host.metadata(&self.draft_marker(id)) {
            Ok(_) => Ok(true),
            Err(error) if error.is_not_found() => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Retires the marker after checking the objects and before clearing `here`.
    pub fn clear_draft_marker(&mut self, id: &SessionId) -> Result<(), HostError> {
        self.host.remove_file(&self.draft_marker(id))
    }

    fn git(&mut self, args: &[&str], stdin: &[u8]) -> Result<Output, StoreError> {
        Ok(self.host.git(Repo::Store, args, stdin)?)
    }

    /// What a command printed that has to succeed.
    fn ask(
        &mut self,
        operation: &'static str,
        args: &[&str],
        stdin: &[u8],
    ) -> Result<Vec<u8>, StoreError> {
        let output = self.git(args, stdin)?;
        match output.status {
            0 => Ok(output.stdout),
            status => Err(failed(operation, status)),
        }
    }
}

fn failed(operation: &'static str, status: i32) -> StoreError {
    StoreError::Host(HostError::GitFailed { operation, status })
}
