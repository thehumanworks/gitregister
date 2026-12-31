//! The refs of a plan (ARCHITECTURE section 5.1, step 2): the temporary ones that hold new commits, and the
//! transactions that move the real ones.

use std::collections::BTreeMap;

use register_kernel::names::{self, LEDGER_REF};

use super::{RemoteChange, SessionChange, Word, Written};
use crate::ids::{CommitId, SessionId};

/// One attempt to write to the store. It names the temporary refs, so no two attempts may be equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Run {
    nanoseconds: u64,
    process: u32,
    number: u32,
}

impl Run {
    /// The attempt that `process` starts at this time, in nanoseconds since 1970, as its `number`th.
    pub fn new(nanoseconds: u64, process: u32, number: u32) -> Run {
        Run {
            nanoseconds,
            process,
            number,
        }
    }

    /// When it started, in nanoseconds since 1970.
    pub fn nanoseconds(self) -> u64 {
        self.nanoseconds
    }

    /// Its name, which no other attempt has: the three numbers.
    pub fn name(self) -> String {
        format!("{}-{}-{}", self.nanoseconds, self.process, self.number)
    }

    /// The attempt with this name, when the name is exactly what [`Run::name`] gives.
    pub fn parse(name: &str) -> Option<Run> {
        // The names of the temporary refs have it as one part, and the kernel reads those.
        let run = TempRef::parse(&format!("refs/register/tmp/{name}/ledger"))?.run;
        (run.name() == name).then_some(run)
    }
}

/// A temporary ref.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TempRef {
    pub(super) run: Run,
    /// The session whose new commit it holds, or none for the ledger.
    pub(super) session: Option<SessionId>,
}

impl TempRef {
    /// The name of the ref: numbers, and the word `ledger` or a session ID.
    pub fn name(&self) -> String {
        let Run {
            nanoseconds,
            process,
            number,
        } = self.run;
        let parts = names::TempRef {
            nanoseconds,
            process,
            number,
            session: self.session.as_ref().map(SessionId::as_str),
        };
        // A `SessionId` is always valid, so there always is a name. Git refuses an empty one.
        names::temp_ref(parts).unwrap_or_default()
    }

    /// The ref with this name, when the name is exactly what [`TempRef::name`] gives.
    pub fn parse(name: &str) -> Option<TempRef> {
        let parts = names::parse_temp_ref(name)?;
        let session = match parts.session {
            Some(id) => Some(SessionId::new(id)?),
            None => None,
        };
        let run = Run::new(parts.nanoseconds, parts.process, parts.number);
        Some(TempRef { run, session })
    }

    /// The session whose new commit it holds, or none for the ledger.
    pub fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// The attempt that made it.
    pub fn run(&self) -> Run {
        self.run
    }
}

/// The refs that a plan is about, as they are in the store.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Refs {
    /// The commit of the ledger.
    pub ledger: Option<CommitId>,
    /// The commit that the store keeps as the ledger of the remote that the plan is about.
    pub remote: Option<CommitId>,
    /// The commits that the store keeps for the sessions of remotes, by the name of the ref. Those that the plan is not about
    /// are not looked at.
    pub remote_sessions: BTreeMap<String, CommitId>,
    /// The commit of each session that has one. Sessions that the plan does not change are not looked at.
    pub sessions: BTreeMap<SessionId, CommitId>,
}

/// The refs that a transaction moves.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Moves {
    /// The new ledger, when it moves.
    pub ledger: Option<CommitId>,
    /// Whether the ref for the ledger of a remote moves.
    pub remote: bool,
    /// How many refs for the sessions of remotes move.
    pub remote_sessions: usize,
    /// Each session that changes with its new commit, or none when its ref is deleted.
    pub sessions: BTreeMap<SessionId, Option<CommitId>>,
}

