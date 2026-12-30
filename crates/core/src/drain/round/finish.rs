//! The last steps of a round: the plan of the store, the state files, and what becomes of the events.

use std::collections::{BTreeMap, BTreeSet};

use super::decision::Asked;
use super::{Drafted, Failure, Fate, Round};
use crate::capture::{Captured, Decision, Prepared, Writing};
use crate::drain::chains::Ways;
use crate::drain::queue::Carried;
use crate::drain::{
    About, Family, Fault, FileStamp, Kind, LogLine, Looked, Operation, Refused, SessionFacts,
    SessionState, Tried,
};
use crate::event::{EventName, Phase};
use crate::ids::{CommitId, SessionId, SessionKey};
use crate::plan::{PlanError, Snapshot, StorePlan, Transcript, Word};
use crate::record::Record;

/// What the shell holds of a session whose capture is written.
#[derive(Clone)]
pub struct Stock<'p> {
    /// The capture that `Looked::Read` was about.
    pub prepared: &'p Prepared<'p>,
    /// The commit that the ref of the session is at.
    pub old: Option<CommitId>,
    /// The snapshots of `Writing::kept`, as the store has them.
    pub kept: Vec<Snapshot<'p>>,
}

impl Drafted {
    /// The captures that are written, by session.
    pub fn captures(&self) -> BTreeMap<&SessionKey, &Writing> {
        let families = self.round.to_store.iter();
        let families = families.filter_map(|main| Some((main, self.round.families.get(main)?)));
        let members = families.flat_map(|(main, family)| family.members(main));
        members
            .filter_map(|(session, looked)| Some((session, looked.writing()?)))
            .collect()
    }

    /// The link records that are written.
    pub fn links(&self) -> impl Iterator<Item = &Record> {
        self.records.iter()
    }

    /// The plan for the ledger `base`. A session of `captures` that has no stock, or whose tree the store would not
    /// take, fails by itself and leaves the others in the plan. A plan that is empty needs no write.
    pub fn plan<'p>(
        self,
        base: Option<CommitId>,
        stock: &BTreeMap<SessionKey, Stock<'p>>,
    ) -> (Planned, StorePlan<'p>) {
        let mut failed: BTreeMap<SessionKey, Kind> = BTreeMap::new();
        // Each turn but the last adds a session to `failed`, so there are no more turns than sessions, and one.
        let (plan, stored) = loop {
            match self.try_plan(base.clone(), stock, &failed) {
                Ok(planned) => break planned,
                Err((session, kind)) => {
                    failed.insert(session, kind);
                }
            }
        };
        let planned = Planned {
            round: self.round,
            asked: self.asked,
            stored,
            failed,
        };
        (planned, plan)
    }

    fn try_plan<'p>(
        &self,
        base: Option<CommitId>,
        stock: &BTreeMap<SessionKey, Stock<'p>>,
        failed: &BTreeMap<SessionKey, Kind>,
    ) -> Result<(StorePlan<'p>, BTreeSet<SessionKey>), (SessionKey, Kind)> {
        let mut captures = self.captures();
        captures.retain(|session, _| !failed.contains_key(*session));
        let entries = captures
            .values()
            .filter_map(|writing| writing.record.clone());
        let records = self.links().cloned().chain(entries);
        let mut plan = StorePlan::records(base, self.round.now, Word::Records, records);
        for (session, writing) in &captures {
            let stock = stock
                .get(*session)
                .filter(|stock| stock.prepared.session() == *session);
            let stock = stock.ok_or_else(|| (SessionKey::clone(session), Kind::Git))?;
            let mut snapshots = stock.kept.clone();
            snapshots.push(Snapshot {
                manifest: writing.manifest.clone(),
                transcript: Transcript::Hashed(stock.prepared.hashed()),
            });
            plan.replace_session(session, stock.old.clone(), snapshots)
                .map_err(|error| (SessionKey::clone(session), kind_of(&error)))?;
        }
        let stored = captures.into_keys().cloned().collect();
        Ok((plan, stored))
    }
}

