//! What one pass over a file finds out for the next one.

use std::collections::BTreeMap;

use register_core::record::{Prompt, Provider};
use register_kernel::sha256::digest;

use super::files::time_of_id;
use super::{Meta, Record, sent, text};
use crate::line::{Line, Lines, Members};
use crate::typed::Typed;
use crate::{Entry, Kind, Limits, Status};

/// What began a turn whose prompts nobody typed.
const AUTOMATIC: [&str; 4] = [
    "guardian_review",
    "app_update_resume",
    "resume_interrupted_task",
    "plugin_onboarding",
];

pub(super) struct Index<'a> {
    /// The first line that is not history of another thread.
    pub own_from: u64,
    /// True when the file says what happened, so that the lines of what was sent are no entries.
    pub has_items: bool,
    /// The last model that a record can hold.
    pub model: Option<String>,
    pub title: Option<String>,
    /// The first prompt that a person typed.
    pub prompt: Option<Prompt>,
    /// The tokens of the session, and the line of the entry that they stand on.
    pub tokens: Option<(u64, u64)>,
    /// The calls after the limit, whose output was not looked for.
    pub left_out: u64,
    /// The line that has the output of a call, by the number of the line of the call.
    outputs: BTreeMap<u64, &'a [u8]>,
}

impl<'a> Index<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits, meta: &mut Meta) -> Index<'a> {
        let start = meta.payload.take("subagent_history_start_ordinal");
        let start = start.and_then(|start| start.as_u64());
        let is_automatic = meta
            .payload
            .has_text("thread_source", Some("guardian_review"));
        let mut own_from = match start {
            None => Some(meta.line),
            Some(_) => None,
        };
        let began = time_of_id(&meta.id);
        let mut has_items = false;
        let mut own = Own::default();
        let lines = Lines::new(bytes).skip_while(|line| line.number <= meta.line);
        for line in lines.take_while(|line| line.number <= limits.lines) {
            let (number, bytes) = (line.number, line.bytes);
            let Some(mut record) = Record::of(line, limits) else {
                continue;
            };
            if !has_items && record.is_event("item_completed") {
                has_items = true;
                own.entries = Entries::default();
            }
            if own_from.is_none() {
                let is_after = start.is_some_and(|start| record.ordinal >= Some(start));
                if is_after || is_of_own_turn(&mut record, began) {
                    own_from = Some(number);
                }
            }
            if own_from.is_none() {
                continue;
            }
            own.add(&mut record, bytes, has_items, limits);
        }
        let entries = own.entries;
        let line = entries.last_response.or(entries.last);
        let typed = entries.typed.filter(|_| !is_automatic);
        let (title, prompt) = typed.map(|one| (one.title, one.prompt)).unzip();
        Index {
            own_from: own_from.unwrap_or(u64::MAX),
            has_items,
            model: own.model,
            title,
            prompt,
            tokens: line.zip(own.tokens),
            left_out: entries.left_out,
            outputs: entries.outputs,
        }
    }

    /// Adds the output to a call that was sent, if there is one in the file. No other entry has one.
    pub fn add_output(&self, call: &mut Entry, limits: Limits) {
        // The line passed as one with an output before.
        let line = self.outputs.get(&call.line).and_then(|bytes| {
            let number = call.line;
            Record::of(Line { number, bytes }, limits)
        });
        if let (Some(mut line), Some(tool)) = (line, &mut call.tool) {
            call.end = line.at;
            tool.result = text(line.payload.take("output"));
            // Nothing says whether the call did what it should.
            tool.status = Status::Unknown;
        }
    }
}

/// True for an event of a turn that began with the thread, whose ID says that it did at `began`, or later. The turns that
/// were copied from another thread began before.
fn is_of_own_turn(record: &mut Record, began: Option<u64>) -> bool {
    let turn = record
        .payload
        .text("turn_id")
        .filter(|_| record.is("event_msg"));
    let turn = turn.and_then(|turn| time_of_id(&turn));
    began.is_some_and(|began| turn >= Some(began))
}

