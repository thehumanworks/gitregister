//! Why a remote was not done, in words that end with what to do, and what is remembered about it.

use register_core::ids::Time;
use register_core::sync::receive::Last;
use register_core::sync::transport::{Remote, RemoteRef, shown_url};
use register_core::sync::{Places, Reason, RemoteError, Success, words};
use register_host::transport::{Transport, TransportError, Words};
use register_host::{HostError, StoreError};

use super::receive::{Asked, By, Outcome, Run};
use super::state::Name;
use crate::advice;
use crate::machine::Machine;

/// Why a remote is not done.
#[derive(Clone)]
pub struct Stop {
    pub outcome: Outcome,
    /// What is still to be remembered about it, when the reason stays until somebody acts.
    pub reason: Option<Reason>,
    pub problem: String,
    /// What the remote or Git said, or the sentence in the place of it.
    pub words: Option<String>,
    /// Whether `words` is that sentence. The problem ends with it then.
    pub is_held: bool,
    /// The ref of the remote that it is about.
    pub about: RemoteRef,
    /// The URL that it is about, as it is configured, when it is about one.
    pub url: Option<String>,
}

impl Stop {
    /// A stop that is over when the command is run again.
    pub fn for_now(outcome: Outcome, problem: String) -> Stop {
        Stop {
            outcome,
            reason: None,
            problem,
            words: None,
            is_held: false,
            about: RemoteRef::ledger(),
            url: None,
        }
    }

    /// Somebody else has the store for longer than a command waits.
    pub fn busy() -> Stop {
        Stop::for_now(
            Outcome::Busy,
            "another gitregister command is running, so this one did not finish; try again."
                .to_string(),
        )
    }

    pub fn remembered(outcome: Outcome, reason: Reason, problem: String) -> Stop {
        Stop {
            reason: Some(reason),
            ..Stop::for_now(outcome, problem)
        }
    }
}

impl Run<'_> {
    /// Removes what is remembered of a failure that this success disproves. The caller has the lock in which it notes the
    /// success, so that what another run writes after it stays (model `AutoSync`, rule 9). A command that is no `sync` leaves
    /// alone what was remembered of the key and of a push.
    pub(super) fn disproved(
        &self,
        machine: &mut impl Machine,
        success: &Success<'_>,
    ) -> Result<(), Stop> {
        let is_of_sync = !matches!(success, Success::Received);
        if self.asked.is_dry || (is_of_sync && self.asked.by == By::OtherCommand) {
            return Ok(());
        }
        let of_host = |error| self.of_host(error);
        let file = self.files.read(machine, Name::Error).map_err(of_host)?;
        if file.is_some_and(|file| RemoteError::is_over(&file, success)) {
            self.files.remove(machine, Name::Error).map_err(of_host)?;
        }
        Ok(())
    }

    /// The same for a push of these refs that was just taken, for a caller that notes nothing else about it and so has no lock.
    pub(super) fn is_taken(
        &self,
        machine: &mut impl Machine,
        names: &[RemoteRef],
    ) -> Result<(), Stop> {
        self.lock(machine)?;
        let disproved = self.disproved(machine, &Success::Taken(names));
        let _ = machine.unlock(&self.layout.lock());
        disproved
    }

    /// Notes why the remote is not done, for `status` and for the next automatic run, in a hold of the lock of its own. When it
    /// does not get the lock nothing is remembered, and the next run meets the same failure.
    pub(super) fn remember(&self, machine: &mut impl Machine, stop: &mut Stop) {
        if stop.reason.is_some() && self.lock(machine).is_ok() {
            self.remember_locked(machine, stop);
            let _ = machine.unlock(&self.layout.lock());
        }
    }

    /// The same for a caller that has the lock. It is written once, by the run that failed, and not over a failure that says
    /// more to the automatic run (FORMATS section 6). The command says it now, so nothing more is said when the note cannot be
    /// written.
    pub(super) fn remember_locked(&self, machine: &mut impl Machine, stop: &mut Stop) {
        let (Some(reason), Ok(at)) = (stop.reason.take(), self.now(machine)) else {
            return;
        };
        let file = self.files.read(machine, Name::Error);
        if !file.is_ok_and(|file| RemoteError::is_kept(reason, file.as_deref())) {
            return;
        }
        let mut error = RemoteError::new(at, reason).about(stop.about.clone());
        if let Some(url) = &stop.url {
            error = error.at_url(url);
        }
        if let Some(words) = &stop.words {
            error = error.with_words(words);
        }
        if let Ok(bytes) = error.encode() {
            let _ = self.files.write(machine, Name::Error, &bytes);
        }
    }

    pub(super) fn now(&self, machine: &mut impl Machine) -> Result<Time, Stop> {
        Time::new(machine.now() / 1_000_000_000).ok_or_else(|| {
            Stop::for_now(
                Outcome::Incomplete,
                "the clock of this machine is wrong, and the time has to be noted. Set it right, then run the command again."
                    .to_string(),
            )
        })
    }

    pub(super) fn replaced(&self, last: &Last) -> Stop {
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

    pub(super) fn missing<M: Machine>(&self, machine: &mut M) -> Stop {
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

    pub(super) fn of_transport(&self, error: TransportError) -> Stop {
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
    pub(super) fn with_words(&self, stop: Stop, said: Words) -> Stop {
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

    pub(super) fn of_host(&self, error: HostError) -> Stop {
        Stop::for_now(
            Outcome::Incomplete,
            advice::of_host(&error, self.asked.program),
        )
    }

    /// The store or the ledger of this clone cannot be read or written. That is no error of the remote, so nothing is
    /// remembered about it, damage neither.
    pub(super) fn of_store(&self, error: StoreError) -> Stop {
        Stop::for_now(
            Outcome::Incomplete,
            advice::of_store(&error, self.asked.program),
        )
    }
}

/// What to do about a ledger that is not valid.
pub(super) const NOT_VALID: &str =
    "Ask those who push there to put it right; until then what is recorded here stays as it is.";

pub(super) fn not_valid(error: &str) -> String {
    let error = error.trim_end_matches('.');
    format!("its ledger is not valid, and nothing was merged. {error}. {NOT_VALID}")
}

pub(super) fn invalid(problem: String) -> Stop {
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
            "The URLs for fetch and for push are both shown as {} and differ only in a part that is not shown",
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
