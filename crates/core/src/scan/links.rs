//! Which links a scan writes (ARCHITECTURE section 5.10): with which sessions a commit is decided, and what the ledger says already.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::drain::{Decided, History, Member, Presence, SessionFacts, decide, to_add};
use crate::event::{self, AbsolutePath};
use crate::ids::{SessionKey, Time};
use crate::ledger::{Ledger, LogicalLink, Pair};
use crate::link::{Observer, Place};
use crate::record::{Evidence, Link, LinkKind, Record, RecordError};

/// The most sessions that are chosen by what they did, as many as a drain takes by their directories.
const MAX_SESSIONS: usize = 64;

/// How long before a commit the last entry of a session can be, in seconds.
const RECENT: u64 = 30 * 86_400;

/// Whether a path is in one of these worktrees or is one of them, by its name alone.
pub fn is_inside(path: &str, worktrees: &[String]) -> bool {
    let mut worktrees = worktrees.iter();
    worktrees.any(|worktree| Place::new(worktree, &[]).below(path).is_some())
}

/// Whether what lies between these two times can have to do with a commit of the time `at`. What is not known excludes nothing.
pub fn can_be_of(first: Option<Time>, last: Option<Time>, at: Time) -> bool {
    let until = last.map(|last| last.seconds().saturating_add(RECENT));
    first.is_none_or(|first| first <= at) && until.is_none_or(|until| until >= at.seconds())
}

/// Those of the stored sessions that wrote a file or ran a command in a worktree, the one with the latest entry first. It is asked once
/// for a worktree, because it looks at all that every session did.
pub fn at_work<'f>(
    worktree: &AbsolutePath,
    worktrees: &[AbsolutePath],
    stored: &'f BTreeMap<SessionKey, SessionFacts>,
) -> Vec<(&'f SessionKey, &'f SessionFacts)> {
    let worktrees: Vec<&str> = worktrees.iter().map(AbsolutePath::as_str).collect();
    let place = Place::new(worktree.as_str(), &worktrees);
    let is_at_work = |facts: &SessionFacts| {
        let session = facts.session();
        let mut calls = session.calls.iter().filter_map(|call| call.cwd);
        let mut edits = session.edits.iter().map(|edit| edit.path);
        calls.any(|path| place.below(path).is_some())
            || edits.any(|path| place.below(path).is_some())
    };
    let mut found: Vec<(&SessionKey, &SessionFacts)> = stored.iter().collect();
    found.retain(|(_, facts)| is_at_work(facts));
    // The sort is stable, so of those with one time the first by key come first.
    found.sort_by_key(|(_, facts)| Reverse(facts.last()));
    found
}

/// The sessions that a commit of the time `at` is decided with. `at_work` are those of the store that did something in its worktree, as
/// [`at_work`] gives them, and of these it is those that began not later than the commit and whose last entry is not more than 30 days
/// before it, the 64 latest of them.
///
/// `open` are those of which more can come, whether something is stored of them or not: until their transcripts reach past the commit,
/// the words of a command prove nothing. `named` are those that the markers of the commit name. They are there also when nothing is
/// known of them, because a marker that names a session must not count for another one. So are those that started one of these,
/// because a marker without a name goes to the root of a family.
pub fn members<'f>(
    at: Time,
    at_work: &[(&'f SessionKey, &'f SessionFacts)],
    stored: &'f BTreeMap<SessionKey, SessionFacts>,
    open: &[SessionKey],
    named: &[SessionKey],
) -> BTreeMap<SessionKey, Member<'f>> {
    let chosen = at_work.iter();
    let chosen = chosen.filter(|(_, facts)| can_be_of(facts.first(), facts.last(), at));
    let chosen = chosen.map(|(session, _)| *session).take(MAX_SESSIONS);
    let member = |session: &SessionKey| {
        let facts = stored.get(session);
        let presence = match (open.contains(session), facts) {
            (false, _) => Presence::Closed,
            (true, Some(_)) => Presence::Open,
            (true, None) => Presence::Unread,
        };
        (session.clone(), Member { facts, presence })
    };
    let mut members = BTreeMap::new();
    let mut left: Vec<&SessionKey> = chosen.chain(named).chain(open).collect();
    // A session is asked for its parent once, so a circle ends too.
    while let Some(session) = left.pop() {
        if !members.contains_key(session) {
            let (session, member) = member(session);
            left.extend(member.facts.and_then(SessionFacts::parent));
            members.insert(session, member);
        }
    }
    members
}

/// Decides a commit as a scan sees it. `is_queued` is whether `commit` is the event of a hook that still waits: then the markers count
/// that it has. Every link says that a scan found it, but for one with the evidence of a marker, which only a hook can see (FORMATS
/// section 3.1).
pub fn decide_as_scan(
    commit: &event::Commit,
    is_queued: bool,
    history: &History,
    worktrees: &[AbsolutePath],
    members: &BTreeMap<SessionKey, Member<'_>>,
    now: Time,
) -> Result<Decided, RecordError> {
    let observer = match is_queued {
        true => Observer::from(commit),
        false => Observer::Scan,
    };
    let decided = decide(commit, &observer, history, worktrees, members, now)?;
    let links = decided.links.into_iter().map(found_by_scan);
    Ok(Decided {
        links: links.collect::<Result<_, _>>()?,
        is_early: decided.is_early,
    })
}

fn found_by_scan(link: Link) -> Result<Link, RecordError> {
    let mut evidence = link.evidence().to_vec();
    let has_marker = evidence.iter().any(|one| matches!(one, Evidence::Env(_)));
    if has_marker || evidence.contains(&Evidence::Scan) {
        return Ok(link);
    }
    evidence.push(Evidence::Scan);
    let (commit, session) = (link.commit().clone(), link.session().clone());
    Link::new(
        commit,
        session,
        link.kind(),
        evidence,
        None,
        Vec::new(),
        link.at(),
    )
}

/// The records of those of the links that tell more than the ledger does. Nothing is told when a link of the kind has all of the
/// evidence already but that a scan found it, nor of a file that the session wrote when it is known that it made the commit. As for a
/// drain, the ledger itself takes nothing for a commit and a session of which somebody withdrew a link.
pub fn news(links: Vec<Link>, ledger: &Ledger) -> Result<Vec<Record>, RecordError> {
    let mut links = links;
    links.retain(|link| !says_as_much(&ledger.pair(link.commit(), link.session()), link));
    to_add(&links, ledger)
}

fn says_as_much(pair: &Pair, link: &Link) -> bool {
    let has_all = |one: &LogicalLink| {
        let evidence = link.evidence().iter();
        let mut evidence = evidence.filter(|item| **item != Evidence::Scan);
        one.kind() == link.kind()
            && one.origin() == link.origin()
            && evidence.all(|item| one.evidence().contains(item))
    };
    let is_maker = |one: &LogicalLink| one.kind() == LinkKind::Agent;
    let links = pair.links();
    links.iter().any(has_all) || (link.kind() == LinkKind::Assisted && links.iter().any(is_maker))
}
