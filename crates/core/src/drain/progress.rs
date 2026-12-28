//! What a drain has settled so far. It goes on only after a round that settled something (ARCHITECTURE section 5.1, "A drain
//! ends").

use std::collections::BTreeSet;

use crate::event::EventName;
use crate::ids::SessionKey;

/// What the rounds of a drain did for the first time, over all of its turns. Of each event and of each session at most two
/// things are noted, and of each file that is no event one. An event for which there is no news counts once beside that, in
/// [`Carried::waited`](super::Carried). A drain has no more rounds than all of these and one, whatever the rounds leave to each
/// other.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Settled {
    /// The events that were judged, also when the judgement was to wait.
    judged: BTreeSet<EventName>,
    /// Those that left the queue, or failed.
    gone: BTreeSet<EventName>,
    /// The sessions that a round had room for. What it found can also be that the store has the transcript as it is, or that
    /// it takes none.
    looked: BTreeSet<SessionKey>,
    /// Those of which a snapshot was stored.
    stored: BTreeSet<SessionKey>,
    /// The files that are no events.
    damaged: BTreeSet<String>,
}

impl Settled {
    /// Whether a round of this drain has judged the event.
    pub fn has_judged(&self, event: &EventName) -> bool {
        self.judged.contains(event)
    }

    /// The sessions that a round of this drain had room for.
    pub fn looked(&self) -> &BTreeSet<SessionKey> {
        &self.looked
    }

    /// Each of these notes something, and says whether it is noted for the first time.
    pub fn judge(&mut self, event: EventName) -> bool {
        self.judged.insert(event)
    }

    pub fn finish(&mut self, event: EventName) -> bool {
        self.gone.insert(event)
    }

    pub fn look(&mut self, session: &SessionKey) -> bool {
        self.looked.insert(session.clone())
    }

    pub fn store(&mut self, session: &SessionKey) -> bool {
        self.stored.insert(session.clone())
    }

    pub fn set_aside(&mut self, file: &str) -> bool {
        self.damaged.insert(file.to_string())
    }
}
