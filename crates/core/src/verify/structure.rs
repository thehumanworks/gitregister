//! The result `structure`: every file of the ledger by itself, and the rules for all of them together. A report can also be
//! about what the ledger gained since an earlier check. Then it is told what was there before, and does not judge that.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::names::{self, FORMAT_PATH, LEDGER_FORMAT, LedgerPath};
use register_kernel::sha256::digest;

use super::{Fault, Lost, Outcome, Problem, Problems, Reason, name_of, outcome};
use crate::ids::{RecordId, SessionId, SnapshotId};
use crate::ledger::{Content, Leaf, Ledger, MODE_FILE, Stored, TreeProblem};
use crate::record::Body;

/// Any commit ID and any record ID, to complete the path of a directory.
const KEY: &str = "0000000000000000000000000000000000000000";
const RECORD: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// What the ledger says of a session, as far as the checks need it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Known {
    /// The entries of each snapshot.
    entries: BTreeMap<SnapshotId, Vec<RecordId>>,
    /// The snapshots of the entries that this report is about.
    named: BTreeSet<SnapshotId>,
    /// Whether the ledger has an entry of a newer format, which can be about any snapshot.
    has_newer: bool,
    is_purged: bool,
}

impl Known {
    /// The entries that name a snapshot, in the order in which they were read.
    pub fn entries(&self, snapshot: &SnapshotId) -> &[RecordId] {
        self.entries.get(snapshot).map_or(&[], Vec::as_slice)
    }

    /// The snapshots that are named by an entry which this report is about, not only by one from before.
    pub(super) fn named(&self) -> &BTreeSet<SnapshotId> {
        &self.named
    }

    /// Whether an entry that this version does not understand can be about any of the snapshots.
    pub fn has_newer(&self) -> bool {
        self.has_newer
    }

    /// Whether the ledger says that there is content somewhere: it has an entry, and the session was not purged.
    pub(super) fn has_content(&self) -> bool {
        !self.is_purged && !self.named.is_empty()
    }
}

/// The report about the files of a ledger tree. They are given one at a time and in any order.
#[derive(Debug, Clone, Default)]
pub struct Structure {
    /// Whether this is about what is new since an earlier check, and not about all of the ledger.
    is_since: bool,
    has_format: bool,
    /// The digest of each path. The paths themselves would be several times as large.
    seen: BTreeSet<[u8; 32]>,
    records: u64,
    newer: u64,
    sessions: BTreeMap<SessionId, Known>,
    problems: Problems,
    /// Why there is no tree to look at.
    without: Option<Reason>,
}

impl Structure {
    /// The report about a ledger of which nothing was looked at yet.
    pub fn new() -> Structure {
        Structure::default()
    }

    /// The report about what a ledger gained since an earlier check. What was there before has to be given to
    /// [`Structure::unchanged`], and what is a part of the ledger now and was not then to the other functions.
    pub fn since() -> Structure {
        Structure {
            is_since: true,
            ..Structure::default()
        }
    }

    /// The report without a ledger.
    pub fn without_ledger() -> Structure {
        Structure {
            without: Some(Reason::NothingRecorded),
            ..Structure::default()
        }
    }

    /// The report when the ledger cannot be opened. `name` is its ref or its commit.
    pub fn unreadable(name: &str, lost: Lost) -> Structure {
        let mut report = Structure {
            without: Some(Reason::NoLedger),
            ..Structure::default()
        };
        report.lost(name.as_bytes(), lost);
        report
    }

    /// Judges a directory. True when it can hold records, so that what is in it has to be looked at. Any other is a
    /// problem as a whole.
    pub fn directory(&mut self, path: &[u8]) -> bool {
        let text = String::from_utf8_lossy(path);
        let mut parts = text.split('/');
        let (class, fan, key) = (parts.next(), parts.next(), parts.next());
        let whole = match (class, fan, key) {
            (_, None, _) => format!("{text}/00/{KEY}/{RECORD}"),
            (_, Some(fan), None) => {
                let rest = KEY.get(fan.len()..).unwrap_or_default();
                format!("{text}/{fan}{rest}/{RECORD}")
            }
            (_, _, Some(_)) => format!("{text}/{RECORD}"),
        };
        if class != Some(FORMAT_PATH) && names::parse_record_path(&whole).is_some() {
            return self.meet(path);
        }
        let is_place_of_file = text == FORMAT_PATH || names::parse_record_path(&text).is_some();
        let problem = match is_place_of_file {
            true => TreeProblem::Mode,
            false => TreeProblem::Shape,
        };
        self.problem(&text, Fault::Ledger(problem));
        false
    }

    /// Notes a file or a directory that was the same at the earlier check. True when a rule can join it with what is new,
    /// so that it has to be given to [`Structure::earlier`]. Such are the entries of a session: two for one snapshot are a
    /// problem of the second.
    pub fn unchanged(&mut self, path: &[u8]) -> bool {
        self.has_format |= path == FORMAT_PATH.as_bytes();
        let is_new = self.meet(path);
        let path = std::str::from_utf8(path).ok();
        let place = path.and_then(names::parse_ledger_path);
        is_new && matches!(place, Some(LedgerPath::Session { .. }))
    }

    /// Takes in a file for which [`Structure::unchanged`] was true. It is not counted, and it is a problem like any other
    /// when it is damaged.
    pub fn earlier(&mut self, path: &[u8], mode: u32, content: Option<Content<'_>>) {
        self.judge(&String::from_utf8_lossy(path), mode, content, false);
    }

