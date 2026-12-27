//! What `resolve` records of the sessions that no hook could link to a commit (ARCHITECTURE section 5.7).
//!
//! The preview and the write are this one decision, on the ledger that is given.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{CommitId, SessionKey, Time};
use crate::ledger::{Ledger, Pair};
use crate::message::Said;
use crate::query::{NamedSession, named_sessions};
use crate::record::{Body, Evidence, Forge, Link, LinkKind, Record, RecordError};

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
    /// It is the merge or squash commit of a request with these commits, as a forge says, whatever its message names. When it
    /// is one of them itself, it has nothing from the others.
    Request {
        forge: Forge,
        /// The number of the request, 1 to 2^53 - 1.
        number: u64,
        commits: &'a [CommitId],
    },
}

/// A commit with sessions that it has a link to that counts, by session key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub commit: CommitId,
    pub sessions: Vec<SessionKey>,
}

/// An observation to record: one reason to link the commit to a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub session: SessionKey,
    /// `Trailer`, `PatchId`, `Range` or `Forge`.
    pub evidence: Evidence,
    /// None for `Trailer`.
    pub origin: Option<CommitId>,
    pub record: Record,
}

/// An observation that is not recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// None in two cases: the range or the request has the commit itself, and that has no session; or a commit of the request
    /// has no link that counts.
    pub session: Option<SessionKey>,
    pub evidence: Evidence,
    pub origin: Option<CommitId>,
    pub reason: Reason,
}

/// Why an observation is not recorded. Where several reasons hold it is the first of this list. `CandidateNotAccepted` and
/// `NotStated` are the only ones that another command line would take away.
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
    /// The ledger has no link that counts for a commit of the request.
    NoLinkForOrigin,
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
            Reason::NoLinkForOrigin => "no link for the origin",
        }
    }
}

/// What is known of the origin of a commit, and what is recorded of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The sessions that the message names and no link records.
    pub named: Vec<NamedSession>,
    /// The commits with an equal patch, each once, in the order given, with those of their sessions that did not come to them
    /// by an equal patch and that the commit does not have. Of several commits with one session, the one with the smallest ID
    /// has it. Without such a session a commit is not among them. Empty with a range or a request.
    pub candidates: Vec<Origin>,
    /// The sessions of the candidates that more commits with an equal patch could give, and how many more.
    pub others: BTreeMap<SessionKey, usize>,
    /// The commits of the range or the request that have a session, each once, in the order given. Empty without either.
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
        Statement::Request {
            forge,
            number,
            commits,
        } => {
            let evidence = Evidence::Forge(forge, number);
            // A commit of the request itself was made by no merge, so the others are not its origins.
            let itself = commits.iter().position(|origin| origin == commit);
            let itself = itself.and_then(|at| commits.get(at..=at));
            let commits = itself.unwrap_or(commits);
            (Some(Reason::NotStated), evidence, None, commits)
        }
    };
    // The commits are named, by a person or by a forge.
    let is_range = !matches!(statement, Statement::Message { .. });
    // A commit is no candidate for itself. A range that has it says something that cannot be recorded.
    let is_origin = |origin: &&CommitId| is_range || *origin != commit;
    let pairs = ledger.pairs_of_commit(commit);
    let records = pairs
        .iter()
        .map(|pair| (pair.session(), Recorded::of(pair)));
    let records: BTreeMap<&SessionKey, Recorded<'_>> = records.collect();
    // The sessions that the commit has by a link that counts, or gets from its message now.
    let linked = pairs.iter().filter(|pair| is_linked(pair));
    let mut had: BTreeSet<&SessionKey> = linked.map(Pair::session).collect();
    let is_withdrawn = |key: &&SessionKey| matches!(records.get(*key), Some(Recorded::Withdrawn));
    had.extend(said.sessions.iter().filter(|key| !is_withdrawn(key)));
    let mut origins = origins(ledger, commits.iter().filter(is_origin), |pair| {
        // Where a person names the commit, every session of it counts.
        if is_range {
            is_linked(pair)
        } else {
            gives_candidate(pair) && !had.contains(pair.session())
        }
    });
    let others = if is_range {
        BTreeMap::new()
    } else {
        choose_one(&mut origins)
    };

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
            evidence: evidence.clone(),
            origin: Some(commit.clone()),
            reason: Reason::IsTheCommitItself,
        });
    }
    if matches!(statement, Statement::Request { .. }) {
        let mut told: BTreeSet<&CommitId> = origins.iter().map(|one| &one.commit).collect();
        told.insert(commit);
        let without = commits.iter().filter(|origin| told.insert(*origin));
        left_out.extend(without.map(|origin| LeftOut {
            session: None,
            evidence: evidence.clone(),
            origin: Some(origin.clone()),
            reason: Reason::NoLinkForOrigin,
        }));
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
        others,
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

/// Whether the session of a pair makes its commit a candidate for one with an equal patch. One that came by an equal patch
/// itself does not: the copies of a commit would become each other's origin.
pub fn gives_candidate(pair: &Pair) -> bool {
    let mut links = pair.links().iter();
    links.any(|link| link.evidence() != [Evidence::PatchId])
}

/// Whether a pair has a link that counts.
fn is_linked(pair: &Pair) -> bool {
    !pair.links().is_empty()
}

/// Those of the commits that have a session of a pair that `counts`, each once.
fn origins<'a>(
    ledger: &Ledger,
    commits: impl Iterator<Item = &'a CommitId>,
    counts: impl Fn(&Pair) -> bool,
) -> Vec<Origin> {
    let mut seen = BTreeSet::new();
    let each_once = commits.filter(|commit| seen.insert(*commit));
    let all = each_once.map(|commit| {
        let pairs = ledger.pairs_of_commit(commit);
        let linked = pairs.iter().filter(|pair| counts(pair));
        Origin {
            commit: commit.clone(),
            sessions: linked.map(|pair| pair.session().clone()).collect(),
        }
    });
    all.filter(|origin| !origin.sessions.is_empty()).collect()
}

/// Leaves each session to the one of the commits with the smallest ID, whatever order they have, so that two clones choose the
/// same, and gives the sessions that others had too, with the number of those.
fn choose_one(origins: &mut Vec<Origin>) -> BTreeMap<SessionKey, usize> {
    let mut chosen: BTreeMap<SessionKey, (CommitId, usize)> = BTreeMap::new();
    for Origin { commit, sessions } in &*origins {
        for session in sessions {
            match chosen.get_mut(session) {
                Some((first, others)) => {
                    *others = others.saturating_add(1);
                    let smallest = commit.min(&*first).clone();
                    *first = smallest;
                }
                None => {
                    chosen.insert(session.clone(), (commit.clone(), 0));
                }
            }
        }
    }
    for Origin { commit, sessions } in &mut *origins {
        sessions.retain(|session| {
            let first = chosen.get(session);
            first.is_some_and(|(first, _)| first == commit)
        });
    }
    origins.retain(|origin| !origin.sessions.is_empty());
    let others = chosen
        .into_iter()
        .map(|(session, (_, count))| (session, count));
    others.filter(|(_, count)| *count > 0).collect()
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