/// What the own lines so far say.
#[derive(Default)]
struct Own<'a> {
    model: Option<String>,
    /// True in a turn that nobody typed the prompts of.
    is_automatic: bool,
    /// The number of tokens that the last event stated for the whole thread.
    total: Option<u64>,
    tokens: Option<u64>,
    entries: Entries<'a>,
}

/// What the entries so far say, of the one or the other kind of lines.
#[derive(Default)]
struct Entries<'a> {
    /// The first prompt that a person typed.
    typed: Option<Typed>,
    last: Option<u64>,
    last_response: Option<u64>,
    calls: usize,
    left_out: u64,
    /// The calls that wait for an output, by a hash of their ID, which can be as long as a line.
    open: BTreeMap<[u8; 32], u64>,
    outputs: BTreeMap<u64, &'a [u8]>,
}

impl<'a> Own<'a> {
    fn add(&mut self, record: &mut Record, bytes: &'a [u8], has_items: bool, limits: Limits) {
        if record.is("turn_context") {
            let model = record.payload.text("model");
            if let Some(model) = model.and_then(|model| Provider::clean(&model)) {
                self.model = Some(model);
            }
        } else if record.is_event("task_started") {
            let turn = record.payload.object("turn_attribution");
            let trigger = turn.and_then(|mut turn| turn.text("turn_trigger"));
            self.is_automatic = trigger.is_some_and(|trigger| AUTOMATIC.contains(&&*trigger));
        } else if record.is_event("token_count") {
            self.add_tokens(&mut record.payload);
        } else if !has_items && let Some(id) = sent::answered(record) {
            self.entries.add_output(&id, bytes);
        } else if let Some(entry) = record.entry(has_items, limits) {
            self.entries
                .add(entry, has_items, self.is_automatic, limits);
        }
    }

    /// Adds what the model processed anew for one reply. What it read from its cache was processed before, and would count
    /// a long thread many times over.
    ///
    /// The total of the thread only says whether the event is a new one: it starts again when a thread is taken up later,
    /// and it includes what was used before a fork.
    fn add_tokens(&mut self, event: &mut Members) {
        let number = |usage: &mut Members, key| usage.take(key).and_then(|n| n.as_u64());
        let Some(mut info) = event.object("info") else {
            return;
        };
        let total = info.object("total_token_usage");
        let total = total.and_then(|mut total| number(&mut total, "total_tokens"));
        let (Some(total), Some(mut last)) = (total, info.object("last_token_usage")) else {
            return;
        };
        if self.total.replace(total) == Some(total) {
            return;
        }
        let mut part = |key| number(&mut last, key).unwrap_or(0);
        let input = part("input_tokens").saturating_sub(part("cached_input_tokens"));
        let tokens = input.saturating_add(part("output_tokens"));
        self.tokens = Some(self.tokens.unwrap_or(0).saturating_add(tokens));
    }
}

impl<'a> Entries<'a> {
    fn add(&mut self, entry: Entry, has_items: bool, is_automatic: bool, limits: Limits) {
        self.last = Some(entry.line);
        match entry.kind {
            Kind::Response => self.last_response = Some(entry.line),
            Kind::Prompt => {
                // What the program began itself is a prompt but says nothing to a person.
                if self.typed.is_none() && !is_automatic {
                    self.typed = entry.text.as_deref().and_then(Typed::of);
                }
            }
            Kind::Tool if has_items => {}
            Kind::Tool if self.calls >= limits.calls => {
                self.left_out = self.left_out.saturating_add(1);
            }
            Kind::Tool => {
                self.calls = self.calls.saturating_add(1);
                if let Some(id) = entry.id {
                    self.open.entry(digest(id.as_bytes())).or_insert(entry.line);
                }
            }
        }
    }

    fn add_output(&mut self, call: &str, bytes: &'a [u8]) {
        if let Some(call) = self.open.remove(&digest(call.as_bytes())) {
            self.outputs.insert(call, bytes);
        }
    }
}
