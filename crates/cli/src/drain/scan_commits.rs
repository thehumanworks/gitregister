//! The commits of a scan (ARCHITECTURE section 5.10): which sessions made those that the reflogs name, by what the store has.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Ask, Found};
use register_core::drain::{
    Carried, MAX_EVENTS, Member, Parsed, Queued, Replaced, SessionFacts, SessionState, Sessions,
    batch, candidates, copy_links, paths, to_add,
};
use register_core::event::{AbsolutePath, Commit, EventName};
use register_core::ids::{CommitId, SessionId, SessionKey, Time};
use register_core::ledger::{self, Ledger};
use register_core::plan::{StorePlan, Word};
use register_core::record::{Link, LinkKind, Record, RecordError, Rewrite};
use register_core::scan::{at_work, can_be_of, decide_as_scan, members, news};
use register_host::{Applied, Layout, Locked};

use super::arena::Arena;
use super::history::histories;
use super::look::Looker;
use super::queue::Queue;
use super::round::{Around, all_states, states};
use super::scan_asked::ask;
use super::scan_captures::{Captures, What};
use super::{known, ledger_head, tried};
use crate::advice;
use crate::link::now;
use crate::machine::Machine;
use crate::place::open;
use crate::scan::hold::hold;
use crate::scan::reflog::InWorktree;

/// What became of the commits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decisions {
    /// Those that were decided.
    pub looked: u64,
    /// Those that nothing reaches any more and that no amend replaced.
    pub unreachable: u64,
    /// The amends whose links were copied.
    pub rewritten: u64,
    /// Those that wait for a session: they are left to a drain, or were decided without all that an open session says.
    pub waiting: u64,
    /// The records that were added.
    pub links: u64,
    /// Those of which Git could not say what they changed.
    pub failed: u64,
    /// Whether Git would have to fetch what it lacks to answer, so that none was decided.
    pub is_partial: bool,
    /// What a dry run would have added.
    pub planned: Vec<Record>,
}

/// Decides the commits that were made in the worktrees, and then copies the links of those that an amend replaced.
pub fn decide(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    made: &[InWorktree],
    captures: &Captures,
    is_dry: bool,
    program: &str,
) -> Result<Decisions, String> {
    let Some(asked) = ask(machine, around, made).map_err(|_| of_git())? else {
        return Ok(Decisions {
            is_partial: true,
            ..Decisions::default()
        });
    };
    let mut decisions = Decisions {
        unreachable: asked.unreachable,
        rewritten: asked.pairs.len() as u64,
        ..Decisions::default()
    };
    if asked.commits.is_empty() && asked.pairs.is_empty() {
        return Ok(decisions);
    }
    let layout = around.layout;
    let mut rounds: Vec<&[Commit]> = asked.commits.chunks(MAX_EVENTS).collect();
    if rounds.is_empty() {
        rounds.push(&[]);
    }
    // Each round of a dry run goes on from what those before it would have written.
    let mut planned: Vec<Record> = Vec::new();
    let count = rounds.len();
    for (number, commits) in rounds.into_iter().enumerate() {
        let is_last = number + 1 == count;
        let round = Round {
            commits,
            pairs: if is_last { &asked.pairs } else { &[] },
            here: &asked.here,
            captures,
        };
        let done = hold(machine, layout, is_dry, program, |machine, lock| {
            round.run(machine, around, lock, &planned, program)
        })?;
        decisions.looked += done.looked;
        decisions.waiting += done.waiting;
        decisions.failed += done.failed;
        decisions.links += done.records.len() as u64;
        if is_dry {
            planned.extend(done.records);
        }
    }
    decisions.planned = planned;
    Ok(decisions)
}

fn of_git() -> String {
    "Git could not say how the commits stand, so none was linked. Run 'git fsck' to check the repository, then run the command again."
        .to_string()
}

fn of_record(error: RecordError) -> String {
    format!("a link cannot be recorded, and none was: {error}.")
}

