//! The receiving half of `fetch` and `sync`, steps 1 to 4 of ARCHITECTURE section 5.5: look at the ledger of a remote,
//! fetch it into the store, check it against the one that was accepted before, and merge it into the ledger of this clone.
//!
//! The lock of the store is held from the fetch to the last change, and not during a look. The files of the purges that arrive
//! come first, then the store's copy of the ledger of the remote moves, then in one transaction the ledger of this clone and
//! the refs of the sessions, and `trusted` is written last. So a run that ends on the way leaves the copy at a commit that
//! `trusted` does not have yet. The ledger of this clone never knows more of a remote than the copy does: a purge takes from the
//! copies where it has to go (DECISIONS D70).
//!
//! What such a run left is ended before anything else that is done with the remote, from the store alone ([`Steps::end_merge`]):
//! the user may accept that the remote has nothing now, or the remote may be gone, and what had come from it has to stay.

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::ledger::{Ledger, TreeProblem};
use register_core::plan::{Moves, StorePlan, Word};
use register_core::sync::receive::{Decision, Facts, Last, decide, is_as_left};
use register_core::sync::transport::{Ask, RemoteRef, Seen};
use register_core::sync::{Trusted, arrived, cut_words, new_conflicts};
use register_host::transport::{Fetched, Transport, Wanted};
use register_host::{Applied, Damage, Earlier, HostError, Layout, Locked, Store, StoreError};
use register_kernel::names::FORMAT_PATH;

use super::letters;
pub use super::received::{Asked, Merge, Outcome, Received};
use super::state::{Files, Name};
pub use super::stop::Stop;
use super::stop::{NOT_VALID, invalid, not_valid};
use super::taken::{Arriving, Merging};
use super::unfinished::Known;
use crate::advice;
use crate::machine::Machine;
use crate::place::{open, wait_for_lock_of_store};
use crate::words::digits;

/// How often a remote is looked at when it moves between a look and the fetch.
const LOOKS: usize = 5;

/// How often the merge is planned, when other writers without a lock move the ledger meanwhile.
const TRIES: usize = 3;

/// What stands in a message for a file in the ledger of a remote. Whoever wrote the ledger chose its name (DECISIONS D93).
const ONE_FILE: &str = "one of its files";

/// Receives from one remote. The store is there. What went wrong is in the answer, so that the other remotes go on.
pub fn receive(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    asked: &Asked<'_>,
) -> Received {
    let mut seen = Seen::default();
    let mut left = None;
    let ended = match Files::find(machine, layout, remote) {
        Ok(files) => {
            let run = Run {
                layout,
                remote,
                files,
                asked,
            };
            run.receive(machine, &mut seen, &mut left)
        }
        Err(error) => {
            let problem = advice::of_host(&error, asked.program);
            Err(Stop::for_now(Outcome::Incomplete, problem))
        }
    };
    let (outcome, merge, is_accepted, problem, words) = match ended {
        Ok(done) => (done.outcome, done.merge, done.is_accepted, None, None),
        Err(stop) => {
            let words = stop.words.filter(|_| !stop.is_held);
            let words = words.map(|words| cut_words(&words).to_string());
            (stop.outcome, None, false, Some(stop.problem), words)
        }
    };
    let received = Received {
        remote: remote.clone(),
        outcome,
        seen,
        merge,
        pushed: None,
        is_accepted,
        problem,
        words,
    };
    match left {
        Some(left) => Received::of_left(remote, left).then(received),
        None => received,
    }
}

/// Whether a tombstone in the ledger removes a snapshot. One that removes a whole session has a file.
fn scrubs_any(ledger: &Ledger) -> bool {
    let mut states = ledger.sessions().into_iter();
    states.any(|state| !state.scrubbed().is_empty())
}

/// What came of the receiving half when nothing stopped it.
pub struct Done {
    outcome: Outcome,
    pub merge: Option<Merge>,
    is_accepted: bool,
}

/// The same half for a caller that asks for one ref more in each look, and that has the lock of the store when it takes what the
/// look saw: `transcript --fetch`, which looks at a remote again in the hold in which it fetched (DECISIONS D93 point 5).
pub struct Steps<'a>(Run<'a>);

