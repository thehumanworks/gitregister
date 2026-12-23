//! What redaction would replace in a file (REQ-REDACT-005).

use super::{Limits, Refusal};
use crate::detect::{Custom, scan};
use crate::json;
use crate::redaction::{Found, Options, RedactionError, redact_transcript};

/// What would be replaced in `bytes`, by line. A file whose first line is JSON is searched line by line as a transcript,
/// any other as one text, in which a key can go over several lines (ARCHITECTURE section 6).
pub fn check(bytes: &[u8], custom: &Custom, limits: Limits) -> Result<Vec<Found>, Refusal> {
    let first = bytes.split(|byte| *byte == b'\n').next();
    if first.is_none_or(|line| json::parse(line, limits.line).is_err()) {
        return text(bytes, custom, limits.bytes);
    }
    let options = Options {
        custom,
        max_bytes: limits.bytes,
        line: limits.line,
    };
    let redacted = redact_transcript(bytes, &options).map_err(Refusal::Redaction)?;
    match redacted.lines > limits.lines {
        true => Err(Refusal::TooManyLines {
            limit: limits.lines,
        }),
        false => Ok(redacted.found),
    }
}

fn text(bytes: &[u8], custom: &Custom, limit: usize) -> Result<Vec<Found>, Refusal> {
    if bytes.len() > limit {
        return Err(Refusal::Redaction(RedactionError::InputTooLarge));
    }
    let text = String::from_utf8_lossy(bytes);
    let mut findings = scan(&text, custom);
    // Of two that start together the longer one names the marker, as in the kernel. The sort is stable.
    findings.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));

    let mut found: Vec<Found> = Vec::new();
    let mut line: u64 = 1;
    let mut counted = 0;
    // Where the last marker starts and ends.
    let mut last = (0, 0);
    for finding in findings {
        match found.last_mut() {
            // Findings that overlap or touch become one marker.
            Some(one) if finding.start <= last.1 => {
                last.1 = last.1.max(finding.end);
                one.bytes = length(last);
            }
            _ => {
                let before = text.as_bytes().get(counted..finding.start);
                let breaks = before.unwrap_or_default().iter();
                let breaks = breaks.filter(|byte| **byte == b'\n').count();
                line = line.saturating_add(u64::try_from(breaks).unwrap_or(u64::MAX));
                counted = finding.start;
                last = (finding.start, finding.end);
                found.push(Found {
                    kind: finding.kind,
                    line,
                    bytes: length(last),
                });
            }
        }
    }
    Ok(found)
}

fn length((start, end): (usize, usize)) -> u64 {
    u64::try_from(end.saturating_sub(start)).unwrap_or(u64::MAX)
}
