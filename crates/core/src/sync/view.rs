//! What the rules of the selection look at: which sessions may be shared at all, the links that count for each, and
//! what follows for the entries and the content of a session.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use register_kernel::names::{self, LedgerPath};

use super::ancestry::Ancestry;
use super::commits::Standing;
use super::select::Why;
use super::sharing::{Sharing, Sharings, States};
use crate::ids::{CommitId, SessionKey};
use crate::ledger::{Ledger, LogicalLink, Pair, SessionState, Stored};
use crate::record::{Body, SessionEntry};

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
struct Work {
    commit: CommitId,
    /// True when such a link counts on the remote too.
    on_remote: bool,
    /// True when the remote has any link of the pair, also one that was withdrawn there.
    is_known_there: bool,
}

/// How many sessions are looked at to say how many commits are pending: the session itself and the nearest above it. An
/// honest line of ancestors has 17 at most, so only the number for a made-up one can be too small. Whether there is any
/// pending work is known for every distance.
const COUNTED: usize = 64;

/// The sessions of a ledger, for one remote.
pub(super) struct View<'a> {
    ledger: &'a Ledger,
    ancestry: Ancestry<'a>,
    open: BTreeMap<SessionKey, Result<Open, Why>>,
    work: BTreeMap<SessionKey, Vec<Work>>,
    /// The sessions whose entries disagree about what is above them, or those of a session above.
    disputed: BTreeSet<&'a SessionKey>,
    /// The pairs that the remote has a link of, also one that was withdrawn there.
    linked_there: BTreeSet<(CommitId, SessionKey)>,
    /// The sessions that were purged, and those below one.
    purged: BTreeSet<SessionKey>,
}

impl<'a> View<'a> {
    pub(super) fn new(ledger: &'a Ledger, remote: &Ledger, states: &States) -> View<'a> {
        let ancestry = Ancestry::new(ledger);
        let mut disputed: BTreeSet<&SessionKey> = ancestry.disputed().collect();
        disputed.extend(ancestry.below(ancestry.disputed(), |_| true));
        let mut work: BTreeMap<SessionKey, Vec<Work>> = BTreeMap::new();
        let pairs = ledger.pairs();
        // Those that count there: a withdrawn link says nothing about the session.
        let there: BTreeMap<_, Vec<LogicalLink>> = remote
            .pairs()
            .into_iter()
            .map(|pair| {
                (
                    (pair.commit().clone(), pair.session().clone()),
                    pair.links().to_vec(),
                )
            })
            .collect();
        let linked_there = linked(remote);
        for pair in pairs.iter().filter(|pair| !pair.links().is_empty()) {
            let of = (pair.commit().clone(), pair.session().clone());
            let there = there.get(&of);
            let is_there = |link: &LogicalLink| {
                let mut there = there.into_iter().flatten();
                there.any(|one| one.kind() == link.kind() && one.origin() == link.origin())
            };
            work.entry(pair.session().clone()).or_default().push(Work {
                commit: pair.commit().clone(),
                on_remote: pair.links().iter().any(is_there),
                is_known_there: linked_there.contains(&of),
            });
        }
        let purged = purged(ledger, &ancestry);
        View {
            open: open(ledger, &ancestry, states, &pairs, &purged),
            linked_there,
            purged,
            ledger,
            ancestry,
            work,
            disputed,
        }
    }

    /// Whether anything of a session may go, whatever is published, and why not.
    pub(super) fn open(&self, session: &SessionKey) -> Result<Open, Why> {
        self.open.get(session).copied().unwrap_or(Err(Why::Private))
    }

    /// Whether the remote has a link of the commit and the session of this link or void, also one that was withdrawn there. A
    /// correction of it arrives there wherever the commit is now.
    pub(super) fn is_linked_there(&self, commit: &CommitId, session: &SessionKey) -> bool {
        let of = (commit.clone(), session.clone());
        self.linked_there.contains(&of)
    }

    /// Whether the session was purged, or one above it.
    pub(super) fn is_purged(&self, session: &SessionKey) -> bool {
        self.purged.contains(session)
    }

    /// The commits whose links can hold back a session: those of the sessions with an entry that are shared by default,
    /// and of every session above them. Pending work holds back nothing of a session that the user allowed.
    pub(super) fn can_hold_back(&self) -> impl Iterator<Item = &CommitId> {
        let is_held = |session: &&SessionKey| {
            self.open(session) == Ok(Open::ByDefault)
                && entries(self.ledger, session).next().is_some()
        };
        let sessions = self.open.keys().filter(is_held);
        let sessions = self.ancestry.with_above(sessions, usize::MAX);
        let work = sessions.into_iter().filter_map(|one| self.work.get(one));
        work.flatten().map(|link| &link.commit)
    }

    /// The rules for the entries and the content of sessions, given what Git said about the commits.
    pub(super) fn gates<F: Fn(&CommitId) -> Standing>(&self, standing: F) -> Gates<'_, F> {
        let is_pending = |link: &Work| standing(&link.commit).is_pending();
        let with_work = self.work.iter();
        let own =
            with_work.filter_map(|(session, work)| work.iter().any(is_pending).then_some(session));
        let own: BTreeSet<&SessionKey> = own.collect();
        let mut pending = self.ancestry.below(own.iter().copied(), |_| true);
        pending.extend(own);
        Gates {
            view: self,
            standing,
            pending,
        }
    }
}

