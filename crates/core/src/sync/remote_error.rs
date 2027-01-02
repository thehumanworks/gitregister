//! Why the last run did not finish with a remote, in the state file `remotes/<remote>/error` (REQ-SYNC-005).

use std::fmt;

use super::file::{self, FileError, Parsed, field, text};
use super::transport::{RemoteRef, is_shown_url, shown_url};
use crate::ids::Time;

/// The type of the state file.
const TYPE: &str = "remote-error";

/// The most bytes of the words of a remote or of Git.
pub const MAX_WORDS_BYTES: usize = 1024;

/// A reason that stays until somebody acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// The remote did not take a push.
    Refused,
    /// The commit to publish could not be signed.
    Unsigned,
    /// The ledger on the remote is not a valid one, or drops or changes a record.
    Invalid,
    /// The ledger on the remote does not continue the one that was accepted.
    Replaced,
    /// The ledger that was accepted is gone from the remote.
    Missing,
    /// The store could not be given all of the ledger.
    Incomplete,
}

impl Reason {
    /// All of them.
    pub const ALL: [Reason; 6] = [
        Reason::Refused,
        Reason::Unsigned,
        Reason::Invalid,
        Reason::Replaced,
        Reason::Missing,
        Reason::Incomplete,
    ];

    /// The word in the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Refused => "refused",
            Reason::Unsigned => "unsigned",
            Reason::Invalid => "invalid",
            Reason::Replaced => "replaced",
            Reason::Missing => "missing",
            Reason::Incomplete => "incomplete",
        }
    }

    /// Its place in the order in which one is kept beside another. A smaller one stands before.
    fn place(self) -> u8 {
        match self {
            // A No of the key, above all: whatever took its place would have the key asked again.
            Reason::Unsigned => 0,
            Reason::Refused => 1,
            Reason::Invalid | Reason::Replaced | Reason::Missing => 2,
            Reason::Incomplete => 3,
        }
    }

    fn parse(word: &str) -> Option<Reason> {
        Reason::ALL
            .into_iter()
            .find(|reason| reason.as_str() == word)
    }
}

/// What the state file says. A file that cannot be read counts as a refusal that is remembered.
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteError {
    at: Time,
    reason: Reason,
    name: Option<RemoteRef>,
    url: Option<String>,
    words: Option<String>,
}

impl RemoteError {
    /// The reason, found at `at`.
    pub fn new(at: Time, reason: Reason) -> RemoteError {
        RemoteError {
            at,
            reason,
            name: None,
            url: None,
            words: None,
        }
    }

    /// The same about a ref of the remote.
    pub fn about(mut self, name: RemoteRef) -> RemoteError {
        self.name = Some(name);
        self
    }

    /// The same about a URL, of which only what may be shown is kept.
    pub fn at_url(mut self, url: &str) -> RemoteError {
        self.url = Some(shown_url(url));
        self
    }

    /// The same with what the remote or Git said, cut at a character so that it is not too long. Every URL in it is
    /// written as it may be shown already ([`super::transport::shown_words`]).
    pub fn with_words(mut self, words: &str) -> RemoteError {
        self.words = Some(cut_words(words).to_string());
        self
    }

    pub fn at(&self) -> Time {
        self.at
    }

    pub fn reason(&self) -> Reason {
        self.reason
    }

    /// The ref of the remote that it is about.
    pub fn name(&self) -> Option<&RemoteRef> {
        self.name.as_ref()
    }

    /// The URL that it is about, as it may be shown.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// What the remote or Git said. It comes from outside, so it is escaped before it is shown.
    pub fn words(&self) -> Option<&str> {
        self.words.as_deref()
    }

