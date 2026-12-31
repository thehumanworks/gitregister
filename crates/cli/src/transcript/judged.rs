//! What is said of the tree of a session that a remote has: whether it may be kept, and why it did not come (ARCHITECTURE sections
//! 5.5 and 7.2, DECISIONS D93 points 2 and 3).

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionKey};
use register_core::ledger::Ledger;
use register_core::sync::demand::{Judgment, Refused, judge, refused};
use register_core::sync::{cut_words, words::held_back};
use register_host::transport::{TransportError, Words};
use register_host::{HostError, Store, StoreError};

use crate::advice;
use crate::machine::Machine;
use crate::sync::receive::{Outcome, Stop};

/// It did not work.
pub(super) struct Failure {
    /// Why, in words of gitregister.
    pub words: String,
    /// What Git or the remote said, line by line.
    pub git: Vec<String>,
}

/// What the checks found.
pub(super) enum Checked {
    /// All of it can be kept, with the words for when the clone lacks something still.
    Whole(&'static str),
    Purged,
    NotDescribed(Refused),
    Refused(Refused),
}

/// The checks of ARCHITECTURE section 7.2, the cheap ones first: no transcript is read of a tree that is refused anyway.
pub(super) fn check<M: Machine>(
    store: &mut Store<'_, M>,
    (session, commit): (&SessionKey, &CommitId),
    ledger: &Ledger,
) -> Result<Checked, StoreError> {
    let held = store.read_session_at(session, commit)?;
    store.check_transcript_sizes(&held)?;
    let ids = held.snapshots();
    let manifests = ids.iter().filter_map(|id| held.manifest(id));
    match judge(ledger, session, manifests) {
        Judgment::Keep => {}
        Judgment::Purged => return Ok(Checked::Purged),
        Judgment::NotDescribed(why) => return Ok(Checked::NotDescribed(why)),
        Judgment::Refused(why) => return Ok(Checked::Refused(why)),
    }
    let state = ledger.session(session);
    let is_current = ids.iter().any(|id| {
        state
            .as_ref()
            .is_some_and(|state| state.current().contains(id))
    });
    let words = match is_current {
        true => "has another state of it, and not this one.",
        false => "has only an older state.",
    };
    store.read_content(held, None)?;
    Ok(Checked::Whole(words))
}

/// The word for an error that is about the tree of the remote and not about this clone.
pub(super) fn refusal_of(error: &StoreError) -> Option<Refused> {
    match error {
        StoreError::Session { error, .. } => Some(refused(&error.problem)),
        // A small tree can have a listing without an end.
        StoreError::TooLarge { .. } | StoreError::Host(HostError::OutputTooLarge { .. }) => {
            Some(Refused::OverLimit)
        }
        StoreError::SessionCommit { .. } | StoreError::Damaged { .. } => Some(Refused::NotASession),
        _ => None,
    }
}

/// The word for what a transport found in the place of a session, when the commit came or was here.
pub(super) fn unfit(error: &TransportError) -> Option<Refused> {
    match error {
        TransportError::NotCommit { .. } | TransportError::NotWhole { .. } => {
            Some(Refused::NotASession)
        }
        TransportError::Host(HostError::OutputTooLarge { .. })
        | TransportError::Store(
            StoreError::TooLarge { .. } | StoreError::Host(HostError::OutputTooLarge { .. }),
        ) => Some(Refused::OverLimit),
        _ => None,
    }
}

/// What a remote answered when a fetch did not work, with the words that `fetch` has for it.
pub(super) fn of_transport(error: TransportError, remote: &RemoteName, program: &str) -> Failure {
    let problem = match &error {
        TransportError::Host(error) => advice::of_host(error, program),
        TransportError::Store(error) => advice::of_store(error, program),
        error => error.for_program(program).to_string(),
    };
    let outcome = match &error {
        TransportError::Unreachable { .. } => Outcome::Unreachable,
        TransportError::Refused(_) => Outcome::Unfit,
        _ => Outcome::Incomplete,
    };
    let said = match &error {
        TransportError::Unreachable { words, .. } | TransportError::NotFetched { words, .. } => {
            Some(words)
        }
        _ => None,
    };
    match said {
        Some(Words::Passed(words)) => failed(outcome, &problem, Some(words)),
        Some(Words::HeldBack { status }) => {
            let held = held_back(remote, *status);
            failed(outcome, &format!("{problem} {held}"), None)
        }
        None => failed(outcome, &problem, None),
    }
}

/// Why the receiving half stopped, with the words that `fetch` has for it.
pub(super) fn of_stop(stop: Stop) -> Failure {
    let said = stop.words.filter(|_| !stop.is_held);
    failed(stop.outcome, &stop.problem, said.as_deref())
}

/// `said` is what Git or the remote said. As much of it is passed on as `fetch` prints.
fn failed(outcome: Outcome, problem: &str, said: Option<&str>) -> Failure {
    let said = cut_words(said.unwrap_or_default()).lines();
    let said = said.filter(|line| !line.trim().is_empty());
    Failure {
        words: format!("{}: {problem}", outcome.as_str()),
        git: said.map(str::to_string).collect(),
    }
}
