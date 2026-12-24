//! How a remote is spoken to: the arguments of each command, whole, and what the answers say.

mod commands;
mod listing;
mod properties;
mod remotes;
mod report;
mod urls;

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId};
use register_core::sync::transport::{Change, RemoteRef};

const LEDGER: &str = "refs/register/ledger";

fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

/// The name of a session whose ID consists of one digit.
fn session(digit: char) -> RemoteRef {
    let id = SessionId::new(&digit.to_string().repeat(64)).unwrap();
    RemoteRef::session(&id).unwrap()
}

fn remote(name: &str) -> RemoteName {
    RemoteName::new(name).unwrap()
}

/// A change of the ledger from one commit to another.
fn ledger(from: Option<char>, to: char) -> Change {
    Change::write(RemoteRef::ledger(), commit(to), from.map(commit))
}