/// What is left to do once the objects are in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Everything that the plan asks for is there already.
    Nothing,
    /// The store is not as it was when the plan was computed.
    Moved,
    /// One or two calls of `git update-ref --stdin`, and what they move together.
    Transaction {
        /// When present, this must commit before Git receives `input`.
        first: Option<Vec<u8>>,
        /// The last transaction. Only this one can delete the temporary refs.
        input: Vec<u8>,
        moves: Moves,
    },
}

/// What a plan wants of the ref of a session.
struct Step<'a> {
    id: &'a SessionId,
    change: &'a SessionChange<'a>,
    /// Where the ref is to point, or none when it is to be deleted.
    new: Option<&'a CommitId>,
    /// Whether it is like that already.
    is_done: bool,
}

impl Written<'_> {
    /// What to do with the refs, given how they are now.
    pub fn decide(&self, current: &Refs) -> Decision {
        let of_sessions: BTreeMap<&SessionId, &CommitId> = self.session_commits().collect();
        let sessions = self.plan.sessions.iter();
        let sessions: Vec<Step<'_>> = sessions
            .map(|(id, change)| {
                let new = of_sessions.get(id).copied();
                let is_done = current.sessions.get(id) == new;
                Step {
                    id,
                    change,
                    new,
                    is_done,
                }
            })
            .collect();
        // None too when that ref is as the plan wants it.
        let remote = self.plan.remote.as_ref();
        let remote = remote.filter(|change| current.remote != change.new);
        let kept: Vec<&RemoteChange> = self
            .plan
            .remote_sessions
            .values()
            .filter(|change| current.remote_sessions.get(&change.name) != change.new.as_ref())
            .collect();
        let has_remote = remote.is_some() || !kept.is_empty();
        if self.added.is_empty() && !has_remote && sessions.iter().all(|step| step.is_done) {
            return Decision::Nothing;
        }
        let is_as_planned = |step: &Step<'_>| {
            step.is_done || current.sessions.get(step.id) == step.change.old.as_ref()
        };
        let has_moved = current.ledger.as_ref() != self.plan.base()
            || remote.is_some_and(|change| current.remote != change.old)
            || kept
                .iter()
                .any(|change| current.remote_sessions.get(&change.name) != change.old.as_ref());
        if has_moved || !sessions.iter().all(is_as_planned) {
            return Decision::Moved;
        }

        let ledger = if self.added.is_empty() {
            None
        } else {
            // Without a commit of its own the plan takes the merged ledger as it is.
            self.ledger_commit().or(self.plan.merged())
        };
        let mut transaction = Transaction::new();
        // D72. Git moves a transaction's refs in no promised order. Give every
        // new snapshot its ref before adding the entry that promises it.
        let captures = ledger.is_some()
            && self.plan.word() == Word::Records.as_str()
            && sessions
                .iter()
                .any(|step| !step.is_done && step.new.is_some());
        let remote_changes = || remote.into_iter().chain(kept.iter().copied());
        let first = match ledger {
            Some(new) if captures => {
                let mut first = Transaction::new();
                first.verify(LEDGER_REF, self.plan.base());
                for step in &sessions {
                    if !step.is_done && step.new.is_some() {
                        first.change(&step.change.name, step.new, step.change.old.as_ref());
                    }
                }
                transaction.change(LEDGER_REF, Some(new), self.plan.base());
                Some(first.finish())
            }
            // D78. A merge takes content away. Its tombstone has to be in
            // the ledger before any local or remote session ref can lose it.
            Some(new)
                if self.plan.merged().is_some()
                    && (!kept.is_empty() || sessions.iter().any(|step| !step.is_done)) =>
            {
                let mut first = Transaction::new();
                first.change(LEDGER_REF, Some(new), self.plan.base());
                for change in remote_changes() {
                    first.verify(&change.name, change.old.as_ref());
                }
                for step in &sessions {
                    first.verify(&step.change.name, current.sessions.get(step.id));
                }
                transaction.verify(LEDGER_REF, Some(new));
                Some(first.finish())
            }
            Some(new) => {
                transaction.change(LEDGER_REF, Some(new), self.plan.base());
                None
            }
            None => {
                // The rest was planned from this ledger, so it must still be there.
                transaction.verify(LEDGER_REF, self.plan.base());
                None
            }
        };
        for change in remote_changes() {
            transaction.change(&change.name, change.new.as_ref(), change.old.as_ref());
        }
        for step in &sessions {
            let name = &step.change.name;
            if step.is_done || (captures && step.new.is_some()) {
                // Someone can have changed the session even between the two transactions.
                transaction.verify(name, step.new);
            } else {
                transaction.change(name, step.new, step.change.old.as_ref());
            }
        }
        for (place, id) in &self.commits {
            transaction.change(&place.name(), None, Some(id));
        }
        let moving = sessions.into_iter().filter(|step| !step.is_done);
        Decision::Transaction {
            first,
            input: transaction.finish(),
            moves: Moves {
                ledger: ledger.cloned(),
                remote: remote.is_some(),
                remote_sessions: kept.len(),
                sessions: moving
                    .map(|step| (step.id.clone(), step.new.cloned()))
                    .collect(),
            },
        }
    }

    /// Updates the expected refs after the first of two transactions has
    /// committed. A failure of the second is compared with this state.
    pub fn after_first(&self, current: &mut Refs, moves: &Moves) {
        if self.plan.merged().is_some() {
            current.ledger.clone_from(&moves.ledger);
        } else {
            for (session, commit) in &moves.sessions {
                if let Some(commit) = commit {
                    current.sessions.insert(session.clone(), commit.clone());
                }
            }
        }
    }

    /// The new commit of each session that got one.
    pub fn session_commits(&self) -> impl Iterator<Item = (&SessionId, &CommitId)> {
        let commits = self.commits.iter();
        commits.filter_map(|(place, id)| Some((place.session.as_ref()?, id)))
    }

    /// The input of `git update-ref --stdin` that deletes the temporary refs and does nothing else, or none when there
    /// is no temporary ref.
    pub fn discard(&self) -> Option<Vec<u8>> {
        delete_temporary(&self.commits)
    }
}

