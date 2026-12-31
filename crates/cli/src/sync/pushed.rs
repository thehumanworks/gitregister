//! A push and what is said about one that the remote did not take (ARCHITECTURE section 5.5, "What a push did").

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionId};
use register_core::plan::{Draft, StorePlan, Word};
use register_core::sync::Reason;
use register_core::sync::transport::{Answer, Ask, Change, Remote, RemoteRef};
use register_host::transport::{
    End, NoAnswer, Pushed, Transport, TransportError, is_partial_clone,
};
use register_host::{Applied, Drafted, Locked, StoreError};

use super::gate::Rests;
use super::leaving;
use super::receive::{Outcome, Run};
use super::stop::Stop;
use super::synced::{Base, Ended, Published, StandsOn, Synced};
use crate::machine::Machine;
use crate::place::open;

/// How often the refs of the store are planned, when other writers without a lock move them meanwhile.
const PLANS: usize = 3;

/// What the pushes of some changes came to.
pub(super) struct Ends {
    pub ends: BTreeMap<RemoteRef, End>,
    /// Those that the remote can have taken although nobody heard so.
    unclear: BTreeSet<RemoteRef>,
    /// The last push, which has the words about what is not done.
    last: Pushed,
    /// Why what was refused was not pushed again.
    stopped: Option<Ended>,
    place: Remote,
}

impl Ends {
    /// Whether the remote took this change, or can have taken it.
    pub(super) fn can_have(&self, name: &RemoteRef) -> bool {
        self.ends.get(name) == Some(&End::Taken) || self.unclear.contains(name)
    }
}

/// A push that did not come to an end.
pub(super) struct NotPushed {
    pub ended: Ended,
    /// Whether the remote can have taken it all the same.
    pub can_be_there: bool,
}

impl From<NotPushed> for Ended {
    fn from(not_pushed: NotPushed) -> Ended {
        not_pushed.ended
    }
}

/// What is kept of the sessions on the remote after a look or a push.
#[derive(Default)]
pub(super) struct Kept {
    /// Whether one of them was purged since the run read the ledger of this clone. It is not kept then.
    pub was_purged: bool,
    /// What a person should know, a sentence each.
    pub notes: Vec<String>,
}

/// What was refused.
pub(super) struct Refused<'a> {
    pub name: &'a RemoteRef,
    /// What it is, for a sentence.
    pub what: String,
    /// Whether the remote has a branch that is called like the ref.
    pub has_branch_like: bool,
}

