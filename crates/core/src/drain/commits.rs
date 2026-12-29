//! What becomes of a `commit` event: which sessions can have made the commit, when it is decided, what is recorded, and
//! whether it is decided again (ARCHITECTURE sections 5.1 and 5.2).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::{Fault, SessionFacts, SessionState};
use crate::event::{self, AbsolutePath};
use crate::ids::{SessionKey, Time};
use crate::ledger::Ledger;
use crate::link::{self, Observer, Place, decide as decide_links};
use crate::record::{Evidence, Link, LinkKind, Record, RecordError};

/// The most sessions that are candidates by their directories.
pub(super) const MAX_CANDIDATES: usize = 64;

/// How long before a commit the last event of a candidate can be, in seconds.
pub(super) const CANDIDATE_FOR: u64 = 30 * DAY;

/// How long a commit waits for transcripts to grow, in seconds.
const WAITS_FOR: u64 = DAY;

const DAY: u64 = 86_400;

/// The sessions that can have to do with a commit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Candidates {
    /// Those with a state, the latest first, and then those that a marker names and that are not among them.
    pub sessions: Vec<SessionKey>,
    /// Those that a marker names and that have no state. The shell looks for their files (section 5.3).
    pub search: Vec<SessionKey>,
}

/// The candidates for a commit among `states`. `worktrees` are the worktrees of the repository: a directory belongs to
/// the innermost one that contains it.
pub fn candidates(
    commit: &event::Commit,
    states: &BTreeMap<SessionKey, SessionState>,
    worktrees: &[AbsolutePath],
) -> Candidates {
    candidates_with(commit, states, worktrees, &BTreeMap::new())
}

/// As for `candidates`, also counting the worktrees that a session's own redacted facts name this round.
pub(super) fn candidates_with(
    commit: &event::Commit,
    states: &BTreeMap<SessionKey, SessionState>,
    worktrees: &[AbsolutePath],
    inferred: &BTreeMap<SessionKey, BTreeSet<AbsolutePath>>,
) -> Candidates {
    let place = place(commit, worktrees);
    let is_here = |state: &SessionState| {
        let mut directories = state.directories();
        state.has_more_directories()
            || directories.any(|directory| place.below(directory.as_str()).is_some())
            || inferred
                .get(state.session())
                .is_some_and(|found| found.contains(&commit.worktree))
    };
    let is_recent = |state: &SessionState| {
        let until = state.last().seconds().saturating_add(CANDIDATE_FOR);
        until >= commit.at.seconds()
    };
    let states_here = states.values();
    let mut here: Vec<&SessionState> = states_here
        .filter(|state| is_recent(state) && is_here(state))
        .collect();
    // The sort is stable, so of those with one time the first by key come first.
    here.sort_by_key(|state| Reverse(state.last()));
    here.truncate(MAX_CANDIDATES);
    let mut found = Candidates {
        sessions: here.iter().map(|state| state.session().clone()).collect(),
        search: Vec::new(),
    };
    for named in commit.markers.sessions() {
        if !states.contains_key(&named) {
            found.search.push(named);
        } else if !found.sessions.contains(&named) {
            found.sessions.push(named);
        }
    }
    found
}

fn place<'a>(commit: &'a event::Commit, worktrees: &'a [AbsolutePath]) -> Place<'a> {
    // The one of the commit is among them and takes nothing from itself.
    let worktrees: Vec<&str> = worktrees.iter().map(AbsolutePath::as_str).collect();
    Place::new(commit.worktree.as_str(), &worktrees)
}

/// How a commit stands in the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// A rebase, a cherry-pick sequence or `git am` is under way in the worktree of the event.
    Busy,
    /// Git does not have the commit.
    Gone,
    /// Git has it, and no `HEAD` of a worktree and no ref reaches it: it was amended or rebased, or a rebase was aborted.
    Unreached,
    /// It is there.
    Here,
    Failed(Fault),
}

/// What is known about a commit that was decided before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Before {
    /// Its latest decision was made without a failure: in an earlier round of this drain, or `tried` says so.
    pub is_decided: bool,
    /// Since then a candidate has ended or has new facts.
    pub has_news: bool,
    /// A candidate is open.
    pub is_awaited: bool,
}

/// Whether a round at `now` decides the commit of an event of the time `at`. If not, the event stays, and nothing is read
/// for it.
pub fn is_due(at: Time, now: Time, before: Before) -> bool {
    let is_waiting = before.is_decided && before.is_awaited && !before.has_news;
    // The day's end is the last decision.
    !is_waiting || is_over(at, now)
}

/// Whether an event has waited for a day. One that is more than a day in the future was written with a wrong clock, and
/// nobody knows how long it has waited.
pub fn is_over(at: Time, now: Time) -> bool {
    now.seconds().abs_diff(at.seconds()) > WAITS_FOR
}

/// A session of the decision.
#[derive(Debug, Clone, Copy)]
pub struct Member<'a> {
    /// None when nothing is known of it but that it is there: then only a marker that names it is evidence.
    pub facts: Option<&'a SessionFacts>,
    pub presence: Presence,
}

/// Whether more can come from a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// It has ended, or no event says that it is open.
    Closed,
    /// It is open in the worktree.
    Open,
    /// It is open, and its transcript could not be read this time, or says nothing yet.
    Unread,
}