/// The input of `git update-ref --stdin` that deletes these temporary refs, each only while it has this commit. None
/// when there are none.
pub fn delete_temporary(refs: &[(TempRef, CommitId)]) -> Option<Vec<u8>> {
    let mut transaction = Transaction::new();
    for (place, id) in refs {
        transaction.change(&place.name(), None, Some(id));
    }
    (!refs.is_empty()).then(|| transaction.finish())
}

/// The text of a transaction. It starts and commits explicitly, so that Git drops one that breaks off.
struct Transaction(String);

impl Transaction {
    fn new() -> Transaction {
        Transaction("start\n".to_string())
    }

    /// Moves a ref from `old` to `new`, where none is a ref that does not exist.
    fn change(&mut self, name: &str, new: Option<&CommitId>, old: Option<&CommitId>) {
        let line = match (new, old) {
            (Some(new), Some(old)) => format!("update {name} {} {}\n", new.as_str(), old.as_str()),
            (Some(new), None) => format!("create {name} {}\n", new.as_str()),
            // Anybody who has access to the store can make a symbolic ref of this name. Without the option Git deletes
            // what it stands for, be it the ledger.
            (None, Some(old)) => {
                format!("option no-deref\ndelete {name} {}\n", old.as_str())
            }
            (None, None) => format!("verify {name}\n"),
        };
        self.0.push_str(&line);
    }

    /// Refuses the transaction unless a ref is at `old`.
    fn verify(&mut self, name: &str, old: Option<&CommitId>) {
        let line = match old {
            Some(old) => format!("verify {name} {}\n", old.as_str()),
            None => format!("verify {name}\n"),
        };
        self.0.push_str(&line);
    }

    fn finish(mut self) -> Vec<u8> {
        self.0.push_str("commit\n");
        self.0.into_bytes()
    }
}