    /// Reads the bytes of a state file.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<RemoteError>, FileError> {
        let Some(value) = file::read(bytes, TYPE)? else {
            return Ok(Parsed::Newer);
        };
        let has = |key| value.get(key).is_some();
        let words_at = |key| field(&value, key, |text| text.as_str());
        let reason = field(&value, "kind", |kind| Reason::parse(kind.as_str()?))?;
        let mut error = RemoteError::new(file::at(&value)?, reason);
        if has("ref") {
            let name = field(&value, "ref", |name| RemoteRef::parse(name.as_str()?))?;
            error = error.about(name);
        }
        if has("url") {
            let url = words_at("url")?;
            if !is_shown_url(url) {
                return Err(FileError::NotExact);
            }
            error.url = Some(url.to_string());
        }
        if has("words") {
            error = error.with_words(words_at("words")?);
        }
        // An unknown key and words that are too long show here.
        if error.encode()? != bytes {
            return Err(FileError::NotExact);
        }
        Ok(Parsed::Known(error))
    }

    /// What is remembered in these bytes of the file. A file that is damaged or of a newer version counts as a refusal, about
    /// no ref that can be told: it stays until a person runs `sync`.
    fn remembered(file: &[u8]) -> (Reason, Option<RemoteRef>) {
        match RemoteError::parse(file).ok().and_then(Parsed::known) {
            Some(error) => (error.reason, error.name),
            None => (Reason::Refused, None),
        }
    }

    /// The kind of failure that these bytes of the file stand for.
    pub fn reason_of(file: &[u8]) -> Reason {
        RemoteError::remembered(file).0
    }

    /// Whether a failure of this kind takes the place of what the file has (FORMATS section 6). One of a kind that stands
    /// before it stays.
    pub fn is_kept(reason: Reason, file: Option<&[u8]>) -> bool {
        file.is_none_or(|file| reason.place() <= RemoteError::reason_of(file).place())
    }

    /// Whether the automatic sync goes to a remote whose state file has these bytes, or to one without a file. Every reason
    /// but [`Reason::Incomplete`] stays until somebody acts, and what this version cannot read counts as a refusal.
    pub fn is_tried_again(file: Option<&[u8]>) -> bool {
        file.is_none_or(|bytes| RemoteError::reason_of(bytes) == Reason::Incomplete)
    }

    /// Whether this success shows that what the file has is over.
    pub fn is_over(file: &[u8], success: &Success<'_>) -> bool {
        let (reason, name) = RemoteError::remembered(file);
        match success {
            Success::Received => matches!(
                reason,
                Reason::Invalid | Reason::Replaced | Reason::Missing | Reason::Incomplete
            ),
            Success::Signed => reason == Reason::Unsigned,
            Success::Taken(names) => {
                reason == Reason::Refused && name.is_some_and(|name| names.contains(&name))
            }
        }
    }

    /// The bytes of the state file.
    pub fn encode(&self) -> Result<Vec<u8>, FileError> {
        let kind = Some(("kind", text(self.reason.as_str())));
        let name = self.name.as_ref().map(|name| ("ref", text(name.as_str())));
        let url = self.url.as_ref().map(|url| ("url", text(url)));
        let words = self.words.as_ref().map(|words| ("words", text(words)));
        let fields = [kind, name, url, words];
        file::write(TYPE, self.at, fields.into_iter().flatten())
    }
}

/// What went well, and so disproves a failure that is remembered (ARCHITECTURE section 5.5).
#[derive(Debug, Clone, Copy)]
pub enum Success<'a> {
    /// The steps 1 to 4: the remote was looked at, and what it has was taken.
    Received,
    /// The key gave a signature.
    Signed,
    /// The remote took a push of these refs.
    Taken(&'a [RemoteRef]),
}

/// Without the URL and the words, which come from outside.
impl fmt::Debug for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteError")
            .field("at", &self.at)
            .field("reason", &self.reason)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The start of the words of a remote or of Git that a file may hold, which is also as much as a command prints of them.
pub fn cut_words(words: &str) -> &str {
    let end = words.floor_char_boundary(MAX_WORDS_BYTES);
    words.get(..end).unwrap_or(words)
}
