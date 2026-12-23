//! How much a ledger holds, for `status` (ARCHITECTURE section 7.5), counted in one of two ways.
//!
//! [`ByRecord`] is what the records say. [`ByName`] is what their names say, for a ledger that is too large to open: a
//! name tells the class of a record and the commit or the session that it is about, and nothing else. A record of a
//! newer format has the name of its class like any other. Whether a pair counts, whether a snapshot is current, and
//! whether this version understands a record is only in the records, so `ByName` has no number for them.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::names::{FORMAT_PATH, LedgerPath, parse_ledger_path, parse_record_path};

use crate::ids::{SessionId, SnapshotId};
use crate::ledger::Ledger;

/// What the records of a ledger say.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ByRecord {
    /// The sessions that have a current snapshot, each with the one that a reader shows.
    pub sessions: BTreeMap<SessionId, SnapshotId>,
    /// Pairs of a commit and a session that are linked.
    pub links: usize,
    /// Pairs that a person withdrew.
    pub withdrawn: usize,
    /// Records that this version does not understand.
    pub newer_format: usize,
}

impl ByRecord {
    /// Counts a whole ledger.
    pub fn of(ledger: &Ledger) -> ByRecord {
        let pairs = ledger.pairs();
        let shown = ledger.sessions().into_iter().filter_map(|state| {
            let snapshot = state.shown()?.clone();
            Some((state.session().id().clone(), snapshot))
        });
        ByRecord {
            sessions: shown.collect(),
            links: pairs.iter().filter(|pair| !pair.links().is_empty()).count(),
            withdrawn: pairs.iter().filter(|pair| pair.withdrawn()).count(),
            newer_format: ledger.unknown_format(),
        }
    }
}

/// What the names of the records of a ledger say.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ByName {
    /// The sessions that an entry names.
    pub sessions: BTreeSet<SessionId>,
    /// The sessions that a tombstone names and no entry.
    pub sessions_with_tombstones_alone: BTreeSet<SessionId>,
    /// Records of entries.
    pub entries: usize,
    /// Records of links.
    pub links: usize,
    /// Commits that a record of a link names.
    pub commits_with_links: usize,
    /// Records of voids.
    pub voids: usize,
    /// Records of tombstones.
    pub tombstones: usize,
    /// Records of a class that this version does not know.
    pub unknown_class: usize,
}

impl ByName {
    /// Counts the paths of the files of a ledger tree, each of which comes once. The error is the first path that
    /// neither a record nor the file `format` has.
    pub fn read<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<ByName, String> {
        let mut found = ByName::default();
        let mut commits = BTreeSet::new();
        let mut buried = BTreeSet::new();
        for path in paths.into_iter().filter(|path| *path != FORMAT_PATH) {
            let refused = || path.to_string();
            let count = match parse_ledger_path(path) {
                Some(LedgerPath::Link { commit, .. }) => {
                    commits.insert(commit);
                    &mut found.links
                }
                Some(LedgerPath::Void { .. }) => &mut found.voids,
                Some(LedgerPath::Session { session, .. }) => {
                    let session = SessionId::new(session).ok_or_else(refused)?;
                    found.sessions.insert(session);
                    &mut found.entries
                }
                Some(LedgerPath::Tombstone { session, .. }) => {
                    buried.insert(SessionId::new(session).ok_or_else(refused)?);
                    &mut found.tombstones
                }
                None if is_of_unknown_class(path) => &mut found.unknown_class,
                None => return Err(refused()),
            };
            *count = count.saturating_add(1);
        }
        found.commits_with_links = commits.len();
        found.sessions_with_tombstones_alone =
            buried.difference(&found.sessions).cloned().collect();
        Ok(found)
    }

    /// How many records there are.
    pub fn records(&self) -> usize {
        [
            self.entries,
            self.links,
            self.voids,
            self.tombstones,
            self.unknown_class,
        ]
        .into_iter()
        .fold(0, usize::saturating_add)
    }
}

/// Whether a path that is none of the known classes is that of a record. The paths of a known class with another key than
/// it has are not, and neither is a directory of the name of the file `format`.
fn is_of_unknown_class(path: &str) -> bool {
    let known = ["links", "voids", "sessions", "tombstones", FORMAT_PATH];
    parse_record_path(path).is_some_and(|place| !known.contains(&place.class))
}
