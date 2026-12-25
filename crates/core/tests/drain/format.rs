//! A format of transcripts for the tests: one JSON object in a line, the first with the session, and with what a link
//! decision takes in the others.

use std::sync::Arc;

use register_core::capture;
use register_core::drain::{Stated, StatedCall, StatedEdit};
use register_core::ids::{SessionKey, Time};
use register_core::json::{self, Json};
use register_core::link::HexWords;
use register_core::record::{Provider, derive_prompt};
use register_kernel::redact::Redacted;

use crate::events::{HERE, time};

pub const FORMAT: &str = "test-jsonl";

/// The first line of a transcript.
pub fn header(session: &str, parent: Option<&str>) -> String {
    let parent = parent.map_or(String::new(), |parent| format!(",\"parent\":\"{parent}\""));
    format!("{{\"session\":\"{session}\"{parent}}}\n")
}

/// A line with nothing but a time.
pub fn moment(at: u64) -> String {
    format!("{{\"at\":{at}}}\n")
}

/// The line of an edit in `HERE`.
pub fn edit(at: u64, file: &str) -> String {
    format!("{{\"at\":{at},\"edit\":\"{HERE}/{file}\"}}\n")
}

/// The line of an edit anywhere.
pub fn edit_at(at: u64, path: &str) -> String {
    format!("{{\"at\":{at},\"edit\":\"{path}\"}}\n")
}

/// The line that says that edits were left out.
pub fn left_out() -> String {
    "{\"left_out\":1}\n".to_string()
}

/// The line of a shell call in `HERE`. One that is open has no end and no output.
pub fn call(at: u64, end: Option<(u64, &str)>, command: &str) -> String {
    let end = end.map_or(String::new(), |(end, output)| {
        format!(",\"end\":{end},\"output\":\"{output}\"")
    });
    format!("{{\"at\":{at},\"command\":\"{command}\"{end}}}\n")
}

fn lines(transcript: &Redacted) -> Vec<Json> {
    let lines = transcript.as_str().lines();
    lines
        .filter_map(|line| json::parse(line.as_bytes(), json::Limits::TRANSCRIPT_LINE).ok())
        .collect()
}

fn has_left_out(lines: &[Json]) -> bool {
    lines.iter().any(|line| line.get("left_out").is_some())
}

fn text<'a>(line: &'a Json, key: &str) -> Option<&'a str> {
    line.get(key)?.as_str()
}

fn moment_of(line: &Json, key: &str) -> Option<Time> {
    Some(time(line.get(key)?.as_u64()?))
}

fn times(lines: &[Json]) -> Option<(Time, Time)> {
    let all = lines
        .iter()
        .flat_map(|line| [moment_of(line, "at"), moment_of(line, "end")]);
    let all: Vec<Time> = all.flatten().collect();
    Some((*all.iter().min()?, *all.iter().max()?))
}

/// What a capture reads.
pub fn read_for_capture(
    _: &str,
    _: capture::Given<'_>,
    transcript: &Redacted,
) -> Result<capture::Facts, capture::Unread> {
    captured(transcript).ok_or(capture::Unread::NoTranscript)
}

fn captured(transcript: &Redacted) -> Option<capture::Facts> {
    let lines = lines(transcript);
    let session = SessionKey::new(text(lines.first()?, "session")?)?;
    Some(capture::Facts {
        is_session_given: false,
        parent: text(&lines[0], "parent").and_then(SessionKey::new),
        provider: Provider::new(session.provider(), None, None, None, None).ok()?,
        session,
        times: times(&lines),
        prompts: 0,
        responses: 0,
        tools: 0,
        tokens: None,
        directories: vec![HERE.to_string()],
        has_more_directories: false,
        files: lines
            .iter()
            .filter_map(|line| Some(text(line, "edit")?.to_string()))
            .collect(),
        has_more_files: has_left_out(&lines),
        title: lines
            .iter()
            .find_map(|line| Some(text(line, "prompt")?.to_string())),
        prompt: lines
            .iter()
            .find_map(|line| derive_prompt(text(line, "prompt")?)),
    })
}

/// What is known of a transcript that says everything itself.
pub fn given(session: &SessionKey) -> capture::Given<'_> {
    capture::Given {
        session,
        path: None,
        directory: None,
    }
}

/// What the link decision reads.
pub fn read_facts(_: &str, _: capture::Given<'_>, transcript: &Redacted) -> Option<Stated> {
    let lines = lines(transcript);
    let cwd: Arc<str> = Arc::from(HERE);
    let edits = lines.iter().filter_map(|line| {
        Some(StatedEdit {
            at: moment_of(line, "at"),
            path: text(line, "edit")?.to_string(),
        })
    });
    let calls = lines.iter().filter_map(|line| {
        Some(StatedCall {
            start: moment_of(line, "at"),
            end: moment_of(line, "end"),
            cwd: Some(Arc::clone(&cwd)),
            command: Some(text(line, "command")?.to_string()),
            words: text(line, "output").map(HexWords::of),
        })
    });
    Some(Stated {
        parent: text(lines.first()?, "parent").and_then(SessionKey::new),
        times: times(&lines),
        edits: edits.collect(),
        calls: calls.collect(),
        is_partial: has_left_out(&lines),
    })
}
