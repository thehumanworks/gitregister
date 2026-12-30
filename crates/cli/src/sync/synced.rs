//! What `sync` came to for a remote, and what a try of it starts from.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::sync::consent::Changed;
use register_core::sync::transport::{Remote, Seen};
use register_core::sync::{Held, Level, cut_words};
use register_host::{Limits, Signed};

use super::cut_short::Before;
use super::receive::{Outcome, Received};
use super::removal::Waited;
use super::sent::Sent;
use super::stop::Stop;
use super::tracking::Branch;

/// How the sending half ended for a remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Published {
    /// An automatic sync leaves the work to a run that is waiting for the key of this remote.
    LeftToAnother,
    /// Everything that was selected is there.
    Done,
    /// The remote lacks nothing that it may have.
    NothingToSend,
    /// A dry run with something to send.
    NotSent,
    /// Nothing is shared with it.
    NotShared,
    /// Something is not as it was agreed to.
    ShareAgain(Changed),
    /// The receiving half did not finish, or this clone could not find out what to send.
    NotTried,
    /// The commit has to be signed and is not, so nothing went.
    NotSigned,
    /// The remote did not take something.
    Refused,
    /// The remote moved at each of the tries.
    KeptMoving,
    /// A push did not reach the remote, or Git gave up before it asked.
    Unreachable,
    /// A setting makes a push unsafe or impossible.
    Unfit,
}

impl Published {
    /// The word for it in every output (FORMATS section 8, `sync`).
    pub fn as_str(self) -> &'static str {
        match self {
            Published::LeftToAnother => "left to another",
            Published::Done => "done",
            Published::NothingToSend => "nothing to send",
            Published::NotSent => "not sent",
            Published::NotShared => "not shared",
            Published::ShareAgain(_) => "share again",
            Published::NotTried => "not tried",
            Published::NotSigned => "not signed",
            Published::Refused => "refused",
            Published::KeptMoving => "kept moving",
            Published::Unreachable => "unreachable",
            Published::Unfit => "unfit",
        }
    }
}

/// What the user asked for beside a plain run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Plain,
    /// Take a replaced or missing history as the new start.
    Accept,
    /// Publish what was accepted last to a remote that lost it.
    Restore,
}

/// What a command asks for each remote.
#[derive(Debug, Clone, Copy)]
pub struct Asking<'a> {
    pub wish: Wish,
    pub is_dry: bool,
    pub limits: Limits,
    /// The name that this program was called by.
    pub program: &'a str,
    /// What the command read before it went to the first remote.
    pub before: Option<&'a Before>,
}

/// What came of it for one remote.
pub struct Synced {
    /// What came in, over all tries. It also has the problem and the words of the sending half.
    pub received: Received,
    /// The level that holds now.
    pub level: Level,
    /// Where the remote is, when that can be told.
    pub place: Option<Remote>,
    /// The remote whose branches and tags say what is published, when it is another one.
    pub commits: Option<RemoteName>,
    pub published: Published,
    /// How often steps 1 to 6 ran.
    pub tries: usize,
    pub heads_not_here: usize,
    pub is_shallow: bool,
    /// What the remote took, or would get in a dry run.
    pub sent: Sent,
    pub held: Vec<Held>,
    /// The branch of another remote that has the commits for which a session is held back, of those that no branch here has.
    pub elsewhere: BTreeMap<SessionKey, Branch>,
    /// Whether the ledger that `--restore` puts back ends in a commit without a signature, though commits are to be signed.
    pub is_restored_unsigned: bool,
    /// What else a person should know, a sentence each.
    pub notes: Vec<String>,
    /// What became of the deletions that waited for it.
    pub waited: Vec<Waited>,
    /// What the last try stands on in the register, once it has read it.
    pub(super) stands_on: Option<StandsOn>,
    pub(super) signatures: Signatures,
    pub(super) released: BTreeSet<SessionId>,
}

/// What a try needs to be in the register until it ends. It holds no lock while it pushes, so another command can change it.
pub(super) struct StandsOn {
    /// The commit of the ledger.
    pub head: Option<CommitId>,
    /// The commits that the try made, and what `--restore` joins with them. No ref names them, so a purge takes them away with
    /// everything else of that kind.
    pub made: BTreeSet<CommitId>,
}

/// Only a sync can take responsibility for pushes that end while a key is waiting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Origin {
    #[default]
    Deletion,
    Person,
    /// The code remote that advertised an update for this round.
    Automatic(RemoteName),
}

/// What the user's key answered so far, for one remote in one command. It is handed from one run at the remote to the next.
#[derive(Default)]
pub struct Signatures {
    pub(super) origin: Origin,
    /// The ledger commit that was signed last. A try that comes to the same one again does not ask the key again.
    pub(super) last: Option<Signed>,
    /// Why there was no signature. Nothing asks the key again then, whatever has moved meanwhile.
    pub(super) refused: Option<Stop>,
}

impl Synced {
    pub(super) fn new(remote: &RemoteName) -> Synced {
        Synced {
            received: Received {
                remote: remote.clone(),
                outcome: Outcome::Incomplete,
                seen: Seen::default(),
                merge: None,
                pushed: None,
                is_accepted: false,
                problem: None,
                words: None,
            },
            level: Level::None,
            place: None,
            commits: None,
            published: Published::NotTried,
            tries: 0,
            heads_not_here: 0,
            is_shallow: false,
            sent: Sent::default(),
            held: Vec::new(),
            elsewhere: BTreeMap::new(),
            is_restored_unsigned: false,
            notes: Vec::new(),
            waited: Vec::new(),
            stands_on: None,
            signatures: Signatures::default(),
            released: BTreeSet::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.published != Published::LeftToAnother && self.received.is_done()
    }

    /// Notes commits that the try made.
    pub(super) fn made<'a>(&mut self, commits: impl IntoIterator<Item = &'a CommitId>) {
        if let Some(stands_on) = &mut self.stands_on {
            stands_on.made.extend(commits.into_iter().cloned());
        }
    }

    pub(super) fn stop(&mut self, published: Published, stop: Stop) {
        self.published = published;
        // The fault is one of this clone then, or of what came in. What was fetched before it stays fetched.
        if published == Published::NotTried && !self.received.outcome.is_good() {
            self.received.outcome = stop.outcome;
        }
        let words = stop.words.filter(|_| !stop.is_held);
        let words = words.map(|words| cut_words(&words).to_string());
        self.received.words = words.filter(|words| !words.trim().is_empty());
        self.received.problem = Some(stop.problem);
    }
}

/// Why a try did not come to its end.
pub(super) enum Ended {
    /// The remote has moved. Start again from what it has now.
    Moved,
    /// The store does not have what was to be pushed any more. Start again and make it once more. When that does not help, this
    /// is what is said.
    NotWhole(Stop),
    /// Somebody has the lock that a push needs.
    Busy,
    Stop(Published, Stop),
}

impl Ended {
    /// A fault of this clone.
    pub(super) fn here(stop: Stop) -> Ended {
        Ended::Stop(Published::NotTried, stop)
    }
}

/// What a try starts from: the two ledgers, and the refs of the remote.
pub(super) struct Base {
    /// The commit of the ledger on the remote.
    pub commit: Option<CommitId>,
    pub theirs: Ledger,
    /// The ledger of this clone, with all of the other one.
    pub merged: Ledger,
    /// The commit of the ledger of this clone that has it.
    pub head: Option<CommitId>,
    pub sessions: BTreeMap<SessionId, CommitId>,
    /// Whether the remote has a branch that is called like the ledger.
    pub has_branch_like: bool,
}
