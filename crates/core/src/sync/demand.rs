//! A transcript that is not here and that somebody asks for (ARCHITECTURE section 5.5, "A transcript that is not here"): which
//! remotes are asked and in which order, whether the tree that one of them has may be kept, where content is read from, and
//! which state a clone shows when it has only an older one. The shell looks, fetches and reads.

use std::cmp::Reverse;

use crate::event::RemoteName;
use crate::ids::{CommitId, SessionKey};
use crate::ledger::Ledger;
use crate::record::Manifest;
use crate::session_tree::SessionTreeProblem;

/// The remotes to ask, given which of them have a ledger here that names the session: those first, and otherwise in the order
/// in which they are given.
pub fn order(remotes: Vec<(RemoteName, bool)>) -> Vec<RemoteName> {
    let (known, others): (Vec<_>, Vec<_>) = remotes.into_iter().partition(|(_, knows)| *knows);
    let ordered = known.into_iter().chain(others);
    ordered.map(|(remote, _)| remote).collect()
}

/// The commits that may hold a snapshot of a session, in the order in which they are read: that of this clone's own ref, then
/// those that are kept of remotes, in the order of their names.
pub fn places<'a>(
    own: Option<&'a CommitId>,
    kept: impl IntoIterator<Item = (&'a str, &'a CommitId)>,
) -> Vec<&'a CommitId> {
    let mut kept: Vec<(&str, &CommitId)> = kept.into_iter().collect();
    kept.sort();
    let mut places: Vec<&CommitId> = Vec::new();
    for commit in own
        .into_iter()
        .chain(kept.into_iter().map(|(_, commit)| commit))
    {
        if !places.contains(&commit) {
            places.push(commit);
        }
    }
    places
}

/// Why the tree of a session that a remote has is not kept. The words are a closed list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A newer version wrote it, or what the ledger has of the session.
    NewerFormat,
    /// It has more files than a session tree can have, or a file that is larger than is allowed.
    OverLimit,
    /// It is no session tree.
    NotASession,
    /// A manifest is not valid, or is of another snapshot or session.
    WrongManifest,
    /// A transcript is not the one that its manifest describes.
    WrongTranscript,
    /// The ledger here does not describe a snapshot of it, and the ledger there has not moved.
    NotInLedger,
    /// It has a snapshot that was scrubbed.
    Scrubbed,
}

impl Refused {
    /// The word for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Refused::NewerFormat => "newer format",
            Refused::OverLimit => "over a limit",
            Refused::NotASession => "not a session",
            Refused::WrongManifest => "wrong manifest",
            Refused::WrongTranscript => "wrong transcript",
            Refused::NotInLedger => "not in the ledger",
            Refused::Scrubbed => "scrubbed",
        }
    }
}

/// The word for what the reader of session trees found wrong.
pub fn refused(problem: &SessionTreeProblem) -> Refused {
    match problem {
        SessionTreeProblem::Newer => Refused::NewerFormat,
        SessionTreeProblem::TooLarge | SessionTreeProblem::TooManySnapshots => Refused::OverLimit,
        SessionTreeProblem::NoFormat
        | SessionTreeProblem::BadFormat
        | SessionTreeProblem::Mode
        | SessionTreeProblem::Shape
        | SessionTreeProblem::NoManifest
        | SessionTreeProblem::NoTranscript
        | SessionTreeProblem::Repeated => Refused::NotASession,
        SessionTreeProblem::Manifest(_)
        | SessionTreeProblem::NotItsId
        | SessionTreeProblem::OtherSession => Refused::WrongManifest,
        SessionTreeProblem::Size | SessionTreeProblem::Hash => Refused::WrongTranscript,
    }
}

/// What the ledger of this clone says to a tree that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgment {
    /// It describes every snapshot and removed none. They need not be current.
    Keep,
    /// The session is purged.
    Purged,
    /// It has no entry for a snapshot that says what the manifest says. The ledger may only have been read too early, so this
    /// decides nothing before a second look (see [`next`]), and then the word is this one.
    NotDescribed(Refused),
    /// Whatever the remote's ledger says, the tree is not kept.
    Refused(Refused),
}

/// Judges the tree of a session, given the manifests in it, by the ledger of this clone.
pub fn judge<'a>(
    ledger: &Ledger,
    session: &SessionKey,
    manifests: impl IntoIterator<Item = &'a Manifest>,
) -> Judgment {
    let manifests: Vec<&Manifest> = manifests.into_iter().collect();
    let state = ledger.session(session);
    let state = state.as_ref();
    if state.is_some_and(|state| state.purged()) {
        return Judgment::Purged;
    }
    if manifests.is_empty() {
        return Judgment::Refused(Refused::NotASession);
    }
    let is_scrubbed =
        |one: &&Manifest| state.is_some_and(|state| state.scrubbed().contains(one.snapshot_id()));
    if manifests.iter().any(is_scrubbed) {
        return Judgment::Refused(Refused::Scrubbed);
    }
    // Entries are equal exactly when their canonical bytes are.
    let is_described = |one: &&Manifest| {
        state.is_some_and(|state| state.entries(one.snapshot_id()).contains(one.entry()))
    };
    if manifests.iter().all(is_described) {
        return Judgment::Keep;
    }
    Judgment::NotDescribed(match ledger.has_unknown_format_of_session(session.id()) {
        true => Refused::NewerFormat,
        false => Refused::NotInLedger,
    })
}

/// What one look at a remote saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// The commit of its ledger, if it has one.
    pub ledger: Option<CommitId>,
    /// The commit of the ref of the session.
    pub session: CommitId,
}

/// What follows from a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The tree is fetched and judged.
    Take,
    /// The remote has the same tree and the same ledger as when the tree was not described, so it is refused.
    Refuse(Refused),
}

/// Decides about a look, given the one after which the tree was not described, if there was one, and the word for that.
pub fn next(undescribed: Option<&(Look, Refused)>, now: &Look) -> Next {
    match undescribed {
        Some((before, why)) if before == now => Next::Refuse(*why),
        _ => Next::Take,
    }
}

/// The older state of a session that this clone captured, of which a newer state was captured elsewhere (FORMATS section 3.3),
/// given the manifests that its own ref holds. None when one of these is current, when the session has no current snapshot, and
/// when the ledger does not describe or has removed what is held. Of several it is the one with the most transcript bytes, then
/// the one with the smallest ID.
pub fn older<'a>(
    ledger: &Ledger,
    session: &SessionKey,
    held: impl IntoIterator<Item = &'a Manifest>,
) -> Option<&'a Manifest> {
    let state = ledger.session(session)?;
    let held: Vec<&Manifest> = held.into_iter().collect();
    let is_current = |one: &&Manifest| state.current().contains(one.snapshot_id());
    if state.current().is_empty() || held.iter().any(is_current) {
        return None;
    }
    let is_left = |one: &&Manifest| {
        let id = one.snapshot_id();
        !state.scrubbed().contains(id) && state.entries(id).contains(one.entry())
    };
    let left = held.into_iter().filter(is_left);
    left.min_by_key(|one| {
        let bytes = one.body().transcript().bytes();
        (Reverse(bytes), one.snapshot_id())
    })
}
