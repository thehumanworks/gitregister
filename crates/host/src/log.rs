//! The log: one line for each failure, and for each sync that nobody typed, in `register/log`, for `status` and `doctor`.
//!
//! An entry has no place for text that was read from somewhere (REQ-NFR-006). It is made of the time, a
//! name written in the source code, a kind out of a closed set, numbers, and IDs that are hex digits. So
//! neither a message of Git nor a line of a transcript fits in one:
//!
//! ```compile_fail,E0597
//! use register_host::log::{Entry, Kind};
//! let entry = {
//!     let message = String::from("a line that was read");
//!     Entry::new(&message, Kind::Io)
//! };
//! drop(entry);
//! ```
//!
//! The same with a name of the program:
//!
//! ```
//! use register_host::log::{Entry, Kind};
//! let entry = {
//!     let message = "drain";
//!     Entry::new(&message, Kind::Io)
//! };
//! drop(entry);
//! ```
//!
//! A line reads `<seconds since 1970> <operation> <kind> [<name>=<number>]... [<kind of ID>=<ID>]...`.

use register_core::drain::{self, About, LogLine};
use register_core::ids::{CommitId, RecordId, SessionId, SnapshotId};

use crate::{Host, HostError, Layout};

/// The most bytes in the log file, and in the one before it: 256 KiB each.
pub const MAX_LOG_BYTES: u64 = 256 * 1024;

/// The most numbers, and the most IDs, that one line shows.
const MAX_PARTS: usize = 8;

/// The most characters of a name that a line shows.
const MAX_NAME: usize = 32;

/// What went wrong, or how a sync ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// There is no usable Git: none, too old, or not one that can be recognised.
    Git,
    /// The repository cannot be used: none, not trusted, or at a path that cannot be recorded.
    Repository,
    /// The store is not there.
    NoStore,
    /// A program is not installed.
    ProgramNotFound,
    /// A program ended with a failure.
    ProgramFailed,
    /// A signal ended a program.
    Killed,
    /// Something is larger than its limit.
    TooLarge,
    /// What the program was given is not what it takes: arguments, or its standard input.
    Input,
    /// The operating system refused.
    Io,
    /// Files of the queue are no events.
    Damaged,
    /// A file is not there.
    Missing,
    /// A file cannot be read.
    Unreadable,
    /// A state file was not written, or could not be read.
    State,
    /// A transcript is not of the session that an event names, or of no format that this version knows.
    OtherSession,
    /// A transcript does not say yet of which session it is: the agent has only begun to write it.
    Begun,
    /// A setting is of no use.
    Config,
    /// Something is over a limit of the formats.
    Limit,
    /// A newer version of the program wrote what is in the way.
    Newer,
    /// The program has a mistake and stopped.
    Panic,
    /// A session started more sessions than are taken.
    LeftOut,
    /// A transcript lies outside the folders where its agent keeps them.
    Outside,
    /// The files of one session do not fit together.
    Parts,
    /// A drain ended with events left that it could not settle.
    Stalled,
    /// The file that says which format the ledger has could not be read.
    Format,
    /// How a sync that nobody typed ended at a remote.
    Synced(Synced),
}

/// How the sending half of a sync ended at a remote (FORMATS section 8, `sync`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synced {
    Done,
    NothingToSend,
    NotShared,
    ShareAgain,
    NotTried,
    NotSigned,
    Refused,
    KeptMoving,
    Unreachable,
    Unfit,
    LeftToAnother,
}

impl Synced {
    const ALL: [Synced; 11] = [
        Synced::Done,
        Synced::NothingToSend,
        Synced::NotShared,
        Synced::ShareAgain,
        Synced::NotTried,
        Synced::NotSigned,
        Synced::Refused,
        Synced::KeptMoving,
        Synced::Unreachable,
        Synced::Unfit,
        Synced::LeftToAnother,
    ];