/// The commits of one hold of the lock.
struct Round<'a> {
    commits: &'a [Commit],
    pairs: &'a [(CommitId, CommitId, Time)],
    here: &'a BTreeSet<CommitId>,
    captures: &'a Captures,
}

/// What it did.
#[derive(Default)]
struct Did {
    looked: u64,
    waiting: u64,
    failed: u64,
    records: Vec<Record>,
}

/// A commit with the name by which Git's answers are found, and whether it is the event of a hook that waits.
struct Case {
    name: EventName,
    commit: Commit,
    is_queued: bool,
}

impl Round<'_> {
    /// Decides the commits, and writes what is missing if there is a lock. `planned` are records that count as written. None when
    /// somebody without a lock changed the store meanwhile, and nothing was written.
    fn run(
        &self,
        machine: &mut impl Machine,
        around: &mut Around<'_>,
        lock: Option<Locked>,
        planned: &[Record],
        program: &str,
    ) -> Result<Option<Did>, String> {
        let layout = around.layout;
        let of_store = |error| advice::of_store(&error, program);
        let at = now(machine)?;
        let head =
            ledger_head(machine, layout).map_err(|stopped| stopped.words(layout, program))?;
        let base = head.clone().map_err(|_| of_git())?;
        let mut did = Did::default();
        let cases = self.cases(machine, layout, &mut did, program)?;
        let captured = self.captures.sessions.iter();
        let excluded = captured.filter(|(_, what)| **what == What::Excluded);
        let mut excluded: BTreeSet<SessionKey> = excluded.map(|(one, _)| one.clone()).collect();
        let states = opened(machine, layout, program, &mut excluded)?;
        let worktrees = around.worktrees.iter();
        let worktrees: Vec<AbsolutePath> = worktrees
            .filter_map(|path| AbsolutePath::new(path))
            .collect();
        // Those that are open in the worktree of each commit.
        let open_at = |commit: &Commit| -> Vec<SessionKey> {
            let found = candidates(commit, &states, &worktrees).sessions.into_iter();
            found.collect()
        };
        let open_at: Vec<Vec<SessionKey>> =
            cases.iter().map(|case| open_at(&case.commit)).collect();
        let named = cases.iter().map(|case| case.commit.markers.sessions());
        let named: Vec<Vec<SessionKey>> = named.collect();

        let mut store = open(machine, layout);
        let refs = store.session_refs().map_err(of_store)?;
        let known = match (&base, cases.is_empty()) {
            (Some(head), false) => {
                let others = states.keys().chain(named.iter().flatten());
                let others = others.map(|session| session.id().clone());
                let ids: BTreeSet<SessionId> = refs.keys().cloned().chain(others).collect();
                let ids = Vec::from_iter(ids);
                let part = store.read_ledger_part(head, &[], &ids).map_err(of_store)?;
                part.ledger.sessions()
            }
            _ => Vec::new(),
        };
        let (purged, mut recorded): (Vec<_>, Vec<_>) =
            known.iter().partition(|state| state.purged());
        recorded.retain(|state| !excluded.contains(state.session()));
        let purged: BTreeSet<&SessionKey> = purged.into_iter().map(|one| one.session()).collect();
        let is_named: BTreeSet<&SessionKey> = open_at.iter().chain(&named).flatten().collect();
        let is_asked = |state: &&&ledger::SessionState| {
            let session = state.session();
            let local = refs.contains_key(session.id());
            // A queued marker can name a recorded session even after its ref was lost.
            if is_named.contains(session) {
                local || !around.config.exclude.is_empty()
            } else {
                local && cases.iter().any(|case| can_be_in(state, case.commit.at))
            }
        };
        let wanted = recorded
            .iter()
            .filter(is_asked)
            .map(|state| state.session().clone());
        let wanted: Vec<SessionKey> = wanted.collect();

        let (taken, prepared) = (Arena::new(), Arena::new());
        let mut looker = Looker::new(machine, around, head, &taken, &prepared);
        looker.prepare(&wanted);
        let mut facts: BTreeMap<SessionKey, SessionFacts> = BTreeMap::new();
        if lock.is_none() {
            facts.extend(self.captures.planned.facts.clone());
            facts.retain(|session, _| !excluded.contains(session));
        }
        for session in wanted {
            if facts.contains_key(&session) {
                continue;
            }
            // Its file was not looked at, or somebody excluded one of its files since it was captured. What cannot be told is no
            // reason to link it: another scan can do that.
            if looker.is_withheld(&session, &[]) != Ok(false) {
                excluded.insert(session);
            } else if let Some(found) = looker.stored_facts(&session, None) {
                facts.insert(session, found);
            }
        }
        recorded.retain(|state| !excluded.contains(state.session()));
        let replaced = self.pairs.iter().flat_map(|(old, new, _)| [old, new]);
        let ids = cases.iter().map(|case| &case.commit.commit).chain(replaced);
        let ids: BTreeSet<CommitId> = ids.cloned().collect();
        let ledger = looker.links(&Vec::from_iter(ids)).map_err(|_| of_git())?;
        let mut ledger = planned.iter().fold(ledger, with);

        let recorded = recorded.into_iter().map(|state| state.session());
        let recorded: BTreeSet<&SessionKey> = recorded.chain(facts.keys()).collect();
        let mut at_work_in = BTreeMap::new();
        for Case { commit, .. } in &cases {
            let at_work = || at_work(&commit.worktree, &worktrees, &facts);
            at_work_in.entry(&commit.worktree).or_insert_with(at_work);
        }
        let decided_with: Vec<BTreeMap<SessionKey, Member<'_>>> =
            (cases.iter().zip(&open_at).zip(&named))
                .map(|((Case { commit, .. }, open), named)| {
                    let at_work = at_work_in
                        .get(&commit.worktree)
                        .map_or(&[][..], Vec::as_slice);
                    // The register can still come to know one that a marker names, and then it is that one's commit.
                    let unknown = named.iter().filter(|session| !recorded.contains(*session));
                    let is_awaited = |session: &&SessionKey| {
                        !purged.contains(*session) && !excluded.contains(*session)
                    };
                    let open = open.iter().chain(unknown).filter(is_awaited);
                    let open: Vec<SessionKey> = open.cloned().collect();
                    members(commit.at, at_work, &facts, &open, named)
                })
                .collect();
        // Nothing is asked about a commit that no session can have to do with.
        let asks = cases
            .iter()
            .zip(&decided_with)
            .filter(|(_, members)| !members.is_empty());
        let asks = asks.map(|(case, members)| Ask {
            event: case.name,
            commit: &case.commit.commit,
            paths: paths(&case.commit, &worktrees, members),
        });
        let histories = histories(looker.machine, &asks.collect::<Vec<_>>());
        for (case, members) in cases.iter().zip(&decided_with) {
            did.looked += 1;
            let history = match histories.get(&case.name) {
                Some(Ok(history)) => history,
                Some(Err(_)) => {
                    did.failed += 1;
                    continue;
                }
                None => continue,
            };
            let decided = decide_as_scan(
                &case.commit,
                case.is_queued,
                history,
                &worktrees,
                members,
                at,
            );
            let mut decided = decided.map_err(of_record)?;
            let is_recorded = |link: &Link| recorded.contains(link.session());
            decided.links.retain(is_recorded);
            let has_maker = decided
                .links
                .iter()
                .any(|link| link.kind() == LinkKind::Agent);
            did.waiting += u64::from(decided.is_early && !has_maker);
            for record in news(decided.links, &ledger).map_err(of_record)? {
                ledger.insert(record.clone());
                did.records.push(record);
            }
        }
        // The pairs come last: what a commit was linked to just now goes on to the one that took its place.
        let pairs = self.pairs.iter().map(|(old, new, at)| Replaced {
            old,
            new,
            how: Rewrite::Amend,
            at: *at,
        });
        let copied = copy_links(
            pairs,
            &ledger,
            &Sessions::new(),
            self.here,
            &BTreeSet::new(),
        );
        let copied = copied.map_err(of_record)?;
        did.records
            .extend(to_add(&copied.links, &ledger).map_err(of_record)?);

        if let Some(lock) = lock.filter(|_| !did.records.is_empty()) {
            let plan = StorePlan::records(base, at, Word::Records, did.records.clone());
            match open(looker.machine, layout)
                .apply(&plan, lock)
                .map_err(of_store)?
            {
                Applied::Moved => return Ok(None),
                Applied::Done(_) => {}
            }
        }
        Ok(Some(did))
    }

    /// The commits that are not the drain's. One whose event is in the queue is, until `tried` says that a drain has looked at it.
    /// From then on it is decided here too, with the markers of the event.
    fn cases(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        did: &mut Did,
        program: &str,
    ) -> Result<Vec<Case>, String> {
        let tried = known(tried(machine, layout));
        let mut queue = Queue::of_first_look(layout);
        let found = queue.list(machine, &tried, &Carried::default());
        let found = found.map_err(|error| advice::of_host(&error, program))?;
        let batch = batch(queue.files(), &Carried::default());
        let mut queued: BTreeMap<CommitId, Vec<Queued<Commit>>> = BTreeMap::new();
        for one in batch.commits {
            queued
                .entry(one.event.commit.clone())
                .or_default()
                .push(one);
        }
        let was_looked_at =
            |name: &EventName| tried.is_decided(name) || tried.unreached().contains_key(name);
        let mut cases = Vec::new();
        for (number, commit) in (1..).zip(self.commits) {
            let events = queued.remove(&commit.commit).unwrap_or_default();
            let is_queued = !events.is_empty();
            // With more events than are held, or than a round takes, nobody knows whether one is of this commit.
            let is_unsure = !is_queued && (found.is_left || batch.more);
            if is_unsure || events.iter().any(|event| !was_looked_at(&event.name)) {
                did.waiting += 1;
                continue;
            }
            let event = events.into_iter().next().map(|queued| queued.event);
            cases.extend(EventName::new(number, 1, 0).map(|name| Case {
                name,
                commit: event.unwrap_or_else(|| commit.clone()),
                is_queued,
            }));
        }
        Ok(cases)
    }
}

