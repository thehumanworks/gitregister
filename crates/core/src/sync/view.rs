//! What the rules of the selection look at: which sessions may be shared at all, the links that count for each, and
//! what follows for the entries and the content of a session.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use register_kernel::names::{self, LedgerPath};

use super::commits::Standing;
use super::select::Why;
use super::sharing::{Above, Sharing, States, effective};
use crate::ids::{CommitId, SessionKey};
use crate::ledger::{Ledger, LogicalLink, Pair, SessionState, Stored};
use crate::record::{Body, Link, SessionEntry};

/// Everything that is known: the local ledger, which has all of the remote's after the merge of step 4. If it does not,
/// what only the remote says counts too, because it can be a tombstone.
pub(super) fn known<'a>(local: &'a Ledger, remote: &Ledger) -> Cow<'a, Ledger> {
    match local.extends(remote) {
        Ok(()) => Cow::Borrowed(local),
        // A path fixes its bytes, so there is always a union. Without one nothing would be known, and nothing sent.
        Err(_) => Cow::Owned(local.merge(remote).unwrap_or_default()),
    }
}

/// The records in the directory that `path` is in: its last part, the record ID, does not matter.
fn directory<'a>(ledger: &'a Ledger, path: LedgerPath<'_>) -> Vec<&'a Stored> {
    let path = names::ledger_path(path).unwrap_or_default();
    let Some((directory, _)) = path.rsplit_once('/') else {
        return Vec::new();
    };
    let records = ledger.records_under(directory);
    records.map(|(_, stored)| stored).collect()
}

/// The records of the class `sessions` of a session. Its ID has the form of a record ID, so it can stand in for one.
fn stored_entries<'a>(ledger: &'a Ledger, session: &SessionKey) -> Vec<&'a Stored> {
    let session = session.id().as_str();
    let record = session;
    directory(ledger, LedgerPath::Session { session, record })
}

/// The entries of a session that this version can read, of all its snapshots.
pub(super) fn entries<'a>(
    ledger: &'a Ledger,
    session: &SessionKey,
) -> impl Iterator<Item = &'a SessionEntry> + use<'a> {
    let stored = stored_entries(ledger, session).into_iter();
    stored.filter_map(|stored| match stored.known()?.body() {
        Body::Session(entry) => Some(entry),
        Body::Link(_) | Body::Void(_) | Body::Tombstone(_) => None,
    })
}

/// True when a newer version wrote one of the entries or tombstones of the session. What is current then, or purged, this
/// version cannot tell.
pub(super) fn has_unknown_format(ledger: &Ledger, session: &SessionKey) -> bool {
    let entries = stored_entries(ledger, session);
    let session = session.id().as_str();
    let record = session;
    let tombstones = directory(ledger, LedgerPath::Tombstone { session, record });
    let mut all = entries.into_iter().chain(tombstones);
    all.any(|stored| stored.known().is_none())
}

/// The commit and the session of a link or a void.
pub(super) fn pair_of(stored: &Stored) -> Option<(&CommitId, &SessionKey)> {
    match stored.known()?.body() {
        Body::Link(link) => Some((link.commit(), link.session())),
        Body::Void(void) => Some((void.commit(), void.session())),
        Body::Session(_) | Body::Tombstone(_) => None,
    }
}

/// Why a session may be shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Open {
    /// Nobody said otherwise.
    ByDefault,
    /// The user allowed it, pending work included.
    Allowed,
}

/// A commit that a session has a link to that counts.
pub(super) struct Work {
    pub(super) commit: CommitId,
    /// True when the remote has a record of such a link.
    on_remote: bool,
}

/// The sessions of a ledger, for one remote.
pub(super) struct View<'a> {
    ledger: &'a Ledger,
    open: BTreeMap<SessionKey, Result<Open, Why>>,
    work: BTreeMap<SessionKey, Vec<Work>>,
}

