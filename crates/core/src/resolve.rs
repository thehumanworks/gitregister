//! What `resolve` records of the sessions that no hook could link to a commit (ARCHITECTURE section 5.7).
//!
//! The preview and the write are this one decision, on the ledger that is given.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{CommitId, SessionKey, Time};
use crate::ledger::{Ledger, Pair};
use crate::message::Said;
use crate::query::{NamedSession, named_sessions};
use crate::record::{Body, Evidence, Link, LinkKind, Record, RecordError};

/// What the command line states about a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Statement<'a> {
    /// Nothing more than its message does.
    Message {
        /// The commits with an equal patch.
        candidates: &'a [CommitId],
        /// Whether the user takes every one of them for an origin.
        accept: bool,
    },
    /// It was made from these commits, whatever its message names.
    Range(&'a [CommitId]),
}

/// A commit with the sessions that it has a link to that counts, by session key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub commit: CommitId,
    pub sessions: Vec<SessionKey>,
}

/// An observation to record: one reason to link the commit to a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub session: SessionKey,
    /// `Trailer`, `PatchId` or `Range`.
    pub evidence: Evidence,
    /// None for `Trailer`.
    pub origin: Option<CommitId>,
    pub record: Record,
}

/// An observation that is not recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// None in one case: the range has the commit itself, and that has no session.
    pub session: Option<SessionKey>,
    pub evidence: Evidence,
    pub origin: Option<CommitId>,
    pub reason: Reason,
}

/// Why an observation is not recorded. Where several reasons hold it is the first of this list: the last two are the only
/// ones that another command line would take away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The origin is the commit.
    IsTheCommitItself,
    /// The pair has a void, open or answered. Only a link by a person counts for it.
    Withdrawn,
    /// A hook or a person linked the pair, and the link counts. The observation would add nothing.
    AlreadyLinked,
    /// A link of this commit, session and origin has this evidence.
    AlreadyRecorded,
    /// The user did not take the candidates.
    CandidateNotAccepted,
    /// The user stated a range, and not that the message is right.
    NotStated,
}

impl Reason {
    /// The words for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::IsTheCommitItself => "is the commit itself",
            Reason::Withdrawn => "withdrawn",
            Reason::AlreadyLinked => "already linked",
            Reason::AlreadyRecorded => "already recorded",
            Reason::CandidateNotAccepted => "candidate not accepted",
            Reason::NotStated => "not stated",
        }
    }
}

/// What is known of the origin of a commit, and what is recorded of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The sessions that the message names and no link records.
    pub named: Vec<NamedSession>,
    /// The commits with an equal patch that have a session, each once, in the order given. Empty with a range.
    pub candidates: Vec<Origin>,
    /// The commits of the range that have a session, each once, in the order given. Empty without a range.
    pub from: Vec<Origin>,
    pub written: Vec<Written>,
    pub left_out: Vec<LeftOut>,
    /// Whether the message names more sessions than were read, or a record of a newer format is about the commit or one
    /// of the commits it is compared with.
    pub may_be_incomplete: bool,
}

