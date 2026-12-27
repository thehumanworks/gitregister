//! What `why` prints of what was found.

use register_adapters::Moment;
use register_core::ids::SessionKey;
use register_core::json::Json;
use register_core::written::LEAST_BYTES;
use register_render::terminal::Safe;

use super::search::Written;
use super::{Blamed, Found, Looked, Reason};
use crate::blame::IS_CUT;
use crate::output::{integer, object};
use crate::view::{State, UNKNOWN_CLASSES, agent, commit_line, present, steps_in_time, text, time};
use crate::words::{minute, things};

/// The most bytes of the ID of an entry that the text shows. The number of the entry is beside it.
const ID_BYTES: usize = 64;

/// The word for an answer that is certain.
const EXACT: &str = "exact";

pub fn lines(found: &Found, program: &str) -> Vec<Safe> {
    let result = found.reason.map_or(EXACT, Reason::result);
    let mut lines = vec![
        Safe::escape(result),
        Safe::default(),
        Safe::escape(&format!("{}:{}", found.path, found.line)),
    ];
    if let Some(reason) = found.reason {
        lines.push(labelled("reason", reason.as_str()));
        lines.extend(more(reason, found, program).map(|more| labelled("", &more)));
    }
    if let Some(blamed) = &found.blamed {
        lines.push(labelled("commit", &commit_line(&blamed.commit)));
    }
    let search = &found.search;
    match &search.written {
        Some((at, written)) => {
            lines.extend(search.looked.get(*at).map(about));
            lines.extend(call(written));
        }
        None => {
            for one in &search.looked {
                lines.push(about(one));
                lines.extend(missing(one, program).iter().map(|line| labelled("", line)));
            }
        }
    }
    let mut last = Vec::new();
    if let Some(one) = search
        .written
        .as_ref()
        .and_then(|(at, _)| search.looked.get(*at))
    {
        let key = one.facts.key.as_str();
        last.push(format!(
            "'{program} transcript {key}' prints the whole session."
        ));
    }
    last.extend(
        found
            .blamed
            .iter()
            .flat_map(|blamed| notes(blamed, found, program)),
    );
    if !last.is_empty() {
        lines.push(Safe::default());
    }
    lines.extend(last.iter().map(|line| Safe::escape(line)));
    lines
}

fn labelled(label: &str, text: &str) -> Safe {
    Safe::escape(&format!("  {label:12}{text}"))
}

/// What the reason means, where its word does not say it.
fn more(reason: Reason, found: &Found, program: &str) -> Option<String> {
    match reason {
        Reason::NoMatch => Some(
            "It may be a person's or a formatter's line, a shell command made it, or the call that wrote it could not be placed."
                .to_string(),
        ),
        Reason::TooShort => Some(format!(
            "With its neighbours of the same commit it has fewer than {LEAST_BYTES} bytes that are not blanks. No transcript was read."
        )),
        Reason::NoLink => {
            let blamed = found.blamed.as_ref()?;
            // The whole ID: a branch can have its first digits for a name.
            let id = blamed.commit.id.as_str();
            Some(match blamed.sessions.named.is_empty() {
                true => "No session is recorded for the commit.".to_string(),
                false => format!(
                    "The commit message names a session that is not recorded for it: see '{program} show {id}'."
                ),
            })
        }
        Reason::NotCommitted | Reason::Missing(_) => None,
    }
}

/// The line about a session.
fn about(one: &Looked) -> Safe {
    let shown = one.shown();
    let mut words = vec![one.facts.key.as_str().to_string()];
    if let Some(body) = shown.body() {
        words.extend([agent(body), minute(body.ended()), steps_in_time(body)]);
    }
    words.extend(shown.family());
    labelled("session", &words.join("  "))
}

/// Why the transcript of a session is not here, and what brings it.
fn missing(one: &Looked, program: &str) -> Vec<String> {
    let shown = one.shown();
    let state = shown.state();
    let mut lines = Vec::new();
    if state != State::Here {
        lines.push(shown.state_line(program));
    }
    if state == State::NotHere {
        let key = one.facts.key.as_str();
        lines.push(format!(
            "'{program} transcript {key} --fetch' gets it from a remote"
        ));
    }
    lines
}

/// The tool call and the prompt in force.
fn call(written: &Written) -> Vec<Safe> {
    let mut words = Vec::from_iter(written.name.clone());
    words.extend(written.at.and_then(Moment::time).map(minute));
    let place = &written.place;
    words.push(match &place.id {
        Some(id) => {
            let shown = id.get(..id.floor_char_boundary(ID_BYTES)).unwrap_or(id);
            let more = if shown.len() < id.len() { "…" } else { "" };
            format!("entry {}, ID {shown}{more}", place.number)
        }
        None => format!("entry {}, line {}", place.number, place.line),
    });
    let mut lines = vec![labelled("tool", &words.join("  "))];
    if let Some(summary) = &written.summary {
        lines.extend(start("summary", summary));
    }
    lines.extend(left_out(written.left_out));
    let Some(prompt) = &written.prompt else {
        lines.push(labelled("prompt", "none before the call"));
        return lines;
    };
    lines.extend(start("prompt", &prompt.start.text));
    lines.extend(left_out(prompt.start.left_out));
    lines
}