fn kind_of(error: &PlanError) -> Kind {
    match error {
        PlanError::TooManySnapshots => Kind::Limit,
        PlanError::Session(_)
        | PlanError::NoSnapshot
        | PlanError::SessionTwice
        | PlanError::NoName => Kind::Git,
    }
}

/// A round whose plan is made.
#[derive(Debug, Clone)]
pub struct Planned {
    round: Round,
    asked: BTreeMap<EventName, Asked>,
    /// The sessions that the plan writes.
    stored: BTreeSet<SessionKey>,
    /// Those that it had to leave out.
    failed: BTreeMap<SessionKey, Kind>,
}

/// What came of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// All of it is in the store, or it was empty.
    Whole,
    /// Nothing can be relied on. The next drain works from the store as it is then.
    Failed(Fault),
}

impl Planned {
    /// Takes what came of the plan.
    pub fn answer(self, written: Written) -> Applied {
        let mut round = self.round;
        let mut stored = self.stored;
        if let Written::Failed(fault) = written {
            stored.clear();
            let failure = (Operation::Write, Kind::from(fault), None);
            for (event, asked) in &self.asked {
                if asked.needs_records {
                    round.fail(*event, failure.clone());
                }
            }
        }
        Applied {
            round,
            asked: self.asked,
            written,
            stored,
            failed: self.failed,
        }
    }
}

/// A round whose plan is in the store.
#[derive(Debug, Clone)]
pub struct Applied {
    pub(super) round: Round,
    asked: BTreeMap<EventName, Asked>,
    written: Written,
    stored: BTreeSet<SessionKey>,
    failed: BTreeMap<SessionKey, Kind>,
}

/// A directory of `state/` with a file for each session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Directory {
    Sessions,
    Captured,
    Facts,
}

impl Directory {
    /// The name of the directory.
    pub fn as_str(self) -> &'static str {
        match self {
            Directory::Sessions => "sessions",
            Directory::Captured => "captured",
            Directory::Facts => "facts",
        }
    }
}

/// A state file to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateFile {
    pub directory: Directory,
    pub session: SessionId,
    pub bytes: Vec<u8>,
}

/// What a round leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// The events to delete: what they asked for is true of the store.
    pub settled: Vec<EventName>,
    /// The events that stay where they are.
    pub kept: Vec<EventName>,
    /// The files that are not the drain's: they stay too.
    pub left: Vec<String>,
    /// The files to move to `events/failed/`: those that are damaged, and events that failed for the third time.
    pub set_aside: Vec<String>,
    /// What `state/tried` says from now on, if that changes. It is written before an event goes: the news that came with
    /// the event can have ended the decision of a commit that still waits.
    pub tried: Option<Tried>,
    /// What goes to the log.
    pub log: Vec<LogLine>,
    /// Whether the drain begins another round, with `carried` and a new listing.
    pub more: bool,
    /// Whether the drain ends here, whatever is new in the queue: this round settled nothing and could not do all of its work,
    /// so another one could go the same way. What is left waits for the next drain.
    pub is_stalled: bool,
    /// Whether an event waits that this round should have handled and could not, so that the store lacks what it says.
    pub is_unread: bool,
    pub carried: Carried,
}

impl Applied {
    /// The state files to write. Those of `captured/` and `facts/` only save work: a failure to write one changes
    /// nothing. They are written after `tried`: with them a transcript is known, and no news for a commit.
    pub fn files(&self) -> Vec<StateFile> {
        let mut files: BTreeMap<(Directory, &SessionId), Vec<u8>> = BTreeMap::new();
        for session in &self.round.changed {
            let state = self.round.states.get(session);
            if let Some(bytes) = state.and_then(|state| state.encode()) {
                files.insert((Directory::Sessions, session.id()), bytes);
            }
        }
        for (main, family) in &self.round.families {
            for (session, looked) in family.members(main) {
                let Some((captured, facts)) = self.cached(session, looked) else {
                    continue;
                };
                if let Some(bytes) = captured.and_then(Captured::encode) {
                    files.insert((Directory::Captured, session.id()), bytes);
                }
                if let Some(bytes) = facts.encode() {
                    files.insert((Directory::Facts, session.id()), bytes);
                }
            }
        }
        let file = |((directory, session), bytes): ((_, &SessionId), _)| StateFile {
            directory,
            session: session.clone(),
            bytes,
        };
        files.into_iter().map(file).collect()
    }

