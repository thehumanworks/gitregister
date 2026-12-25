//! The receiving half of `fetch` and `sync`, steps 1 to 4 of ARCHITECTURE section 5.5: look at the ledger of a remote,
//! fetch it into the store, check it against the one that was accepted before, and merge it into the ledger of this clone.
//!
//! The lock of the store is held from the fetch to the last change, and not during a look. The refs move in one
//! transaction, and `trusted` is written after it. So a run that ends between the two leaves the ref of the remote at a
//! commit that `trusted` does not have yet, and the next one does the rest.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Ledger, TreeProblem};
use register_core::plan::{StorePlan, Word};
use register_core::session_tree::SessionTreeProblem;
use register_core::sync::receive::{Decision, Facts, Last, decide};
use register_core::sync::transport::{Ask, Remote, RemoteRef, Seen, shown_url};
use register_core::sync::{
    Arrived, Cleanup, Places, Reason, RemoteError, Tree, Trusted, arrived, cut_words, kept_older,
    local_cleanup, new_conflicts, removed_by_tombstones, to_look_at, words,
};
use register_core::verify::Fault;
use register_host::transport::{Fetched, Transport, TransportError, Wanted, Words};
use register_host::{
    Applied, Damage, Earlier, HostError, Layout, Limits, Locked, SessionManifests, Store,
    StoreError,
};

use super::state::{Files, Name};
use crate::advice;
use crate::machine::Machine;
use crate::place::{open, wait_for_lock_of_store};
use crate::words::digits;

/// How often a remote is looked at when it moves between a look and the fetch.
const LOOKS: usize = 5;

/// How often the merge is planned, when other writers without a lock move the ledger meanwhile.
const TRIES: usize = 3;

/// How the receiving half ended for a remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Something came, or what came before was completed.
    Merged,
    /// The remote has the ledger that was accepted before.
    Unchanged,
    /// The remote has no ledger yet.
    NoLedger,
    /// Its ledger does not continue the accepted one, or it cannot be told which one that was.
    Replaced,
    /// The accepted ledger is gone from it.
    Missing,
    /// Its ledger breaks a rule of the format, or dropped or changed a record.
    Invalid,
    /// The store could not be given all of it, or not be written.
    Incomplete,
    /// It gave no answer.
    Unreachable,
    /// A setting makes it unsafe or impossible to ask it.
    Unfit,
    /// Another command has the lock of the store.
    Busy,
}

impl Outcome {
    /// The word for it in every output (FORMATS section 8, `fetch`).
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Merged => "merged",
            Outcome::Unchanged => "unchanged",
            Outcome::NoLedger => "no ledger",
            Outcome::Replaced => "replaced",
            Outcome::Missing => "missing",
            Outcome::Invalid => "invalid",
            Outcome::Incomplete => "incomplete",
            Outcome::Unreachable => "unreachable",
            Outcome::Unfit => "unfit",
            Outcome::Busy => "busy",
        }
    }
}

/// What a command asks of the receiving half.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// Whether the user takes a replaced or missing history as the new start.
    pub accept: bool,
    /// Whether the look asks for the branches and tags of the remote too.
    pub with_heads: bool,
    /// What a ledger may have.
    pub limits: Limits,
    /// The name that this program was called by.
    pub program: &'a str,
}

/// What came of it for one remote.
#[derive(Debug, Clone)]
pub struct Received {
    pub remote: RemoteName,
    pub outcome: Outcome,
    /// What the last look saw. Nothing, when there was no answer.
    pub seen: Seen,
    /// What was merged. None for a remote without a ledger and for one that was not done.
    pub merge: Option<Merge>,
    /// Why it was not done, in a sentence that ends with what to do.
    pub problem: Option<String>,
    /// What the remote or Git said about that, as much as is stored of it. It comes from outside: it is escaped when it is
    /// shown.
    pub words: Option<String>,
}

