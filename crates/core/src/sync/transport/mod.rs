//! How a remote is spoken to (ARCHITECTURE section 5.5, "Transport"; DECISIONS D18 and D45), as functions of values: the
//! exact arguments of each Git command, what its output says, and which remotes are refused. The shell runs Git.
//!
//! Git has many words for "no", and they differ with its version and with the moment. None of them is read here. A push is
//! taken when the line of its ref has a flag that says so, and after any other answer a new look at the remote tells
//! whether it moved or refused.

mod command;
mod listing;
mod printed;
mod remote;
mod report;
mod url;

pub use command::{Change, Command, HookName, Offer, Operation, What};
pub use listing::{Ask, MAX_PUSH_BYTES, Seen, advertises_update, proposed_updates};
pub use remote::{READ_SETTINGS, Refusal, Remote, Settings, Unfit};
pub use report::{Answer, At, Ending, Taken, ending, is_taken, moved_or_refused, read_push};
pub(super) use url::is_shown_url;
pub use url::{shown_url, shown_words};

use register_kernel::names;

use crate::ids::SessionId;

/// The name of a ref that the register has on a remote: that of the ledger or of a session, and no other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RemoteRef(String);

impl RemoteRef {
    /// The ref of the ledger.
    pub fn ledger() -> RemoteRef {
        RemoteRef(names::LEDGER_REF.to_string())
    }

    /// The ref of a session.
    pub fn session(id: &SessionId) -> Option<RemoteRef> {
        names::session_ref(id.as_str()).map(RemoteRef)
    }

    /// The ref with exactly this name, if it is one of the register's.
    pub fn parse(name: &str) -> Option<RemoteRef> {
        let is_one = name == names::LEDGER_REF || names::parse_session_ref(name).is_some();
        is_one.then(|| RemoteRef(name.to_string()))
    }

    /// The whole name, which starts with `refs/register/`.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it is the ledger and not a session.
    pub fn is_ledger(&self) -> bool {
        self.0 == names::LEDGER_REF
    }

    /// The session, unless it is the ledger.
    pub fn session_id(&self) -> Option<SessionId> {
        SessionId::new(names::parse_session_ref(&self.0)?)
    }
}

/// The lines of an output that are whole. One that the output breaks off in is none.
fn whole_lines(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    let lines = output.split_inclusive(|byte| *byte == b'\n');
    lines.filter_map(|line| line.strip_suffix(b"\n"))
}

/// The parts of a line before and after its first tab.
fn at_tab(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut parts = line.splitn(2, |byte| *byte == b'\t');
    Some((parts.next()?, parts.next()?))
}
