//! What `share` says about a remote (REQ-SYNC-001), in sentences that are the same in every run, so that they stay read; and
//! what stands in the place of words that are held back.

use super::{Level, Places};
use crate::event::RemoteName;

/// What is and is not known about who can read what is sent.
pub const READERS: [&str; 3] = [
    "Whoever can read the repository at these URLs can read what is sent.",
    "gitregister cannot see who that is.",
    "What was sent cannot be taken back from a copy that somebody made.",
];

/// What a person has to know when the push URL is another one than the fetch URL.
pub fn of_places(places: Places) -> Option<&'static str> {
    match places {
        Places::One => None,
        // Which part that is cannot be told: `a@v2.git` can be the name of a repository.
        Places::Unseen => Some(
            "The two URLs differ only in a part that is not shown, and both have to name one repository: gitregister sends to the one and looks at the other.",
        ),
        Places::Apart => Some(
            "The two URLs are not the same, and both have to name one repository: gitregister sends to the one and looks at the other.",
        ),
    }
}

/// What goes to a remote at a level.
pub fn what_goes(level: Level) -> &'static str {
    match level {
        Level::None => "Nothing is sent there.",
        Level::Ledger => {
            "The ledger goes there: which commit belongs to which session, as IDs, evidence tags and numbers, and no text of a person."
        }
        Level::All => {
            "The ledger goes there: which commit belongs to which session, as IDs, evidence tags and numbers. The redacted transcripts go there as well: what was asked, what the agent did and what it answered."
        }
    }
}

/// What is said instead of the words of Git and of a remote that [`shown_words`](super::transport::shown_words) holds back.
/// `status` is the one that Git ended with.
pub fn held_back(remote: &RemoteName, status: i32) -> String {
    format!(
        "Git failed with status {status}, and its words are held back, because a URL of this remote may hold a password. 'git ls-remote {}' shows them.",
        remote.as_str()
    )
}