    /// The word for it in a line, which has no spaces.
    fn as_str(self) -> &'static str {
        match self {
            Synced::Done => "done",
            Synced::NothingToSend => "nothing-to-send",
            Synced::NotShared => "not-shared",
            Synced::ShareAgain => "share-again",
            Synced::NotTried => "not-tried",
            Synced::NotSigned => "not-signed",
            Synced::Refused => "refused",
            Synced::KeptMoving => "kept-moving",
            Synced::Unreachable => "unreachable",
            Synced::Unfit => "unfit",
            Synced::LeftToAnother => "left-to-another",
        }
    }

    /// Whether nothing went wrong.
    fn is_good(self) -> bool {
        matches!(
            self,
            Synced::Done | Synced::NothingToSend | Synced::NotShared | Synced::LeftToAnother
        )
    }

    /// Whether this word of a line says that a sync did what it should. No failure has one of these words.
    pub fn is_good_word(word: &str) -> bool {
        let mut good = Synced::ALL.into_iter().filter(|one| one.is_good());
        good.any(|one| one.as_str() == word)
    }
}

impl Kind {
    /// The word for it in a line.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Git => "git",
            Kind::Repository => "repository",
            Kind::NoStore => "no-store",
            Kind::ProgramNotFound => "program-not-found",
            Kind::ProgramFailed => "program-failed",
            Kind::Killed => "killed",
            Kind::TooLarge => "too-large",
            Kind::Input => "input",
            Kind::Io => "io",
            Kind::Damaged => "damaged",
            Kind::Missing => "missing",
            Kind::Unreadable => "unreadable",
            Kind::State => "state",
            Kind::OtherSession => "other-session",
            Kind::Begun => "begun",
            Kind::Config => "config",
            Kind::Limit => "limit",
            Kind::Newer => "newer",
            Kind::Panic => "panic",
            Kind::LeftOut => "left-out",
            Kind::Outside => "outside",
            Kind::Parts => "parts",
            Kind::Stalled => "stalled",
            Kind::Format => "format",
            Kind::Synced(synced) => synced.as_str(),
        }
    }
}

impl From<drain::Kind> for Kind {
    fn from(kind: drain::Kind) -> Kind {
        match kind {
            drain::Kind::Damaged => Kind::Damaged,
            drain::Kind::Missing => Kind::Missing,
            drain::Kind::Unreadable => Kind::Unreadable,
            drain::Kind::Git => Kind::Git,
            drain::Kind::State => Kind::State,
            drain::Kind::TooLarge => Kind::TooLarge,
            drain::Kind::OtherSession => Kind::OtherSession,
            drain::Kind::Begun => Kind::Begun,
            drain::Kind::Limit => Kind::Limit,
            drain::Kind::LeftOut => Kind::LeftOut,
            drain::Kind::Newer => Kind::Newer,
            drain::Kind::Outside => Kind::Outside,
            drain::Kind::Parts => Kind::Parts,
            drain::Kind::Stalled => Kind::Stalled,
        }
    }
}

/// An ID that a line may show. Each type holds hex digits only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Id {
    /// A commit of the code repository.
    Commit(CommitId),
    /// A session.
    Session(SessionId),
    /// A ledger record.
    Record(RecordId),
    /// A snapshot of a session.
    Snapshot(SnapshotId),
}

/// One line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    operation: &'static str,
    kind: Kind,
    numbers: Vec<(&'static str, u64)>,
    ids: Vec<Id>,
}

impl Entry {
    /// A failure of `operation`, which is a name in the source code such as `drain`.
    pub fn new(operation: &'static str, kind: Kind) -> Entry {
        Entry {
            operation,
            kind,
            numbers: Vec::new(),
            ids: Vec::new(),
        }
    }

