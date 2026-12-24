//! Where the result of each tool call is.

use std::collections::{BTreeMap, BTreeSet};

use register_core::json::Json;
use register_core::record::{Prompt, Provider};
use register_kernel::sha256::digest;

use super::time;
use super::title::Titles;
use super::turn::{Item, Speaker, Turn, first_call, items, text};
use crate::line::{Lines, Members, value};
use crate::{Entry, Limits, Moment, Status};

/// The results in one line that count. Each has the line parsed again when its call is read, so without a bound a line
/// of megabytes with a result for every call would be parsed as often as there are calls. No line was seen with more
/// than one.
const RESULTS_IN_LINE: usize = 16;

/// What one pass over a file finds out for the next one.
pub(super) struct Index<'a> {
    /// The line that has the result of a call, by the number of the line of the call.
    results: BTreeMap<u64, &'a [u8]>,
    /// The calls after the limit, whose results were not looked for.
    pub left_out: u64,
    /// The last model that a record can hold.
    pub model: Option<String>,
    pub title: Option<String>,
    /// The first prompt that a person typed.
    pub prompt: Option<Prompt>,
}

/// How a call ended.
pub(super) struct Outcome {
    pub end: Option<Moment>,
    pub result: Option<String>,
    pub status: Status,
    /// The files that the program saw a shell command change.
    pub changed: Vec<String>,
}

impl<'a> Index<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits, is_main: bool) -> Index<'a> {
        let mut index = Index {
            results: BTreeMap::new(),
            left_out: 0,
            model: None,
            title: None,
            prompt: None,
        };
        let mut titles = Titles::default();
        // The calls that wait for a result, by a hash of their ID, which can be as long as a line.
        let mut open: BTreeMap<[u8; 32], u64> = BTreeMap::new();
        let mut calls: usize = 0;
        for line in Lines::new(bytes).take_while(|line| line.number <= limits.lines) {
            let Some(mut members) = value(line.bytes, limits).ok().and_then(Members::of) else {
                continue;
            };
            titles.add_line(&mut members);
            let Some(mut turn) = Turn::of(members, is_main) else {
                continue;
            };
            match turn.speaker {
                Speaker::Assistant => {
                    let model = turn.message.text("model");
                    if let Some(model) = model.and_then(|model| Provider::clean(&model)) {
                        index.model = Some(model);
                    }
                    let Some(mut call) = first_call(turn.items) else {
                        continue;
                    };
                    if calls >= limits.calls {
                        index.left_out = index.left_out.saturating_add(1);
                        continue;
                    }
                    calls = calls.saturating_add(1);
                    if let Some(id) = call.text("id") {
                        open.entry(digest(id.as_bytes())).or_insert(line.number);
                    }
                }
                Speaker::User => {
                    titles.add_prompt(&mut turn);
                    for mut result in results(turn.items) {
                        let id = result.text("tool_use_id");
                        let call = id.and_then(|id| open.remove(&digest(id.as_bytes())));
                        if let Some(call) = call {
                            index.results.insert(call, line.bytes);
                        }
                    }
                }
            }
        }
        (index.title, index.prompt) = titles.choose();
        index
    }

    /// How the call of this entry ended, if its result is known.
    pub fn outcome(&self, call: &Entry, limits: Limits) -> Option<Outcome> {
        let line = self.results.get(&call.line)?;
        // The line passed as one of the conversation before.
        let mut turn = Turn::of(Members::of(value(line, limits).ok()?)?, false)?;
        let mut result = results(turn.items)
            .find(|result| result.has_text("tool_use_id", call.id.as_deref()))?;
        let mut more = turn.line.object("toolUseResult").unwrap_or_default();
        let status = if result.is_true("is_error") {
            Status::Failure
        } else if more.is_true("interrupted") {
            Status::Cancelled
        } else {
            Status::Success
        };
        let diff = more.object("bashEditDiff");
        Some(Outcome {
            end: time(&mut turn.line),
            result: text(&items(result.take("content"))),
            status,
            changed: diff.map(changed).unwrap_or_default(),
        })
    }
}

/// The files that a shell command wrote, each once: one that was created or deleted stands among the changed ones too.
///
/// None when the program says that it cannot tell them from what others wrote at that time, or when its list was cut
/// (ARCHITECTURE section 5.2). It cuts `changedFiles` at 200 and does not say so, but it counts: `files` has the first
/// few of all of them, to be shown, and `moreFiles` is the number of the others.
fn changed(mut diff: Members) -> Vec<String> {
    let files: Vec<String> = diff.texts("changedFiles").collect();
    let shown = match diff.take("files") {
        Some(Json::Array(shown)) => shown.len() as u64,
        _ => 0,
    };
    let more = diff.take("moreFiles").and_then(|more| more.as_u64());
    let is_cut = (files.len() as u64) < shown.saturating_add(more.unwrap_or(0));
    if diff.is_true("shared") || diff.is_true("unavailable") || is_cut {
        return Vec::new();
    }
    let others = ["createdFiles", "deletedFiles"].map(|key| diff.texts(key));
    let files: BTreeSet<String> = files
        .into_iter()
        .chain(others.into_iter().flatten())
        .collect();
    files.into_iter().collect()
}

/// The results among the items of a message that count.
fn results(items: Vec<Item>) -> impl Iterator<Item = Members> {
    let results = items.into_iter().filter_map(|item| match item {
        Item::Result(result) => Some(result),
        _ => None,
    });
    results.take(RESULTS_IN_LINE)
}
