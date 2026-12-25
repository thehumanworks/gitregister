//! What the calls of one response waited for.

use register_core::json::Json;

use super::order::{Order, What};
use super::times::Times;
use crate::line::{Lines, Members, value};
use crate::{Limits, Moment, Status};

/// The results of the calls of one line.
///
/// A result says nothing of its call. When there is one for each call, they are in the order of the calls. When there are
/// fewer, nobody knows whose they are, and no call has one.
#[derive(Clone)]
pub(super) struct Results<'a> {
    /// The lines of the results, and when each came: one for each call, or none.
    lines: Vec<(&'a [u8], Option<Moment>)>,
    /// When the line came that ended the waiting for a result that is missing.
    ended: Option<Moment>,
}

/// How a call ended.
pub(super) struct Outcome {
    pub end: Option<Moment>,
    pub result: Option<String>,
    pub status: Status,
}

impl<'a> Results<'a> {
    /// Looks for the results of `calls` calls in the lines after theirs, up to the next response or prompt. No line is
    /// looked at for two responses, so all of these passes together are one over the file.
    pub fn of(
        calls: usize,
        mut lines: Lines<'a>,
        mut order: Order,
        times: &mut Times<'a>,
        limits: Limits,
    ) -> Results<'a> {
        let mut found = Vec::new();
        let mut ended = None;
        while found.len() < calls {
            let line = lines.next().filter(|line| line.number <= limits.lines);
            let Some(line) = line else {
                break;
            };
            let Some(step) = order.read(&line, limits) else {
                continue;
            };
            // A call without an end would reach to the end of the session, so a line without a time takes the next one
            // that there is, or else the last one before it.
            let next = || times.after(line.number);
            let at = step.at.or_else(next).or(order.latest());
            if !matches!(step.what, What::Result) {
                ended = at;
                break;
            }
            found.push((line.bytes, at));
        }
        if found.len() < calls {
            found.clear();
        }
        Results {
            lines: found,
            ended,
        }
    }

    /// How many lines are results of these calls.
    pub fn count(&self) -> usize {
        self.lines.len()
    }

    /// How the call at this place among those of its line ended.
    pub fn outcome(&self, place: usize, limits: Limits) -> Outcome {
        // The line passed as one with a result before.
        let line = self.lines.get(place);
        let line = line.and_then(|(line, at)| Some((Members::of(value(line, limits).ok()?)?, *at)));
        line.map_or(
            Outcome {
                end: self.ended,
                result: None,
                status: Status::Unknown,
            },
            |(line, end)| Outcome::of(line, end),
        )
    }
}

impl Outcome {
    fn of(mut line: Members, end: Option<Moment>) -> Outcome {
        let has_failed = line.has_text("status", Some("ERROR"));
        let error = line.take("error").filter(is_stated);
        let status = match has_failed || error.is_some() {
            true => Status::Failure,
            false => Status::Success,
        };
        let text = line.text("content").filter(|text| !text.is_empty());
        let error = error.and_then(|error| error.as_str().map(str::to_string));
        Outcome {
            end,
            result: text.or(error),
            status,
        }
    }
}

/// False for a `null` and an empty text, which are how a program can write that there was no error.
fn is_stated(error: &Json) -> bool {
    *error != Json::Null && error.as_str() != Some("")
}