impl Run<'_> {
    /// Makes commits for the remote in the store. `sessions` are those whose content is in them, chosen from the ledger of this
    /// clone at `known`. When one of them was purged since, nothing is written: the content would lie in the store after the
    /// removal, and no ref would lead to it.
    pub(super) fn make(
        &self,
        machine: &mut impl Machine,
        draft: &Draft<'_>,
        known: Option<&CommitId>,
        sessions: &[SessionId],
    ) -> Result<Drafted, Ended> {
        let lock = self.lock(machine).map_err(Ended::here)?;
        let made = self.make_locked(machine, draft, known, sessions, lock);
        let _ = machine.unlock(&self.layout.lock());
        made
    }

    fn make_locked(
        &self,
        machine: &mut impl Machine,
        draft: &Draft<'_>,
        known: Option<&CommitId>,
        sessions: &[SessionId],
        lock: Locked,
    ) -> Result<Drafted, Ended> {
        let of_store = |error| Ended::here(self.of_store(error));
        if !sessions.is_empty() {
            let head = open(machine, self.layout).ledger_head().map_err(of_store)?;
            let purged = self.purged_since(machine, known, head.as_ref(), sessions);
            if !purged.map_err(Ended::here)?.is_empty() || known != head.as_ref() {
                return Err(Ended::Moved);
            }
        }
        let made = open(machine, self.layout).draft(draft, lock);
        made.map_err(of_store)
    }

    /// Notes what a try stands on. A dry run makes nothing, and the commit that it has for the ledger was never written here.
    pub(super) fn stand(&self, base: &Base, done: &mut Synced) {
        done.stands_on = (!self.asked.is_dry).then(|| StandsOn {
            head: base.head.clone(),
            made: BTreeSet::new(),
        });
    }

    /// The end of a try. A fault of this clone is none when another command, such as a purge, has changed the register since the
    /// try read it: what is missing then is what that command took away, and the next try works from what is there.
    pub(super) fn or_moved<T>(
        &self,
        machine: &mut impl Machine,
        ended: Result<T, Ended>,
        done: &mut Synced,
    ) -> Result<T, Ended> {
        let stands_on = done.stands_on.take();
        // Between checking a draft and pushing it a removal can take its last copy. That can
        // give no answer from Git at all. Say what changed here, without assuming anything
        // about the remote or repeating a push whose result is unknown.
        if matches!(ended, Err(Ended::Stop(Published::Unreachable, _)))
            && let Some(base) = &stands_on
            && !base.made.is_empty()
            && open(machine, self.layout)
                .still_here(&base.made)
                .is_ok_and(|here| here != base.made)
        {
            let problem = format!(
                "the store changed during the push. A commit made for it is gone from this clone. Run '{} sync {}' again.",
                self.asked.program,
                self.remote.as_str()
            );
            return Err(Ended::here(Stop::for_now(Outcome::Incomplete, problem)));
        }
        let is_here = matches!(
            &ended,
            Err(Ended::Stop(Published::NotTried, stop)) if stop.outcome != Outcome::Busy
        );
        let Some(stands_on) = stands_on.filter(|_| is_here) else {
            return ended;
        };
        let mut store = open(machine, self.layout);
        let has_other = |head: Option<CommitId>| head != stands_on.head;
        let is_changed = store.ledger_head().is_ok_and(has_other)
            || store
                .still_here(&stands_on.made)
                .is_ok_and(|here| here != stands_on.made);
        match is_changed {
            true => Err(Ended::Moved),
            false => ended,
        }
    }

    /// The words for a commit that Git did not make and did not complain about.
    pub(super) fn not_made(&self) -> Stop {
        Stop::for_now(
            Outcome::Incomplete,
            format!(
                "the commit to send could not be made in the register, so what was to go in it did not go. Run '{} doctor'.",
                self.asked.program
            ),
        )
    }

    /// Pushes changes, and once more those that were refused: a remote can refuse for a moment, while it works on a ref beside
    /// them (DECISIONS D45). What the user decided is looked at before each push.
    pub(super) fn push(
        &self,
        machine: &mut impl Machine,
        changes: &[Change],
        rests: Rests<'_>,
    ) -> Result<Ends, NotPushed> {
        let first = self.push_once(machine, changes.to_vec(), rests)?;
        let mut unclear = BTreeSet::new();
        let mut all = Ends {
            ends: self.ends_of(machine, changes, &first, &mut unclear),
            unclear,
            last: first,
            stopped: None,
            place: rests.place().clone(),
        };
        let is_refused = |change: &&Change| all.ends.get(change.name()) == Some(&End::Refused);
        let left: Vec<Change> = changes.iter().filter(is_refused).cloned().collect();
        if left.is_empty() {
            return Ok(all);
        }
        match self.push_once(machine, left.clone(), rests) {
            Ok(again) => {
                let ends = self.ends_of(machine, &left, &again, &mut all.unclear);
                all.ends.extend(ends);
                all.last = again;
            }
            // What the remote took before is still there, and the caller counts it.
            Err(stopped) => {
                if stopped.can_be_there {
                    all.unclear
                        .extend(left.iter().map(|change| change.name().clone()));
                }
                all.stopped = Some(stopped.ended);
            }
        }
        Ok(all)
    }

    /// What became of each change. When Git reports nothing for the URL, no line for the ref and none for another name, that
    /// is no answer: the push reached nobody, or it was taken and the answer got lost, and then the remote has the new value.
    /// A line for another name alone is an answer: the branch of that name is the reason. What stays without an answer gets into
    /// `unclear`.
    fn ends_of(
        &self,
        machine: &mut impl Machine,
        changes: &[Change],
        pushed: &Pushed,
        unclear: &mut BTreeSet<RemoteRef>,
    ) -> BTreeMap<RemoteRef, End> {
        let mut ends: BTreeMap<RemoteRef, End> = pushed.ends.iter().cloned().collect();
        let not_known = pushed.ends.iter().filter(|(_, end)| *end == End::NotKnown);
        unclear.extend(not_known.map(|(name, _)| name.clone()));
        if !pushed.at.is_empty() {
            return ends;
        }
        let mut asked = Vec::new();
        for (name, end) in &mut ends {
            match end {
                End::Refused => {
                    *end = End::NotKnown;
                    unclear.insert(name.clone());
                }
                End::Moved => asked.push(Ask::Ref(name.clone())),
                End::Taken | End::NotKnown => {}
            }
        }
        if asked.is_empty() {
            return ends;
        }
        // Without an answer they stay moved, and the run starts again with a look of its own.
        let seen = Transport::new(machine, self.layout).look(self.remote, &asked);
        let is_asked = |change: &&Change| asked.contains(&Ask::Ref(change.name().clone()));
        for change in changes.iter().filter(is_asked) {
            match &seen {
                Ok(seen) if seen.at(change.name()) == change.new_value() => {
                    ends.insert(change.name().clone(), End::Taken);
                }
                Ok(_) => {}
                Err(_) => {
                    unclear.insert(change.name().clone());
                }
            }
        }
        ends
    }

    fn push_once(
        &self,
        machine: &mut impl Machine,
        changes: Vec<Change>,
        rests: Rests<'_>,
    ) -> Result<Pushed, NotPushed> {
        // An old Git can fetch into the store during a push from a partial clone, and the transport would not wait for the
        // lock. From any other clone a slow push keeps nobody from the store.
        let is_partial = is_partial_clone(machine);
        let before = |ended| NotPushed {
            ended,
            can_be_there: false,
        };
        let is_partial = is_partial.map_err(|error| before(Ended::here(self.of_host(error))))?;
        let mut lock = match is_partial || rests.is_asked_with_lock() {
            true => Some(self.lock(machine).map_err(Ended::here).map_err(before)?),
            false => None,
        };
        // To wait for the lock takes time in which the user can decide something else, so it comes first.
        let open = self.still_open(machine, rests);
        if !is_partial && lock.take().is_some() {
            let _ = machine.unlock(&self.layout.lock());
        }
        let pushed =
            open.map(|()| Transport::new(machine, self.layout).push(self.remote, changes, lock));
        if lock.is_some() {
            let _ = machine.unlock(&self.layout.lock());
        }
        let pushed = pushed.map_err(before)?;
        pushed.map_err(|error| NotPushed {
            // With every other one Git was not started.
            can_be_there: matches!(
                error,
                TransportError::Host(_) | TransportError::Unreachable { .. }
            ),
            ended: self.of_push(error),
        })
    }

    fn of_push(&self, error: TransportError) -> Ended {
        match error {
            TransportError::Store(StoreError::Busy) => Ended::Busy,
            // Nothing leads to what was made for the remote, so another command can have removed it.
            TransportError::NotWhole { .. } => Ended::NotWhole(Stop::for_now(
                Outcome::Incomplete,
                error.for_program(self.asked.program).to_string(),
            )),
            error => {
                let published = match &error {
                    TransportError::Refused(_) => Published::Unfit,
                    TransportError::Unreachable { .. } => Published::Unreachable,
                    _ => Published::NotTried,
                };
                // About a fetch these say that what came is not valid. Here it is what this clone has.
                let own = match &error {
                    TransportError::NotCommit { .. } | TransportError::Incomplete { .. } => {
                        Some(error.for_program(self.asked.program).to_string())
                    }
                    _ => None,
                };
                let mut stop = self.of_transport(error);
                if let Some(problem) = own {
                    (stop.outcome, stop.problem) = (Outcome::Incomplete, problem);
                }
                // What does not stay until somebody acts is not remembered.
                stop.reason = None;
                Ended::Stop(published, stop)
            }
        }
    }

    /// The end of a run whose push has no answer that can be told.
    pub(super) fn no_answer(&self, ends: Ends) -> Ended {
        let why = ends.last.no_answer.unwrap_or(NoAnswer::Other);
        let words = ends.last.words;
        let stop = self.of_transport(TransportError::Unreachable { why, words });
        // A failure to sign the push certificate precedes sending changes. Only advice
        // depends on Git's words, including for an URL for which those words are hidden.
        if !stop.is_held
            && stop.words.as_ref().is_some_and(|text| {
                text.lines()
                    .any(|line| line == "fatal: failed to sign the push certificate")
            })
        {
            let problem = format!(
                "Git did not start the push because it could not sign the push certificate. Check your signing key, then run '{} sync {}' again.",
                self.asked.program,
                self.remote.as_str()
            );
            return Ended::Stop(Published::Unreachable, Stop { problem, ..stop });
        }
        let problem = format!(
            "a push got no answer, so what it was to bring may not be there. {} Then run '{} sync {}' again.",
            stop.problem,
            self.asked.program,
            self.remote.as_str()
        );
        Ended::Stop(Published::Unreachable, Stop { problem, ..stop })
    }

    /// The end of a run in which the remote refused something twice.
    pub(super) fn refused(&self, refused: Refused<'_>, ends: Ends) -> Ended {
        if let Some(ended) = ends.stopped {
            return ended;
        }
        let (program, remote) = (self.asked.program, self.remote.as_str());
        let mut answers = ends
            .last
            .at
            .iter()
            .filter_map(|at| at.refs.get(refused.name));
        let reason = answers.find_map(|answer| match answer {
            Answer::NotTaken(words) => words.clone(),
            Answer::Taken(_) => None,
        });
        let name = refused.name.as_str();
        let problem = if refused.has_branch_like {
            format!(
                "the remote has a branch 'refs/heads/{name}', and Git cannot tell it from {}, which was therefore not sent. That branch has to be deleted on the remote: 'git push {remote} --delete refs/heads/{name}'. Then run '{program} sync {remote}' again.",
                refused.what
            )
        } else {
            let reason = reason.as_ref();
            let reason = reason.map_or(String::new(), |reason| format!(" ({reason})"));
            format!(
                "the remote refused {}{reason}. Whoever runs it decides who may write refs/register/*: ask for that, then run '{program} sync {remote}' again.",
                refused.what
            )
        };
        let mut stop = Stop::remembered(Outcome::Incomplete, Reason::Refused, problem);
        stop.about = refused.name.clone();
        stop.url = ends.place.push_urls().first().cloned();
        stop = self.with_words(stop, ends.last.words);
        if stop
            .words
            .as_ref()
            .is_none_or(|words| words.trim().is_empty())
        {
            stop.words = reason;
        }
        Ended::Stop(Published::Refused, stop)
    }

    /// Notes in the store what the refs of these sessions on the remote are now. There is none for one without a commit.
    /// `known` is the ledger of this clone that they were chosen from. A session that was purged since is not kept. `sent` are the
    /// commits that this run sent and that the remote has or can have: when such a session was purged, its file says that.
    pub(super) fn keep_sessions(
        &self,
        machine: &mut impl Machine,
        known: Option<&CommitId>,
        now: &BTreeMap<SessionId, Option<CommitId>>,
        sent: &BTreeMap<SessionId, CommitId>,
        from_sync_push: bool,
    ) -> Result<Kept, Stop> {
        if (now.is_empty() && sent.is_empty()) || self.asked.is_dry {
            return Ok(Kept::default());
        }
        let lock = self.lock(machine)?;
        if from_sync_push && !now.is_empty() {
            self.proved(machine, |error| {
                error.reason() == Reason::Refused
                    && error
                        .name()
                        .and_then(RemoteRef::session_id)
                        .is_some_and(|id| now.contains_key(&id))
            });
        }
        let kept = self.keep_locked(machine, known, now, sent, lock);
        let _ = machine.unlock(&self.layout.lock());
        kept
    }

    /// The same for a caller that has the lock.
    pub(super) fn keep_locked(
        &self,
        machine: &mut impl Machine,
        known: Option<&CommitId>,
        now: &BTreeMap<SessionId, Option<CommitId>>,
        sent: &BTreeMap<SessionId, CommitId>,
        lock: Locked,
    ) -> Result<Kept, Stop> {
        if self.asked.is_dry {
            return Ok(Kept::default());
        }
        let of_store = |error| self.of_store(error);
        let at = self.now(machine)?;
        let with_content = now.iter().filter(|(_, commit)| commit.is_some());
        let with_content = with_content.map(|(id, _)| id).chain(sent.keys());
        let with_content: BTreeSet<SessionId> = with_content.cloned().collect();
        let with_content: Vec<SessionId> = with_content.into_iter().collect();
        for _ in 0..PLANS {
            let mut store = open(machine, self.layout);
            let kept = store.remotes().map_err(of_store)?;
            let kept = kept.get(self.remote.as_str());
            let head = store.ledger_head().map_err(of_store)?;
            let purged = self.purged_since(machine, known, head.as_ref(), &with_content)?;
            let scrubbed =
                self.scrubbed_since(machine, known, head.as_ref(), &with_content, sent)?;
            let mut late = Vec::new();
            let mut notes = Vec::new();
            for (id, session) in &purged {
                let Some(commit) = sent.get(id) else {
                    continue;
                };
                match self.note_late(machine, session, commit, head.as_ref()) {
                    Ok(leaving) => late.push(leaving),
                    Err(problem) => notes.push(self.not_noted(session, &problem)),
                }
            }
            let mut plan = StorePlan::records(head, at, Word::Records, []);
            for (session, new) in now
                .iter()
                .filter(|(id, _)| !purged.contains_key(*id) && !scrubbed.contains(*id))
            {
                let old = kept.and_then(|kept| kept.sessions.get(session));
                if old == new.as_ref() {
                    continue;
                }
                plan.keep_remote_session(self.remote, session, old.cloned(), new.clone())
                    .map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
            }
            let is_done = plan.is_empty() || {
                let applied = open(machine, self.layout).apply(&plan, lock);
                applied.map_err(of_store)? != Applied::Moved
            };
            if is_done {
                if !late.is_empty() {
                    // What goes wrong stays in the files, and is said at the end of the command.
                    leaving::remove(machine, self.layout, &mut late, lock, self.asked.program);
                }
                return Ok(Kept {
                    was_purged: !purged.is_empty() || !scrubbed.is_empty(),
                    notes,
                });
            }
        }
        Err(self.of_store(StoreError::Busy))
    }
}