    /// What of `error` may be logged: its kind and its number, not its path.
    pub fn of(operation: &'static str, error: &HostError) -> Entry {
        let (kind, name, number) = match error {
            HostError::GitNotFound | HostError::GitTooOld(_) | HostError::GitVersionUnknown => {
                (Kind::Git, "", None)
            }
            HostError::NotARepository { .. }
            | HostError::NotTrusted { .. }
            | HostError::UnsupportedPath { .. } => (Kind::Repository, "", None),
            HostError::NoStore => (Kind::NoStore, "", None),
            HostError::ProgramNotFound { .. } => (Kind::ProgramNotFound, "", None),
            HostError::NotReading { .. } => (Kind::ProgramFailed, "", None),
            HostError::GitFailed { status, .. } => (Kind::ProgramFailed, "status", Some(*status)),
            HostError::Killed { signal, .. } => (Kind::Killed, "signal", Some(*signal)),
            HostError::OutputTooLarge { .. }
            | HostError::FileTooLarge { .. }
            | HostError::TooManyEntries { .. } => (Kind::TooLarge, "", None),
            HostError::NotAFile { .. } => (Kind::Io, "", None),
            HostError::Io { code, .. } => (Kind::Io, "os", *code),
        };
        let entry = Entry::new(operation, kind);
        match number.and_then(|number| u64::try_from(number).ok()) {
            Some(number) => entry.with_number(name, number),
            None => entry,
        }
    }

    /// A line that a round of the drain gives. A number that is zero says nothing and is left out.
    pub fn of_drain(line: &LogLine) -> Entry {
        let mut entry = Entry::new(line.operation.as_str(), Kind::from(line.kind));
        let numbers = [
            ("events", line.events),
            ("tries", line.tries),
            ("left-out", line.left_out),
        ];
        entry
            .numbers
            .extend(numbers.into_iter().filter(|(_, number)| *number > 0));
        entry
            .ids
            .extend(line.about.clone().map(|about| match about {
                About::Commit(id) => Id::Commit(id),
                About::Session(id) => Id::Session(id),
            }));
        entry
    }

    /// The entry with a number, under a name in the source code.
    pub fn with_number(mut self, name: &'static str, number: u64) -> Entry {
        self.numbers.push((name, number));
        self
    }

    /// The entry with the ID of what the failure is about.
    pub fn with_id(mut self, id: Id) -> Entry {
        self.ids.push(id);
        self
    }

    /// The line, with its line feed.
    fn line(&self, seconds: u64) -> String {
        let mut line = format!("{seconds} {} {}", name(self.operation), self.kind.as_str());
        for (label, number) in self.numbers.iter().take(MAX_PARTS) {
            line.push_str(&format!(" {}={number}", name(label)));
        }
        for id in self.ids.iter().take(MAX_PARTS) {
            let (label, id) = match id {
                Id::Commit(id) => ("commit", id.as_str()),
                Id::Session(id) => ("session", id.as_str()),
                Id::Record(id) => ("record", id.as_str()),
                Id::Snapshot(id) => ("snapshot", id.as_str()),
            };
            line.push_str(&format!(" {label}={id}"));
        }
        line.push('\n');
        line
    }
}

/// `text` as one short word, so that a line stays one line whatever a caller names its operation.
fn name(text: &str) -> String {
    let word = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    text.chars().take(MAX_NAME).map(word).collect()
}

/// Adds `entry` to the log of the repository. A full log becomes `log.1`, and the `log.1` before it is
/// gone. Two processes that find the log full at the same moment can lose the older half.
pub fn write(host: &mut dyn Host, layout: &Layout, entry: &Entry) -> Result<(), HostError> {
    let line = entry.line(host.now() / 1_000_000_000);
    let register = layout.register();
    let log = format!("{register}/log");
    let size = match host.metadata(&log) {
        Ok(log) => log.size,
        Err(error) if error.is_not_found() => 0,
        Err(error) => return Err(error),
    };
    if size.saturating_add(line.len() as u64) > MAX_LOG_BYTES {
        host.rename(&log, &format!("{register}/log.1"))?;
    }
    host.append(&log, line.as_bytes())
}