/// A merge of the ledger of a remote.
#[derive(Debug, Clone)]
pub struct Merge {
    /// The ledger of the remote.
    pub theirs: Ledger,
    /// The ledger of this clone, which has all of it now.
    pub merged: Ledger,
    /// What this clone did not have.
    pub arrived: Arrived,
    /// How many snapshots here were removed for a tombstone.
    pub removed_here: usize,
    /// How many snapshots here an entry among what arrived replaced. They are kept.
    pub kept_older: usize,
    /// The snapshots for which there are entries now that disagree.
    pub conflicts: Vec<(SessionKey, SnapshotId)>,
}

impl Received {
    /// The commit of the ledger on the remote.
    pub fn ledger(&self) -> Option<&CommitId> {
        self.seen.at(&RemoteRef::ledger())
    }

    /// Whether the remote was done.
    pub fn is_done(&self) -> bool {
        self.problem.is_none()
    }
}

/// Why a remote is not done.
struct Stop {
    outcome: Outcome,
    /// What is remembered about it, when the reason stays until somebody acts.
    reason: Option<Reason>,
    problem: String,
    /// What the remote or Git said, or the sentence in the place of it.
    words: Option<String>,
    /// Whether `words` is that sentence. The problem ends with it then.
    is_held: bool,
}

impl Stop {
    /// A stop that is over when the command is run again.
    fn for_now(outcome: Outcome, problem: String) -> Stop {
        Stop {
            outcome,
            reason: None,
            problem,
            words: None,
            is_held: false,
        }
    }

    fn remembered(outcome: Outcome, reason: Reason, problem: String) -> Stop {
        Stop {
            reason: Some(reason),
            ..Stop::for_now(outcome, problem)
        }
    }
}

/// What this clone knows of the ledger of a remote.
#[derive(Clone, PartialEq, Eq)]
struct Known {
    /// The bytes of the state file `trusted`.
    file: Option<Vec<u8>>,
    /// The commit that the store keeps.
    kept: Option<CommitId>,
}

impl Known {
    fn last(&self) -> Last {
        let file = self.file.as_deref().map(Trusted::parse);
        Last::find(file, self.kept.as_ref())
    }
}

/// Receives from one remote. The store is there. What went wrong is in the answer, so that the other remotes go on.
pub fn receive(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    asked: &Asked<'_>,
) -> Received {
    let mut seen = Seen::default();
    let ended = match Files::find(machine, layout, remote) {
        Ok(files) => {
            let run = Run {
                layout,
                remote,
                files,
                asked,
            };
            run.receive(machine, &mut seen)
        }
        Err(error) => {
            let problem = advice::of_host(&error, asked.program);
            Err(Stop::for_now(Outcome::Incomplete, problem))
        }
    };
    let (outcome, merge, problem, words) = match ended {
        Ok((outcome, merge)) => (outcome, merge, None, None),
        Err(stop) => {
            let words = stop.words.filter(|_| !stop.is_held);
            let words = words.map(|words| cut_words(&words).to_string());
            (stop.outcome, None, Some(stop.problem), words)
        }
    };
    Received {
        remote: remote.clone(),
        outcome,
        seen,
        merge,
        problem,
        words,
    }
}

type Done = (Outcome, Option<Merge>);

struct Run<'a> {
    layout: &'a Layout,
    remote: &'a RemoteName,
    files: Files,
    asked: &'a Asked<'a>,
}

