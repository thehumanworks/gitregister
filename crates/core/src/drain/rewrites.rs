//! What the replacement of commits by others adds to the ledger (ARCHITECTURE section 5.4). `scan` asks this too, for the
//! amended commits that a reflog names.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{CommitId, SessionKey, Time};
use crate::ledger::Ledger;
use crate::record::{Evidence, Link, LinkKind, RecordError, Rewrite};

/// The sessions that commits are linked to.
pub type Sessions = BTreeMap<CommitId, BTreeSet<SessionKey>>;

/// Git replaced a commit by another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replaced<'a> {
    pub old: &'a CommitId,
    pub new: &'a CommitId,
    pub how: Rewrite,
    pub at: Time,
}

/// What follows from a batch of replacements.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Copied {
    /// The links of the new commits, also those that the ledger has: [`to_add`](super::to_add) leaves these out.
    pub links: Vec<Link>,
    /// What would be linked to new commits that are not there. No record says it. It is of use to a later batch in which
    /// these commits were replaced in their turn.
    pub passed: Sessions,
}

/// Copies the links that count for each old commit to the new one, as far as the replacements lead, so that their order
/// does not matter. `ledger` has to have the records of all these commits, `passed` is what earlier batches gave, and
/// `here` are the new commits that a ref reaches. Of two equal replacements the earlier one counts.
///
/// Each link becomes one of the kind `rewritten` whose origin is the commit that was replaced last. A session that was
/// withdrawn from a commit goes no further, neither from there nor through there. A link whose origin is not there and has
/// none itself is only made when no other pair of the batch links the session. A link that the new commit has of its own, or
/// that the ledger has already, is no reason to leave it out.
///
/// `unseen` are the commits that Git can have made on the way to a squash. Where one has no link itself, the commits that led
/// to it are the origins, and it is one only when none of them is known.
pub fn copy_links<'a>(
    replaced: impl IntoIterator<Item = Replaced<'a>>,
    ledger: &Ledger,
    passed: &Sessions,
    here: &BTreeSet<CommitId>,
    unseen: &BTreeSet<CommitId>,
) -> Result<Copied, RecordError> {
    let flow = Flow::new(replaced, ledger, passed);
    let nothing = Sessions::new();
    let linked = flow.spread(&nothing);
    let mut copied = Copied::default();
    for (new, from) in &flow.back {
        for session in linked.get(new).into_iter().flatten() {
            let mut olds = from.keys().map(|(old, _)| old);
            if flow.is_voided(new, session) || !olds.any(|old| has(&linked, old, session)) {
                continue;
            }
            if !here.contains(*new) {
                let passed = copied.passed.entry(CommitId::clone(new)).or_default();
                passed.insert(session.clone());
                continue;
            }
            let known = |commit: &CommitId| {
                if here.contains(commit) || has(&flow.recorded, commit, session) {
                    Known::Linked
                } else if unseen.contains(commit) {
                    Known::Unseen
                } else {
                    Known::Gone
                }
            };
            let origins = flow.origins(new, session, &linked, known);
            let best = origins.keys().map(|(old, _)| known(old)).max();
            for ((old, is_rebase), at) in origins {
                if Some(known(old)) != best {
                    continue;
                }
                let how = match is_rebase {
                    true => Rewrite::Rebase,
                    false => Rewrite::Amend,
                };
                copied.links.push(Link::new(
                    CommitId::clone(new),
                    session.clone(),
                    LinkKind::Rewritten,
                    vec![Evidence::Rewrite(how)],
                    Some(old.clone()),
                    Vec::new(),
                    at,
                )?);
            }
        }
    }
    Ok(copied)
}

/// Those of the sessions `found` of temporary commits that have to be recorded, because a commit for which `counts` says so
/// would lack the session without them. Of several that lead to it one after the other it is the last.
pub(super) fn needed<'a>(
    replaced: impl IntoIterator<Item = Replaced<'a>>,
    ledger: &Ledger,
    passed: &Sessions,
    found: &Sessions,
    counts: impl Fn(&CommitId) -> bool,
) -> Sessions {
    let flow = Flow::new(replaced, ledger, passed);
    let nothing = Sessions::new();
    let without = flow.spread(&nothing);
    let with = flow.spread(found);
    let counting = with.iter().filter(|(commit, _)| counts(commit));
    let all = counting.flat_map(|(commit, sessions)| sessions.iter().map(|one| (*commit, one)));
    let lacking = all.filter(|(commit, session)| !has(&without, commit, session));
    let mut open: Vec<(&CommitId, &SessionKey)> = lacking.collect();
    let mut seen: BTreeSet<(&CommitId, &SessionKey)> = open.iter().copied().collect();
    let mut needed = Sessions::new();
    // Each commit is opened once for a session, so this ends.
    while let Some((commit, session)) = open.pop() {
        // Nothing is copied to it, and no record of its own counts either.
        if flow.is_voided(commit, session) {
            continue;
        }
        let mut found = found.get(commit).into_iter().flatten();
        if found.any(|one| one == session) {
            let sessions = needed.entry(commit.clone()).or_default();
            sessions.insert(session.clone());
            continue;
        }
        for (old, _) in flow.back.get(commit).into_iter().flat_map(BTreeMap::keys) {
            if has(&with, old, session) && seen.insert((old, session)) {
                open.push((old, session));
            }
        }
    }
    needed
}

/// What is known of a commit that brings a session. The origins are those of which the most is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Known {
    /// Git can have made it on the way to a squash, and it has no link itself.
    Unseen,
    /// It is not there, and has no link itself.
    Gone,
    /// It is there, or has a link itself.
    Linked,
}

