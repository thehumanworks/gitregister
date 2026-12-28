//! Which links count between a commit and a session (FORMATS sections 3.1 and 3.2).

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::names::{self, LedgerPath};

use super::{Ledger, Stored};
use crate::ids::{CommitId, RecordId, SessionKey, Time};
use crate::record::{Body, Evidence, Link, LinkKind, Record};

/// What a ledger says about a commit and a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    commit: CommitId,
    session: SessionKey,
    links: Vec<LogicalLink>,
    open_voids: Vec<RecordId>,
    voids: usize,
}

impl Pair {
    /// The commit.
    pub fn commit(&self) -> &CommitId {
        &self.commit
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// True when a void of the pair is open, so that no link counts.
    pub fn withdrawn(&self) -> bool {
        !self.open_voids.is_empty()
    }

    /// The links that count, sorted by kind (agent, assisted, rewritten, derived, manual), then by origin.
    pub fn links(&self) -> &[LogicalLink] {
        &self.links
    }

    /// The voids that no manual link answers, sorted.
    pub fn open_voids(&self) -> &[RecordId] {
        &self.open_voids
    }

    /// How many voids the pair has, answered or not.
    pub fn voids(&self) -> usize {
        self.voids
    }
}

/// The observations of one commit, session, kind and origin, shown as one link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalLink {
    kind: LinkKind,
    origin: Option<CommitId>,
    evidence: Vec<Evidence>,
    at: Time,
    records: usize,
}

impl LogicalLink {
    /// What the session did for the commit.
    pub fn kind(&self) -> LinkKind {
        self.kind
    }

    /// The commit that the link was copied from.
    pub fn origin(&self) -> Option<&CommitId> {
        self.origin.as_ref()
    }

    /// The evidence of all observations, sorted by tag, without repeats.
    pub fn evidence(&self) -> &[Evidence] {
        &self.evidence
    }

    /// The time of the earliest observation.
    pub fn at(&self) -> Time {
        self.at
    }

    /// How many observations there are.
    pub fn records(&self) -> usize {
        self.records
    }
}

/// The records of one pair.
#[derive(Debug, Default)]
pub(super) struct PairRecords<'a> {
    links: Vec<&'a Link>,
    voids: BTreeSet<&'a RecordId>,
}

impl<'a> PairRecords<'a> {
    fn add(&mut self, record: &'a Record) {
        match record.body() {
            Body::Link(link) => self.links.push(link),
            Body::Void(_) => {
                self.voids.insert(record.id());
            }
            Body::Session(_) | Body::Tombstone(_) => {}
        }
    }

    /// The links of every kind, whether they count or not.
    pub(super) fn links(&self) -> &[&'a Link] {
        &self.links
    }

    /// True when there is a manual link, whether it counts or not.
    pub(super) fn has_manual(&self) -> bool {
        self.links.iter().any(|link| is_manual(link))
    }

    /// True when there is a void, answered or not.
    pub(super) fn has_void(&self) -> bool {
        !self.voids.is_empty()
    }

    /// The record IDs that manual links answer. There need not be such a void.
    pub(super) fn answered(&self) -> BTreeSet<&'a RecordId> {
        self.links.iter().flat_map(|link| link.after()).collect()
    }

    /// The voids that no manual link answers, sorted.
    pub(super) fn open_voids(&self) -> Vec<RecordId> {
        let answered = self.answered();
        let ids = self.voids.iter().filter(|id| !answered.contains(*id));
        ids.map(|id| RecordId::clone(id)).collect()
    }

    /// What the records say together.
    fn state(&self, commit: &CommitId, session: &SessionKey) -> Pair {
        let open_voids = self.open_voids();
        let counts =
            |link: &&&Link| self.voids.is_empty() || (open_voids.is_empty() && is_manual(link));
        let mut groups: BTreeMap<(u8, Option<&CommitId>), Vec<&Link>> = BTreeMap::new();
        for link in self.links.iter().filter(counts) {
            let key = (rank(link.kind()), link.origin());
            groups.entry(key).or_default().push(link);
        }
        Pair {
            commit: commit.clone(),
            session: session.clone(),
            links: groups.values().filter_map(|group| show(group)).collect(),
            open_voids,
            voids: self.voids.len(),
        }
    }
}

/// The commit and the session of a link or a void.
fn pair_of(record: &Record) -> Option<(&CommitId, &SessionKey)> {
    match record.body() {
        Body::Link(link) => Some((link.commit(), link.session())),
        Body::Void(void) => Some((void.commit(), void.session())),
        Body::Session(_) | Body::Tombstone(_) => None,
    }
}

/// The state of each pair that has a link or a void among the records, by commit, then by session key.
fn states<'a>(records: impl Iterator<Item = &'a Record>) -> Vec<Pair> {
    let mut pairs: BTreeMap<_, PairRecords<'a>> = BTreeMap::new();
    for record in records {
        if let Some(pair) = pair_of(record) {
            pairs.entry(pair).or_default().add(record);
        }
    }
    pairs
        .into_iter()
        .map(|((commit, session), records)| records.state(commit, session))
        .collect()
}

/// The observations of one logical link as one, or `None` when there are none.
fn show(observations: &[&Link]) -> Option<LogicalLink> {
    let first = observations.first()?;
    let evidence = match observations {
        [only] => only.evidence().to_vec(),
        _ => {
            let all = observations.iter().flat_map(|link| link.evidence());
            let by_tag: BTreeMap<String, &Evidence> = all.map(|item| (item.tag(), item)).collect();
            by_tag.into_values().cloned().collect()
        }
    };
    Some(LogicalLink {
        kind: first.kind(),
        origin: first.origin().cloned(),
        evidence,
        at: observations.iter().map(|link| link.at()).min()?,
        records: observations.len(),
    })
}

fn is_manual(link: &Link) -> bool {
    link.kind() == LinkKind::Manual
}

/// The place of a kind in the order in which a reader lists them.
fn rank(kind: LinkKind) -> u8 {
    match kind {
        LinkKind::Agent => 0,
        LinkKind::Assisted => 1,
        LinkKind::Rewritten => 2,
        LinkKind::Derived => 3,
        LinkKind::Manual => 4,
    }
}

impl Ledger {
    /// What the ledger says about a commit and a session. A pair without records has no links and no voids.
    pub fn pair(&self, commit: &CommitId, session: &SessionKey) -> Pair {
        self.pair_records(commit, session).state(commit, session)
    }

    /// The pairs of a commit that have any record, by session key.
    pub fn pairs_of_commit(&self, commit: &CommitId) -> Vec<Pair> {
        states(self.records_of_commit(commit))
    }

    /// Every pair that has any record, by commit, then by session key.
    pub fn pairs(&self) -> Vec<Pair> {
        states(self.records.values().filter_map(Stored::known))
    }

    /// The links and voids of a pair.
    pub(super) fn pair_records(&self, commit: &CommitId, session: &SessionKey) -> PairRecords<'_> {
        let mut pair = PairRecords::default();
        for record in self.records_of_commit(commit) {
            if pair_of(record) == Some((commit, session)) {
                pair.add(record);
            }
        }
        pair
    }

    /// The links and voids of a commit, without a look at the rest of the ledger.
    fn records_of_commit(&self, commit: &CommitId) -> impl Iterator<Item = &Record> {
        let commit = commit.as_str();
        let links =
            self.directory(|record| names::ledger_path(LedgerPath::Link { commit, record }));
        let voids =
            self.directory(|record| names::ledger_path(LedgerPath::Void { commit, record }));
        links.chain(voids)
    }
}
