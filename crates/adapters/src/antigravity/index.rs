//! What one pass over a file finds out for the next one.

use register_core::record::Prompt;

use super::order::{Order, What};
use crate::line::Lines;
use crate::typed::Typed;
use crate::{AdapterError, Limits};

/// The tag that the program puts around what a person typed. What it adds itself stands after it, in tags of their own.
const REQUEST: (&str, &str) = ("<USER_REQUEST>", "</USER_REQUEST>");

pub(super) struct Index {
    pub title: Option<String>,
    /// The first prompt that a person typed.
    pub prompt: Option<Prompt>,
}

impl Index {
    /// Refuses a file whose prompts, responses and calls are more than a file can have lines: a line can hold as many calls
    /// as it has room for.
    pub fn new(bytes: &[u8], limits: Limits) -> Result<Index, AdapterError> {
        let mut order = Order::default();
        let mut typed = None;
        let mut entries: u64 = 0;
        for line in Lines::new(bytes).take_while(|line| line.number <= limits.lines) {
            let (texts, calls) = match order.read(&line, limits).map(|step| step.what) {
                Some(What::Prompt(Some(text))) => {
                    typed = typed.or_else(|| Typed::of(request(&text)));
                    (true, 0)
                }
                Some(What::Reply(reply)) => (reply.text.is_some(), reply.calls.len()),
                _ => (false, 0),
            };
            entries = entries
                .saturating_add(u64::from(texts))
                .saturating_add(u64::try_from(calls).unwrap_or(u64::MAX));
            if entries > limits.lines {
                let limit = limits.lines;
                return Err(AdapterError::TooManyEntries { limit });
            }
        }
        let (title, prompt) = typed.map(|one| (one.title, one.prompt)).unzip();
        Ok(Index { title, prompt })
    }
}

/// The part of a prompt that a person typed.
fn request(text: &str) -> &str {
    let (open, close) = REQUEST;
    match text.strip_prefix(open) {
        Some(rest) => rest.split_once(close).map_or(rest, |(typed, _)| typed),
        None => text,
    }
}
