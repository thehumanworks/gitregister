//! The programs: `sync`, `sync --accept` and `sync --restore`, one step of the model at a time. Every decision is one of the
//! product's own functions; what is here is the order of the steps and what each of them reads and writes.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionId, SnapshotId};
use register_core::ledger::Ledger;
use register_core::sync::commits::{Standing, commits_to_ask};
use register_core::sync::receive::{Decision, Facts, Last, decide, is_as_left};
use register_core::sync::{
    Back, Cleanup, Input, Level, Push, Selection, SessionPush, Snapshots, States, Tree, Trees,
    Visit, after, barred, local_cleanup, put_back, select, session_push, sessions_to_read,
    sessions_to_visit, whole,
};

use super::world::{SESSIONS, World, parsed};
use crate::world::key;

/// What a person asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Sync,
    Accept,
    Restore,
}

/// Which step a program has done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    Idle,
    /// It starts, or starts again.
    Over,
    Looked,
    Merged,
    Trusted,
    /// The look before the push of the ledger let it through.
    Open,
    Pushed,
    Took,
    /// Step 7.
    Refs,
    /// The look before the push of the ref of this session let it through.
    RefOpen(&'static str),
    /// `--restore` has a ledger to put back.
    Back,
    BackOpen,
    BackRefs,
}

/// What the look at the gate found: what the user wanted then, and what was accepted last.
#[derive(Debug, Clone)]
pub struct Gate {
    pub level: Level,
    pub states: States,
    pub newest: Option<CommitId>,
}

/// One program.
#[derive(Debug, Clone)]
pub struct Run {
    pub home: usize,
    pub at: At,
    /// What was asked for, and what this pass does.
    pub command: Command,
    how: Command,
    /// The ledger commit that the look saw, and the one that the remote has after the push of this run.
    pub seen: Option<CommitId>,
    pub now: Option<CommitId>,
    pub refs: Snapshots,
    pub heads: BTreeSet<CommitId>,
    pub level: Level,
    pub states: States,
    /// The ledger of the clone after the merge.
    pub own: Ledger,
    pub local: BTreeSet<CommitId>,
    pub away: BTreeSet<CommitId>,
    known: (Option<CommitId>, Option<CommitId>),
    pub selection: Selection,
    /// The ledger that the remote has, or gets from this run.
    next: Ledger,
    there: Trees,
    twice: bool,
    back: Back,
    pub gate: Option<Gate>,
}