/// The commits at the other end of the replacements of one, and whether each was a rebase, with the first time of it.
type Ends<'a> = BTreeMap<(&'a CommitId, bool), Time>;

type Linked<'a> = BTreeMap<&'a CommitId, BTreeSet<SessionKey>>;

fn has(linked: &Linked<'_>, commit: &CommitId, session: &SessionKey) -> bool {
    let sessions = linked.get(commit);
    sessions.is_some_and(|sessions| sessions.contains(session))
}

/// The ways that sessions go from commit to commit, and where they come from.
struct Flow<'a> {
    /// By old commit.
    on: BTreeMap<&'a CommitId, Ends<'a>>,
    /// By new commit.
    back: BTreeMap<&'a CommitId, Ends<'a>>,
    /// The sessions that earlier batches gave.
    passed: Linked<'a>,
    /// Those of links that count.
    recorded: Linked<'a>,
    /// Those that nothing is copied to.
    voided: Linked<'a>,
}

impl<'a> Flow<'a> {
    fn new(
        replaced: impl IntoIterator<Item = Replaced<'a>>,
        ledger: &Ledger,
        passed: &Sessions,
    ) -> Flow<'a> {
        let mut flow = Flow {
            on: BTreeMap::new(),
            back: BTreeMap::new(),
            passed: BTreeMap::new(),
            recorded: BTreeMap::new(),
            voided: BTreeMap::new(),
        };
        for Replaced { old, new, how, at } in replaced {
            // Git also names commits that a rebase left as they were.
            if old == new {
                continue;
            }
            let is_rebase = how == Rewrite::Rebase;
            for (ways, from, to) in [(&mut flow.on, old, new), (&mut flow.back, new, old)] {
                let ends = ways.entry(from).or_default();
                let first = ends.entry((to, is_rebase)).or_insert(at);
                *first = at.min(*first);
            }
        }
        let commits: BTreeSet<&CommitId> =
            flow.on.keys().chain(flow.back.keys()).copied().collect();
        for commit in commits {
            if let Some(sessions) = passed.get(commit) {
                flow.passed.insert(commit, sessions.clone());
            }
            for pair in ledger.pairs_of_commit(commit) {
                let session = || pair.session().clone();
                if !pair.links().is_empty() {
                    flow.recorded.entry(commit).or_default().insert(session());
                }
                if pair.voids() > 0 {
                    flow.voided.entry(commit).or_default().insert(session());
                }
            }
        }
        flow
    }

    fn is_voided(&self, commit: &CommitId, session: &SessionKey) -> bool {
        has(&self.voided, commit, session)
    }

    /// The sessions of each commit when all are copied, with the sessions `more` that some have.
    fn spread<'f>(&'f self, more: &'f Sessions) -> Linked<'f> {
        let mut linked = Linked::new();
        let all = [&self.passed, &self.recorded].into_iter().flatten();
        let all = all.flat_map(|(commit, sessions)| sessions.iter().map(|one| (*commit, one)));
        let more = more.iter();
        let more =
            more.flat_map(|(commit, sessions)| sessions.iter().map(move |one| (commit, one)));
        let more = more.filter(|(commit, session)| !self.is_voided(commit, session));
        // A session comes in here once for each commit, so this ends.
        let mut open: Vec<(&CommitId, &SessionKey)> = Vec::new();
        for (commit, session) in all.chain(more) {
            if linked.entry(commit).or_default().insert(session.clone()) {
                open.push((commit, session));
            }
        }
        while let Some((old, session)) = open.pop() {
            for (new, _) in self.on.get(old).into_iter().flat_map(BTreeMap::keys) {
                if !self.is_voided(new, session)
                    && linked.entry(*new).or_default().insert(session.clone())
                {
                    open.push((new, session));
                }
            }
        }
        linked
    }

    /// The commits that bring a session to `new`: those that it replaced, and through unseen ones those before these.
    fn origins(
        &self,
        new: &CommitId,
        session: &SessionKey,
        linked: &Linked<'_>,
        known: impl Fn(&CommitId) -> Known,
    ) -> Ends<'a> {
        let bring = |commit: &CommitId| {
            let ends = self.back.get(commit).into_iter().flatten();
            let ends = ends.map(|((old, is_rebase), at)| (*old, *is_rebase, *at));
            ends.filter(|(old, ..)| *old != new && has(linked, old, session))
                .collect::<Vec<_>>()
        };
        let mut origins = Ends::new();
        for (old, is_rebase, at) in bring(new) {
            origins.insert((old, is_rebase), at);
        }
        // What a pair of the new commit says of an origin stands, also when another way leads from there.
        let direct: BTreeSet<&CommitId> = origins.keys().map(|(old, _)| *old).collect();
        let is_unseen = |commit: &CommitId| known(commit) == Known::Unseen;
        let mut open: Vec<&CommitId> = direct
            .iter()
            .copied()
            .filter(|old| is_unseen(old))
            .collect();
        let mut seen: BTreeSet<&CommitId> = open.iter().copied().collect();
        // Each unseen commit is opened once, so this ends.
        while let Some(middle) = open.pop() {
            if self.is_voided(middle, session) {
                continue;
            }
            for (old, is_rebase, at) in bring(middle) {
                if is_unseen(old) {
                    if seen.insert(old) {
                        open.push(old);
                    }
                } else if !direct.contains(old) {
                    let first = origins.entry((old, is_rebase)).or_insert(at);
                    *first = at.min(*first);
                }
            }
        }
        origins
    }
}
