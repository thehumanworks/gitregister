//! Which events a round of the drain takes from the queue, and in which order (FORMATS section 6).

use std::collections::BTreeSet;

use crate::event::{self, Body, EventName, Parsed};

/// The most events that one round takes.
pub const MAX_EVENTS: usize = 10_000;

/// The directory in the queue for events that are set aside.
pub const FAILED: &str = "failed";

/// An entry of the directory `events/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub content: Content,
}

/// What there is of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Bytes(Vec<u8>),
    /// It could not be read, or is more than an event can be, or no file.
    Unreadable,
}

/// What the earlier rounds of the same drain say to the next one. The first round has the empty one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Carried {
    /// The events that stay in the queue and are not looked at again.
    pub(super) done: BTreeSet<EventName>,
    /// The commits that were decided and wait for a transcript to grow. Every round looks whether one has.
    pub(super) waiting: BTreeSet<EventName>,
}

/// An event with the name of its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued<T> {
    pub name: EventName,
    pub event: T,
}

/// What a round does with the queue. Each kind of event is in the order of the names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Batch {
    pub sessions: Vec<Queued<event::Session>>,
    pub commits: Vec<Queued<event::Commit>>,
    pub rewrites: Vec<Queued<event::Rewrite>>,
    /// The files that the drain does not handle: those of a newer version, and `pushed` events.
    pub left: Vec<String>,
    /// The files that are no events, to be moved to `events/failed/`.
    pub damaged: Vec<String>,
    /// Whether there are events for another round.
    pub more: bool,
    /// The names of all files that are not damaged, also of those that wait for another round.
    pub(super) names: BTreeSet<EventName>,
}

/// The batch of the next round: the oldest events by name that no earlier round of this drain has taken, and the commits
/// that still wait.
pub fn batch(files: impl IntoIterator<Item = File>, carried: &Carried) -> Batch {
    let mut files: Vec<File> = files.into_iter().collect();
    files.retain(|file| file.name != FAILED);
    // Names have a fixed width, so their texts sort as they do.
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut batch = Batch::default();
    let mut taken: usize = 0;
    for File {
        name: text,
        content,
    } in files
    {
        let parsed = match &content {
            Content::Bytes(bytes) => event::parse(bytes).ok(),
            Content::Unreadable => None,
        };
        let (Some(name), Some(parsed)) = (EventName::parse(&text), parsed) else {
            batch.damaged.push(text);
            continue;
        };
        batch.names.insert(name);
        let event = match &parsed {
            Parsed::Known(event) => event.body(),
            Parsed::Newer => {
                batch.left.push(text);
                continue;
            }
        };
        let is_waiting = carried.waiting.contains(&name);
        match event {
            Body::Pushed(_) => {
                batch.left.push(text);
                continue;
            }
            _ if carried.done.contains(&name) => continue,
            // It was counted in the round that took it.
            _ if is_waiting => {}
            _ if taken >= MAX_EVENTS => {
                batch.more = true;
                continue;
            }
            _ => taken = taken.saturating_add(1),
        }
        match event.clone() {
            Body::Session(event) => batch.sessions.push(Queued { name, event }),
            Body::Commit(event) => batch.commits.push(Queued { name, event }),
            Body::Rewrite(event) => batch.rewrites.push(Queued { name, event }),
            Body::Pushed(_) => {}
        }
    }
    batch
}
