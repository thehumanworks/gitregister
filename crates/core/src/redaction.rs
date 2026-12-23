//! From the bytes of a transcript to the only form that may be stored: `Redacted` (ARCHITECTURE section 6).

use std::fmt;
use std::slice::Iter;

use register_kernel::redact::{AssembleError, Assembler, Redacted, Span, replace};

use crate::detect::{Custom, Finding, Role, is_secret_name, scan, scan_member};
use crate::json::{self, Json};

/// How a transcript is redacted.
pub struct Options<'a> {
    pub custom: &'a Custom,
    /// The most bytes of the input, and of the output.
    pub max_bytes: usize,
    /// The reader's limits for one line, normally `Limits::TRANSCRIPT_LINE`.
    pub line: json::Limits,
}

/// One marker that was written. It says where the secret was and never what it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub kind: &'static str,
    /// The line of the transcript, from 1.
    pub line: u64,
    /// The length of what the marker replaced, with the escapes of JSON decoded.
    pub bytes: u64,
}

/// A redacted transcript and what was found in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub transcript: Redacted,
    /// One entry per marker written, by line.
    pub found: Vec<Found>,
    pub lines: u64,
}

/// Why nothing was redacted. Then nothing may be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedactionError {
    InputTooLarge,
    OutputTooLarge,
    /// Markers made a JSON line longer than the reader's limit, so it could not be read back.
    LineTooLong {
        line: u64,
    },
    /// A bug: the detector of this kind, or the named step, gave something impossible.
    Internal(&'static str),
}

impl fmt::Display for RedactionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RedactionError::InputTooLarge => write!(
                f,
                "the transcript is over the size limit and is not stored; raise register.maxTranscriptBytes to keep it"
            ),
            RedactionError::OutputTooLarge => write!(
                f,
                "the redacted transcript is over the size limit and is not stored; raise register.maxTranscriptBytes to keep it"
            ),
            RedactionError::LineTooLong { line } => write!(
                f,
                "line {line} of the transcript is too long once its secrets are replaced, so the transcript is not stored; shorten or remove that line"
            ),
            RedactionError::Internal(part) => write!(
                f,
                "redaction failed ({part}), so the transcript is not stored; this is a bug in gitregister, please report it"
            ),
        }
    }
}

impl std::error::Error for RedactionError {}

/// The redacted form of a transcript.
pub fn redact_transcript(input: &[u8], options: &Options<'_>) -> Result<Outcome, RedactionError> {
    if input.len() > options.max_bytes {
        return Err(RedactionError::InputTooLarge);
    }
    let mut transcript = Assembler::new(options.max_bytes);
    let mut found = Vec::new();
    let mut lines: u64 = 0;
    for line in input.split_inclusive(|byte| *byte == b'\n') {
        lines = lines.saturating_add(1);
        let mut redaction = Line {
            options,
            number: lines,
            found: &mut found,
        };
        let content = line.strip_suffix(b"\n");
        let stored = redaction.redact(content.unwrap_or(line))?;
        transcript.text(&stored).map_err(output_error)?;
        if content.is_some() {
            transcript.structural(b"\n").map_err(output_error)?;
        }
    }
    Ok(Outcome {
        transcript: transcript.finish(),
        found,
        lines,
    })
}

/// The redacted form of one piece of text that is not a transcript (a title, a commit message shown in output).
pub fn redact_text(text: &str, custom: &Custom) -> Result<Redacted, RedactionError> {
    Ok(replace_findings(text, scan(text, custom))?.0)
}

fn output_error(error: AssembleError) -> RedactionError {
    match error {
        AssembleError::TooLarge => RedactionError::OutputTooLarge,
        AssembleError::NotStructural { .. } => RedactionError::Internal("structure"),
    }
}

/// `text` with a marker for every stretch of findings, and those stretches.
fn replace_findings(
    text: &str,
    findings: Vec<Finding>,
) -> Result<(Redacted, Vec<Finding>), RedactionError> {
    let merged = merge(findings);
    let spans: Vec<Span<'_>> = merged
        .iter()
        .map(|finding| Span {
            start: finding.start,
            end: finding.end,
            kind: finding.kind,
        })
        .collect();
    match replace(text, &spans) {
        Ok(redacted) => Ok((redacted, merged)),
        Err(error) => {
            let kind = merged.get(error.index).map_or("replace", |span| span.kind);
            Err(RedactionError::Internal(kind))
        }
    }
}

/// The findings as the kernel merges them: those that overlap or touch become one, with the kind of the first,
/// then of the longest. It is done here too because the report has one entry per marker.
fn merge(mut findings: Vec<Finding>) -> Vec<Finding> {
    // The sort is stable, so of equal findings the first stays first.
    findings.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut merged: Vec<Finding> = Vec::new();
    for finding in findings {
        match merged.last_mut() {
            Some(last) if finding.start <= last.end => last.end = last.end.max(finding.end),
            _ => merged.push(finding),
        }
    }
    merged
}