/// Decides what to record of a commit, at a time. An error is one of the commit IDs given: an origin of another length.
///
/// The ledger needs the records of the commit, of the candidates or the range, and of the sessions that the message names.
pub fn resolve(
    ledger: &Ledger,
    commit: &CommitId,
    said: &Said,
    statement: Statement<'_>,
    at: Time,
) -> Result<Resolution, RecordError> {
    let (message_refused, evidence, refused, commits) = match statement {
        Statement::Message { candidates, accept } => {
            let refused = (!accept).then_some(Reason::CandidateNotAccepted);
            (None, Evidence::PatchId, refused, candidates)
        }
        Statement::Range(commits) => (Some(Reason::NotStated), Evidence::Range, None, commits),
    };
    let is_range = matches!(statement, Statement::Range(_));
    // A commit is no candidate for itself. A range that has it says something that cannot be recorded.
    let is_origin = |origin: &&CommitId| is_range || *origin != commit;
    let origins = origins(ledger, commits.iter().filter(is_origin));

    let trailers = said.sessions.iter().map(|session| Observation {
        session,
        evidence: Evidence::Trailer,
        origin: None,
    });
    let copies = origins.iter().flat_map(|origin| {
        origin.sessions.iter().map(|session| Observation {
            session,
            evidence: evidence.clone(),
            origin: Some(&origin.commit),
        })
    });
    let observations = trailers
        .map(|one| (one, message_refused))
        .chain(copies.map(|one| (one, refused)));

    let pairs = ledger.pairs_of_commit(commit);
    let records = pairs
        .iter()
        .map(|pair| (pair.session(), Recorded::of(pair)));
    let records: BTreeMap<&SessionKey, Recorded<'_>> = records.collect();
    let (mut written, mut left_out) = (Vec::new(), Vec::new());
    for (observation, refused) in observations {
        let recorded = records.get(observation.session);
        let reason = obstacle(commit, recorded, &observation).or(refused);
        let (session, origin) = (observation.session.clone(), observation.origin.cloned());
        match reason {
            Some(reason) => left_out.push(LeftOut {
                session: Some(session),
                evidence: observation.evidence,
                origin,
                reason,
            }),
            None => written.push(Written {
                record: record(commit, &observation, at)?,
                session,
                evidence: observation.evidence,
                origin,
            }),
        }
    }
    let has_sessions = origins.iter().any(|origin| origin.commit == *commit);
    if is_range && commits.contains(commit) && !has_sessions {
        left_out.push(LeftOut {
            session: None,
            evidence,
            origin: Some(commit.clone()),
            reason: Reason::IsTheCommitItself,
        });
    }

    let mut read = commits.iter().chain([commit]);
    let may_be_incomplete =
        said.names_more || read.any(|commit| ledger.has_unknown_format_of_commit(commit));
    let (candidates, from) = if is_range {
        (Vec::new(), origins)
    } else {
        (origins, Vec::new())
    };
    Ok(Resolution {
        named: named_sessions(ledger, commit, said),
        candidates,
        from,
        written,
        left_out,
        may_be_incomplete,
    })
}

/// One reason to link the commit to a session.
struct Observation<'a> {
    session: &'a SessionKey,
    evidence: Evidence,
    origin: Option<&'a CommitId>,
}

/// Those of the commits that have a session, each once.
fn origins<'a>(ledger: &Ledger, commits: impl Iterator<Item = &'a CommitId>) -> Vec<Origin> {
    let mut seen = BTreeSet::new();
    let each_once = commits.filter(|commit| seen.insert(*commit));
    let all = each_once.map(|commit| {
        let pairs = ledger.pairs_of_commit(commit);
        let linked = pairs.iter().filter(|pair| !pair.links().is_empty());
        Origin {
            commit: commit.clone(),
            sessions: linked.map(|pair| pair.session().clone()).collect(),
        }
    });
    all.filter(|origin| !origin.sessions.is_empty()).collect()
}

/// What the ledger says of the commit and a session, as far as it stands in the way of an observation. It is made once for
/// a pair, which can have as many links as the range has commits.
enum Recorded<'a> {
    Withdrawn,
    /// By a hook or a person.
    Linked,
    /// The origins and the tags of the evidence of its `derived` links.
    Derived(BTreeSet<(Option<&'a CommitId>, String)>),
}

impl Recorded<'_> {
    fn of(pair: &Pair) -> Recorded<'_> {
        if pair.voids() > 0 {
            return Recorded::Withdrawn;
        }
        // Without a void every link counts, so the pair shows them all.
        let links = pair.links();
        if links.iter().any(|link| link.kind() != LinkKind::Derived) {
            return Recorded::Linked;
        }
        let observations = links.iter().flat_map(|link| {
            let evidence = link.evidence().iter();
            evidence.map(|item| (link.origin(), item.tag()))
        });
        Recorded::Derived(observations.collect())
    }
}

/// Why an observation cannot be recorded, whatever the user states.
fn obstacle(
    commit: &CommitId,
    recorded: Option<&Recorded<'_>>,
    observation: &Observation<'_>,
) -> Option<Reason> {
    if observation.origin == Some(commit) {
        return Some(Reason::IsTheCommitItself);
    }
    match recorded? {
        Recorded::Withdrawn => Some(Reason::Withdrawn),
        Recorded::Linked => Some(Reason::AlreadyLinked),
        Recorded::Derived(all) => {
            let is_recorded = all.contains(&(observation.origin, observation.evidence.tag()));
            is_recorded.then_some(Reason::AlreadyRecorded)
        }
    }
}

fn record(
    commit: &CommitId,
    observation: &Observation<'_>,
    at: Time,
) -> Result<Record, RecordError> {
    let link = Link::new(
        commit.clone(),
        observation.session.clone(),
        LinkKind::Derived,
        vec![observation.evidence.clone()],
        observation.origin.cloned(),
        Vec::new(),
        at,
    )?;
    Record::new(Body::Link(link))
}