/// The row "SessionEntry" of ARCHITECTURE section 5.5 for every session.
pub(super) struct Gates<'v, F> {
    view: &'v View<'v>,
    standing: F,
    /// The sessions with pending work of their own or above them.
    pending: BTreeSet<&'v SessionKey>,
}

impl<F: Fn(&CommitId) -> Standing> Gates<'_, F> {
    /// Whether the entries of a session may go, and so its content, and why not. A link that may go does go in the same
    /// run, so it counts like one that the remote has.
    pub(super) fn of(&self, session: &SessionKey) -> Result<(), Why> {
        let (view, standing) = (self.view, &self.standing);
        let open = view.open(session)?;
        // The links of another session count only when no entry denies that it is above this one.
        let line = match view.disputed.contains(session) {
            true => Vec::new(),
            false => view.ledger.ancestors(session),
        };
        let mut unpublished = BTreeSet::new();
        let mut is_shared = false;
        for one in [session].into_iter().chain(line) {
            let may_go = view.open(one).is_ok();
            for link in view.work.get(one).into_iter().flatten() {
                let is_eligible =
                    link.is_known_there || standing(&link.commit) == Standing::Published;
                is_shared |= link.on_remote || (may_go && is_eligible);
                if may_go && !is_eligible {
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
        if open == Open::Allowed || !self.pending.contains(session) {
            return Ok(());
        }
        let pending = self.pending_of(session);
        let commits = pending.len().max(1);
        let is_elsewhere = |commit: &&CommitId| standing(commit) == Standing::Elsewhere;
        Err(
            match !pending.is_empty() && pending.iter().all(is_elsewhere) {
                true => Why::PendingElsewhere(commits),
                false => Why::PendingWork(commits),
            },
        )
    }

    /// The commits that are pending work of a session and of the nearest above it.
    pub(super) fn pending_of(&self, session: &SessionKey) -> BTreeSet<&CommitId> {
        let (view, standing) = (self.view, &self.standing);
        let nearest = view.ancestry.with_above([session], COUNTED).into_iter();
        let commits = nearest.filter_map(|one| view.work.get(one)).flatten();
        let commits = commits.map(|link| &link.commit);
        commits
            .filter(|commit| standing(commit).is_pending())
            .collect()
    }
}

/// The pairs that a ledger has a link of, also one that is withdrawn.
fn linked(ledger: &Ledger) -> BTreeSet<(CommitId, SessionKey)> {
    let links = ledger
        .records_under("")
        .filter_map(|(_, stored)| match stored.known()?.body() {
            Body::Link(link) => Some((link.commit().clone(), link.session().clone())),
            Body::Void(_) | Body::Session(_) | Body::Tombstone(_) => None,
        });
    links.collect()
}

/// The sessions that were purged, and those below one. A purge of a session covers what that session started: the person wanted
/// nothing more of it to be anywhere.
fn purged(ledger: &Ledger, ancestry: &Ancestry<'_>) -> BTreeSet<SessionKey> {
    let states = ledger.sessions();
    let is_purged = states.iter().filter(|state| state.purged());
    let own: BTreeSet<&SessionKey> = is_purged.map(SessionState::session).collect();
    let below = ancestry.below(own.iter().copied(), |_| true);
    own.into_iter().chain(below).cloned().collect()
}

/// Whether anything of each session that has a record may go.
fn open(
    ledger: &Ledger,
    ancestry: &Ancestry<'_>,
    states: &States,
    pairs: &[Pair],
    purged: &BTreeSet<SessionKey>,
) -> BTreeMap<SessionKey, Result<Open, Why>> {
    let known = ledger.sessions();
    let sessions = known.iter().map(SessionState::session);
    let sessions = sessions.chain(pairs.iter().map(Pair::session));
    let sharings = Sharings::new(ledger, ancestry, states);
    let open = |session: &SessionKey| match sharings.of(session) {
        Sharing::Never => Err(Why::Private),
        _ if purged.contains(session) => Err(Why::Purged),
        Sharing::Default { shared: false } => Err(Why::MixedScope),
        Sharing::Default { shared: true } => Ok(Open::ByDefault),
        Sharing::Allow => Ok(Open::Allowed),
    };
    let sessions: BTreeSet<&SessionKey> = sessions.collect();
    let with_answer = sessions.into_iter().map(|one| (one.clone(), open(one)));
    with_answer.collect()
}
