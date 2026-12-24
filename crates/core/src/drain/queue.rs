//! Which events a round of the drain takes from the queue, and in which order (FORMATS section 6).

use std::collections::{BTreeMap, BTreeSet};

use super::Kind;
use crate::event::{self, Body, EventName, Parsed};
use crate::ids::SessionKey;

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
    /// The sessions with an event that failed, and why. The event is not looked at again in this drain, and no commit that
    /// the session can have made is decided without it.
    pub(super) failed: BTreeMap<SessionKey, Kind>,
    /// Whether the state file of a session with an event could not be read, so that nobody knows where it works.
    pub(super) has_unread_state: bool,
}

impl Carried {
    /// Whether an earlier round has left the event in the queue, so that no other round of this drain takes it.
    pub fn is_done(&self, event: &EventName) -> bool {
        self.done.contains(event)
    }

    /// Whether the event is a commit that every round looks at again.
    pub fn is_waiting(&self, event: &EventName) -> bool {
        self.waiting.contains(event)
    }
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
    /// Whether commits are among them. The round does not know what its news means for these.
    pub(super) has_more_commits: bool,
    /// The names of all files that are not damaged, also of those that wait for another round.
    pub(super) names: BTreeSet<EventName>,
}

/// The batch of the next round: the oldest events by name that no earlier round of this drain has taken, those of sessions
/// before all others, and the commits that still wait. While an event of a session is left for a later round, no commit is
/// taken: the session can have made it.
pub fn batch(files: impl IntoIterator<Item = File>, carried: &Carried) -> Batch {
    let mut files: Vec<File> = files.into_iter().collect();
    files.retain(|file| file.name != FAILED);
    // Names have a fixed width, so their texts sort as they do.
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut batch = Batch::default();
    let mut others = Vec::new();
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
        match event {
            Body::Pushed(_) => batch.left.push(text),
            _ if carried.done.contains(&name) => {}
            Body::Session(_) if taken >= MAX_EVENTS => batch.more = true,
            Body::Session(event) => {
                taken = taken.saturating_add(1);
                let event = event.clone();
                batch.sessions.push(Queued { name, event });
            }
            Body::Commit(_) | Body::Rewrite(_) => others.push((name, event.clone())),
        }
    }
    let has_more_sessions = batch.more;
    for (name, event) in others {
        let is_commit = matches!(event, Body::Commit(_));
        // One that waits was counted in the round that took it.
        let is_waiting = carried.waiting.contains(&name);
        if has_more_sessions || (taken >= MAX_EVENTS && !is_waiting) {
            batch.more = true;
            batch.has_more_commits |= is_commit;
            continue;
        }
        if !is_waiting {
            taken = taken.saturating_add(1);
        }
        match event {
            Body::Commit(event) => batch.commits.push(Queued { name, event }),
            Body::Rewrite(event) => batch.rewrites.push(Queued { name, event }),
            Body::Session(_) | Body::Pushed(_) => {}
        }
    }
    batch
}