/// The ledger with one record more.
fn with(mut ledger: Ledger, record: &Record) -> Ledger {
    ledger.insert(record.clone());
    ledger
}

/// Whether a session can have to do with a commit of this time, by what the ledger says of it.
fn can_be_in(state: &ledger::SessionState, at: Time) -> bool {
    let entries = state.current().iter().flat_map(|id| state.entries(id));
    let mut bodies = entries.map(|entry| entry.body());
    bodies.any(|body| can_be_of(body.started(), Some(body.ended()), at))
}

/// The open sessions. Also exclude incomplete workspace sets, even for closed sessions whose files are gone (D107).
fn opened(
    machine: &mut impl Machine,
    layout: &Layout,
    program: &str,
    excluded: &mut BTreeSet<SessionKey>,
) -> Result<BTreeMap<SessionKey, SessionState>, String> {
    let unknown = || {
        format!(
            "which sessions are open cannot be told, so no commit was linked: {}/state/sessions cannot be read. Check its permissions and run '{program} scan' again.",
            layout.register()
        )
    };
    let ids = all_states(machine, layout).map_err(|_| unknown())?;
    let mut open = BTreeMap::new();
    for found in states(machine, layout, ids).into_values() {
        match found {
            Found::Bytes(Ok(Parsed::Known(state))) if state.workspaces_missing() => {
                excluded.insert(state.session().clone());
            }
            Found::Bytes(Ok(Parsed::Known(state))) if state.is_open() => {
                open.insert(state.session().clone(), state);
            }
            // One that is damaged is made again at the next event of its session.
            Found::Bytes(_) => {}
            Found::Unreadable => return Err(unknown()),
        }
    }
    Ok(open)
}
