//! A push and what is said about one that the remote did not take (ARCHITECTURE section 5.5, "What a push did").

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::plan::{Draft, StorePlan, Word};
use register_core::sync::Reason;
use register_core::sync::transport::{Answer, Ask, Change, Remote, RemoteRef};
use register_host::transport::{
    End, NoAnswer, Pushed, Transport, TransportError, is_partial_clone,
};
use register_host::{Applied, Drafted, StoreError};

use super::gate::Basis;
use super::receive::{Outcome, Run};
use super::stop::Stop;
use super::synced::{Ended, Published};
use crate::machine::Machine;
use crate::place::open;

/// How often the refs of the store are planned, when other writers without a lock move them meanwhile.
const PLANS: usize = 3;

/// What the pushes of some changes came to.
pub(super) struct Ends {
    pub ends: BTreeMap<RemoteRef, End>,
    /// The last push, which has the words about what is not done.
    last: Pushed,
    /// Why what was refused was not pushed again.
    stopped: Option<Ended>,
    place: Remote,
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
    /// Makes commits for the remote in the store.
    pub(super) fn make(
        &self,
        machine: &mut impl Machine,
        draft: &Draft<'_>,
    ) -> Result<Drafted, Stop> {
        let lock = self.lock(machine)?;
        let made = open(machine, self.layout).draft(draft, lock);
        let _ = machine.unlock(&self.layout.lock());
        made.map_err(|error| self.of_store(error))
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
        basis: &Basis,
    ) -> Result<Ends, Ended> {
        let first = self.push_once(machine, changes.to_vec(), basis)?;
        let mut all = Ends {
            ends: self.ends_of(machine, changes, &first),
            last: first,
            stopped: None,
            place: basis.place.clone(),
        };
        let is_refused = |change: &&Change| all.ends.get(change.name()) == Some(&End::Refused);
        let left: Vec<Change> = changes.iter().filter(is_refused).cloned().collect();
        if left.is_empty() {
            return Ok(all);
        }
        match self.push_once(machine, left.clone(), basis) {
            Ok(again) => {
                all.ends.extend(self.ends_of(machine, &left, &again));
                all.last = again;
            }
            // What the remote took before is still there, and the caller counts it.
            Err(ended) => all.stopped = Some(ended),
        }
        Ok(all)
    }

    /// What became of each change. When Git reports nothing for the URL, no line for the ref and none for another name, that
    /// is no answer: the push reached nobody, or it was taken and the answer got lost, and then the remote has the new value.
    /// A line for another name alone is an answer: the branch of that name is the reason.
    fn ends_of(
        &self,
        machine: &mut impl Machine,
        changes: &[Change],
        pushed: &Pushed,
    ) -> BTreeMap<RemoteRef, End> {
        let mut ends: BTreeMap<RemoteRef, End> = pushed.ends.iter().cloned().collect();
        if !pushed.at.is_empty() {
            return ends;
        }
        let mut asked = Vec::new();
        for (name, end) in &mut ends {
            match end {
                End::Refused => *end = End::NotKnown,
                End::Moved => asked.push(Ask::Ref(name.clone())),
                End::Taken | End::NotKnown => {}
            }
        }
        if asked.is_empty() {
            return ends;
        }
        // Without an answer they stay moved, and the run starts again with a look of its own.
        if let Ok(seen) = Transport::new(machine, self.layout).look(self.remote, &asked) {
            let is_asked = |change: &&Change| asked.contains(&Ask::Ref(change.name().clone()));
            for change in changes.iter().filter(is_asked) {
                if seen.at(change.name()) == change.new_value() {
                    ends.insert(change.name().clone(), End::Taken);
                }
            }
        }
        ends
    }

    fn push_once(
        &self,
        machine: &mut impl Machine,
        changes: Vec<Change>,
        basis: &Basis,
    ) -> Result<Pushed, Ended> {
        // An old Git can fetch into the store during a push from a partial clone, and the transport would not wait for the
        // lock. From any other clone a slow push keeps nobody from the store.
        let is_partial = is_partial_clone(machine);
        let is_partial = is_partial.map_err(|error| Ended::here(self.of_host(error)))?;
        let lock = match is_partial {
            true => Some(self.lock(machine).map_err(Ended::here)?),
            false => None,
        };
        // To wait for the lock takes time in which the user can decide something else, so it comes first.
        let open = self.still_open(machine, basis);
        let pushed =
            open.map(|()| Transport::new(machine, self.layout).push(self.remote, changes, lock));
        if lock.is_some() {
            let _ = machine.unlock(&self.layout.lock());
        }
        pushed?.map_err(|error| match error {
            TransportError::Store(StoreError::Busy) => Ended::Busy,
            // Nothing leads to what was made for the remote, so another command can have removed it.
            TransportError::NotWhole { .. } => {
                Ended::NotWhole(Stop::for_now(Outcome::Incomplete, error.to_string()))
            }
            error => {
                let published = match &error {
                    TransportError::Refused(_) => Published::Unfit,
                    TransportError::Unreachable { .. } => Published::Unreachable,
                    _ => Published::NotTried,
                };
                // About a fetch these say that what came is not valid. Here it is what this clone has.
                let own = match &error {
                    TransportError::NotCommit { .. } | TransportError::Incomplete { .. } => {
                        Some(error.to_string())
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
        })
    }

    /// The end of a run whose push has no answer that can be told.
    pub(super) fn no_answer(&self, ends: Ends) -> Ended {
        let why = ends.last.no_answer.unwrap_or(NoAnswer::Other);
        let words = ends.last.words;
        let stop = self.of_transport(TransportError::Unreachable { why, words });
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
    pub(super) fn keep_sessions(
        &self,
        machine: &mut impl Machine,
        now: &BTreeMap<SessionId, Option<CommitId>>,
    ) -> Result<(), Stop> {
        if now.is_empty() || self.asked.is_dry {
            return Ok(());
        }
        let at = self.now(machine)?;
        let lock = self.lock(machine)?;
        let mut keep = || {
            for _ in 0..PLANS {
                let mut store = open(machine, self.layout);
                let of_store = |error| self.of_store(error);
                let kept = store.remotes().map_err(of_store)?;
                let kept = kept.get(self.remote.as_str());
                let head = store.ledger_head().map_err(of_store)?;
                let mut plan = StorePlan::records(head, at, Word::Records, []);
                for (session, new) in now {
                    let old = kept.and_then(|kept| kept.sessions.get(session));
                    if old == new.as_ref() {
                        continue;
                    }
                    plan.keep_remote_session(self.remote, session, old.cloned(), new.clone())
                        .map_err(|error| Stop::for_now(Outcome::Incomplete, error.to_string()))?;
                }
                if plan.is_empty() || store.apply(&plan, lock).map_err(of_store)? != Applied::Moved
                {
                    return Ok(());
                }
            }
            Err(self.of_store(StoreError::Busy))
        };
        let kept = keep();
        let _ = machine.unlock(&self.layout.lock());
        kept
    }
}
