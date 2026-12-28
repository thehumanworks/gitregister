//! What a round puts in the log, as parts that hold no text (ARCHITECTURE section 4.5, REQ-NFR-006).

use std::collections::BTreeMap;

use super::{Fault, Refused};
use crate::ids::{CommitId, SessionId};

/// What the drain was doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Operation {
    /// Reading the queue.
    Queue,
    /// Capturing a session.
    Capture,
    /// Linking a commit.
    Link,
    /// Writing the store or the state.
    Write,
}

impl Operation {
    /// The word in the line.
    pub fn as_str(self) -> &'static str {
        match self {
            Operation::Queue => "drain-queue",
            Operation::Capture => "drain-capture",
            Operation::Link => "drain-link",
            Operation::Write => "drain-write",
        }
    }
}

/// What went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Files of the queue are no events.
    Damaged,
    Missing,
    Unreadable,
    Git,
    /// A state file was not written, or could not be read.
    State,
    TooLarge,
    OtherSession,
    /// A transcript does not say yet of which session it is.
    Begun,
    /// A limit of the formats.
    Limit,
    /// A session started more sessions than are taken.
    LeftOut,
    /// A newer version of the program wrote what is in the way.
    Newer,
    /// A transcript lies outside the folders where its agent keeps them.
    Outside,
    /// The files of a thread cannot be read as one transcript.
    Parts,
    /// A drain ended after a round that settled nothing, with events left.
    Stalled,
}

impl Kind {
    /// The word in the line.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Damaged => "damaged",
            Kind::Missing => "missing",
            Kind::Unreadable => "unreadable",
            Kind::Git => "git",
            Kind::State => "state",
            Kind::TooLarge => "too-large",
            Kind::OtherSession => "other-session",
            Kind::Begun => "begun",
            Kind::Limit => "limit",
            Kind::LeftOut => "left-out",
            Kind::Newer => "newer",
            Kind::Outside => "outside",
            Kind::Parts => "parts",
            Kind::Stalled => "stalled",
        }
    }
}

impl From<Fault> for Kind {
    fn from(fault: Fault) -> Kind {
        match fault {
            Fault::Missing => Kind::Missing,
            Fault::Unreadable => Kind::Unreadable,
            Fault::Git => Kind::Git,
            Fault::Parts => Kind::Parts,
        }
    }
}

impl From<Refused> for Kind {
    fn from(refused: Refused) -> Kind {
        match refused {
            Refused::TooLarge => Kind::TooLarge,
            Refused::OtherSession => Kind::OtherSession,
            Refused::Begun => Kind::Begun,
            Refused::Limit => Kind::Limit,
            Refused::Newer => Kind::Newer,
            Refused::Outside => Kind::Outside,
        }
    }
}

/// What a line is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    Commit(CommitId),
    Session(SessionId),
}

/// One line of the log. It is made of words of closed sets, numbers, and an ID of hex digits: there is no place for a
/// text that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub operation: Operation,
    pub kind: Kind,
    pub about: Option<About>,
    /// How many events or files of the queue it concerns.
    pub events: u64,
    /// How often one of them has failed by now.
    pub tries: u64,
    /// How many sessions were left out.
    pub left_out: u64,
}

/// The lines of a round. What happens to several events for one reason is one line.
#[derive(Debug, Clone, Default)]
pub(super) struct Lines(BTreeMap<(Operation, Kind, Option<About>), Numbers>);

#[derive(Debug, Clone, Copy, Default)]
struct Numbers {
    events: u64,
    tries: u64,
    left_out: u64,
}

impl Lines {
    /// Something that concerns no event by itself.
    pub fn note(&mut self, operation: Operation, kind: Kind, about: Option<About>) {
        self.0.entry((operation, kind, about)).or_default();
    }

    /// The same for a failure that is not counted.
    pub fn failure(&mut self, (operation, kind, about): (Operation, Kind, Option<About>)) {
        self.note(operation, kind, about);
    }

    /// One event more. It has failed `tries` times.
    pub fn event(&mut self, operation: Operation, kind: Kind, about: Option<About>, tries: u64) {
        let numbers = self.0.entry((operation, kind, about)).or_default();
        numbers.events = numbers.events.saturating_add(1);
        numbers.tries = numbers.tries.max(tries);
    }

    /// So many events that the drain leaves to the next one.
    pub fn stalled(&mut self, events: u64) {
        let key = (Operation::Queue, Kind::Stalled, None);
        self.0.entry(key).or_default().events = events;
    }

    /// Sub-sessions of a session that were left out.
    pub fn left_out(&mut self, session: SessionId, count: u64) {
        let key = (
            Operation::Capture,
            Kind::LeftOut,
            Some(About::Session(session)),
        );
        self.0.entry(key).or_default().left_out = count;
    }

    pub fn finish(self) -> Vec<LogLine> {
        let lines = self.0.into_iter();
        let line = |((operation, kind, about), numbers): (_, Numbers)| LogLine {
            operation,
            kind,
            about,
            events: numbers.events,
            tries: numbers.tries,
            left_out: numbers.left_out,
        };
        lines.map(line).collect()
    }
}
