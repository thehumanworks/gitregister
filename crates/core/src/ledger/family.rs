//! Which sessions belong together: the ancestors and the root of a session, and the families of a ledger (FORMATS
//! section 3.3, "Sub-sessions").

use std::collections::BTreeMap;

use register_kernel::names::{self, LedgerPath};

use super::Ledger;
use crate::ids::SessionKey;
use crate::record::{Body, SessionEntry};

/// The most steps from a session to its root.
const MAX_STEPS: usize = 16;

/// What the entries of a session state: its parent, or that there is none.
type Stated<'a> = Option<&'a SessionKey>;

/// What each session that has an entry states, by session. Entries of one session that disagree are settled by the
/// one with the smallest snapshot ID, and different entries of that snapshot by the smallest record ID.
///
/// The entries of a session, or at least those of each snapshot, come in the order of their record IDs, as the paths of a ledger
/// have them.
pub(super) fn stated<'a>(
    entries: impl Iterator<Item = &'a SessionEntry>,
) -> BTreeMap<&'a SessionKey, Stated<'a>> {
    let mut settling: BTreeMap<&SessionKey, &SessionEntry> = BTreeMap::new();
    for entry in entries {
        let first = settling.entry(entry.body().session()).or_insert(entry);
        if entry.snapshot() < first.snapshot() {
            *first = entry;
        }
    }
    let parent = |(session, entry): (_, &'a SessionEntry)| (session, entry.body().parent());
    settling.into_iter().map(parent).collect()
}

/// The sessions from the parent of `session` up to its root, where `state` gives what a session states, or `None` when
/// it has no entry. There is none when the session is its own root.
///
/// A cycle has no end, so it needs no look at the sessions passed: like a line that is too long, it is what has not
/// ended after the most steps.
fn climb<'a>(
    session: &SessionKey,
    state: impl Fn(&SessionKey) -> Option<Stated<'a>>,
) -> Vec<&'a SessionKey> {
    let mut line = Vec::new();
    let mut parent = state(session).flatten();
    // The first turn is at the session itself, before any step.
    for _ in 0..=MAX_STEPS {
        let Some((next, stated)) = parent.and_then(|key| Some((key, state(key)?))) else {
            return line;
        };
        line.push(next);
        parent = stated;
    }
    Vec::new()
}

impl Ledger {
    /// The line of ancestors of `session`, from its parent up to its root, which is the last. It is empty when the
    /// session is its own root: it states no parent, or one that this ledger has no entry for, or the line is a cycle
    /// or has more than 16 steps.
    ///
    /// Every entry counts, also one whose snapshot was replaced, scrubbed or purged. An entry of a newer format
    /// cannot be read and does not count.
    pub fn ancestors(&self, session: &SessionKey) -> Vec<&SessionKey> {
        climb(session, |key| {
            let session = key.id().as_str();
            let entries = self
                .entries_at(|record| names::ledger_path(LedgerPath::Session { session, record }));
            // All of them are of this session, so there is one at most.
            stated(entries).pop_first().map(|(_, parent)| parent)
        })
    }

    /// The session at the top of the family of `session`: the last of its ancestors, or itself when it has none.
    pub fn root<'a>(&'a self, session: &'a SessionKey) -> &'a SessionKey {
        self.ancestors(session).pop().unwrap_or(session)
    }

    /// The sessions that have an entry, by their root. A family is sorted by key, and its root is one of it.
    pub fn families(&self) -> BTreeMap<&SessionKey, Vec<&SessionKey>> {
        // The first and the last path of the class have the first and the last ID in both places.
        let entries = self.entries_at(|id| {
            names::ledger_path(LedgerPath::Session {
                session: id,
                record: id,
            })
        });
        let stated = stated(entries);
        let mut families: BTreeMap<&SessionKey, Vec<&SessionKey>> = BTreeMap::new();
        for session in stated.keys().copied() {
            let line = climb(session, |key| stated.get(key).copied());
            let root = line.last().copied().unwrap_or(session);
            families.entry(root).or_default().push(session);
        }
        families
    }

    /// The sessions with an entry whose root is `root`, sorted by key. There is none when `root` is not a root or has
    /// no entry.
    pub fn family(&self, root: &SessionKey) -> Vec<&SessionKey> {
        self.families().remove(root).unwrap_or_default()
    }

    /// The session entries between the two paths that `path_of` makes of the smallest and the largest ID.
    fn entries_at(
        &self,
        path_of: impl Fn(&str) -> Option<String>,
    ) -> impl Iterator<Item = &SessionEntry> {
        self.directory(path_of)
            .filter_map(|record| match record.body() {
                Body::Session(entry) => Some(entry),
                Body::Link(_) | Body::Void(_) | Body::Tombstone(_) => None,
            })
    }
}
