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
/// none itself is only made when no other pair of the batch links the session: a squash also amends commits that nobody
/// ever sees. A link that the new commit has of its own, or that the ledger has already, is no reason to leave it out.
pub fn copy_links<'a>(
    replaced: impl IntoIterator<Item = Replaced<'a>>,
    ledger: &Ledger,
    passed: &Sessions,
    here: &BTreeSet<CommitId>,
) -> Result<Copied, RecordError> {
    let mut ways: BTreeMap<&CommitId, BTreeMap<(&CommitId, bool), Time>> = BTreeMap::new();
    for Replaced { old, new, how, at } in replaced {
        // Git also names commits that a rebase left as they were.
        if old != new {
            let from_old = ways.entry(old).or_default();
            let first = from_old.entry((new, how == Rewrite::Rebase)).or_insert(at);
            *first = at.min(*first);
        }
    }
    let news = ways.values().flat_map(BTreeMap::keys).map(|(new, _)| *new);
    let commits: BTreeSet<&CommitId> = ways.keys().copied().chain(news).collect();

    // The sessions of each commit so far, and those that nothing more is copied to.
    let mut linked: BTreeMap<&CommitId, BTreeSet<SessionKey>> = BTreeMap::new();
    let mut voided: BTreeSet<(&CommitId, SessionKey)> = BTreeSet::new();
    let mut recorded: BTreeSet<(&CommitId, SessionKey)> = BTreeSet::new();
    for commit in commits {
        let sessions = linked.entry(commit).or_default();
        sessions.extend(passed.get(commit).into_iter().flatten().cloned());
        for pair in ledger.pairs_of_commit(commit) {
            if !pair.links().is_empty() {
                sessions.insert(pair.session().clone());
                recorded.insert((commit, pair.session().clone()));
            }
            if pair.voids() > 0 {
                voided.insert((commit, pair.session().clone()));
            }
        }
    }

    let mut copied = Copied::default();
    let mut through_gone: Vec<Link> = Vec::new();
    let mut copied_to: BTreeSet<(CommitId, SessionKey)> = BTreeSet::new();
    let start = linked.iter().flat_map(|(commit, sessions)| {
        let sessions = sessions.iter().cloned();
        sessions.map(|session| (*commit, session))
    });
    // A session comes in here once for each commit, so this ends, and each link is made once.
    let mut open: BTreeSet<(&CommitId, SessionKey)> = start.collect();
    while let Some((old, session)) = open.pop_first() {
        let is_gone = !here.contains(old) && !recorded.contains(&(old, session.clone()));
        for ((new, is_rebase), at) in ways.get(old).into_iter().flatten() {
            if voided.contains(&(*new, session.clone())) {
                continue;
            }
            if here.contains(*new) {
                let how = match is_rebase {
                    true => Rewrite::Rebase,
                    false => Rewrite::Amend,
                };
                let link = Link::new(
                    CommitId::clone(new),
                    session.clone(),
                    LinkKind::Rewritten,
                    vec![Evidence::Rewrite(how)],
                    Some(old.clone()),
                    Vec::new(),
                    *at,
                )?;
                if is_gone {
                    through_gone.push(link);
                } else {
                    copied_to.insert((CommitId::clone(new), session.clone()));
                    copied.links.push(link);
                }
            } else {
                let passed = copied.passed.entry(CommitId::clone(new)).or_default();
                passed.insert(session.clone());
            }
            if linked.entry(new).or_default().insert(session.clone()) {
                open.insert((new, session.clone()));
            }
        }
    }
    through_gone
        .retain(|link| !copied_to.contains(&(link.commit().clone(), link.session().clone())));
    copied.links.extend(through_gone);
    Ok(copied)
}
