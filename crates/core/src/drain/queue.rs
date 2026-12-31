//! Which events a round of the drain takes from the queue, and in which order (FORMATS section 6).

use std::collections::{BTreeMap, BTreeSet};

use super::chains::Replacements;
use super::progress::Settled;
use super::round::Chains;
use super::{SessionState, Tried};
use crate::event::{self, Body, EventName, Parsed};
use crate::ids::{CommitId, SessionId, SessionKey, SnapshotId};

/// The most events that one round takes.
pub const MAX_EVENTS: usize = 10_000;

/// A round takes events of rewrites until they have this many pairs. The last one can have more than are missing.
pub const MAX_PAIRS: usize = 10_000;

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
    /// The commits that were decided and wait for a transcript to grow, and the rewrites that were handled and wait for these.
    /// Every round looks whether there is news.
    pub(super) waiting: BTreeSet<EventName>,
    /// Those that waited in the turns before this one, until its first round. They keep their place beside the others, and `tried`
    /// says whether they wait: another drain can have noted meanwhile that there is news for them.
    pub(super) placed: BTreeSet<EventName>,
    /// The events that stay in the queue and ask for a capture, each with its session: one that failed, or that the pause keeps, or a
    /// state file that cannot be written. This turn does not look at the event again, and while the transcript cannot be read no
    /// commit that the session can have made is decided without it.
    pub(super) asking: BTreeMap<EventName, SessionKey>,
    /// Queued captures a pause prevented in this turn. Even if capture resumes between rounds,
    /// those events stay until the next turn, when their facts can show work in another worktree.
    pub(super) paused_work: BTreeSet<SessionKey>,
    /// The events in the queue of sessions whose state file could not be read, also in a round that did not take the event. Nobody
    /// knows where these sessions work, so no commit is decided while there are any.
    pub(super) unread_states: BTreeSet<EventName>,
    /// The sessions whose state file this turn could not write, with what it would say. Nobody else writes these files while the
    /// drain has the lock. In the next turn it would undo what others did meanwhile, and the events that said it are taken again.
    pub(super) unwritten: BTreeMap<SessionKey, SessionState>,
    /// Those of which the log has said it in this drain.
    pub(super) unwritten_said: BTreeSet<SessionId>,
    /// The events that failed, with what a later turn of this drain has to know of them.
    pub(super) failures: BTreeMap<EventName, Failed>,
    /// The snapshots that were news for the commits that wait. Each is news once, also when nothing can be written down about
    /// the transcript and every round reads it again.
    pub(super) told: BTreeSet<(SessionKey, SnapshotId)>,
    /// The commits that have waited in this drain. That the files of a session changed is no news for them any more.
    pub(super) waited: BTreeSet<EventName>,
    /// What the drain did so far.
    pub(super) settled: Settled,
    /// The commits that nothing reaches and whose time is not over. Every round looks whether something took their place.
    pub(super) unreached: BTreeSet<EventName>,
    /// What the replaced commits have to do with each other.
    pub(super) chains: Chains,
}

/// An event that failed in this drain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failed {
    /// It is of this session.
    Session(SessionKey),
    /// It is of this commit.
    Commit(CommitId),
    Rewrite(event::Rewrite),
}

impl Carried {
    /// What a drain says to its next turn, when it gave its lock back in between. Other commands can have changed anything
    /// meanwhile, so that turn begins as a new drain does. But it is still the same drain: what failed is not tried again,
    /// nothing is decided without it, nothing is news twice, and what one turn has settled the next one does not settle again, so
    /// that the drain ends. What waited has given up its place in a round, or as many as a round takes would keep those behind
    /// them from every turn that has one round. Only the place goes on, and not that it waits.
    ///
    /// `is_there` says of an event that it is still in the queue: what another command has done or set aside holds nothing up.
    pub fn for_next_turn(&self, is_there: impl Fn(&EventName) -> bool) -> Carried {
        let placed = self.waiting.union(&self.placed);
        let mut next = Carried {
            placed: placed.filter(|name| is_there(name)).copied().collect(),
            told: self.told.clone(),
            waited: self.waited.clone(),
            settled: self.settled.clone(),
            unwritten_said: self.unwritten_said.clone(),
            ..Carried::default()
        };
        let failures = self.failures.iter().filter(|(name, _)| is_there(name));
        for (name, failed) in failures {
            next.done.insert(*name);
            next.failures.insert(*name, failed.clone());
            match failed {
                Failed::Session(session) => {
                    next.asking.insert(*name, session.clone());
                    if self.unread_states.contains(name) {
                        next.unread_states.insert(*name);
                    }
                }
                Failed::Commit(commit) => next.chains.open_at(commit),
                Failed::Rewrite(event) => next.chains.hold(&Queued {
                    name: *name,
                    event: event.clone(),
                }),
            }
        }
        next
    }

