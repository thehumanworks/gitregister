//! Counting what a ledger says, when it can be too large to open every record.
//!
//! The path of a record names its commit or its session. So a list of the paths tells which commits have one link and
//! nothing else, and such a commit has one linked pair. Only the others have to be opened: a second link can be of the
//! same session or of another, and a void withdraws a pair that only the records name.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId, SnapshotId};
use register_core::ledger::Ledger;
use register_kernel::names::{FORMAT_PATH, LedgerPath, parse_ledger_path, parse_record_path};

/// The paths of a ledger, counted by what they are about.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paths {
    records: usize,
    /// Records of a class that this version does not know.
    unknown: usize,
    commits: BTreeMap<CommitId, Of>,
    sessions: BTreeMap<SessionId, Of>,
}

/// Which records to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// All of them.
    All,
    /// Those of some groups.
    Some(Groups),
}

/// Of the records that the paths do not settle, those that are opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Groups {
    /// The sessions with a tombstone.
    pub sessions: bool,
    /// The commits with a void.
    pub withdrawals: bool,
    /// The commits with several links and no void.
    pub several: bool,
}

impl Groups {
    fn has_commit(self, commit: &Of) -> bool {
        (self.withdrawals && has_voids(commit)) || (self.several && has_several(commit))
    }

    fn has_session(self, session: &Of) -> bool {
        self.sessions && is_reduced(session)
    }
}

/// What is recorded.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tally {
    /// The sessions that have a current snapshot. For one that was opened, the snapshot that a reader shows.
    pub sessions: BTreeMap<SessionId, Option<SnapshotId>>,
    /// Pairs of a commit and a session that count.
    pub linked: usize,
    pub withdrawn: usize,
    /// Records of a newer format among those that were opened, and those of a class that is not known.
    pub newer: usize,
    /// How many records were counted by their paths alone.
    pub not_opened: usize,
    /// Each is true when neither the paths nor what was opened settled all of its records. There can be more then.
    pub more_sessions: bool,
    pub more_linked: bool,
    pub more_withdrawn: bool,
}

impl Paths {
    /// Reads what `ls-tree -r -z --name-only` prints. The error is a path that no record has.
    pub fn read(printed: &[u8]) -> Result<Paths, String> {
        let mut paths = Paths::default();
        for path in printed.split(|byte| *byte == 0) {
            if path.is_empty() || path == FORMAT_PATH.as_bytes() {
                continue;
            }
            let refused = || String::from_utf8_lossy(path).into_owned();
            let path = std::str::from_utf8(path).map_err(|_| refused())?;
            paths.add(path).ok_or_else(refused)?;
        }
        Ok(paths)
    }

    fn add(&mut self, path: &str) -> Option<()> {
        self.records += 1;
        match parse_ledger_path(path) {
            Some(LedgerPath::Link { commit, .. }) => self.of_commit(commit)?.records += 1,
            Some(LedgerPath::Void { commit, .. }) => self.of_commit(commit)?.removals += 1,
            Some(LedgerPath::Session { session, .. }) => self.of_session(session)?.records += 1,
            Some(LedgerPath::Tombstone { session, .. }) => self.of_session(session)?.removals += 1,
            None => {
                let class = parse_record_path(path)?.class;
                if class == "sessions" || class == "tombstones" {
                    return None;
                }
                self.unknown += 1;
            }
        }
        Some(())
    }

    fn of_commit(&mut self, commit: &str) -> Option<&mut Of> {
        Some(self.commits.entry(CommitId::new(commit)?).or_default())
    }

    fn of_session(&mut self, session: &str) -> Option<&mut Of> {
        Some(self.sessions.entry(SessionId::new(session)?).or_default())
    }

    /// Which records to open when at most `limit` may be: all, or those that the paths do not settle. These are in three
    /// groups, and a group is opened as a whole or not at all, because after a part of it the number would be a lower bound all the same.
    pub fn opening(&self, limit: usize) -> Opening {
        if self.records <= limit {
            return Opening::All;
        }
        let mut left = limit;
        let mut fits = |records: usize| {
            let after = left.checked_sub(records);
            left = after.unwrap_or(left);
            after.is_some()
        };
        let sessions = fits(size(self.sessions.values().filter(|of| is_reduced(of))));
        let withdrawals = fits(size(self.commits.values().filter(|of| has_voids(of))));
        let several = fits(size(self.commits.values().filter(|of| has_several(of))));
        Opening::Some(Groups {
            sessions,
            withdrawals,
            several,
        })
    }

    /// The commits and the sessions of some groups.
    pub fn members(&self, groups: Groups) -> (Vec<CommitId>, Vec<SessionId>) {
        let commits = self.commits.iter().filter(|(_, of)| groups.has_commit(of));
        let sessions = self
            .sessions
            .iter()
            .filter(|(_, of)| groups.has_session(of));
        (
            commits.map(|(commit, _)| commit.clone()).collect(),
            sessions.map(|(session, _)| session.clone()).collect(),
        )
    }

    /// Counts, given the records that were opened.
    pub fn tally(&self, opening: &Opening, opened: &Ledger) -> Tally {
        let mut tally = Tally {
            newer: opened.unknown_format(),
            ..Tally::default()
        };
        for pair in opened.pairs() {
            if pair.withdrawn() {
                tally.withdrawn += 1;
            } else {
                tally.linked += 1;
            }
        }
        for state in opened.sessions() {
            if let Some(shown) = state.shown() {
                let session = state.session().id().clone();
                tally.sessions.insert(session, Some(shown.clone()));
            }
        }
        let Opening::Some(groups) = *opening else {
            return tally;
        };

        tally.newer += self.unknown;
        for of in self.commits.values().filter(|of| !groups.has_commit(of)) {
            tally.not_opened += of.records + of.removals;
            // Links that no void can withdraw are of one session at least.
            tally.linked += usize::from(!has_voids(of));
            tally.more_linked |= has_voids(of) || has_several(of);
            tally.more_withdrawn |= has_voids(of);
        }
        for (session, of) in self
            .sessions
            .iter()
            .filter(|(_, of)| !groups.has_session(of))
        {
            tally.not_opened += of.records + of.removals;
            tally.more_sessions |= is_reduced(of);
            // Without a tombstone there is always a snapshot that no other replaces.
            if !is_reduced(of) {
                tally.sessions.insert(session.clone(), None);
            }
        }
        tally
    }
}

/// How many records there are of a commit or a session: links and voids, or entries and tombstones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Of {
    records: usize,
    removals: usize,
}

/// A session that may have nothing left.
fn is_reduced(session: &Of) -> bool {
    session.removals > 0
}

/// A commit with a pair that may be withdrawn.
fn has_voids(commit: &Of) -> bool {
    commit.removals > 0
}

/// A commit whose links can be of one session or of several.
fn has_several(commit: &Of) -> bool {
    commit.removals == 0 && commit.records > 1
}

fn size<'a>(group: impl Iterator<Item = &'a Of>) -> usize {
    group.map(|of| of.records + of.removals).sum()
}