impl Member<'_> {
    /// Whether the transcript of an open session does not yet reach past `time`. Times are whole seconds, so a
    /// transcript that ends in the second of the commit can lack the end of the call that made it.
    fn is_behind(&self, time: Time) -> bool {
        match self.presence {
            Presence::Closed => false,
            Presence::Unread => true,
            Presence::Open => self
                .facts
                .is_some_and(|facts| facts.last().is_none_or(|last| last <= time)),
        }
    }
}

/// What Git says about a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    /// The committer time.
    pub time: Time,
    /// Those of the asked paths that the commit changed against its first parent, and with each the time of the
    /// previous commit that changed it, if there is one. Others do no harm.
    pub changed: BTreeMap<Vec<u8>, Option<Time>>,
}

/// The paths of which the decision has to know whether the commit changed them: those in the worktree of the commit that
/// a session edited, from its top.
pub fn paths(
    commit: &event::Commit,
    worktrees: &[AbsolutePath],
    members: &BTreeMap<SessionKey, Member<'_>>,
) -> BTreeSet<String> {
    let place = place(commit, worktrees);
    let facts = members.values().filter_map(|member| member.facts);
    let edited = facts.flat_map(SessionFacts::edited);
    let below = edited.filter_map(|path| place.below(path));
    let paths = below.map(|path| path.join("/"));
    paths.filter(|path| !path.is_empty()).collect()
}

impl From<&event::Commit> for Observer {
    /// The hook that wrote the event.
    fn from(commit: &event::Commit) -> Observer {
        let markers = commit.markers.as_map().clone();
        Observer::Hook { markers }
    }
}

/// What is recorded about a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decided {
    pub links: Vec<Link>,
    /// Whether an open session has a transcript that does not reach past the commit yet, so that a later decision can
    /// find more. The last decision is not early.
    pub is_early: bool,
}

/// Decides a commit with `link::decide`, and leaves out what a transcript that is behind could still take away. When the
/// day is over at `now`, this is the last decision, and nobody is waited for in it: nothing is left out. `observer` is who looks
/// at the commit: the hook that wrote the event, or a scan (ARCHITECTURE section 5.10).
pub fn decide(
    commit: &event::Commit,
    observer: &Observer,
    history: &History,
    worktrees: &[AbsolutePath],
    members: &BTreeMap<SessionKey, Member<'_>>,
    now: Time,
) -> Result<Decided, RecordError> {
    let changed = history.changed.iter();
    let stated = link::Commit {
        id: commit.commit.clone(),
        time: history.time,
        worktree: commit.worktree.as_str(),
        others: worktrees.iter().map(AbsolutePath::as_str).collect(),
        changed: changed.map(|(path, at)| (path.as_slice(), *at)).collect(),
    };
    let sessions = members.iter().map(|(key, member)| {
        let session = member.facts.map(SessionFacts::session);
        (key.clone(), session.unwrap_or_default())
    });
    let mut sessions: BTreeMap<SessionKey, link::Session<'_>> = sessions.collect();
    let decided = decide_links(&stated, &sessions, observer, commit.at)?;
    let links = decided.into_values().filter_map(Result::ok);
    let mut links: Vec<Link> = links.collect();

    let is_last = is_over(commit.at, now);
    let is_early = !is_last && members.values().any(|one| one.is_behind(history.time));
    let maker = links.iter().find(|link| is_maker(link)).map(Link::session);
    if let Some(maker) = maker.cloned()
        && is_early
    {
        // The output of another session can still show the commit ID, and that of the call itself can name other commits.
        // Without the words of the commands only an output with the commit ID is left.
        for session in sessions.values_mut() {
            for call in &mut session.calls {
                call.commits = false;
            }
        }
        let by_id = decide_links(&stated, &sessions, observer, commit.at)?;
        let has_id = |link: &Link| is_maker(link) && *link.session() == maker;
        if !by_id.values().flatten().any(has_id) {
            let named = commit.markers.sessions();
            let sure = links.iter().map(|link| without_maker(link, &named));
            links = sure
                .filter_map(Result::transpose)
                .collect::<Result<_, _>>()?;
        }
    }
    Ok(Decided { links, is_early })
}

/// Whether the link says that a shell call of the session made the commit.
fn is_maker(link: &Link) -> bool {
    link.evidence().contains(&Evidence::ToolCommit)
}

/// What is left of a link while nobody knows whose call made the commit: the files, and the marker when it names the
/// session. A marker without a name goes where `tool-commit` goes (section 5.2), so it says nothing yet either.
fn without_maker(link: &Link, named: &[SessionKey]) -> Result<Option<Link>, RecordError> {
    let is_sure = |evidence: &&Evidence| match evidence {
        Evidence::ToolCommit => false,
        Evidence::Env(_) => named.contains(link.session()),
        _ => true,
    };
    let evidence: Vec<Evidence> = link.evidence().iter().filter(is_sure).cloned().collect();
    let has_marker = |evidence: &Evidence| matches!(evidence, Evidence::Env(_));
    let kind = match evidence.iter().any(has_marker) {
        true => LinkKind::Agent,
        // Who found it is no evidence by itself.
        false if evidence.iter().all(|one| *one == Evidence::Scan) => return Ok(None),
        false => LinkKind::Assisted,
    };
    let (commit, session) = (link.commit().clone(), link.session().clone());
    Link::new(commit, session, kind, evidence, None, Vec::new(), link.at()).map(Some)
}

/// The records of the links that the ledger does not have yet (section 4.3).
pub fn to_add(links: &[Link], ledger: &Ledger) -> Result<Vec<Record>, RecordError> {
    let records = links
        .iter()
        .map(|link| ledger.plan_observation(link.clone()));
    records.filter_map(Result::transpose).collect()
}
