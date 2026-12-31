//! Session metadata and the result, if known, of each call.

use std::collections::BTreeMap;

use register_core::record::{Prompt, derive_title};
use register_kernel::sha256::digest;

use super::row::{Call, Outcome, Row};
use crate::line::Lines;
use crate::typed::Typed;
use crate::{AdapterError, Limits, Moment};

#[derive(Default)]
pub(super) struct Index<'a> {
    pub title: Option<String>,
    pub prompt: Option<Prompt>,
    pub model: Option<String>,
    pub left_out: u64,
    pub incomplete_tools: bool,
    /// By ordinal, not line number. One line can have several calls, and results can arrive out of order.
    results: Vec<Option<&'a [u8]>>,
}

impl<'a> Index<'a> {
    pub fn new(
        lines: Lines<'a>,
        limits: Limits,
        since: Option<Moment>,
    ) -> Result<Self, AdapterError> {
        let mut index = Index::default();
        let mut typed = None;
        let mut selected = None;
        let mut entries = 0u64;
        // Keep a fixed-size key even for a call ID as long as the line.
        let mut open = BTreeMap::new();
        for line in lines.take_while(|line| line.number <= limits.lines) {
            match Row::read(line.bytes, limits, since) {
                Some(Row::Name(name)) => index.title = name.as_deref().and_then(derive_title),
                Some(Row::Model(model)) => selected = Some(model),
                Some(Row::Message(message)) => {
                    entries = entries
                        .saturating_add(u64::from(message.text.is_some()))
                        .saturating_add(u64::try_from(message.calls.len()).unwrap_or(u64::MAX));
                    if message.user && typed.is_none() {
                        typed = message.text.as_deref().and_then(Typed::of);
                    }
                    if message.model.is_some() {
                        index.model = message.model;
                    }
                    // Pi writes the results of a reply before the next user or assistant message.
                    // An interrupted branch can leave a call open and the next branch can reuse its ID.
                    open.clear();
                    for call in message.calls {
                        let position = index.results.len();
                        let key = call
                            .id
                            .filter(|id| !id.is_empty())
                            .map(|id| digest(id.as_bytes()));
                        if position >= limits.calls {
                            index.left_out = index.left_out.saturating_add(1);
                            if let Some(key) = key {
                                open.remove(&key);
                            }
                            continue;
                        }
                        index.results.push(None);
                        if let Some(key) = key {
                            // No result identifies which call it ended if the same ID occurs twice.
                            open.entry(key)
                                .and_modify(|slot| *slot = None)
                                .or_insert(Some(position));
                        }
                    }
                }
                Some(Row::Result(result)) => {
                    index.incomplete_tools |= result.nested.incomplete;
                    let key = result.id.map(|id| digest(id.as_bytes()));
                    if let Some(Some(position)) = key.and_then(|key| open.remove(&key))
                        && let Some(slot) = index.results.get_mut(position)
                    {
                        *slot = Some(line.bytes);
                        entries = entries.saturating_add(
                            u64::try_from(result.nested.calls.len()).unwrap_or(u64::MAX),
                        );
                    } else if !result.nested.calls.is_empty() {
                        index.incomplete_tools = true;
                    }
                }
                _ => {}
            }
            if entries > limits.lines {
                return Err(AdapterError::TooManyEntries {
                    limit: limits.lines,
                });
            }
        }
        index.model = index.model.or(selected);
        if let Some(typed) = typed {
            index.title = index.title.or(Some(typed.title));
            index.prompt = Some(typed.prompt);
        }
        Ok(index)
    }

    pub fn result(&self, position: usize, call: &Call, limits: Limits) -> Option<Outcome> {
        let bytes = self.results.get(position)?.as_ref()?;
        let Row::Result(result) = Row::read(bytes, limits, None)? else {
            return None;
        };
        let same_name = result.name.as_ref().is_none_or(|name| name == &call.name);
        (same_name && result.id == call.id).then_some(result)
    }
}
