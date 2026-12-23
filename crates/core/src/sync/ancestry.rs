//! Which sessions the entries of a ledger state to have started which, read once for all sessions.
//!
//! `Ledger::ancestors` settles entries that disagree by one of them, and ends where a session has no entry. That is right
//! for showing a family. Here one false entry could free a session from a private one that way, so whatever makes a
//! session more private is handed down along every parent that any entry states.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::ids::SessionKey;
use crate::ledger::Ledger;
use crate::record::{Body, Scope};

/// The sessions of a ledger with every parent that an entry states. "Above" a session are its parents, theirs, and so on.
pub(super) struct Ancestry<'a> {
    /// What the entries of each session state: a parent, or that there is none.
    stated: BTreeMap<&'a SessionKey, BTreeSet<Option<&'a SessionKey>>>,
    /// The sessions that state each parent. The parent need not have an entry.
    children: BTreeMap<&'a SessionKey, BTreeSet<&'a SessionKey>>,
    /// The sessions with an entry of mixed scope.
    mixed: BTreeSet<&'a SessionKey>,
}

impl<'a> Ancestry<'a> {
    pub(super) fn new(ledger: &'a Ledger) -> Ancestry<'a> {
        let mut ancestry = Ancestry {
            stated: BTreeMap::new(),
            children: BTreeMap::new(),
            mixed: BTreeSet::new(),
        };
        for (_, stored) in ledger.records_under("") {
            let Some(Body::Session(entry)) = stored.known().map(|record| record.body()) else {
                continue;
            };
            let (session, parent) = (entry.body().session(), entry.body().parent());
            ancestry.stated.entry(session).or_default().insert(parent);
            if let Some(parent) = parent {
                ancestry.children.entry(parent).or_default().insert(session);
            }
            if entry.body().scope() == Scope::Mixed {
                ancestry.mixed.insert(session);
            }
        }
        ancestry
    }

    /// The sessions with an entry of mixed scope.
    pub(super) fn mixed(&self) -> &BTreeSet<&'a SessionKey> {
        &self.mixed
    }

    /// The sessions whose own entries disagree about the parent.
    pub(super) fn disputed(&self) -> impl Iterator<Item = &'a SessionKey> {
        let stated = self.stated.iter();
        stated.filter_map(|(session, parents)| (parents.len() > 1).then_some(*session))
    }

    /// Every session that another one states as its parent.
    pub(super) fn parents(&self) -> impl Iterator<Item = &'a SessionKey> {
        self.children.keys().copied()
    }

    /// The sessions that have one of `sessions` above them. The search does not go on below a session for which `goes_on`
    /// is false. Each session is passed once, so this takes about as many steps as there are entries.
    pub(super) fn below(
        &self,
        sessions: impl IntoIterator<Item = &'a SessionKey>,
        goes_on: impl Fn(&SessionKey) -> bool,
    ) -> BTreeSet<&'a SessionKey> {
        let mut below = BTreeSet::new();
        let mut waiting: Vec<&SessionKey> = sessions.into_iter().collect();
        while let Some(session) = waiting.pop() {
            for child in self.children.get(session).into_iter().flatten().copied() {
                if below.insert(child) && goes_on(child) {
                    waiting.push(child);
                }
            }
        }
        below
    }

    /// `sessions` and the sessions above them, the nearest first, but no more than `most`.
    pub(super) fn with_above<'b>(
        &self,
        sessions: impl IntoIterator<Item = &'b SessionKey>,
        most: usize,
    ) -> Vec<&'b SessionKey>
    where
        'a: 'b,
    {
        let mut waiting: VecDeque<&'b SessionKey> = sessions.into_iter().collect();
        let mut seen: BTreeSet<&SessionKey> = waiting.iter().copied().collect();
        let mut found = Vec::new();
        while let Some(session) = waiting.pop_front() {
            if found.len() >= most {
                break;
            }
            found.push(session);
            let parents = self.stated.get(session).into_iter().flatten().flatten();
            waiting.extend(parents.copied().filter(|parent| seen.insert(parent)));
        }
        found
    }
}
