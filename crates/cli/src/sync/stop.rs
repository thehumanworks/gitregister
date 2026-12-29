//! Why a remote was not done, in words that end with what to do, and what is remembered about it.

use register_core::event::RemoteName;
use register_core::ids::Time;
use register_core::sync::receive::Last;
use register_core::sync::transport::{Remote, RemoteRef, shown_url};
use register_core::sync::{Parsed, Places, Reason, RemoteError, words};
use register_host::transport::{Transport, TransportError, Words};
use register_host::{HostError, Layout, StoreError};

use super::receive::{Asked, Outcome, Run};
use super::state::{Files, Name};
use crate::advice;
use crate::machine::Machine;

/// Why a remote is not done.
#[derive(Clone)]
pub struct Stop {
    pub outcome: Outcome,
    /// What is remembered about it, when the reason stays until somebody acts.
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

/// A person asks to try again, before even the first pending deletion of this remote.
pub(super) fn begin_again(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
) -> Result<(), HostError> {
    let files = Files::find(machine, layout, remote)?;
    if files.of_other().is_none() && files.link(machine)?.is_none() {
        files.remove(machine, Name::Error)?;
    }
    Ok(())
}

/// A weaker failure cannot hide one that takes a different success to disprove (D103).
fn priority(reason: Reason) -> u8 {
    match reason {
        Reason::Unsigned => 3,
        Reason::Refused => 2,
        Reason::Invalid | Reason::Replaced | Reason::Missing => 1,
        Reason::Incomplete => 0,
    }
}

impl Run<'_> {
    /// What was remembered about the remote is over, because a person tries it again.
    pub(super) fn forget_error(&self, machine: &mut impl Machine) -> Result<(), Stop> {
        let removed = self.files.remove(machine, Name::Error);
        removed.map(|_| ()).map_err(|error| self.of_host(error))
    }

    /// The remote gave its ledger, so what was remembered about that is over, and so is a note that is damaged. What is about a push
    /// stays, and what a newer version wrote, which may be: otherwise one `fetch` would make the next automatic run push again
    /// (REQ-SYNC-005).
    pub(super) fn finish(&self, machine: &mut impl Machine) -> Result<(), Stop> {
        let error = self.files.read(machine, Name::Error);
        let error = error.map_err(|error| self.of_host(error))?;
        let is_over = match error.map(|bytes| RemoteError::parse(&bytes)) {
            Some(Ok(Parsed::Known(error))) => error.reason().is_of_fetch(),
            Some(Ok(Parsed::Newer)) | None => false,
            Some(Err(_)) => true,
        };
        match is_over {
            true => self.forget_error(machine),
            false => Ok(()),
        }
    }

    /// In the hold in which a signature or an accepted push is noted, only a failure of
    /// that kind (and for that ref) is over. A purge by itself has no last look at pushes
    /// and therefore may lift neither failure.
    pub(super) fn proved(
        &self,
        machine: &mut impl Machine,
        now: impl FnOnce(&RemoteError) -> bool,
    ) {
        if let Ok(Some(bytes)) = self.files.read(machine, Name::Error)
            && let Ok(Parsed::Known(error)) = RemoteError::parse(&bytes)
            && now(&error)
        {
            let _ = self.files.remove(machine, Name::Error);
        }
    }

    /// The receiving half and the key note their own failures before releasing the lock.
    /// A refusal is noted once, here, only if the lock is obtained.
    pub(super) fn remember_after(&self, machine: &mut impl Machine, stop: &Stop) {
        if !self.asked.is_dry
            && !matches!(stop.reason, None | Some(Reason::Unsigned))
            && self.lock(machine).is_ok()
        {
            self.remember(machine, stop);
            let _ = machine.unlock(&self.layout.lock());
        }
    }

    /// Notes why the remote is not done, for `status` and for the next automatic run. The command says it now, so nothing
    /// more is said when the note cannot be written.
    pub(super) fn remember(&self, machine: &mut impl Machine, stop: &Stop) {
        let (Some(reason), Ok(at)) = (stop.reason, self.now(machine)) else {
            return;
        };
        if reason != Reason::Unsigned {
            let Ok(last) = self.files.read(machine, Name::Error) else {
                return;
            };
            if let Some(bytes) = last {
                let Ok(Parsed::Known(old)) = RemoteError::parse(&bytes) else {
                    return;
                };
                if reason == Reason::Incomplete || priority(old.reason()) > priority(reason) {
                    return;
                }
            }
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
        let restore = format!(
            "'{program} sync --restore {remote}' joins it with the one that was accepted before"
        );
        let problem = match last {
            Last::Unreadable => format!(
                "the record of what was accepted from it cannot be read, because it is damaged or a newer gitregister wrote it, so the ledger that is there now was not merged. Update gitregister if there is a newer one; otherwise {accept}."
            ),
            Last::Nothing | Last::Commit(_) => format!(
                "its ledger does not continue the one that was accepted from it before, so somebody replaced the shared history, and it was not merged. Ask those who push there. {restore}, and {accept}."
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
            "the ledger that was accepted from it is gone from there. What is recorded here stays.{cause} '{program} sync --restore {remote}' publishes it again, and '{program} sync --accept {remote}' accepts that there is none."
        );
        Stop::remembered(Outcome::Missing, Reason::Missing, problem)
    }

    pub(super) fn of_transport(&self, error: TransportError) -> Stop {
        let problem = error.for_program(self.asked.program).to_string();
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