impl Run<'_> {
    fn receive<M: Machine>(&self, machine: &mut M, seen: &mut Seen) -> Result<Done, Stop> {
        if let Some(path) = self.files.of_other() {
            // That another remote has that name is said by the look at the settings.
            let place = Transport::new(machine, self.layout).remote(self.remote);
            place.map_err(|error| self.of_transport(error))?;
            let problem = advice::of_other_name(path, self.remote.as_str());
            return Err(Stop::for_now(Outcome::Incomplete, problem));
        }
        let link = self.files.link(machine);
        if let Some(link) = link.map_err(|error| self.of_host(error))? {
            let problem = advice::of_link(&link);
            return Err(Stop::for_now(Outcome::Incomplete, problem));
        }
        let mut asks = vec![Ask::Ref(RemoteRef::ledger())];
        asks.extend(self.asked.with_heads.then_some(Ask::Heads));
        let path = self.layout.lock();
        for _ in 0..LOOKS {
            let before = self.known(machine)?;
            let looked = Transport::new(machine, self.layout).look(self.remote, &asks);
            *seen = looked.map_err(|error| self.of_transport(error))?;
            let ledger = seen.at(&RemoteRef::ledger());
            let lock = wait_for_lock_of_store(machine, self.layout);
            let Some(lock) = lock.map_err(|error| self.of_host(error))? else {
                return Err(Stop::for_now(
                    Outcome::Busy,
                    "another gitregister command is running, so nothing was fetched; try again."
                        .to_string(),
                ));
            };
            let ended = self.locked(machine, &before, ledger, lock);
            if let Err(stop) = &ended {
                self.remember(machine, stop);
            }
            // The system releases it when this program ends, if this fails.
            let _ = machine.unlock(&path);
            if let Some(done) = ended? {
                return Ok(done);
            }
        }
        Err(Stop::for_now(
            Outcome::Incomplete,
            format!(
                "its ledger was changed by others at each of {LOOKS} tries, and nothing was merged. Run the command again."
            ),
        ))
    }

    fn known(&self, machine: &mut impl Machine) -> Result<Known, Stop> {
        let file = self.files.read(machine, Name::Trusted);
        let file = file.map_err(|error| self.of_host(error))?;
        let kept = open(machine, self.layout).remote_ledger(self.remote);
        let kept = kept.map_err(|error| self.of_store(error))?;
        Ok(Known { file, kept })
    }

    /// Steps 2 to 4, with the lock. None when the look was too early: the remote or this clone has moved since.
    fn locked<M: Machine>(
        &self,
        machine: &mut M,
        before: &Known,
        seen: Option<&CommitId>,
        lock: Locked,
    ) -> Result<Option<Done>, Stop> {
        let known = self.known(machine)?;
        // Another command accepted something newer meanwhile. The old look must not be taken for a history that went back.
        if known != *before {
            return Ok(None);
        }
        let last = known.last();
        let Some(seen) = seen else {
            let facts = Facts {
                last: &last,
                seen: None,
                continues: false,
                is_valid: false,
                accept: self.asked.accept,
            };
            if decide(&facts) != Decision::NoLedger {
                return Err(self.missing(machine));
            }
            self.forget(machine, &known, lock)?;
            self.finish(machine)?;
            return Ok(Some((Outcome::NoLedger, None)));
        };
        if !self.fetch(machine, &known, seen, lock)? {
            return Ok(None);
        }
        let done = self.check_and_merge(machine, &known, &last, seen, lock)?;
        self.finish(machine)?;
        Ok(Some(done))
    }

    /// Gets a commit into the store. False when the remote does not have it any more.
    fn fetch<M: Machine>(
        &self,
        machine: &mut M,
        known: &Known,
        seen: &CommitId,
        lock: Locked,
    ) -> Result<bool, Stop> {
        // The commit that the store keeps was whole when its ref was written.
        let tip = match &known.kept {
            Some(kept) => {
                let has = open(machine, self.layout).has_commit(kept);
                has.map_err(|error| self.of_store(error))?.then_some(kept)
            }
            None => None,
        };
        if tip == Some(seen) {
            return Ok(true);
        }
        let name = RemoteRef::ledger();
        let wanted = Wanted {
            name: &name,
            commit: seen,
            tip,
        };
        let mut transport = Transport::new(machine, self.layout);
        let fetched = transport.fetch(self.remote, wanted, lock, self.asked.limits);
        match fetched.map_err(|error| self.of_transport(error))? {
            Fetched::Whole => Ok(true),
            Fetched::Moved | Fetched::Missing => Ok(false),
        }
    }

    /// Steps 3 and 4 for a commit that the store has.
    fn check_and_merge<M: Machine>(
        &self,
        machine: &mut M,
        known: &Known,
        last: &Last,
        seen: &CommitId,
        lock: Locked,
    ) -> Result<Done, Stop> {
        let mut store = Store::new(machine, self.layout, self.asked.limits);
        let continues = match last.commit() {
            Some(last) if last != seen => {
                let earlier = store.earlier(last, seen);
                earlier.map_err(|error| self.of_store(error))? == Earlier::Ancestor
            }
            _ => false,
        };
        let decided = |is_valid| {
            decide(&Facts {
                last,
                seen: Some(seen),
                continues,
                is_valid,
                accept: self.asked.accept,
            })
        };
        // Nothing of a history that is not accepted anyway is read.
        if decided(true) == Decision::Replaced {
            return Err(self.replaced(last));
        }
        let since = last.commit().filter(|last| continues || *last == seen);
        let read = self.read(&mut store, seen, since)?;
        let (is_new, theirs) = match (decided(read.is_ok()), read) {
            (Decision::Unchanged, Ok(theirs)) => (false, theirs),
            (_, Ok(theirs)) => (true, theirs),
            (_, Err(problem)) => return Err(invalid(problem)),
        };
        let (merge, has_moved) = self.merge(machine, known, seen, theirs, lock)?;
        let is_noted = known.file.is_some() && last.commit() == Some(seen);
        if !is_noted {
            let at = self.now(machine)?;
            let commit = seen.clone();
            let bytes = Trusted { at, commit }.encode();
            let bytes =
                bytes.map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
            let written = self.files.write(machine, Name::Trusted, &bytes);
            written.map_err(|error| self.of_host(error))?;
        }
        let outcome = match is_new || has_moved {
            true => Outcome::Merged,
            false => Outcome::Unchanged,
        };
        Ok((outcome, Some(merge)))
    }

    /// Reads the ledger of a commit, and checks that the commits since `since` only added to it. Every record that one of
    /// them added is in the last one then, where each is checked. The inner error says what is wrong with the ledger.
    fn read<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        commit: &CommitId,
        since: Option<&CommitId>,
    ) -> Result<Result<Ledger, String>, Stop> {
        let ledger = match store.read_ledger(commit) {
            Ok(ledger) => ledger,
            Err(error) => return self.of_ledger(store, commit, error).map(Err),
        };
        let history = store.check_history(commit, since);
        let history = history.map_err(|error| self.of_store(error))?;
        Ok(match history.problems().first().first() {
            None => Ok(ledger),
            Some(problem) => Err(format!(
                "its ledger does not only grow, and nothing was merged. Commit {}, {}: {}. {NOT_VALID}",
                problem.commit.as_ref().map_or("", CommitId::as_str),
                problem.name,
                problem.fault
            )),
        })
    }

    /// What is wrong with a ledger that cannot be read, when that is the fault of whoever wrote it.
    fn of_ledger<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        commit: &CommitId,
        error: StoreError,
    ) -> Result<String, Stop> {
        let is_newer = matches!(
            &error,
            StoreError::Ledger { error, .. } if error.problem == TreeProblem::BadFormat
        );
        if is_newer && store.is_ledger_newer(commit).unwrap_or(false) {
            return Ok(
                "its ledger was written by a newer gitregister, and nothing was merged. Update gitregister, then run the command again."
                    .to_string(),
            );
        }
        let is_theirs = match &error {
            StoreError::Ledger { .. } | StoreError::TooLarge { .. } => true,
            // The ref leads to something that is no ledger commit.
            StoreError::Damaged { damage, .. } => matches!(damage, Damage::Kind { .. }),
            StoreError::Host(HostError::OutputTooLarge { .. }) => true,
            _ => false,
        };
        if !is_theirs {
            return Err(self.of_store(error));
        }
        let error = match error {
            StoreError::Damaged { name, .. } => {
                format!("{} is not what a ledger has there", name.escape_debug())
            }
            error => error.to_string(),
        };
        Ok(not_valid(&error))
    }

    /// Step 4: the ref for the ledger of the remote, the merge and the local cleanup, in one transaction. Says whether the
    /// ledger of this clone moved.
    fn merge<M: Machine>(
        &self,
        machine: &mut M,
        known: &Known,
        seen: &CommitId,
        theirs: Ledger,
        lock: Locked,
    ) -> Result<(Merge, bool), Stop> {
        let of_store = |error| self.of_store(error);
        let at = self.now(machine)?;
        for _ in 0..TRIES {
            let mut store = open(machine, self.layout);
            let head = store.ledger_head().map_err(of_store)?;
            let before = match &head {
                Some(head) => store.read_ledger(head).map_err(of_store)?,
                None => Ledger::new(),
            };
            let merged = before.merge(&theirs).map_err(|error| {
                // Two contents with one hash. One of the two sides is damaged.
                invalid(format!("{error}. Run '{} verify'.", self.asked.program))
            })?;
            if merged.len() > before.len() {
                self.check_size(&merged)?;
            }
            let mut plan = StorePlan::merge(head, at, seen.clone(), &theirs);
            if known.kept.as_ref() != Some(seen) {
                plan.keep_remote_ledger(self.remote, known.kept.clone(), Some(seen.clone()))
                    .map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
            }
            let (removed_here, kept_older) = self.clean(&mut store, &mut plan, &before, &merged)?;
            match store.apply(&plan, lock).map_err(of_store)? {
                Applied::Done(moves) => {
                    let merge = Merge {
                        arrived: arrived(&before, &merged),
                        conflicts: new_conflicts(&before, &merged),
                        removed_here,
                        kept_older,
                        merged,
                        theirs,
                    };
                    return Ok((merge, moves.ledger.is_some()));
                }
                Applied::Moved => {}
            }
        }
        Err(Stop::for_now(
            Outcome::Incomplete,
            format!(
                "the register was changed {TRIES} times by others meanwhile, and nothing was merged. Run the command again."
            ),
        ))
    }

    /// Refuses a merge that this clone could not read any more: its ledger has the limits of one from a remote.
    fn check_size(&self, merged: &Ledger) -> Result<(), Stop> {
        let limits = self.asked.limits;
        let bytes = merged.files().map(|(_, content)| content.len() as u64);
        let bytes = bytes.fold(0, u64::saturating_add);
        let limit = if merged.files().count() > limits.ledger_files {
            format!("{} files", digits(limits.ledger_files as u64))
        } else if bytes > limits.ledger_bytes {
            format!("{} bytes", digits(limits.ledger_bytes))
        } else {
            return Ok(());
        };
        Err(invalid(format!(
            "its ledger and the one of this clone are together over the limit of {limit} for one ledger, and nothing was merged. Each of them is good by itself, and what is recorded here stays as it is. Look for a newer gitregister, which can have a higher limit."
        )))
    }

    /// Adds to the plan what becomes of the sessions here of which a tombstone removes something. Gives how many snapshots
    /// go for one, and how many are kept although the merge made them older ones.
    fn clean<M: Machine>(
        &self,
        store: &mut Store<'_, M>,
        plan: &mut StorePlan<'_>,
        before: &Ledger,
        merged: &Ledger,
    ) -> Result<(usize, usize), Stop> {
        let of_store = |error| self.of_store(error);
        let refs = store.session_refs().map_err(of_store)?;
        let here: BTreeSet<SessionId> = refs.keys().cloned().collect();
        let wanted = to_look_at(before, merged, &here);
        let sessions = refs.into_iter().filter(|(id, _)| wanted.contains(id));
        let sessions: Vec<(SessionId, CommitId)> = sessions.collect();
        let mut trees: BTreeMap<SessionId, Tree> = BTreeMap::new();
        let mut held: BTreeMap<SessionId, SessionManifests> = BTreeMap::new();
        let mut rest = sessions.as_slice();
        while !rest.is_empty() {
            let read = store.read_sessions(rest).map_err(of_store)?;
            let (now, later) = rest.split_at(read.len().min(rest.len()));
            rest = later;
            for ((id, commit), read) in now.iter().zip(read) {
                let tree = match read {
                    Ok(manifests) => {
                        let snapshots = manifests.snapshots().into_iter().cloned().collect();
                        held.insert(id.clone(), manifests);
                        Tree::Holds(snapshots)
                    }
                    Err(error) => match error.in_session(commit) {
                        Some((_, Fault::Session(SessionTreeProblem::Newer))) => Tree::Newer,
                        Some(_) => Tree::Invalid,
                        None => return Err(of_store(error)),
                    },
                };
                trees.insert(id.clone(), tree);
            }
        }
        let cleanups = local_cleanup(merged, &trees);
        let states = merged.sessions();
        let keys: BTreeMap<&SessionId, &SessionKey> = states
            .iter()
            .map(|state| (state.session().id(), state.session()))
            .collect();
        for (id, old) in sessions {
            let (Some(cleanup), Some(key)) = (cleanups.get(&id), keys.get(&id)) else {
                continue;
            };
            // A snapshot whose transcript was lost has nothing to keep.
            let kept = match cleanup {
                Cleanup::Keep => continue,
                Cleanup::DeleteRef => Vec::new(),
                Cleanup::Rewrite(kept) => {
                    let manifests = held.get(&id);
                    let kept = kept.iter();
                    kept.filter_map(|snapshot| manifests?.kept(snapshot))
                        .collect()
                }
            };
            let planned = match kept.is_empty() {
                true => plan.delete_session(key, old),
                false => plan.replace_session(key, Some(old), kept),
            };
            planned.map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
        }
        let removed = removed_by_tombstones(merged, &trees);
        Ok((removed, kept_older(before, merged, &trees)))
    }

    /// Gives up what was accepted from the remote, if anything was: the user takes it that the remote has nothing.
    fn forget<M: Machine>(&self, machine: &mut M, known: &Known, lock: Locked) -> Result<(), Stop> {
        if known.kept.is_some() {
            let at = self.now(machine)?;
            let mut store = open(machine, self.layout);
            let head = store.ledger_head().map_err(|error| self.of_store(error))?;
            let mut plan = StorePlan::records(head, at, Word::Records, []);
            plan.keep_remote_ledger(self.remote, known.kept.clone(), None)
                .map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
            let applied = store.apply(&plan, lock);
            if applied.map_err(|error| self.of_store(error))? == Applied::Moved {
                return Err(self.of_store(StoreError::Busy));
            }
        }
        if known.file.is_some() {
            let removed = self.files.remove(machine, Name::Trusted);
            removed.map_err(|error| self.of_host(error))?;
        }
        Ok(())
    }

    /// The remote is done, so what was remembered about it is over.
    fn finish(&self, machine: &mut impl Machine) -> Result<(), Stop> {
        let removed = self.files.remove(machine, Name::Error);
        removed.map(|_| ()).map_err(|error| self.of_host(error))
    }

    /// Notes why the remote is not done, for `status` and for the next automatic run. The command says it now, so nothing
    /// more is said when the note cannot be written.
    fn remember(&self, machine: &mut impl Machine, stop: &Stop) {
        let (Some(reason), Ok(at)) = (stop.reason, self.now(machine)) else {
            return;
        };
        let mut error = RemoteError::new(at, reason).about(RemoteRef::ledger());
        if let Some(words) = &stop.words {
            error = error.with_words(words);
        }
        if let Ok(bytes) = error.encode() {
            let _ = self.files.write(machine, Name::Error, &bytes);
        }
    }

    fn now(&self, machine: &mut impl Machine) -> Result<Time, Stop> {
        Time::new(machine.now() / 1_000_000_000).ok_or_else(|| {
            Stop::for_now(
                Outcome::Incomplete,
                "the clock of this machine is wrong, and the time has to be noted. Set it right, then run the command again."
                    .to_string(),
            )
        })
    }

    fn replaced(&self, last: &Last) -> Stop {
        let Asked { program, .. } = self.asked;
        let remote = self.remote.as_str();
        let accept = format!(
            "'{program} sync --accept {remote}' takes the ledger that is there now as the new start"
        );
        let problem = match last {
            Last::Unreadable => format!(
                "the record of what was accepted from it cannot be read, because it is damaged or a newer gitregister wrote it, so nothing was merged. Update gitregister if there is a newer one; otherwise {accept}."
            ),
            Last::Nothing | Last::Commit(_) => format!(
                "its ledger does not continue the one that was accepted from it before, so somebody replaced the shared history, and nothing was merged. Ask those who push there; {accept}."
            ),
        };
        Stop::remembered(Outcome::Replaced, Reason::Replaced, problem)
    }

    fn missing<M: Machine>(&self, machine: &mut M) -> Stop {
        let Asked { program, .. } = self.asked;
        let remote = self.remote.as_str();
        // The remote was read a moment ago. Without it the message is still right.
        let place = Transport::new(machine, self.layout).remote(self.remote);
        let cause = place.ok().and_then(|place| two_places(&place));
        let cause = cause.unwrap_or_default();
        let problem = format!(
            "the ledger that was accepted from it is gone from there, and nothing was changed here.{cause} '{program} sync --restore {remote}' publishes it again, and '{program} sync --accept {remote}' accepts that there is none."
        );
        Stop::remembered(Outcome::Missing, Reason::Missing, problem)
    }

    fn of_transport(&self, error: TransportError) -> Stop {
        let problem = error.to_string();
        match error {
            TransportError::Host(error) => self.of_host(error),
            // The code repository has its objects, and the transport measures them before it copies them.
            TransportError::Store(error @ StoreError::TooLarge { .. }) => {
                invalid(not_valid(&error.to_string()))
            }
            TransportError::Store(error) => self.of_store(error),
            TransportError::Refused(_) => Stop::for_now(Outcome::Unfit, problem),
            TransportError::Unreachable { words, .. } => {
                self.with_words(Stop::for_now(Outcome::Unreachable, problem), words)
            }
            TransportError::NotFetched { words, .. } => {
                let stop = Stop::remembered(Outcome::Incomplete, Reason::Incomplete, problem);
                self.with_words(stop, words)
            }
            TransportError::StoreNotWritten { .. } => Stop::for_now(Outcome::Incomplete, problem),
            TransportError::NotCommit { .. } | TransportError::NotWhole { .. } => {
                invalid(not_valid(&problem))
            }
            // The last two are about a push.
            TransportError::Incomplete { .. }
            | TransportError::NotAfter { .. }
            | TransportError::NotInStore { .. } => {
                Stop::remembered(Outcome::Incomplete, Reason::Incomplete, problem)
            }
        }
    }

    /// The same stop with what Git said. That goes to a line of its own, and what is said in the place of it to the problem,
    /// so that every form of the output has it.
    fn with_words(&self, stop: Stop, said: Words) -> Stop {
        match said {
            Words::Passed(words) => Stop {
                words: Some(words),
                ..stop
            },
            Words::HeldBack { status } => {
                let sentence = words::held_back(self.remote, status);
                Stop {
                    problem: format!("{} {sentence}", stop.problem),
                    words: Some(sentence),
                    is_held: true,
                    ..stop
                }
            }
        }
    }

    fn of_host(&self, error: HostError) -> Stop {
        Stop::for_now(
            Outcome::Incomplete,
            advice::of_host(&error, self.asked.program),
        )
    }

    /// The store or the ledger of this clone cannot be read or written. That is no error of the remote, so nothing is
    /// remembered about it, damage neither.
    fn of_store(&self, error: StoreError) -> Stop {
        Stop::for_now(
            Outcome::Incomplete,
            advice::of_store(&error, self.asked.program),
        )
    }
}