/// The lines of the start of a text, the first one with its label.
fn start(label: &str, text: &str) -> impl Iterator<Item = Safe> {
    let labels = [label].into_iter().chain(std::iter::repeat(""));
    let lines = text.lines().zip(labels);
    lines.map(|(line, label)| labelled(label, line))
}

/// How much of a text is not shown, if anything.
fn left_out(bytes: u64) -> Option<Safe> {
    let what = || format!("({} left out)", things(bytes, "byte"));
    (bytes > 0).then(|| labelled("", &what()))
}

/// How many sessions could not be read, when a call was found: one of them may have a later one. None when all could be read.
fn unread(found: &Found) -> Option<String> {
    found.search.written.as_ref()?;
    let looked = found.search.looked.iter();
    let count = looked.filter(|one| one.shown().state() != State::Here);
    let count = count.count() as u64;
    let which = match count {
        0 => return None,
        1 => "It",
        _ => "One of them",
    };
    let sessions = things(count, "session");
    Some(format!(
        "{sessions} could not be read. {which} may have written the line later."
    ))
}

/// Why there can be more to know than what is said.
fn notes(blamed: &Blamed, found: &Found, program: &str) -> Vec<String> {
    let mut notes = Vec::from_iter(unread(found));
    if blamed.sessions.may_miss_something() {
        let id = blamed.commit.id.as_str();
        notes.push(format!(
            "There may be more to know of the commit's sessions: '{program} show {id}' says why."
        ));
    }
    if found.search.without_started {
        notes.push(
            "The register is too large to be read whole, so the sessions that these ones started were not looked at."
                .to_string(),
        );
    }
    if blamed.is_cut {
        notes.push(IS_CUT.to_string());
    }
    if blamed.has_unknown_classes || found.search.has_unknown {
        notes.push(UNKNOWN_CLASSES.to_string());
    }
    notes
}

/// The document of FORMATS section 8.
pub fn json(found: &Found, program: &str) -> Vec<(String, Json)> {
    let search = &found.search;
    let blamed = found.blamed.as_ref();
    // The text says why.
    let may_be_incomplete = blamed.is_some_and(|one| !notes(one, found, program).is_empty());
    let written = search.written.as_ref();
    let session = written.and_then(|(at, _)| search.looked.get(*at));
    let call = written.map(|(_, written)| written.as_ref());
    let sessions = search.looked.iter().map(|one| {
        let state = one.shown().state();
        named(one, Some(text(state.as_str())))
    });
    let result = found.reason.map_or(EXACT, Reason::result);
    present([
        ("path", Some(text(&found.path))),
        ("line", Some(integer(found.line))),
        ("rev", found.rev.as_ref().map(|rev| text(rev.as_str()))),
        ("result", Some(text(result))),
        ("reason", found.reason.map(|reason| text(reason.as_str()))),
        ("commit", blamed.and_then(|blamed| blamed.document.clone())),
        ("session", session.map(|one| named(one, None))),
        ("sessions", Some(Json::Array(sessions.collect()))),
        ("tool", call.map(tool)),
        (
            "prompt",
            call.and_then(|call| call.prompt.as_ref()).map(|prompt| {
                object([
                    ("text", text(&prompt.start.text)),
                    ("bytesLeftOut", integer(prompt.start.left_out)),
                    ("entry", text(&prompt.place.in_document())),
                ])
            }),
        ),
        ("mayBeIncomplete", Some(Json::Bool(may_be_incomplete))),
    ])
}

/// A session by its key and ID, with the one that started it: a sub-agent never looks as if it stood alone (REQ-CAPTURE-010).
fn named(one: &Looked, state: Option<Json>) -> Json {
    let names = |key: &SessionKey| {
        [
            ("key", Some(text(key.as_str()))),
            ("id", Some(text(key.id().as_str()))),
        ]
    };
    let parent = one.shown().parent().map(names);
    let parent = parent.map(|parent| Json::Object(present(parent)));
    let [key, id] = names(&one.facts.key);
    Json::Object(present([key, id, ("state", state), ("parent", parent)]))
}

fn tool(call: &Written) -> Json {
    let at = call.at.and_then(Moment::time).map(time);
    Json::Object(present([
        ("name", call.name.as_deref().map(text)),
        ("summary", call.summary.as_deref().map(text)),
        ("at", at),
        ("entry", Some(text(&call.place.in_document()))),
        ("bytesLeftOut", Some(integer(call.left_out))),
    ]))
}