/// What one look saw, and what this clone knew of the remote just before it.
pub struct Looked {
    before: Known,
    pub seen: Seen,
}

impl<'a> Steps<'a> {
    /// What comes before the first look. The caller does not have the lock.
    pub fn begin(
        machine: &mut impl Machine,
        layout: &'a Layout,
        remote: &'a RemoteName,
        asked: &'a Asked<'a>,
    ) -> Result<Steps<'a>, Stop> {
        let files = Files::find(machine, layout, remote);
        let files = files.map_err(|error| {
            let problem = advice::of_host(&error, asked.program);
            Stop::for_now(Outcome::Incomplete, problem)
        })?;
        let run = Run {
            layout,
            remote,
            files,
            asked,
        };
        run.begin(machine)?;
        Ok(Steps(run))
    }

    /// Step 1, for the ledger and for `also` in one answer. The caller does not have the lock: a merge that was cut short is ended
    /// first, in a hold of its own, and added to `left`.
    pub fn end_and_look(
        &self,
        machine: &mut impl Machine,
        also: &RemoteRef,
        left: &mut Option<Merge>,
    ) -> Result<Looked, Stop> {
        let asks = [Ask::Ref(RemoteRef::ledger()), Ask::Ref(also.clone())];
        let (before, seen) = self.0.end_and_look(machine, &asks, left)?;
        Ok(Looked { before, seen })
    }

    /// The same in a hold of the lock that the caller has, so that no merge can have been cut.
    pub fn look(&self, machine: &mut impl Machine, also: &RemoteRef) -> Result<Looked, Stop> {
        let asks = [Ask::Ref(RemoteRef::ledger()), Ask::Ref(also.clone())];
        let (before, seen) = self.0.look(machine, &asks)?;
        Ok(Looked { before, seen })
    }

    /// Ends a merge that was cut short, in a hold of the lock that the caller has: the store's copy of the ledger of the remote has
    /// a record that the ledger of this clone lacks. It goes through step 4 as if it had just been fetched, and `trusted` stays as
    /// it is. This is what comes first each time that anything is done with a remote, and it asks nobody. None when there is
    /// nothing to end.
    pub fn end_merge(
        &self,
        machine: &mut impl Machine,
        lock: Locked,
    ) -> Result<Option<Merge>, Stop> {
        let ended = self.0.end_locked(machine, lock);
        if let Err(stop) = &ended {
            self.0.remember(machine, stop);
        }
        ended
    }

    /// Steps 2 to 4 for that look, in a hold of the lock that the caller has. None when the look was too early.
    pub fn take(
        &self,
        machine: &mut impl Machine,
        looked: &Looked,
        lock: Locked,
    ) -> Result<Option<Done>, Stop> {
        self.0.take(machine, &looked.before, &looked.seen, lock)
    }
}

/// One remote in one command.
pub(super) struct Run<'a> {
    pub layout: &'a Layout,
    pub remote: &'a RemoteName,
    pub files: Files,
    pub asked: &'a Asked<'a>,
}