impl<'a> View<'a> {
    pub(super) fn new(ledger: &'a Ledger, remote: &Ledger, states: &States) -> View<'a> {
        let states_of = ledger.sessions();
        let with_state = states_of.iter().map(SessionState::session);
        let pairs = ledger.pairs();
        let sessions = with_state.chain(pairs.iter().map(Pair::session));
        let sessions: BTreeSet<&SessionKey> = sessions.collect();
        let open = |session: &SessionKey| (session.clone(), open(session, ledger, states));
        let shared = links(remote);
        let mut work: BTreeMap<SessionKey, Vec<Work>> = BTreeMap::new();
        for pair in pairs.iter().filter(|pair| !pair.links().is_empty()) {
            let there = shared.get(&(pair.commit(), pair.session()));
            let is_there = |link: &LogicalLink| {
                let mut there = there.into_iter().flatten();
                there.any(|one| one.kind() == link.kind() && one.origin() == link.origin())
            };
            work.entry(pair.session().clone()).or_default().push(Work {
                commit: pair.commit().clone(),
                on_remote: pair.links().iter().any(is_there),
            });
        }
        View {
            ledger,
            open: sessions.into_iter().map(open).collect(),
            work,
        }
    }

    /// Every session that has a record, sorted by key.
    pub(super) fn sessions(&self) -> impl Iterator<Item = &SessionKey> {
        self.open.keys()
    }

    /// Whether anything of a session may go, whatever is published, and why not.
    pub(super) fn open(&self, session: &SessionKey) -> Result<Open, Why> {
        self.open.get(session).copied().unwrap_or(Err(Why::Private))
    }

    /// What a session has links to, and every session above it by any entry.
    pub(super) fn work(&self, session: &SessionKey) -> impl Iterator<Item = &Work> {
        let above = Above::of(session, self.ledger, |_| true).sessions;
        let own = self.work.get(session);
        let above = above.into_iter().filter_map(|one| self.work.get(&one));
        own.into_iter().chain(above).flatten()
    }

    /// Whether the entries of a session may go, and so its content (the row "SessionEntry" of ARCHITECTURE section 5.5),
    /// and why not. A link that may go does go in the same run, so it counts like one that the remote has.
    pub(super) fn gate(
        &self,
        session: &SessionKey,
        standing: impl Fn(&CommitId) -> Standing,
    ) -> Result<(), Why> {
        let open = self.open(session)?;
        // The links of another session count only when no entry denies that it is above this one.
        let line = match Above::of(session, self.ledger, |_| true).agreed {
            true => self.ledger.ancestors(session),
            false => Vec::new(),
        };
        let mut unpublished = BTreeSet::new();
        let mut is_shared = false;
        for one in [session].into_iter().chain(line) {
            let may_go = self.open(one).is_ok();
            for link in self.work.get(one).into_iter().flatten() {
                let is_published = standing(&link.commit) == Standing::Published;
                is_shared |= link.on_remote || (may_go && is_published);
                if may_go && !is_published {
                    unpublished.insert(&link.commit);
                }
            }
        }
        if !is_shared {
            return Err(match unpublished.len() {
                0 => Why::NoLinkShared,
                commits => Why::Unpublished(commits),
            });
        }
        if open == Open::Allowed {
            return Ok(());
        }
        let is_pending = |commit: &&CommitId| standing(commit) == Standing::Local;
        let pending = self.work(session).map(|link| &link.commit);
        let pending: BTreeSet<&CommitId> = pending.filter(is_pending).collect();
        match pending.len() {
            0 => Ok(()),
            commits => Err(Why::PendingWork(commits)),
        }
    }
}

/// The links of a ledger by commit and session, also those that do not count.
fn links(ledger: &Ledger) -> BTreeMap<(&CommitId, &SessionKey), Vec<&Link>> {
    let mut links: BTreeMap<_, Vec<&Link>> = BTreeMap::new();
    for (_, stored) in ledger.records_under("") {
        if let Some(Body::Link(link)) = stored.known().map(|record| record.body()) {
            let pair = (link.commit(), link.session());
            links.entry(pair).or_default().push(link);
        }
    }
    links
}

/// Whether anything of `session` may go. A purge of a session covers what that session started: the person wanted nothing
/// more of it to be anywhere.
fn open(session: &SessionKey, ledger: &Ledger, states: &States) -> Result<Open, Why> {
    let is_purged = |session: &SessionKey| {
        let state = ledger.session(session);
        state.is_some_and(|state| state.purged())
    };
    let above = Above::of(session, ledger, |_| true).sessions;
    match effective(session, ledger, states) {
        Sharing::Never => Err(Why::Private),
        _ if is_purged(session) || above.iter().any(is_purged) => Err(Why::Purged),
        Sharing::Default { shared: false } => Err(Why::MixedScope),
        Sharing::Default { shared: true } => Ok(Open::ByDefault),
        Sharing::Allow => Ok(Open::Allowed),
    }
}