    /// What `captured/` and `facts/` say about a transcript that was read, when the store has it.
    pub(super) fn cached<'a>(
        &self,
        session: &SessionKey,
        looked: &'a Looked,
    ) -> Option<(Option<&'a Captured>, &'a SessionFacts)> {
        let Looked::Read {
            decision, facts, ..
        } = looked
        else {
            return None;
        };
        match decision {
            Decision::Unchanged { captured, .. } => Some((captured.as_ref(), facts)),
            Decision::Write(writing) if self.stored.contains(session) => {
                Some((Some(&writing.captured), facts))
            }
            Decision::Write(_) | Decision::Known { .. } | Decision::Purged => None,
        }
    }

    /// Takes the sessions whose file in `sessions/` could not be written, and says what becomes of the events.
    pub fn answer(self, unwritten: &BTreeSet<SessionId>) -> Ended {
        self.answer_with_observations(unwritten, None)
    }

    /// As for [`Applied::answer`], with the metadata seen when looking at silent sessions. Without a lock no observation
    /// is kept. In particular, no turn guesses what other writers or a concurrent purge considered.
    pub fn answer_with_observations(
        self,
        unwritten: &BTreeSet<SessionId>,
        observed: Option<&BTreeMap<SessionKey, FileStamp>>,
    ) -> Ended {
        let mut round = self.round.clone();
        self.note_captures(&mut round);
        self.note_states(&mut round, unwritten);
        for queued in &self.round.batch.sessions {
            let event = &queued.event;
            // Capture is paused, so it waits until capture goes on, whatever became of its state.
            if round.is_paused {
                round.keep_session(queued, event.phase != Phase::Start);
                continue;
            }
            let outcome = match event.phase == Phase::Start {
                true => self.outcome_of_start(&event.session),
                false => self.outcome(&event.session),
            };
            match outcome {
                // What is left of it is done in the next round.
                Ok(Fate::Postponed) => {
                    round.fates.insert(queued.name, Fate::Postponed);
                }
                // Only the event says where the session works. Nothing is wrong with it, whatever became of the capture.
                outcome if unwritten.contains(event.session.id()) => {
                    if let Err(failure) = outcome {
                        round.lines.failure(failure);
                    }
                    // As in `Begun::answer`. Of a start that asks for nothing a commit can have had the session captured.
                    let state = round.states.get(&event.session);
                    let is_outside = state.is_some_and(SessionState::is_outside);
                    let asks = event.phase != Phase::Start
                        || (is_outside && round.to_store.contains(&event.session));
                    round.keep_session(queued, asks);
                    round.lacks_state = true;
                }
                // Somebody paused the capture when the round had begun.
                Ok(Fate::Kept) => round.keep_session(queued, true),
                Ok(fate) => {
                    round.fates.insert(queued.name, fate);
                }
                Err(failure) => round.fail_session(queued.name, &event.session, failure),
            }
        }
        for (event, asked) in &self.asked {
            let mut failures = asked.linked.iter().filter_map(|main| self.unsaved(main));
            if round.fates.get(event) != Some(&Fate::Failed)
                && let Some(failure) = failures.next()
            {
                round.fail(*event, failure);
            }
        }
        let postponed = self.keep_commits(&mut round, unwritten);
        round.keep_sources();
        // Before the news, for which a commit is judged once more.
        self.note_settled(&mut round);
        // These were judged. Give the next unjudged commit priority for the missing facts.
        for event in postponed {
            round.fates.insert(event, Fate::Postponed);
        }
        self.tell_commits(&mut round);
        // A locked paused round learns nothing about files. Keep the earlier watches
        // of decisions it left idle, just as for any other round with no observations.
        let empty = BTreeMap::new();
        let observed = observed
            .filter(|_| self.written == Written::Whole)
            .map(|files| if round.is_paused { &empty } else { files });
        round.end(observed)
    }

    /// Keeps for the next rounds what the state files lack, and says it in the log, once in a drain. While capture is paused every
    /// event of a session waits anyway.
    fn note_states(&self, round: &mut Round, unwritten: &BTreeSet<SessionId>) {
        for session in &self.round.changed {
            let id = session.id();
            let state = self.round.states.get(session);
            let Some(state) = state.filter(|_| unwritten.contains(id)) else {
                round.carried.unwritten.remove(session);
                continue;
            };
            round
                .carried
                .unwritten
                .insert(session.clone(), state.clone());
            if !round.is_paused {
                round.say_unwritten(id);
            }
        }
    }

    /// Keeps the commits whose marker names a session of which there was no state file, when none could be written: perhaps nothing else
    /// tells of that session, and then only the commit leads there again (DECISIONS D104). Nothing is wrong with them, whatever
    /// became of their links. The rewrites that lead on from them wait too: without them nothing would reach the old commit.
    fn keep_commits(&self, round: &mut Round, unwritten: &BTreeSet<SessionId>) -> Vec<EventName> {
        // Another commit's unread transcript can still show work in this worktree (D106).
        // A marker kept for its state must see those facts when the next round has room,
        // just as it would in a new turn. Only the first look can hold it up (D92).
        // As in Round::admit, only a main session supplies direct evidence.
        let unread_main = |session: &SessionKey| {
            !round.carried.settled.looked().contains(session)
                && round
                    .families
                    .get(session)
                    .is_some_and(|family| family.main == Looked::NoRoom)
        };
        let awaits_facts = !unwritten.is_empty()
            && round.worktrees.len() > 1
            && round.known.iter().any(|(event, sessions)| {
                round.fates.get(event) == Some(&Fate::Postponed) && sessions.iter().any(unread_main)
            });
        let mut postponed = Vec::new();
        let mut kept = BTreeSet::new();
        for queued in &self.round.batch.commits {
            let fate = round.fates.get(&queued.name);
            // The next round decides it, or it is there until the pause ends.
            let is_open = matches!(fate, Some(Fate::Postponed | Fate::Kept));
            if is_open || !round.known.contains_key(&queued.name) {
                continue;
            }
            let mut lacking = queued.event.markers.sessions();
            lacking.retain(|one| unwritten.contains(one.id()) && !round.filed.contains(one));
            for session in &lacking {
                round.say_unwritten(session.id());
            }
            if !lacking.is_empty() {
                round.fates.insert(queued.name, Fate::Kept);
                if let Some(failure) = round.failures.remove(&queued.name) {
                    round.lines.failure(failure);
                } else if awaits_facts {
                    postponed.push(queued.name);
                }
                round.lacks_state = true;
                kept.insert(&queued.event.commit);
            }
        }
        let ways = Ways::of(&self.round.batch.rewrites);
        for rewrite in ways.with_later(ways.from(kept)) {
            if round.fates.get(&rewrite) != Some(&Fate::Failed) {
                round.fates.insert(rewrite, Fate::Kept);
            }
        }
        postponed
    }

    /// Notes what this round did for the first time in the drain.
    fn note_settled(&self, round: &mut Round) {
        let settled = &mut round.carried.settled;
        let mut is_new = false;
        for file in &round.batch.damaged {
            is_new |= settled.set_aside(file);
        }
        for (event, fate) in &round.fates {
            match fate {
                Fate::Postponed => continue,
                Fate::Waiting if round.idle.contains(event) => {
                    // It had the place of one that no round has taken yet, and has it no more.
                    is_new |= round.batch.more && !round.carried.waited.contains(event);
                    continue;
                }
                Fate::Settled | Fate::Failed | Fate::SetAside => is_new |= settled.finish(*event),
                Fate::Kept | Fate::Waiting | Fate::Unreached | Fate::Passed => {}
            }
            is_new |= settled.judge(*event);
        }
        for (main, family) in &self.round.families {
            for (session, looked) in family.members(main) {
                is_new |= looked.had_room() && settled.look(session);
                is_new |= self.stored.contains(session) && settled.store(session);
            }
        }
        round.has_settled = is_new;
    }

    /// A start normally asks for no capture. A known conversation that went outside
    /// needs a mixed snapshot even when a pause begins after the round has started.
    fn outcome_of_start(&self, main: &SessionKey) -> Result<Fate, Failure> {
        if let Some(failure) = self.unsaved(main) {
            return Err(failure);
        }
        let to_store = self.round.to_store.contains(main);
        let family = self.round.families.get(main).filter(|_| to_store);
        if family.is_some_and(Family::is_paused)
            && self
                .round
                .states
                .get(main)
                .is_some_and(|state| state.is_outside())
        {
            return Ok(Fate::Kept);
        }
        Ok(match family.is_some_and(Family::has_no_room) {
            true => Fate::Postponed,
            false => Fate::Settled,
        })
    }

    /// What became of the capture of a session and of those that it started.
    fn outcome(&self, main: &SessionKey) -> Result<Fate, Failure> {
        let Some(family) = self.round.families.get(main) else {
            return Err((Operation::Capture, Kind::Unreadable, None));
        };
        // Nothing of a purged session is looked at, so nothing can be wrong with it. A session that it started is one of its own,
        // and may not be purged: the event is what brings its capture, so it waits for that.
        for (session, looked) in family.members(main) {
            if let Some(fault) = looked.failed() {
                return Err(failed_capture(session, Kind::from(fault)));
            }
        }
        if let Some(failure) = self.unsaved(main) {
            return Err(failure);
        }
        Ok(if family.is_paused() {
            Fate::Kept
        } else if family.has_no_room() {
            Fate::Postponed
        } else if family.main == Looked::Refused(Refused::Outside) {
            Fate::SetAside
        } else {
            Fate::Settled
        })
    }

    /// Why a capture of the session, or of one that it started, is not in the store as it should be.
    fn unsaved(&self, main: &SessionKey) -> Option<Failure> {
        if !self.round.to_store.contains(main) {
            return None;
        }
        let mut members = self.round.families.get(main)?.members(main);
        let is_unsaved = |(session, looked): &(&SessionKey, &Looked)| {
            looked.writing().is_some() && !self.stored.contains(*session)
        };
        let (session, _) = members.find(is_unsaved)?;
        Some(match (self.written, self.failed.get(session)) {
            (_, Some(kind)) => failed_capture(session, *kind),
            (Written::Failed(fault), None) => (Operation::Write, Kind::from(fault), None),
            (Written::Whole, None) => failed_capture(session, Kind::Git),
        })
    }

    /// Puts in the log what went wrong with transcripts, also where no event fails for it.
    fn note_captures(&self, round: &mut Round) {
        let told = self.round.batch.sessions.iter();
        let told: BTreeSet<&SessionKey> = told.map(|queued| &queued.event.session).collect();
        for (main, family) in &self.round.families {
            for (session, looked) in family.members(main) {
                // No event asked for the file, and the commit has what the store says.
                if !told.contains(main) && family.stored.contains_key(session) {
                    continue;
                }
                let kind = match looked {
                    // Nothing is wrong with it. While a commit waits for more, each round would say it again.
                    Looked::Refused(Refused::Begun) if !told.contains(main) => continue,
                    Looked::Refused(refused) => Kind::from(*refused),
                    Looked::Failed(fault) | Looked::Withheld(fault) => Kind::from(*fault),
                    _ => match self.failed.get(session) {
                        Some(kind) => *kind,
                        None => continue,
                    },
                };
                round.lines.failure(failed_capture(session, kind));
            }
        }
    }
}

