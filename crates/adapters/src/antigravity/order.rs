//! What each line of the file is, in the order of the file.

use super::call::{Call, RESPONSE, calls};
use crate::line::{Line, Members, value};
use crate::{Limits, Moment};

/// A line of a type that is read, at its place in the order.
pub(super) struct Step {
    /// Its `step_index`.
    pub index: u64,
    /// None also for a time that no record can hold.
    pub at: Option<Moment>,
    pub what: What,
}

/// What such a line says.
pub(super) enum What {
    /// With its text, if it has one.
    Prompt(Option<String>),
    Reply(Reply),
    Result,
}

/// What a response says, which can be nothing.
pub(super) struct Reply {
    /// A text that is not empty.
    pub text: Option<String>,
    pub calls: Vec<Call>,
    pub tokens: Option<u64>,
}

/// Goes from line to line. What a line is depends on nothing but the lines before it, so several passes over the same
/// lines find the same steps.
#[derive(Clone, Default)]
pub(super) struct Order {
    /// The highest number so far.
    last: Option<u64>,
    /// The time of the last line that had one.
    latest: Option<Moment>,
}

impl Order {
    /// The last time so far.
    pub fn latest(&self) -> Option<Moment> {
        self.latest
    }

    /// What the next line is. None when it does not count: it is an other line.
    pub fn read(&mut self, line: &Line<'_>, limits: Limits) -> Option<Step> {
        let mut members = Members::of(value(line.bytes, limits).ok()?)?;
        let index = members.take("step_index")?.as_u64()?;
        if self.last >= Some(index) {
            return None;
        }
        let kind = members.text("type")?;
        let at = members.text("created_at");
        let what = match kind.as_str() {
            "USER_INPUT" => What::Prompt(members.text("content")),
            RESPONSE => What::Reply(Reply::of(members, limits)),
            "GENERIC" => What::Result,
            _ => return None,
        };
        self.last = Some(index);
        let at = at.and_then(|at| Moment::parse(&at));
        let at = at.filter(|at| at.time().is_some());
        self.latest = at.or(self.latest);
        Some(Step { index, at, what })
    }
}

impl Reply {
    fn of(mut line: Members, limits: Limits) -> Reply {
        let calls = calls(&mut line, limits);
        Reply {
            text: line.text("content").filter(|text| !text.is_empty()),
            calls,
            tokens: ["input_tokens", "output_tokens"]
                .into_iter()
                .filter_map(|key| line.take(key)?.as_u64())
                .reduce(u64::saturating_add),
        }
    }
}