/// What to do about a ledger that is not valid.
const NOT_VALID: &str =
    "Ask those who push there to put it right; until then what is recorded here stays as it is.";

fn not_valid(error: &str) -> String {
    let error = error.trim_end_matches('.');
    format!("its ledger is not valid, and nothing was merged. {error}. {NOT_VALID}")
}

fn invalid(problem: String) -> Stop {
    Stop::remembered(Outcome::Invalid, Reason::Invalid, problem)
}

/// A cause for a ledger that is missing: it was sent to another repository than the one that is looked at.
fn two_places(place: &Remote) -> Option<String> {
    let shown = |urls: &[String]| {
        let urls: Vec<String> = urls.iter().map(|url| shown_url(url)).collect();
        urls.join(" and ")
    };
    let looked_at = place.fetch_urls().get(..1).unwrap_or_default();
    let differ = match Places::of(place) {
        Places::One => return None,
        Places::Unseen => format!(
            "The URLs for fetch and for push are both shown as {} and differ in the name or password, which is not shown",
            shown(looked_at)
        ),
        Places::Apart => format!(
            "The URL for fetch is {} and the URL for push is {}",
            shown(looked_at),
            shown(place.push_urls())
        ),
    };
    Some(format!(
        " {differ}: if they are not one repository, what was sent is in the other one, and the URL has to be corrected."
    ))
}