/// What a step did, as far as a promise is about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Did {
    /// Nothing: it waits for the lock, or there is no program.
    Nothing,
    Step,
    /// It pushed the ledger with what it selected.
    PushedLedger,
    /// It pushed the ref of a session.
    PushedRef(&'static str),
    /// It put the ledger back.
    PutLedgerBack,
    /// It put the ref of a session back.
    PutRefBack(&'static str),
    /// It stopped at a replaced or missing history.
    Refused,
    /// It had done all steps.
    Done,
}

impl Run {
    pub fn idle(home: usize) -> Run {
        Run {
            home,
            at: At::Idle,
            command: Command::Sync,
            how: Command::Sync,
            seen: None,
            now: None,
            refs: Snapshots::new(),
            heads: BTreeSet::new(),
            level: Level::None,
            states: States::new(),
            own: Ledger::new(),
            local: BTreeSet::new(),
            away: BTreeSet::new(),
            known: (None, None),
            selection: Selection::default(),
            next: Ledger::new(),
            there: Trees::new(),
            twice: false,
            back: Back::Nothing,
            gate: None,
        }
    }

    /// Whether it holds the lock of the store between its steps.
    pub fn has_lock(&self) -> bool {
        matches!(self.at, At::Merged | At::Took)
    }

    /// Whether this pass takes a replaced or missing history as the new start.
    pub fn is_accepting(&self) -> bool {
        self.how == Command::Accept
    }

    fn start_over(&mut self, how: Command) {
        (self.at, self.how, self.gate) = (At::Over, how, None);
    }

    /// What Git says about the commits that the selection asks for.
    fn answers(&self, own: &Ledger, remote: &Ledger) -> BTreeMap<CommitId, Standing> {
        let standing = |commit: &CommitId| match () {
            () if self.heads.contains(commit) => Standing::Published,
            () if self.local.contains(commit) => Standing::Local,
            () if self.away.contains(commit) => Standing::Elsewhere,
            () => Standing::Other,
        };
        let asked = commits_to_ask(own, remote, &self.states).into_iter();
        asked
            .map(|commit| (commit.clone(), standing(&commit)))
            .collect()
    }

    /// Steps 5 and 7, as far as they decide: what is selected, and what the refs of the sessions on the remote are for this
    /// clone.
    fn chooses(&mut self, captured: &Snapshots, remote: &Ledger) {
        let ours: BTreeSet<SessionId> = captured.keys().cloned().collect();
        let read = sessions_to_read(&self.own, &ours, self.level);
        let refs = self.refs.iter();
        let tree = |id: &SessionId, held: &BTreeSet<SnapshotId>| match read.contains(id) {
            true => Tree::Holds(held.clone()),
            false => Tree::Unread,
        };
        self.there = refs
            .map(|(id, held)| (id.clone(), tree(id, held)))
            .collect();
        self.selection = select(&Input {
            local: &self.own,
            remote,
            level: self.level,
            states: &self.states,
            commits: &self.answers(&self.own, remote),
            here: captured,
            there: &self.there,
        });
        self.next = after(remote, &self.own, &self.selection).unwrap();
    }

    /// Step 7: what is still to do with the refs of sessions, and whether the ledger has to be looked at once more before.
    fn pushes(&self) -> (Vec<(&'static str, Push)>, bool) {
        if self.level == Level::None {
            return (Vec::new(), false);
        }
        let held = |tree: &Tree| match tree {
            Tree::Holds(held) => Some(held.clone()),
            _ => None,
        };
        let refs = self.there.iter().filter(|(_, tree)| **tree != Tree::Unread);
        let refs = refs.map(|(id, tree)| (id.clone(), held(tree))).collect();
        let visited = sessions_to_visit(&Visit {
            ledger: &self.next,
            known: &self.own,
            selection: &self.selection,
            refs: &refs,
        });
        let mut looks = false;
        let pushes = visited.iter().map(|session| {
            let of_session = self.selection.snapshots.iter();
            let of_session = of_session.filter(|one| one.session == *session);
            let push = session_push(&SessionPush {
                session,
                ledger: &self.next,
                known: &self.own,
                tree: self.there.get(session.id()).unwrap_or(&Tree::Absent),
                selected: &of_session.map(|one| one.snapshot.clone()).collect(),
                not_moved: self.twice,
            });
            looks |= push == Push::LookAgain;
            let name = SESSIONS.into_iter().find(|name| *name == session.as_str());
            (name.unwrap(), push)
        });
        let pushes: Vec<_> = pushes.collect();
        let changes = pushes.into_iter().filter(|(_, push)| match push {
            Push::Write { .. } | Push::Delete => true,
            Push::Nothing | Push::LookAgain | Push::Leave(_) => false,
        });
        (changes.collect(), looks)
    }
}

impl World {
    /// Starts a command in an idle program. The merge that was cut short comes first, and then the look.
    pub fn begin(&mut self, run: usize, command: Command) {
        self.trace.push(format!("program {run} begins {command:?}"));
        let home = self.runs[run].home;
        self.runs[run] = Run {
            command,
            how: command,
            at: At::Over,
            ..Run::idle(home)
        };
    }

    /// What a run would know that began now and had nothing to merge.
    fn fresh(&self, home: usize) -> Run {
        let clone = &self.clones[home];
        let mut run = Run {
            seen: self.hub.ledger.clone(),
            now: self.hub.ledger.clone(),
            refs: self.hub.refs.clone(),
            heads: self.hub.heads.clone(),
            level: clone.level,
            states: clone.states.clone(),
            own: clone.own.clone(),
            local: clone.local.clone(),
            away: clone.away.clone(),
            ..Run::idle(home)
        };
        run.chooses(&clone.captured, &self.tree(self.hub.ledger.as_ref()));
        run
    }

    /// Whether a sync of this clone would change nothing.
    pub fn is_at_rest(&self, home: usize) -> bool {
        let (clone, there) = (&self.clones[home], &self.hub.ledger);
        if clone.kept != *there || clone.file != *there {
            return false;
        }
        let run = self.fresh(home);
        let all = self.tree(there.as_ref());
        let is_merged = clone.own.extends(&all) == Ok(());
        is_merged && run.selection.records.is_empty() && run.pushes() == (Vec::new(), false)
    }

    /// Whether this program comes to its end now, while the world is as it saw it. Of a clone with two programs that is not said:
    /// the other one can have been ended between its writes to the two notes about the ledger.
    pub fn is_finishing(&self, run: usize) -> bool {
        let (it, clone) = (&self.runs[run], &self.clones[self.runs[run].home]);
        let others = self
            .runs
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != run);
        let mut others = others.map(|(_, other)| other);
        it.at == At::Refs
            && it.pushes() == (Vec::new(), false)
            && self.hub.ledger == it.now
            && self.hub.refs == it.refs
            && self.hub.heads == it.heads
            && (clone.level, &clone.states, &clone.own) == (it.level, &it.states, &it.own)
            && (&clone.local, &clone.away) == (&it.local, &it.away)
            && others.all(|other| other.home != it.home)
    }

    /// Whether what the selection was made from is something else by now.
    fn has_changed(&self, run: &Run) -> bool {
        let clone = &self.clones[run.home];
        (clone.level, &clone.states, &clone.own) != (run.level, &run.states, &run.own)
    }

    fn look_at_gate(&self, run: &Run) -> Gate {
        let clone = &self.clones[run.home];
        Gate {
            level: clone.level,
            states: clone.states.clone(),
            newest: self.newest(run.home),
        }
    }

    /// The refs of sessions that this program of a `--restore` can put back.
    pub fn goes_back(&self, run: &Run) -> Vec<&'static str> {
        if run.level != Level::All {
            return Vec::new();
        }
        let there = self.tree(run.now.as_ref());
        let own = run.own.merge(&there).unwrap();
        let kept = self.clones[run.home].refs.iter();
        let lost = kept.filter(|(id, _)| !run.refs.contains_key(*id));
        let lost: Snapshots = lost.map(|(id, held)| (id.clone(), held.clone())).collect();
        let selection = select(&Input {
            local: &own,
            remote: &there,
            level: run.level,
            states: &run.states,
            commits: &run.answers(&own, &there),
            here: &lost,
            there: &Trees::new(),
        });
        let trees = lost
            .iter()
            .map(|(id, held)| (id.clone(), Tree::Holds(held.clone())));
        let back = whole(&trees.collect(), &there, &selection);
        let goes = SESSIONS
            .into_iter()
            .filter(|one| back.contains(key(one).id()));
        goes.collect()
    }

    /// One step of a program.
    pub fn step(&mut self, number: usize) -> Did {
        let mut run = self.runs[number].clone();
        let before = run.at;
        let did = self.moves(number, &mut run);
        if did != Did::Nothing {
            let text = format!("program {number}: {before:?} to {:?}, {did:?}", run.at);
            self.trace.push(text);
            self.runs[number] = run;
        }
        did
    }

    fn moves(&mut self, number: usize, run: &mut Run) -> Did {
        let home = run.home;
        let is_locked = self.is_locked(number);
        match run.at {
            At::Idle => return Did::Nothing,
            // EndMerge: from the store alone, with the lock.
            At::Over if self.is_cut(home) => {
                if is_locked {
                    return Did::Nothing;
                }
                let copy = self.tree(self.clones[home].kept.as_ref());
                let own = &mut self.clones[home].own;
                *own = own.merge(&copy).unwrap();
            }
            At::Over => self.looks(run),
            At::Looked => return self.merges(run, is_locked),
            At::Merged => {
                self.clones[home].file = run.seen.clone();
                run.at = At::Trusted;
            }
            At::Trusted => return self.selects(run),
            At::Open => {
                if self.hub.ledger != run.seen {
                    run.start_over(Command::Sync);
                    return Did::Step;
                }
                let commit = self.make(run.seen.iter().cloned().collect(), run.next.clone());
                self.hub.ledger = Some(commit.clone());
                (run.at, run.now) = (At::Pushed, Some(commit));
                return Did::PushedLedger;
            }
            At::Pushed => {
                if is_locked {
                    return Did::Nothing;
                }
                let clone = &mut self.clones[home];
                let file = parsed(clone.file.as_ref());
                run.at = match is_as_left(run.seen.as_ref(), file.as_ref(), clone.kept.as_ref()) {
                    true => {
                        clone.own = clone.own.merge(&run.next).unwrap();
                        clone.kept = run.now.clone();
                        At::Took
                    }
                    false => At::Refs,
                };
            }
            At::Took => {
                self.clones[home].file = run.now.clone();
                run.at = At::Refs;
            }
            At::Refs => return self.gates_ref(run),
            At::RefOpen(session) => return self.pushes_ref(run, session),
            At::Back => {
                if is_locked {
                    return Did::Nothing;
                }
                let clone = &self.clones[home];
                let known = (clone.file.clone(), clone.kept.clone());
                if self.has_changed(run) || known != run.known {
                    run.start_over(Command::Restore);
                } else {
                    (run.at, run.gate) = (At::BackOpen, Some(self.look_at_gate(run)));
                }
            }
            At::BackOpen => return self.puts_ledger_back(run),
            At::BackRefs => return self.puts_ref_back(run),
        }
        Did::Step
    }

    /// Step 1.
    fn looks(&self, run: &mut Run) {
        let clone = &self.clones[run.home];
        *run = Run {
            at: At::Looked,
            command: run.command,
            how: run.how,
            seen: self.hub.ledger.clone(),
            now: self.hub.ledger.clone(),
            heads: self.hub.heads.clone(),
            level: clone.level,
            states: clone.states.clone(),
            known: (clone.file.clone(), clone.kept.clone()),
            refs: self.hub.refs.clone(),
            ..Run::idle(run.home)
        };
    }

    /// What `--restore` does with the ledger that this program saw.
    fn back(&self, run: &Run) -> Back {
        if run.how != Command::Restore {
            return Back::Nothing;
        }
        let last = self.last(run.home);
        let continues = self.descends(run.seen.as_ref(), last.commit());
        put_back(&last, run.seen.as_ref(), continues)
    }

    /// Steps 2 to 4 but for the file `trusted`.
    fn merges(&mut self, run: &mut Run, is_locked: bool) -> Did {
        let home = run.home;
        let back = self.back(run);
        if is_locked && !matches!(back, Back::Whole(_)) {
            return Did::Nothing;
        }
        if self.is_old(run) {
            run.start_over(run.how);
            return Did::Step;
        }
        let clone = &self.clones[home];
        (run.local, run.away) = (clone.local.clone(), clone.away.clone());
        let last = self.last(home);
        if let Back::Whole(last) | Back::Join { last, .. } = &back {
            let lost = self.tree(Some(last));
            run.own = clone.own.clone();
            let is_barred = !barred(&lost, &clone.own, &run.states).is_empty();
            run.at = match run.level == Level::None || is_barred {
                true => At::Idle,
                false => At::Back,
            };
            run.back = back;
            return Did::Step;
        }
        match self.decides(run, &last) {
            Decision::Merge | Decision::Unchanged | Decision::NoLedger => {}
            Decision::Replaced | Decision::Missing => {
                run.at = At::Idle;
                return Did::Refused;
            }
            Decision::Invalid => unreachable!("every ledger here is valid"),
        }
        let theirs = self.tree(run.seen.as_ref());
        let clone = &mut self.clones[home];
        clone.own = clone.own.merge(&theirs).unwrap();
        clone.kept = run.seen.clone();
        // Nothing is scrubbed or purged here, so a merge takes no transcript away.
        let refs = clone.captured.iter().chain(&clone.refs);
        let refs = refs
            .map(|(id, held)| (id.clone(), Tree::Holds(held.clone())))
            .collect();
        let cleaned = local_cleanup(&clone.own, &refs);
        assert!(cleaned.values().all(|one| *one == Cleanup::Keep));
        (run.at, run.own) = (At::Merged, clone.own.clone());
        Did::Step
    }

    /// Whether another program of the clone accepted something since the look, or the fetch by name would bring another commit.
    fn is_old(&self, run: &Run) -> bool {
        let clone = &self.clones[run.home];
        let is_fetched = run.seen.is_some() && run.seen != clone.kept;
        (&clone.file, &clone.kept) != (&run.known.0, &run.known.1)
            || (is_fetched && self.hub.ledger != run.seen)
    }

    fn decides(&self, run: &Run, last: &Last) -> Decision {
        decide(&Facts {
            last,
            seen: run.seen.as_ref(),
            continues: last.commit().is_some() && self.descends(run.seen.as_ref(), last.commit()),
            is_valid: true,
            accept: run.how == Command::Accept,
        })
    }

    /// Step 5 and the look before the push of step 6.
    fn selects(&mut self, run: &mut Run) -> Did {
        // The refs are from a later answer than the ledger here, which can see more: a transcript whose entry this run has not
        // seen.
        run.refs = self.hub.refs.clone();
        if run.level == Level::None {
            run.at = At::Idle;
            return Did::Done;
        }
        let there = self.tree(run.seen.as_ref());
        let clone = &mut self.clones[run.home];
        run.chooses(&clone.captured, &there);
        if run.level == Level::All {
            // The store keeps what it read and could check.
            for (id, tree) in &run.there {
                let session = SESSIONS
                    .into_iter()
                    .find(|one| key(one).id() == id)
                    .unwrap();
                match tree {
                    Tree::Holds(held)
                        if held.is_subset(&super::world::described(&run.own, session)) =>
                    {
                        clone.refs.insert(id.clone(), held.clone());
                    }
                    _ => {}
                }
            }
        }
        if run.selection.records.is_empty() {
            run.at = At::Refs;
        } else if self.has_changed(run) {
            run.start_over(Command::Sync);
        } else {
            (run.at, run.gate) = (At::Open, Some(self.look_at_gate(run)));
        }
        Did::Step
    }

    /// The look before the push of the ref of one session, or the end.
    fn gates_ref(&mut self, run: &mut Run) -> Did {
        let (pushes, looks) = run.pushes();
        if looks {
            match self.hub.ledger == run.now {
                true => run.twice = true,
                false => run.start_over(Command::Sync),
            }
            return Did::Step;
        }
        let Some((session, _)) = pushes.first() else {
            if run.command == Command::Restore && !self.goes_back(run).is_empty() {
                run.at = At::BackRefs;
                return Did::Step;
            }
            run.at = At::Idle;
            return Did::Done;
        };
        if self.has_changed(run) {
            run.start_over(Command::Sync);
        } else {
            (run.at, run.gate) = (At::RefOpen(session), Some(self.look_at_gate(run)));
        }
        Did::Step
    }

    fn pushes_ref(&mut self, run: &mut Run, session: &'static str) -> Did {
        let id = key(session).id().clone();
        if self.hub.refs.get(&id) != run.refs.get(&id) {
            run.start_over(Command::Sync);
            return Did::Step;
        }
        let (pushes, _) = run.pushes();
        let push = pushes.into_iter().find(|(one, _)| *one == session);
        let stood = &mut self.clones[run.home].refs;
        if let Some((_, Push::Write { snapshots, .. })) = push {
            let held: BTreeSet<SnapshotId> = snapshots.into_iter().collect();
            for refs in [&mut self.hub.refs, &mut run.refs, stood] {
                refs.insert(id.clone(), held.clone());
            }
            run.there.insert(id, Tree::Holds(held));
        } else {
            for refs in [&mut self.hub.refs, &mut run.refs, stood] {
                refs.remove(&id);
            }
            run.there.remove(&id);
        }
        run.at = At::Refs;
        Did::PushedRef(session)
    }

    fn puts_ledger_back(&mut self, run: &mut Run) -> Did {
        if self.hub.ledger != run.seen {
            run.start_over(Command::Restore);
            return Did::Step;
        }
        let commit = match run.back.clone() {
            Back::Whole(last) => last,
            Back::Join { theirs, last } => {
                let both = self.tree(Some(&theirs));
                let both = both.merge(&self.tree(Some(&last))).unwrap();
                self.make(vec![theirs, last], both)
            }
            Back::Nothing | Back::Unknown | Back::IsThere => unreachable!("nothing goes back"),
        };
        self.hub.ledger = Some(commit.clone());
        (run.seen, run.now, run.at) = (Some(commit.clone()), Some(commit), At::BackRefs);
        Did::PutLedgerBack
    }

    fn puts_ref_back(&mut self, run: &mut Run) -> Did {
        let Some(session) = self.goes_back(run).first().copied() else {
            run.start_over(Command::Sync);
            return Did::Step;
        };
        if self.has_changed(run) {
            run.start_over(run.how);
            return Did::Step;
        }
        run.gate = Some(self.look_at_gate(run));
        let id = key(session).id().clone();
        let held = self.clones[run.home].refs[&id].clone();
        run.refs.insert(id.clone(), held.clone());
        if self.hub.refs.contains_key(&id) {
            return Did::Step;
        }
        self.hub.refs.insert(id, held);
        Did::PutRefBack(session)
    }

    /// Ends a program between two of its steps. One that has the lock and could merge can also end between the two transactions of
    /// that: the copy of the remote's ledger moved, and the ledger of the clone did not.
    pub fn cut(&mut self, number: usize) -> bool {
        let run = self.runs[number].clone();
        if run.at == At::Idle {
            return false;
        }
        let is_fetched = run.seen.is_some() && run.seen != self.clones[run.home].kept;
        if run.at == At::Looked
            && is_fetched
            && !self.is_locked(number)
            && !self.is_old(&run)
            && !matches!(self.back(&run), Back::Whole(_) | Back::Join { .. })
            && self.decides(&run, &self.last(run.home)) == Decision::Merge
        {
            self.clones[run.home].kept = run.seen.clone();
            self.trace
                .push(format!("program {number} ends in its merge"));
        }
        self.trace
            .push(format!("program {number} ends at {:?}", run.at));
        self.runs[number] = Run::idle(run.home);
        true
    }
}
