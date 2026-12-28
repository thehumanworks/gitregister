//! Why a session has no transcript to print, and what to do about it (ARCHITECTURE section 7.5).

use register_core::event::RemoteName;
use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::Json;

use super::Lacks;
use crate::named::short;
use crate::output::Answer;
use crate::view::{State, present, text, time};
use crate::words::minute;

/// Why there is no transcript to print.
pub struct Missing {
    state: State,
    /// When it was purged or scrubbed.
    at: Option<Time>,
    /// The words for it, with what to do next.
    problem: String,
}

impl Missing {
    fn new(state: State, problem: String) -> Missing {
        Missing {
            state,
            at: None,
            problem,
        }
    }

    /// The answer: a program gets the state too, and the output is empty in every other form.
    pub fn answer(self, key: &SessionKey) -> Answer {
        let session = present([
            ("key", Some(text(key.as_str()))),
            ("id", Some(text(key.id().as_str()))),
        ]);
        let transcript = present([
            ("state", Some(text(self.state.as_str()))),
            ("removedAt", self.at.map(time)),
        ]);
        Answer {
            json: present([
                ("session", Some(Json::Object(session))),
                ("transcript", Some(Json::Object(transcript))),
            ]),
            ..Answer::failed(self.problem)
        }
    }
}

pub fn purged(key: &SessionKey, at: Time, program: &str) -> Missing {
    let problem = format!(
        "{} was purged at {}: its transcript was deleted and is never recorded again. '{program} sessions' lists what is recorded.",
        key.as_str(),
        minute(at)
    );
    Missing {
        at: Some(at),
        ..Missing::new(State::Purged, problem)
    }
}

pub fn never_captured(key: &SessionKey, program: &str) -> Missing {
    let problem = format!(
        "{} was never captured here, so there is no transcript. '{program} import <file>' records a session from its transcript, and '{program} sessions' lists what is recorded.",
        key.as_str()
    );
    Missing::new(State::NeverCaptured, problem)
}

pub fn not_here(key: &SessionKey, program: &str) -> Missing {
    let problem = format!(
        "the transcript of {} is not here: this clone does not have it. '{program} import <file>' records it from the file of the session, and '{program} sessions' lists what is known without it.",
        key.as_str()
    );
    Missing::new(State::NotHere, problem)
}

/// The transcript is not here, and these remotes may have it. Each comes with whether its ledger names the session.
pub fn elsewhere(
    key: &SessionKey,
    remotes: &[(RemoteName, bool)],
    snapshot: Option<&str>,
    program: &str,
) -> Missing {
    let key = key.as_str();
    let named = |knows: bool| {
        let remotes = remotes.iter().filter(|(_, it_knows)| *it_knows == knows);
        remotes
            .map(|(remote, _)| remote.as_str())
            .collect::<Vec<_>>()
    };
    let snapshot = snapshot.map_or(String::new(), |id| format!(" --snapshot {id}"));
    let command = format!("'{program} transcript {key}{snapshot} --fetch'");
    let who = match named(true).as_slice() {
        [] => format!("{command} asks {} for it.", listed(&named(false))),
        [one] => format!("The ledger of {one} names it, and {command} asks for it there."),
        some => format!(
            "The ledgers of {} name it, and {command} asks for it there.",
            listed(some)
        ),
    };
    let problem = format!(
        "the transcript of {key} is not here: this clone does not have it. {who} '{program} import <file>' records it from the file of the session."
    );
    Missing::new(State::NotHere, problem)
}

fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Remotes were to be asked, and none is enabled.
pub(super) fn nobody_asked(lacks: &Lacks, program: &str) -> Missing {
    let problem = format!(
        "{}, and there is no remote to ask: '{program} fetch <remote>' reads the ledger of one and enables it. {}",
        lead(lacks),
        what_else(lacks, program)
    );
    Missing::new(state(lacks), problem)
}

/// Remotes were asked, and none gave it. `said` is what each of them answered.
pub(super) fn not_got(lacks: &Lacks, said: &[String], program: &str) -> Missing {
    let problem = format!(
        "{}, and no remote gave it. {} {}",
        lead(lacks),
        said.join(" "),
        what_else(lacks, program)
    );
    Missing::new(state(lacks), problem)
}

/// A purge at the same time could not be kept out, and could leave the transcript here.
pub(super) fn without_locks(lacks: &Lacks, program: &str) -> Missing {
    let problem = format!(
        "{}, and nothing was fetched: the file system of this clone has no locks, so a purge at the same time could leave the transcript here. Run this in a clone on a file system that has locks, such as a local disk. {}",
        lead(lacks),
        what_else(lacks, program)
    );
    Missing::new(state(lacks), problem)
}

fn lead(lacks: &Lacks) -> String {
    let key = lacks.session.as_str();
    match state(lacks) {
        State::Older => format!("the current state of {key} is not here"),
        State::NeverCaptured => format!("{key} was never captured here"),
        _ => format!("the transcript of {key} is not here"),
    }
}

fn state(lacks: &Lacks) -> State {
    match lacks.is_captured {
        _ if lacks.has_older => State::Older,
        true => State::NotHere,
        false => State::NeverCaptured,
    }
}

fn what_else(lacks: &Lacks, program: &str) -> String {
    let key = lacks.session.as_str();
    match lacks.has_older {
        true => {
            format!("'{program} transcript {key}' prints the older state that this clone has.")
        }
        false => format!("'{program} import <file>' records it from the file of the session."),
    }
}

pub fn newer(key: &SessionKey) -> Missing {
    let problem = format!(
        "a newer gitregister wrote what is recorded of {}. Update gitregister to read it.",
        key.as_str()
    );
    Missing::new(State::Newer, problem)
}

/// `why` ends with what to do next.
pub fn damaged(key: &SessionKey, why: &str) -> Missing {
    // Said once is enough.
    let why = why.strip_prefix("The register is damaged: ").unwrap_or(why);
    let problem = format!(
        "the transcript of {} is damaged, so nothing of it is printed. {why}",
        key.as_str()
    );
    Missing::new(State::Damaged, problem)
}

/// `last` is when the last capture was scrubbed.
pub fn all_scrubbed(key: &SessionKey, last: Option<Time>, program: &str) -> Missing {
    let problem = format!(
        "no capture of {} is left: it was scrubbed{}. '{program} import <file>' records the session again when its file has changed or more of it is redacted.",
        key.as_str(),
        at_minute(last)
    );
    Missing {
        at: last,
        ..Missing::new(State::Scrubbed, problem)
    }
}

/// One capture was scrubbed, and there is another.
pub fn scrubbed_one(
    key: &SessionKey,
    snapshot: &SnapshotId,
    at: Option<Time>,
    program: &str,
) -> Missing {
    let (id, key) = (short(snapshot.as_str()), key.as_str());
    let problem = format!(
        "snapshot {id} of {key} was scrubbed{}. '{program} transcript {key}' prints the capture that is left.",
        at_minute(at)
    );
    Missing {
        at,
        ..Missing::new(State::Scrubbed, problem)
    }
}

fn at_minute(at: Option<Time>) -> String {
    at.map(|at| format!(" at {}", minute(at)))
        .unwrap_or_default()
}