    /// Judges a file. `content` is none when the blob cannot be read.
    pub fn file(&mut self, path: &[u8], mode: u32, content: Option<Content<'_>>) {
        let Ok(text) = std::str::from_utf8(path) else {
            self.records = self.records.saturating_add(1);
            let path = String::from_utf8_lossy(path);
            return self.problem(&path, Fault::Ledger(TreeProblem::Shape));
        };
        if text == FORMAT_PATH {
            self.has_format = true;
        } else {
            self.records = self.records.saturating_add(1);
        }
        if self.meet(path) {
            self.judge(text, mode, content, true);
        }
    }

    /// Notes an object on the way to the files that cannot be read.
    pub fn lost(&mut self, path: &[u8], lost: Lost) {
        self.problem(&String::from_utf8_lossy(path), Fault::Lost(lost));
    }

    /// Applies the rules for the whole ledger. Call it after the last file.
    pub fn finish(&mut self) {
        if !self.has_format && self.without.is_none() && !self.problems.is_hopeless() {
            self.problem(FORMAT_PATH, Fault::Ledger(TreeProblem::NoFormat));
        }
        for (session, known) in &self.sessions {
            for (snapshot, entries) in &known.entries {
                let [_, others @ ..] = entries.as_slice() else {
                    continue;
                };
                for record in others {
                    let (session, record) = (session.as_str(), record.as_str());
                    let path = names::ledger_path(LedgerPath::Session { session, record });
                    self.problems.add(Problem {
                        name: path.unwrap_or_default(),
                        commit: None,
                        file: None,
                        fault: Fault::Conflict(snapshot.clone()),
                    });
                }
            }
        }
    }

    /// Whether this is about what is new since an earlier check, and not about all of the ledger.
    pub fn is_since(&self) -> bool {
        self.is_since
    }

    /// Whether an entry that this report is about names a snapshot.
    pub fn has_entries(&self) -> bool {
        self.sessions.values().any(|known| !known.named.is_empty())
    }

    /// How many files there are beside `format`, without those that were there at the earlier check.
    pub fn records(&self) -> u64 {
        self.records
    }

    /// How many of the records are of a newer format, or of a type that this version does not know.
    pub fn newer(&self) -> u64 {
        self.newer
    }

    /// What the valid records say of each session.
    pub fn sessions(&self) -> &BTreeMap<SessionId, Known> {
        &self.sessions
    }

    /// Why there is no tree that was looked at, if there is none.
    pub fn without(&self) -> Option<Reason> {
        self.without
    }

    /// What is wrong.
    pub fn problems(&self) -> &Problems {
        &self.problems
    }

    /// The word for the result.
    pub fn outcome(&self) -> Outcome {
        outcome(&self.problems, self.without)
    }

    /// Takes note of a path. False when it was there already, which is a problem: no tree has a name twice.
    fn meet(&mut self, path: &[u8]) -> bool {
        let is_new = self.seen.insert(digest(path));
        if !is_new {
            let path = String::from_utf8_lossy(path);
            self.problem(&path, Fault::Ledger(TreeProblem::Repeated));
        }
        is_new
    }

    /// Judges a file by itself. `is_new` is false for one that was there at the earlier check.
    fn judge(&mut self, path: &str, mode: u32, content: Option<Content<'_>>, is_new: bool) {
        let Some(content) = content else {
            return self.lost(path.as_bytes(), Lost::Missing);
        };
        let leaf = Leaf {
            path,
            mode,
            content,
        };
        match read(leaf) {
            Ok(ledger) => ledger
                .records_under("")
                .for_each(|(path, stored)| self.note(path, stored, is_new)),
            Err(problem) => self.problem(path, Fault::Ledger(problem)),
        }
    }

    /// Takes in what a valid record says about its session.
    fn note(&mut self, path: &str, stored: &Stored, is_new: bool) {
        let Some(record) = stored.known() else {
            self.newer = self.newer.saturating_add(u64::from(is_new));
            if let Some(LedgerPath::Session { session, .. }) = names::parse_ledger_path(path)
                && let Some(session) = SessionId::new(session)
            {
                self.sessions.entry(session).or_default().has_newer = true;
            }
            return;
        };
        match record.body() {
            Body::Session(entry) => {
                let session = entry.body().session().id().clone();
                let known = self.sessions.entry(session).or_default();
                let entries = known.entries.entry(entry.snapshot().clone()).or_default();
                entries.push(record.id().clone());
                if is_new {
                    known.named.insert(entry.snapshot().clone());
                }
            }
            Body::Tombstone(tombstone) if tombstone.snapshot().is_none() => {
                let session = tombstone.session().id().clone();
                self.sessions.entry(session).or_default().is_purged = true;
            }
            Body::Link(_) | Body::Void(_) | Body::Tombstone(_) => {}
        }
    }

    fn problem(&mut self, path: &str, fault: Fault) {
        self.problems.add(Problem {
            name: name_of(path),
            commit: None,
            file: None,
            fault,
        });
    }
}

/// Reads a file as the reader of the ledger does, which is what fixes the rules: as the only one beside `format`.
fn read(leaf: Leaf<'_>) -> Result<Ledger, TreeProblem> {
    let format = Leaf {
        path: FORMAT_PATH,
        mode: MODE_FILE,
        content: Content::Bytes(LEDGER_FORMAT),
    };
    let format = (leaf.path != FORMAT_PATH).then_some(format);
    Ledger::read(format.into_iter().chain([leaf])).map_err(|error| error.problem)
}
