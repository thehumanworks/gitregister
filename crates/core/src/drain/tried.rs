//! The state file `tried`: how often the handling of an event failed, and which waiting commits and rewrites were handled.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::canonical::Value;

use super::state::{self, Parsed, State, StateError, field, text};
use crate::event::EventName;

/// The failure after which an event is set aside.
const LAST_TRY: u64 = 3;

/// The most events that are counted, and the most waiting ones that are named.
const MAX_ENTRIES: usize = 10_000;

/// What one drain says to the next about the events that stay in the queue.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tried {
    /// How often the handling of each event failed: once or twice. One that never failed is not there.
    counts: BTreeMap<EventName, u64>,
    /// The waiting commits whose latest decision took in all the news there was, and the rewrites that a round has handled
    /// and that stay on purpose.
    decided: BTreeSet<EventName>,
}

impl Tried {
    /// No event failed, and no commit waits.
    pub fn new() -> Tried {
        Tried::default()
    }

    /// How often the handling of the event failed.
    pub fn count(&self, event: &EventName) -> u64 {
        self.counts.get(event).copied().unwrap_or(0)
    }

    /// Whether the event is a commit or a rewrite that waits, and that no round needs to look at until there is news.
    pub fn is_decided(&self, event: &EventName) -> bool {
        self.decided.contains(event)
    }

    /// The counts after a round in which the events of `failed` failed, and the events that failed for the third time:
    /// they go to `events/failed/`. `present` are the events that are in the queue after the round, with those of
    /// `failed`; the entries of others are dropped. When the file is full, the oldest events are counted first.
    pub fn after(
        &self,
        failed: &BTreeSet<EventName>,
        present: &BTreeSet<EventName>,
    ) -> (Tried, BTreeSet<EventName>) {
        let mut counts = self.counts.clone();
        counts.retain(|event, _| present.contains(event));
        let mut set_aside = BTreeSet::new();
        for event in failed {
            let count = self.count(event).saturating_add(1);
            if count >= LAST_TRY {
                counts.remove(event);
                set_aside.insert(*event);
            } else if counts.len() < MAX_ENTRIES || counts.contains_key(event) {
                counts.insert(*event, count);
            }
        }
        let mut decided = self.decided.clone();
        decided.retain(|event| present.contains(event) && !failed.contains(event));
        (Tried { counts, decided }, set_aside)
    }

    /// The same with these events named as those that wait. The oldest are named first, and one that finds no place is only
    /// looked at once more.
    pub(super) fn with_decided(self, waiting: BTreeSet<EventName>) -> Tried {
        Tried {
            decided: waiting.into_iter().take(MAX_ENTRIES).collect(),
            ..self
        }
    }

    /// The same without the counts of these events.
    pub(super) fn without(mut self, events: &BTreeSet<EventName>) -> Tried {
        self.counts.retain(|event, _| !events.contains(event));
        self
    }

    /// The bytes of the file. There are always some, because the file has room for all entries.
    pub fn encode(&self) -> Option<Vec<u8>> {
        state::encode(self)
    }

    /// What the bytes of a file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Tried>, StateError> {
        state::parse(bytes)
    }
}

impl State for Tried {
    const TYPE: &'static str = "tried";
    // A count takes 43 bytes with its comma, and a name 41.
    const MAX_BYTES: usize = 1 << 20;

    fn fields(&self) -> Vec<(&'static str, Value)> {
        let counts = self.counts.iter();
        let counts = counts.map(|(event, count)| (event.to_string(), Value::Int(*count)));
        let decided = self.decided.iter().map(|event| text(&event.to_string()));
        vec![
            ("decided", Value::Array(decided.collect())),
            ("events", Value::Object(counts.collect())),
        ]
    }

    fn read(value: &Value) -> Result<Tried, StateError> {
        let counts = field(value, "events", |events| {
            let events = events.as_object()?;
            let entry = |(event, count): (&String, &Value)| {
                let count = count.as_u64().filter(|count| (1..LAST_TRY).contains(count));
                Some((EventName::parse(event)?, count?))
            };
            let is_small = events.len() <= MAX_ENTRIES;
            is_small.then(|| events.iter().map(entry).collect::<Option<_>>())?
        })?;
        let decided = field(value, "decided", |names| {
            let names = names
                .as_array()
                .filter(|names| names.len() <= MAX_ENTRIES)?;
            let names = names.iter().map(|name| EventName::parse(name.as_str()?));
            let names: Vec<EventName> = names.collect::<Option<_>>()?;
            // A name has a fixed width, so the names are in the order of their bytes.
            let is_sorted = names.is_sorted_by(|one, next| one < next);
            is_sorted.then(|| names.into_iter().collect())
        })?;
        Ok(Tried { counts, decided })
    }
}