fn failed_capture(session: &SessionKey, kind: Kind) -> Failure {
    let about = About::Session(session.id().clone());
    (Operation::Capture, kind, Some(about))
}

impl Round {
    /// Says in the log that the state file of a session cannot be written, once in a drain.
    fn say_unwritten(&mut self, session: &SessionId) {
        if self.carried.unwritten_said.insert(session.clone()) {
            let about = Some(About::Session(session.clone()));
            self.lines.note(Operation::Write, Kind::State, about);
        }
    }

    /// Counts the failures and sorts the events.
    fn end(mut self, observed: Option<&BTreeMap<SessionKey, FileStamp>>) -> Ended {
        self.note_chains();
        let failed: BTreeSet<EventName> = self.failures.keys().copied().collect();
        let gone = self.fates.iter();
        let gone = gone.filter(|(_, fate)| matches!(fate, Fate::Settled | Fate::SetAside));
        let mut present = std::mem::take(&mut self.batch.names);
        for (event, _) in gone {
            present.remove(event);
        }
        let counted = self.tried.as_ref();
        let counted = counted.map(|tried| tried.after(&failed, &present));
        let third = counted.as_ref().map(|(_, third)| third.clone());
        let third = third.unwrap_or_default();
        let aside = self.set_chains_aside(&third);
        for (event, (operation, kind, about)) in std::mem::take(&mut self.failures) {
            let before = self.tried.as_ref().map_or(0, |tried| tried.count(&event));
            let tries = before.saturating_add(1);
            self.lines.event(operation, kind, about, tries);
        }

        let replaced = self.replacements();
        let mut unreached = std::mem::take(&mut self.unreached);
        unreached.retain(|event, _| {
            let commit = self.commits.get(event);
            let is_replaced = commit.is_some_and(|commit| replaced.has(commit));
            present.contains(event) && !third.contains(event) && !is_replaced
        });
        let left = self.left_rewrites(&unreached);
        let fates = self.fates.values();
        let postponed = fates.filter(|fate| **fate == Fate::Postponed).count();
        let is_unfinished = self.batch.more || postponed > 0;
        let is_stalled = is_unfinished && !self.has_settled;
        if is_stalled {
            let events = u64::try_from(postponed).unwrap_or(u64::MAX);
            self.lines.stalled(events);
        }
        let mut ended = Ended {
            settled: Vec::new(),
            kept: Vec::new(),
            left: self.batch.left,
            set_aside: self.batch.damaged,
            tried: None,
            log: self.lines.finish(),
            more: is_unfinished && !is_stalled,
            is_stalled,
            is_unread: self.unlisted.is_some() || is_stalled || self.lacks_state,
            carried: self.carried,
        };
        ended.carried.waiting.clear();
        ended.carried.placed.clear();
        ended.carried.unreached.clear();
        for (event, fate) in self.fates {
            let carried = &mut ended.carried;
            match fate {
                Fate::Settled => {
                    ended.settled.push(event);
                    continue;
                }
                Fate::Failed if third.contains(&event) => {
                    // Nobody tries it again.
                    carried.asking.remove(&event);
                    carried.unread_states.remove(&event);
                    ended.set_aside.push(event.to_string());
                    continue;
                }
                Fate::SetAside => {
                    ended.set_aside.push(event.to_string());
                    continue;
                }
                Fate::Failed => {
                    ended.is_unread = true;
                    carried.done.insert(event);
                }
                Fate::Kept => {
                    carried.done.insert(event);
                }
                Fate::Waiting => {
                    carried.waiting.insert(event);
                }
                Fate::Unreached => {
                    carried.unreached.insert(event);
                }
                Fate::Postponed => {}
                Fate::Passed => continue,
            }
            ended.kept.push(event);
        }
        let chains = &mut ended.carried.chains;
        let mut waiting = ended.carried.waiting.clone();
        ended.carried.waited.extend(&waiting);
        // The next drain takes the rewrites again that lead on from what is left.
        if is_unfinished {
            ended.kept.extend(chains.passing());
        } else {
            // Nobody asks any more for what they gave.
            let done = chains.passing().filter(|event| !left.contains(event));
            ended.settled.extend(done);
            ended.kept.extend(&left);
            waiting.extend(&left);
            chains.keep(&left);
        }
        if let (Some(tried), Some((after, _))) = (&self.tried, counted) {
            // The news about an event that had no room, was in a rebase or was not taken is gone in the next round. So only
            // those are named that this round knows to wait.
            let after = after.without(&aside).waiting_for(waiting, unreached);
            let after = after.observing(&self.known, &self.states, observed);
            ended.tried = (after != *tried).then_some(after);
        }
        ended
    }
}
