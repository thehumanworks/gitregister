//! Two clones and a remote as values, and what happens to them beside the steps of the programs: the state of
//! `verification/models/sharing/Sharing.tla`, with the ledgers and the rules of the product.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId};
use register_core::ledger::Ledger;
use register_core::record::{Body, Evidence, Link, LinkKind, Record, Void};
use register_core::sync::receive::{Last, is_cut_short};
use register_core::sync::{Level, Parsed, Snapshots, State, States, Trusted};

use super::run::Run;
use crate::support::Rng;
use crate::world::{Entry, OTHER, ROOT, commit, ids, key, snapshot, time};

pub const SESSIONS: [&str; 2] = [ROOT, OTHER];
/// The commits that can be linked, each with its session: one that each clone made before the start, and one that the first clone
/// makes later. The second has an ID of 64 digits.
pub const COMMITS: [(char, &str); 3] = [('a', ROOT), ('b', OTHER), ('c', ROOT)];

/// The clone that captured a session first, and in which the agent makes the commits of that session.
pub fn owner(session: &str) -> usize {
    usize::from(session == OTHER)
}

/// What can happen beside the steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A drain stored a newer state of a session.
    Capture,
    /// The session made a commit, and a drain linked it.
    Commit,
    /// `git push` of a commit.
    Push,
    /// The branch goes from the remote.
    Drop,
    /// The local branch goes.
    Forget,
    /// `git push` of a commit to a fork, and the fork's branch pruned.
    Fork,
    Prune,
    Unlink,
    Link,
    Private,
    Allow,
    Share,
    /// A mirror push by anybody takes every ref of gitregister from the remote.
    Lose,
    /// A program ends between two of its steps, or between the two transactions of a merge.
    Cut,
}

/// One clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clone {
    pub own: Ledger,
    /// The store's copy of the remote's ledger, and what the state file `trusted` names.
    pub kept: Option<CommitId>,
    pub file: Option<CommitId>,
    /// The session refs of the remote that the store keeps, by what they hold.
    pub refs: Snapshots,
    /// The refs of the sessions that this clone captured.
    pub captured: Snapshots,
    pub states: States,
    pub level: Level,
    /// The commits on local branches, and on tracking branches of a fork.
    pub local: BTreeSet<CommitId>,
    pub away: BTreeSet<CommitId>,
}

/// The remote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hub {
    pub ledger: Option<CommitId>,
    pub refs: Snapshots,
    pub heads: BTreeSet<CommitId>,
    /// How often it lost its register.
    pub lost: usize,
}

/// A commit of the ledger of the remote.
#[derive(Debug, Clone)]
struct Made {
    parents: Vec<CommitId>,
    tree: Ledger,
}