    /// Whether an earlier round has left the event in the queue, so that no other round of this drain takes it.
    pub fn is_done(&self, event: &EventName) -> bool {
        self.done.contains(event) || self.chains.has(event)
    }

    /// Whether the event is a commit or a rewrite that every round looks at again, beside those that it takes.
    pub fn is_waiting(&self, event: &EventName) -> bool {
        self.has_waited(event) || self.unreached.contains(event)
    }

    /// The same without the commits that nothing reaches.
    pub(super) fn has_waited(&self, event: &EventName) -> bool {
        self.waiting.contains(event) || self.placed.contains(event)
    }

    /// Whether the event was handled and waits, as far as this drain and `tried` say, so that a round leaves it alone without
    /// news. When `tried` cannot be read, nobody can have noted that there is some.
    pub(super) fn is_handled(&self, event: &EventName, tried: Option<&Tried>) -> bool {
        self.waiting.contains(event)
            || tried.map_or(self.placed.contains(event), |tried| tried.is_decided(event))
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
    /// The events of sessions that an earlier round of this drain has left in the queue.
    pub(super) stayed: Vec<(EventName, SessionId)>,
    /// The files that the drain does not handle: those of a newer version, and `pushed` events.
    pub left: Vec<String>,
    /// The files that are no events, to be moved to `events/failed/`.
    pub damaged: Vec<String>,
    /// Whether there are events for another round.
    pub more: bool,
    /// Whether commits are among them. The round does not know what its news means for these.
    pub(super) has_more_commits: bool,
    /// What the rewrites of the queue replaced, whichever round takes these.
    pub replaced: Replacements,
    /// What those of them replaced that are not among `rewrites`.
    pub(super) elsewhere: Replacements,
    /// The names of all files that are not damaged, also of those that wait for another round.
    pub(super) names: BTreeSet<EventName>,
}

/// The batch of the next round: the oldest events by name that no earlier round of this drain has taken, those of sessions
/// before all others, and the commits that still wait. While an event of a session is left for a later round, no commit is
/// taken: the session can have made it. While a commit is left, no rewrite is taken: the links of the commit are copied.
pub fn batch(files: impl IntoIterator<Item = File>, carried: &Carried) -> Batch {
    let mut files: Vec<File> = files.into_iter().collect();
    files.retain(|file| file.name != FAILED);
    // Names have a fixed width, so their texts sort as they do.
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut batch = Batch::default();
    let (mut commits, mut rewrites) = (Vec::new(), Vec::new());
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
        if let Body::Rewrite(event) = event {
            batch.replaced.add(event);
        }
        match event {
            Body::Pushed(_) => batch.left.push(text),
            Body::Rewrite(event) if carried.is_done(&name) => batch.elsewhere.add(event),
            Body::Session(event) if carried.is_done(&name) => {
                batch.stayed.push((name, event.session.id().clone()));
            }
            _ if carried.is_done(&name) => {}
            Body::Session(_) if taken >= MAX_EVENTS => batch.more = true,
            Body::Session(event) => {
                taken = taken.saturating_add(1);
                let event = event.clone();
                batch.sessions.push(Queued { name, event });
            }
            Body::Commit(event) => commits.push((name, event.clone())),
            Body::Rewrite(event) => rewrites.push((name, event.clone())),
        }
    }
    let has_more_sessions = batch.more;
    for (name, event) in commits {
        // One that waits was counted in the round that took it.
        let is_waiting = carried.is_waiting(&name);
        if has_more_sessions || (taken >= MAX_EVENTS && !is_waiting) {
            batch.more = true;
            batch.has_more_commits = true;
            continue;
        }
        if !is_waiting {
            taken = taken.saturating_add(1);
        }
        batch.commits.push(Queued { name, event });
    }
    let mut pairs: usize = 0;
    let mut is_left = false;
    for (name, event) in rewrites {
        let is_waiting = carried.has_waited(&name);
        // Those after it wait as well, because they can lead on from it.
        if has_more_sessions || batch.has_more_commits || (pairs >= MAX_PAIRS && !is_waiting) {
            batch.more = true;
            is_left = true;
        }
        if is_left {
            batch.elsewhere.add(&event);
            continue;
        }
        if !is_waiting {
            pairs = pairs.saturating_add(event.pairs.as_slice().len());
        }
        batch.rewrites.push(Queued { name, event });
    }
    batch
}