/// The redaction of one line.
struct Line<'a> {
    options: &'a Options<'a>,
    number: u64,
    found: &'a mut Vec<Found>,
}

/// What is still to be written of a container.
enum Unwritten<'a> {
    Items(Iter<'a, Json>),
    /// The members of an object, and the role of those with the key `value`.
    Members(Iter<'a, (String, Json)>, Role),
}

/// What an object like `{"name":"DB_PASSWORD","value":"…"}` says about its value.
fn role_of_value(members: &[(String, Json)]) -> Role {
    let is_secret =
        |(key, value): &(String, Json)| key == "name" && value.as_str().is_some_and(is_secret_name);
    if members.iter().any(is_secret) {
        Role::Secret
    } else {
        Role::Plain
    }
}

impl Line<'_> {
    /// The stored form of a line, given without its line feed.
    fn redact(&mut self, line: &[u8]) -> Result<Redacted, RedactionError> {
        if let Ok(value) = json::parse(line, self.options.line) {
            return self.json(&value);
        }
        let text = String::from_utf8_lossy(line);
        let redacted = self.replace(&text, scan(&text, self.options.custom))?;
        // Markers can make a line short enough to be JSON, or replace what was not JSON in it. It would be read
        // as JSON from now on, so it is stored as JSON. What `json` gives is JSON, so once is enough.
        match json::parse(redacted.as_bytes(), self.options.line) {
            Ok(value) => self.json(&value),
            Err(_) => Ok(redacted),
        }
    }

    /// The stored form of a JSON line. It does not recurse.
    fn json(&mut self, value: &Json) -> Result<Redacted, RedactionError> {
        let line = self.number;
        let error = |error| match output_error(error) {
            RedactionError::OutputTooLarge => RedactionError::LineTooLong { line },
            other => other,
        };
        let mut out = Assembler::new(self.options.line.max_bytes);
        let mut open: Vec<Unwritten> = Vec::new();
        let mut value = value;
        let mut role = Role::Plain;
        loop {
            // True until something has been written into the innermost container.
            let mut first = false;
            match value {
                Json::Null => out.structural(b"null"),
                Json::Bool(true) => out.structural(b"true"),
                Json::Bool(false) => out.structural(b"false"),
                Json::Number(text) => out.structural(text.as_bytes()),
                Json::String(text) => out.json_string(&self.string(text, role)?),
                Json::Array(items) => {
                    open.push(Unwritten::Items(items.iter()));
                    first = true;
                    out.structural(b"[")
                }
                Json::Object(members) => {
                    open.push(Unwritten::Members(members.iter(), role_of_value(members)));
                    first = true;
                    out.structural(b"{")
                }
            }
            .map_err(error)?;
            // Close the containers that have nothing left, up to one that has.
            value = loop {
                let (next, end) = match open.last_mut() {
                    None => return Ok(out.finish()),
                    Some(Unwritten::Items(items)) => {
                        (items.next().map(|item| (None, item, Role::Plain)), b"]")
                    }
                    Some(Unwritten::Members(members, of_value)) => {
                        let next = members.next().map(|(key, member)| {
                            let role = match key.as_str() {
                                "value" => *of_value,
                                _ => Role::of(key),
                            };
                            (Some(key), member, role)
                        });
                        (next, b"}")
                    }
                };
                let Some((key, next, next_role)) = next else {
                    out.structural(end).map_err(error)?;
                    open.pop();
                    first = false;
                    continue;
                };
                if !first {
                    out.structural(b",").map_err(error)?;
                }
                if let Some(key) = key {
                    out.json_string(&self.string(key, Role::Plain)?)
                        .map_err(error)?;
                    out.structural(b":").map_err(error)?;
                }
                role = next_role;
                break next;
            };
        }
    }

    /// A key or a string value, redacted.
    fn string(&mut self, text: &str, role: Role) -> Result<Redacted, RedactionError> {
        self.replace(text, scan_member(text, self.options.custom, role))
    }

    /// `text` with its findings replaced, which are added to the report.
    fn replace(&mut self, text: &str, findings: Vec<Finding>) -> Result<Redacted, RedactionError> {
        let (redacted, merged) = replace_findings(text, findings)?;
        self.found.extend(merged.iter().map(|span| Found {
            kind: span.kind,
            line: self.number,
            bytes: u64::try_from(span.end.saturating_sub(span.start)).unwrap_or(u64::MAX),
        }));
        Ok(redacted)
    }
}
