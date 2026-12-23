//! Why a session has no transcript to print, and what to do about it (ARCHITECTURE section 7.5).

use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::Json;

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