impl Run<'_> {
    /// Whether the state files of the remote may be used. They may not when they are those of another name, or behind a link.
    pub(super) fn may_use_files(&self, machine: &mut impl Machine) -> Result<(), Stop> {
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
        Ok(())
    }

    /// What comes before the first look.
    fn begin(&self, machine: &mut impl Machine) -> Result<(), Stop> {
        self.may_use_files(machine)?;
        if !self.asked.is_dry {
            self.follow_letters(machine)?;
        }
        Ok(())
    }

    /// Step 1. What this clone knows of the remote is read before the look.
    fn look(&self, machine: &mut impl Machine, asks: &[Ask]) -> Result<(Known, Seen), Stop> {
        let before = self.before_look(machine)?;
        let looked = Transport::new(machine, self.layout).look(self.remote, asks);
        let seen = looked.map_err(|error| self.of_transport(error))?;
        Ok((before, seen))
    }

    /// Steps 2 to 4, with the lock, and the note about a remote that is not done.
    fn take<M: Machine>(
        &self,
        machine: &mut M,
        before: &Known,
        seen: &Seen,
        lock: Locked,
    ) -> Result<Option<Done>, Stop> {
        let ended = self.locked(machine, before, seen, lock);
        if let Err(stop) = &ended
            && !self.asked.is_dry
        {
            self.remember(machine, stop);
        }
        ended
    }

    fn receive<M: Machine>(
        &self,
        machine: &mut M,
        seen: &mut Seen,
        left: &mut Option<Merge>,
    ) -> Result<Done, Stop> {
        self.begin(machine)?;
        let mut asks = vec![Ask::Ref(RemoteRef::ledger())];
        asks.extend(self.asked.with_heads.then_some(Ask::Heads));
        asks.extend(self.asked.with_sessions.then_some(Ask::Sessions));
        let path = self.layout.lock();
        for _ in 0..LOOKS {
            let (before, now) = self.end_and_look(machine, &asks, left)?;
            *seen = now;
            let lock = self.lock(machine)?;
            let ended = self.take(machine, &before, seen, lock);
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

    pub(super) fn lock(&self, machine: &mut impl Machine) -> Result<Locked, Stop> {
        let lock = wait_for_lock_of_store(machine, self.layout);
        lock.map_err(|error| self.of_host(error))?
            .ok_or_else(Stop::busy)
    }

    /// Lets the refs of the store follow the directory with the state files, when the name of the remote got other letters.
    fn follow_letters(&self, machine: &mut impl Machine) -> Result<(), Stop> {
        let others = letters::others(machine, self.layout, self.remote);
        if others.map_err(|error| self.of_store(error))?.is_empty() {
            return Ok(());
        }
        // Not when there is a remote for each of the names: they are of the other one then.
        let place = Transport::new(machine, self.layout).remote(self.remote);
        place.map_err(|error| self.of_transport(error))?;
        self.forget_kept();
        let lock = self.lock(machine)?;
        let followed = self.follow_locked(machine, lock);
        let _ = machine.unlock(&self.layout.lock());
        followed
    }

    fn follow_locked(&self, machine: &mut impl Machine, lock: Locked) -> Result<(), Stop> {
        let others = letters::others(machine, self.layout, self.remote);
        let others = others.map_err(|error| self.of_store(error))?;
        // With its state file the user says that it is the same remote.
        let trusted = self.files.read(machine, Name::Trusted);
        let is_same = trusted.map_err(|error| self.of_host(error))?.is_some();
        let at = self.now(machine)?;
        let (layout, remote) = (self.layout, self.remote);
        let done = letters::follow(machine, layout, remote, &others, is_same, at, lock);
        match done.map_err(|error| self.of_store(error))? {
            true => Ok(()),
            false => Err(self.of_store(StoreError::Busy)),
        }
    }

    /// What the command read before is old after this.
    fn forget_kept(&self) {
        if let Some(before) = self.asked.before {
            before.forget_kept();
        }
    }

    /// Steps 2 to 4, with the lock. None when the look was too early: the remote or this clone has moved since.
    fn locked<M: Machine>(
        &self,
        machine: &mut M,
        before: &Known,
        looked: &Seen,
        lock: Locked,
    ) -> Result<Option<Done>, Stop> {
        let known = self.known(machine)?;
        // Another command accepted something newer meanwhile. The old look must not be taken for a history that went back.
        if known != *before {
            return Ok(None);
        }
        let last = known.last();
        let Some(seen) = looked.at(&RemoteRef::ledger()) else {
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
            if !self.asked.is_dry {
                self.forget(machine, &known, lock)?;
                self.finish(machine)?;
            }
            return Ok(Some(Done {
                outcome: Outcome::NoLedger,
                merge: None,
                is_accepted: last != Last::Nothing,
            }));
        };
        if !self.fetch(machine, &known, seen, lock)? {
            return Ok(None);
        }
        let done = self.check_and_merge(machine, &known, &last, (seen, looked), lock)?;
        if !self.asked.is_dry {
            self.finish(machine)?;
        }
        Ok(Some(done))
    }

    /// Gets a commit into the store. False when the remote does not have it any more.
    pub(super) fn fetch<M: Machine>(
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
        (seen, looked): (&CommitId, &Seen),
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
        let decide_with = |accept, is_valid| {
            decide(&Facts {
                last,
                seen: Some(seen),
                continues,
                is_valid,
                accept,
            })
        };
        let decided = |is_valid| decide_with(self.asked.accept, is_valid);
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
        let is_accepted = decide_with(false, true) == Decision::Replaced;
        let at = (seen, looked, is_accepted);
        let (merge, has_moved) = self.merge(machine, known, at, theirs, lock)?;
        let is_noted = known.noted().as_ref() == Some(seen);
        if !is_noted && !self.asked.is_dry {
            self.trust(machine, seen)?;
        }
        // To complete what an earlier run left counts too.
        let completes = known.continues && !is_noted;
        let outcome = match is_new || has_moved || completes {
            true => Outcome::Merged,
            false => Outcome::Unchanged,
        };
        Ok(Done {
            outcome,
            merge: Some(merge),
            is_accepted,
        })
    }

    /// Notes the commit as the one that was accepted last.
    fn trust(&self, machine: &mut impl Machine, commit: &CommitId) -> Result<(), Stop> {
        let at = self.now(machine)?;
        let commit = commit.clone();
        let bytes = Trusted { at, commit }.encode();
        let bytes = bytes.map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
        let written = self.files.write(machine, Name::Trusted, &bytes);
        written.map_err(|error| self.of_host(error))
    }

    /// Step 4 for a commit that this clone made and the remote took in the place of `before`, with the ledger in it.
    pub(super) fn take_pushed(
        &self,
        machine: &mut impl Machine,
        before: Option<&CommitId>,
        commit: &CommitId,
        ledger: Ledger,
    ) -> Result<(), Stop> {
        let lock = self.lock(machine)?;
        let take = || {
            let known = self.known(machine)?;
            if !is_as_left(before, known.trusted().as_ref(), known.kept.as_ref()) {
                // Another command accepted something meanwhile, or was killed when it had moved one of the two. What it left stands,
                // and the next run takes this commit from the remote.
                return Ok(());
            }
            let at = (commit, &Seen::default(), false);
            self.merge(machine, &known, at, ledger, lock)?;
            self.trust(machine, commit)
        };
        let taken = take();
        let _ = machine.unlock(&self.layout.lock());
        taken
    }

    /// The ledger in a commit that was accepted, when the store has it.
    pub(super) fn accepted(
        &self,
        machine: &mut impl Machine,
        commit: &CommitId,
    ) -> Result<Option<Ledger>, Stop> {
        let mut store = open(machine, self.layout);
        let of_store = |error| self.of_store(error);
        if !store.has_commit(commit).map_err(of_store)? {
            return Ok(None);
        }
        store.read_ledger(commit).map(Some).map_err(of_store)
    }

    /// Reads the ledger of a commit, and checks that the commits since `since` only added to it. Every record that one of
    /// them added is in the last one then, where each is checked. The inner error says what is wrong with the ledger.
    pub(super) fn read<M: Machine>(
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
                "its ledger does not only grow, and nothing was merged. Commit {}, {ONE_FILE}: {}. {NOT_VALID}",
                problem.commit.as_ref().map_or("", CommitId::as_str),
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
            // An ID: for a file there is an error of its own.
            StoreError::Damaged { name, .. } => {
                format!("{} is not what a ledger has there", name.escape_debug())
            }
            StoreError::Ledger { commit, mut error } => {
                if error.path != FORMAT_PATH {
                    error.path = ONE_FILE.to_string();
                }
                format!("{}: {error}", commit.as_str())
            }
            error => error.to_string(),
        };
        Ok(not_valid(&error))
    }

    /// Moves the ref for the ledger of the remote, in a transaction of its own. False when another writer moved a ref meanwhile.
    fn move_copy<M: Machine>(
        &self,
        machine: &mut M,
        plan: StorePlan<'_>,
        old: Option<&CommitId>,
        new: &CommitId,
        lock: Locked,
    ) -> Result<bool, Stop> {
        let mut plan = plan;
        plan.keep_remote_ledger(self.remote, old.cloned(), Some(new.clone()))
            .map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
        let applied = open(machine, self.layout).apply(&plan, lock);
        Ok(applied.map_err(|error| self.of_store(error))? != Applied::Moved)
    }

    /// Step 4: the ref for the ledger of the remote, and after it the merge and the local cleanup in one transaction. The flag
    /// is whether the user accepted this history in the place of another one. Says whether the ledger of this clone moved.
    pub(super) fn merge<M: Machine>(
        &self,
        machine: &mut M,
        known: &Known,
        (seen, looked, is_accepted): (&CommitId, &Seen, bool),
        theirs: Ledger,
        lock: Locked,
    ) -> Result<(Merge, bool), Stop> {
        let of_store = |error| self.of_store(error);
        let at = self.now(machine)?;
        self.forget_kept();
        let mut kept = known.kept.clone();
        let mut notes = Vec::new();
        for _ in 0..TRIES {
            let mut store = open(machine, self.layout);
            let head = store.ledger_head().map_err(of_store)?;
            let read = head.as_ref().and_then(|head| self.asked.before?.own(head));
            let before = match (read, &head) {
                (Some(read), _) => read,
                (None, Some(head)) => store.read_ledger(head).map_err(of_store)?,
                (None, None) => Ledger::new(),
            };
            let left = match self.asked.is_dry {
                true => Some(self.with_left(machine, before.clone())?),
                false => None,
            };
            let merged = left.as_ref().unwrap_or(&before).merge(&theirs);
            let merged = merged.map_err(|error| {
                // Two contents with one hash. One of the two sides is damaged.
                invalid(format!("{error}. Run '{} verify'.", self.asked.program))
            })?;
            if merged.len() > before.len() {
                self.check_size(&merged)?;
            }
            let mut plan = StorePlan::merge(head.clone(), at, seen.clone(), &theirs);
            let mut store = open(machine, self.layout);
            let mut cleaned = self.clean(&mut store, &mut plan, &before, &merged)?;
            let is_unfinished = known.is_unfinished(seen);
            let mut arriving = Arriving::default();
            let applied = match self.asked.is_dry {
                // What `apply` would say.
                true => Applied::Done(Moves {
                    ledger: (merged.len() > before.len()).then(|| seen.clone()),
                    ..Moves::default()
                }),
                false => {
                    let dropped = &mut cleaned.dropped;
                    self.clean_remotes(&mut store, &mut plan, &merged, dropped)?;
                    arriving = self.arriving(
                        machine,
                        &Merging {
                            before: &before,
                            theirs: &theirs,
                            is_new: kept.as_ref() != Some(seen),
                            is_accepted,
                            merged: &merged,
                            seen: looked,
                            dropped,
                        },
                    )?;
                    notes.append(&mut arriving.notes);
                    if kept.as_ref() != Some(seen) {
                        let plan = StorePlan::records(head.clone(), at, Word::Records, []);
                        if !self.move_copy(machine, plan, kept.as_ref(), seen, lock)? {
                            continue;
                        }
                        kept = Some(seen.clone());
                    }
                    let is_all_here = head.is_some() && merged.len() == before.len();
                    match is_all_here && dropped.is_empty() {
                        true => Applied::Done(Moves::default()),
                        false => {
                            let mut store = open(machine, self.layout);
                            store.apply(&plan, lock).map_err(of_store)?
                        }
                    }
                }
            };
            match applied {
                Applied::Done(moves) => {
                    let mut left = BTreeSet::new();
                    if !self.asked.is_dry {
                        // What a tombstone names goes from the store, and not from its refs alone (FORMATS section 3.4). It is
                        // done before the commit is noted as accepted, so that the next run finds a killed one.
                        let has_scrubbed = is_unfinished && scrubs_any(&merged);
                        left =
                            self.take_away(machine, &mut arriving, has_scrubbed, &cleaned, lock)?;
                        notes.append(&mut arriving.notes);
                    }
                    let has_moved = moves.ledger.is_some();
                    let merge = Merge {
                        head: moves.ledger.or(head),
                        arrived: arrived(&before, &merged),
                        conflicts: new_conflicts(&before, &merged),
                        removed_here: cleaned.removed(&merged, &left),
                        kept_older: cleaned.kept_older,
                        merged,
                        theirs,
                        notes,
                    };
                    return Ok((merge, has_moved));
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
}