/// Everything.
pub struct World {
    pub clones: [Clone; 2],
    pub hub: Hub,
    pub runs: Vec<Run>,
    history: BTreeMap<CommitId, Made>,
    /// Which clone captured each snapshot of a session.
    pub by: BTreeMap<(&'static str, SnapshotId), usize>,
    /// Whether a session worked elsewhere too.
    pub has_mixed: bool,
    snapshots: usize,
    voids: u64,
    /// How many things may still happen.
    pub left: usize,
    /// The steps so far, for the message of a test that fails.
    pub trace: Vec<String>,
}

/// Any two records with a time of their own.
fn withdrawal(digit: char, session: &str, number: u64) -> Record {
    Record::new(Body::Void(Void::new(
        commit(digit),
        key(session),
        time(10 + number),
    )))
    .unwrap()
}

fn by_agent(digit: char, session: &str) -> Record {
    let evidence = vec![Evidence::ToolCommit];
    let (of, session) = (commit(digit), key(session));
    let link = Link::new(
        of,
        session,
        LinkKind::Agent,
        evidence,
        None,
        vec![],
        time(1),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

impl World {
    /// Each clone has what it captured, and nothing is on the remote. `both` says that the second clone captured a state of the
    /// first session too, and `mixed` that the session of the second clone worked elsewhere as well.
    pub fn new(homes: &[usize], both: bool, mixed: bool, levels: [Level; 2], left: usize) -> World {
        let clone = |level| Clone {
            own: Ledger::new(),
            kept: None,
            file: None,
            refs: Snapshots::new(),
            captured: Snapshots::new(),
            states: States::new(),
            level,
            local: BTreeSet::new(),
            away: BTreeSet::new(),
        };
        let mut world = World {
            clones: levels.map(clone),
            hub: Hub {
                heads: BTreeSet::from([commit('a'), commit('b')]),
                ..Hub::default()
            },
            runs: homes.iter().map(|home| Run::idle(*home)).collect(),
            history: BTreeMap::new(),
            by: BTreeMap::new(),
            has_mixed: mixed,
            snapshots: 0,
            voids: 0,
            left,
            trace: Vec::new(),
        };
        for (digit, session) in &COMMITS[..2] {
            let clone = &mut world.clones[owner(session)];
            clone.own.insert(by_agent(*digit, session));
            clone.local.insert(commit(*digit));
        }
        world.store_state(owner(ROOT), ROOT, false);
        world.store_state(owner(OTHER), OTHER, mixed);
        if both {
            world.store_state(owner(OTHER), ROOT, false);
        }
        world
    }

    /// A drain of clone `at` stores a new state of a session, which replaces each one that this clone knows as current.
    fn store_state(&mut self, at: usize, session: &'static str, mixed: bool) {
        self.snapshots += 1;
        let number = self.snapshots;
        let clone = &mut self.clones[at];
        let mut entry = Entry::new(session, number);
        for old in 1..number {
            if current(&clone.own, session).contains(&snapshot(old)) {
                entry = entry.replacing(old);
            }
        }
        let is_mixed = mixed || session == OTHER && is_mixed(&clone.own, session);
        let entry = if is_mixed { entry.mixed() } else { entry };
        clone.own.insert(entry.record());
        let id = key(session).id().clone();
        clone.captured.insert(id, ids(&[number]));
        self.by.insert((session, snapshot(number)), at);
    }

    /// The records of a commit, and none without one.
    pub fn tree(&self, of: Option<&CommitId>) -> Ledger {
        of.map_or(Ledger::new(), |of| self.history[of].tree.clone())
    }

    /// A new commit of the ledger of the remote. IDs of both lengths occur.
    pub fn make(&mut self, parents: Vec<CommitId>, tree: Ledger) -> CommitId {
        let number = self.history.len() + 1;
        let id = match number % 2 {
            0 => format!("{number:064x}"),
            _ => format!("{number:040x}"),
        };
        let id = CommitId::new(&id).unwrap();
        self.history.insert(id.clone(), Made { parents, tree });
        id
    }

    /// Whether `old` is `new`, a commit before it, or no ledger.
    pub fn descends(&self, new: Option<&CommitId>, old: Option<&CommitId>) -> bool {
        let Some(old) = old else {
            return true;
        };
        let mut waiting: Vec<&CommitId> = new.into_iter().collect();
        while let Some(one) = waiting.pop() {
            if one == old {
                return true;
            }
            waiting.extend(&self.history[one].parents);
        }
        false
    }

    /// What clone `at` accepted last, as the product finds it.
    pub fn last(&self, at: usize) -> Last {
        let clone = &self.clones[at];
        let continues =
            clone.file.is_some() && self.descends(clone.kept.as_ref(), clone.file.as_ref());
        Last::find(parsed(clone.file.as_ref()), clone.kept.as_ref(), continues)
    }

    /// The same, said once more without the product.
    pub fn newest(&self, at: usize) -> Option<CommitId> {
        let clone = &self.clones[at];
        match self.descends(clone.kept.as_ref(), clone.file.as_ref()) {
            true => clone.kept.clone(),
            false => clone.file.clone(),
        }
    }

    /// Whether a merge of clone `at` was cut short, as the product finds it.
    pub fn is_cut(&self, at: usize) -> bool {
        let clone = &self.clones[at];
        let copy = self.tree(clone.kept.as_ref());
        let copy: Vec<&str> = copy.files().map(|(path, _)| path).collect();
        is_cut_short(copy, clone.own.files().map(|(path, _)| path))
    }

    /// Lets one of these things happen, if the chosen one can. Says whether it did.
    pub fn happens(&mut self, event: Event, rng: &mut Rng) -> bool {
        let (digit, of) = *rng.pick(&COMMITS);
        let id = commit(digit);
        let at = rng.below(self.clones.len());
        let session = *rng.pick(&SESSIONS);
        let state = key(session).id().clone();
        let maker = &mut self.clones[owner(of)];
        let done = match event {
            Event::Capture => {
                let can = self.clones[at].captured.contains_key(&state);
                if can {
                    self.store_state(at, session, false);
                }
                can
            }
            Event::Commit => maker.local.insert(id) && maker.own.insert(by_agent(digit, of)),
            Event::Push => maker.local.contains(&id) && self.hub.heads.insert(id),
            Event::Drop => self.hub.heads.remove(&id),
            Event::Forget => maker.local.remove(&id),
            Event::Fork => maker.local.contains(&id) && maker.away.insert(id),
            Event::Prune => maker.away.remove(&id),
            Event::Unlink => {
                let can = is_linked(&self.clones[at].own, digit, of);
                if can {
                    self.voids += 1;
                    let void = withdrawal(digit, of, self.voids);
                    self.clones[at].own.insert(void);
                }
                can
            }
            Event::Link => {
                let own = &mut self.clones[at].own;
                let open: Vec<_> = open_voids(own, digit, of);
                let can =
                    has_link(own, digit, of) && (!open.is_empty() || !has_manual(own, digit, of));
                let (of, kind) = (key(of), LinkKind::Manual);
                can && {
                    let link = Link::new(id, of, kind, vec![], None, open, time(5));
                    own.insert(Record::new(Body::Link(link.unwrap())).unwrap())
                }
            }
            Event::Private | Event::Allow => {
                let set = match event {
                    Event::Private => State::Never,
                    _ => State::Allow,
                };
                let knows = self.clones[at].own.session(&key(session)).is_some();
                knows && self.clones[at].states.insert(state, set) != Some(set)
            }
            Event::Share => {
                let level = *rng.pick(&[Level::None, Level::Ledger, Level::All]);
                let old = std::mem::replace(&mut self.clones[at].level, level);
                old != level
            }
            Event::Lose => {
                let can = self.hub.ledger.take().is_some();
                if can {
                    self.hub.refs.clear();
                    self.hub.lost += 1;
                }
                can
            }
            Event::Cut => {
                let run = rng.below(self.runs.len());
                self.cut(run)
            }
        };
        if done {
            self.left -= 1;
            self.trace
                .push(format!("{event:?} {digit} {session} clone {at}"));
        }
        done
    }

    /// Whether a program of the same clone has the lock.
    pub fn is_locked(&self, run: usize) -> bool {
        let others = self.runs.iter().enumerate();
        let mut others = others.filter(|(other, _)| *other != run);
        others.any(|(_, other)| other.home == self.runs[run].home && other.has_lock())
    }
}

/// What the state file with this commit says.
pub fn parsed(
    file: Option<&CommitId>,
) -> Option<Result<Parsed<Trusted>, register_core::sync::FileError>> {
    file.map(|commit| {
        Ok(Parsed::Known(Trusted {
            at: time(1),
            commit: commit.clone(),
        }))
    })
}

pub fn current(ledger: &Ledger, session: &str) -> BTreeSet<SnapshotId> {
    let state = ledger.session(&key(session));
    state.map_or(BTreeSet::new(), |state| {
        state.current().iter().cloned().collect()
    })
}

/// The snapshots that an entry describes.
pub fn described(ledger: &Ledger, session: &str) -> BTreeSet<SnapshotId> {
    let records = ledger
        .records_under("")
        .filter_map(|(_, stored)| stored.known());
    let entries = records.filter_map(|record| match record.body() {
        Body::Session(entry) if entry.body().session().as_str() == session => Some(entry),
        _ => None,
    });
    entries.map(|entry| entry.snapshot().clone()).collect()
}

fn is_mixed(ledger: &Ledger, session: &str) -> bool {
    let states = register_core::sync::effective(&key(session), ledger, &States::new());
    states == register_core::sync::Sharing::Default { shared: false }
}

/// The links and the voids of a pair.
fn of_pair<'a>(ledger: &'a Ledger, digit: char, session: &str) -> Vec<&'a Record> {
    let (commit, session) = (commit(digit), key(session));
    let is_of = |of: &CommitId, whose: &SessionKey| *of == commit && *whose == session;
    let records = ledger
        .records_under("")
        .filter_map(|(_, stored)| stored.known());
    let records = records.filter(|record| match record.body() {
        Body::Link(link) => is_of(link.commit(), link.session()),
        Body::Void(void) => is_of(void.commit(), void.session()),
        Body::Session(_) | Body::Tombstone(_) => false,
    });
    records.collect()
}

/// Whether the ledger has any link of the pair, also one that was withdrawn.
pub fn has_link(ledger: &Ledger, digit: char, session: &str) -> bool {
    let of_pair = of_pair(ledger, digit, session);
    of_pair
        .iter()
        .any(|record| matches!(record.body(), Body::Link(_)))
}

fn has_manual(ledger: &Ledger, digit: char, session: &str) -> bool {
    let is_manual = |record: &&Record| match record.body() {
        Body::Link(link) => link.kind() == LinkKind::Manual,
        _ => false,
    };
    of_pair(ledger, digit, session).iter().any(is_manual)
}

/// The withdrawals of the pair.
pub fn voids_of(ledger: &Ledger, digit: char, session: &str) -> Vec<RecordId> {
    let of_pair = of_pair(ledger, digit, session).into_iter();
    let voids = of_pair.filter(|record| matches!(record.body(), Body::Void(_)));
    voids.map(|void| void.id().clone()).collect()
}

/// Those that no link answers.
fn open_voids(ledger: &Ledger, digit: char, session: &str) -> Vec<RecordId> {
    let answered = answered_voids(ledger, digit, session);
    let mut open = voids_of(ledger, digit, session);
    open.retain(|void| !answered.contains(void));
    open
}

/// Whether the pair was withdrawn and nobody linked it again.
pub fn is_withdrawn(ledger: &Ledger, digit: char, session: &str) -> bool {
    !open_voids(ledger, digit, session).is_empty()
}

/// Whether a link of the pair counts.
pub fn is_linked(ledger: &Ledger, digit: char, session: &str) -> bool {
    has_link(ledger, digit, session) && !is_withdrawn(ledger, digit, session)
}

/// The withdrawals of the pair that a link in the ledger answers.
pub fn answered_voids(ledger: &Ledger, digit: char, session: &str) -> BTreeSet<RecordId> {
    let of_pair = of_pair(ledger, digit, session).into_iter();
    let after = of_pair.filter_map(|record| match record.body() {
        Body::Link(link) if link.kind() == LinkKind::Manual => Some(link.after()),
        _ => None,
    });
    after.flatten().cloned().collect()
}
