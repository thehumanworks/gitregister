//! What a ledger says about one snapshot of a session (FORMATS section 3.3).

use register_kernel::canonical::Value;
use register_kernel::limits::MAX_INT;
use register_kernel::names;

use super::fields::{
    Entry, Fields, int, object, parsed, sorted, text, time, to_array, to_object, to_text,
};
use super::{Provider, RecordError};
use crate::ids::{SessionKey, SnapshotId, Time};

/// The most bytes in the name of a transcript format.
const MAX_FORMAT_BYTES: usize = 32;
/// The most snapshots that one snapshot replaces.
const MAX_REPLACES: usize = 16;

/// Fails when `value` is above what a canonical integer can hold.
fn check_int(name: &'static str, value: u64) -> Result<(), RecordError> {
    if value <= MAX_INT {
        Ok(())
    } else {
        Err(RecordError::BadValue(name))
    }
}

/// The counts that `Stats` is made of, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsParts {
    /// Prompts of the user.
    pub prompts: u64,
    /// Responses of the agent.
    pub responses: u64,
    /// Tool calls.
    pub tools: u64,
    /// Secrets that were replaced in the transcript.
    pub redactions: u64,
    /// Tokens used, when the agent states them.
    pub tokens: Option<u64>,
}

/// How much happened in a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stats(StatsParts);

impl Stats {
    /// The counts, if none is above 2^53 - 1.
    pub fn new(parts: StatsParts) -> Result<Stats, RecordError> {
        check_int("prompts", parts.prompts)?;
        check_int("responses", parts.responses)?;
        check_int("tools", parts.tools)?;
        check_int("redactions", parts.redactions)?;
        if let Some(tokens) = parts.tokens {
            check_int("tokens", tokens)?;
        }
        Ok(Stats(parts))
    }

    /// Prompts of the user.
    pub fn prompts(&self) -> u64 {
        self.0.prompts
    }

    /// Responses of the agent.
    pub fn responses(&self) -> u64 {
        self.0.responses
    }

    /// Tool calls.
    pub fn tools(&self) -> u64 {
        self.0.tools
    }

    /// Secrets that were replaced in the transcript.
    pub fn redactions(&self) -> u64 {
        self.0.redactions
    }

    /// Tokens used, when the agent states them.
    pub fn tokens(&self) -> Option<u64> {
        self.0.tokens
    }

    fn read(fields: Fields<'_>) -> Result<Stats, RecordError> {
        let fields = fields.only(&["prompts", "redactions", "responses", "tokens", "tools"])?;
        Stats::new(StatsParts {
            prompts: fields.required("prompts", int)?,
            responses: fields.required("responses", int)?,
            tools: fields.required("tools", int)?,
            redactions: fields.required("redactions", int)?,
            tokens: fields.optional("tokens", int)?,
        })
    }

    fn to_value(&self) -> Value {
        to_object([
            ("prompts", Some(Value::Int(self.0.prompts))),
            ("responses", Some(Value::Int(self.0.responses))),
            ("tools", Some(Value::Int(self.0.tools))),
            ("redactions", Some(Value::Int(self.0.redactions))),
            ("tokens", self.0.tokens.map(Value::Int)),
        ])
    }
}

/// The stored, redacted transcript that a snapshot holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptInfo {
    bytes: u64,
    format: String,
    sha256: String,
}

impl TranscriptInfo {
    /// The description, if `format` is `[a-z0-9-]{1,32}` and `sha256` is 64 lowercase hex digits.
    pub fn new(bytes: u64, format: &str, sha256: &str) -> Result<TranscriptInfo, RecordError> {
        let is_format_byte = |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-');
        let is_format =
            (1..=MAX_FORMAT_BYTES).contains(&format.len()) && format.bytes().all(is_format_byte);
        if !is_format {
            return Err(RecordError::BadValue("format"));
        }
        if !names::is_hash_id(sha256) {
            return Err(RecordError::BadValue("sha256"));
        }
        check_int("bytes", bytes)?;
        Ok(TranscriptInfo {
            bytes,
            format: format.to_string(),
            sha256: sha256.to_string(),
        })
    }

    /// The size in bytes.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The name of the format (FORMATS section 5).
    pub fn format(&self) -> &str {
        &self.format
    }

    /// The SHA-256 of the bytes, as lowercase hex.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    fn read(fields: Fields<'_>) -> Result<TranscriptInfo, RecordError> {
        let fields = fields.only(&["bytes", "format", "sha256"])?;
        TranscriptInfo::new(
            fields.required("bytes", int)?,
            fields.required("format", text)?,
            fields.required("sha256", text)?,
        )
    }

    fn to_value(&self) -> Value {
        to_object([
            ("bytes", Some(Value::Int(self.bytes))),
            ("format", Some(to_text(&self.format))),
            ("sha256", Some(to_text(&self.sha256))),
        ])
    }
}

/// Where a session worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Only in this repository.
    Repo,
    /// Elsewhere too.
    Mixed,
}

impl Scope {
    /// The word for the scope in a record.
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Repo => "repo",
            Scope::Mixed => "mixed",
        }
    }

    fn parse(text: &str) -> Option<Scope> {
        [Scope::Repo, Scope::Mixed]
            .into_iter()
            .find(|scope| scope.as_str() == text)
    }
}

/// The parts that a session body is made of, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionParts {
    pub session: SessionKey,
    /// The session that started this one, as the agent program states it. It is of the same provider.
    pub parent: Option<SessionKey>,
    /// Its kind is the provider of `session`.
    pub provider: Provider,
    /// The first time in the transcript, not after `ended`.
    pub started: Option<Time>,
    /// The last time in the transcript.
    pub ended: Time,
    pub stats: Stats,
    pub transcript: TranscriptInfo,
    /// The snapshots of the session that this one continues, at most 16.
    pub replaces: Vec<SnapshotId>,
    pub scope: Scope,
}

/// What a manifest and its session entry have in common.
// Boxed because it is much larger than what the other kinds of record hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionBody(Box<SessionParts>);

impl SessionBody {
    /// The keys of a body in a record.
    const KEYS: [&'static str; 9] = [
        "ended",
        "parent",
        "provider",
        "replaces",
        "scope",
        "session",
        "started",
        "stats",
        "transcript",
    ];

    /// The body, with `replaces` sorted and without repeats, if its parts go together.
    pub fn new(mut parts: SessionParts) -> Result<SessionBody, RecordError> {
        if parts.provider.kind() != parts.session.provider() {
            return Err(RecordError::Rule(
                "the provider kind must be that of the session key",
            ));
        }
        if let Some(parent) = &parts.parent {
            if parent.provider() != parts.session.provider() {
                return Err(RecordError::Rule(
                    "the parent must be a session of the same provider",
                ));
            }
            if *parent == parts.session {
                return Err(RecordError::Rule("a session must not be its own parent"));
            }
        }
        if parts.started.is_some_and(|started| started > parts.ended) {
            return Err(RecordError::Rule("started must not be after ended"));
        }
        parts.replaces.sort();
        parts.replaces.dedup();
        if parts.replaces.len() > MAX_REPLACES {
            return Err(RecordError::Rule("replaces holds at most 16 IDs"));
        }
        Ok(SessionBody(Box::new(parts)))
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.0.session
    }

    /// The session that started this one, when the agent program states one (FORMATS section 3.3).
    pub fn parent(&self) -> Option<&SessionKey> {
        self.0.parent.as_ref()
    }

    /// The agent program.
    pub fn provider(&self) -> &Provider {
        &self.0.provider
    }

    /// The first time in the transcript, when it has any.
    pub fn started(&self) -> Option<Time> {
        self.0.started
    }

    /// The last time in the transcript.
    pub fn ended(&self) -> Time {
        self.0.ended
    }

    /// The counts.
    pub fn stats(&self) -> &Stats {
        &self.0.stats
    }

    /// The stored transcript.
    pub fn transcript(&self) -> &TranscriptInfo {
        &self.0.transcript
    }

    /// The snapshots that this one continues, sorted, without repeats.
    pub fn replaces(&self) -> &[SnapshotId] {
        &self.0.replaces
    }

    /// Where the session worked.
    pub fn scope(&self) -> Scope {
        self.0.scope
    }

    /// The body in the fields of a record that has the keys of a body, those in `more`, and no others.
    pub(super) fn read(fields: Fields<'_>, more: &[&str]) -> Result<SessionBody, RecordError> {
        let fields = fields.only(&[&Self::KEYS, more].concat())?;
        let session = fields.required("session", parsed(SessionKey::new))?;
        // The record has the native ID alone, because the provider is that of the session.
        let parent = |native: &str| SessionKey::new(&[session.provider(), ":", native].concat());
        SessionBody::new(SessionParts {
            parent: fields.optional("parent", parsed(parent))?,
            session,
            provider: Provider::read(fields.required("provider", object)?)?,
            started: fields.optional("started", time)?,
            ended: fields.required("ended", time)?,
            stats: Stats::read(fields.required("stats", object)?)?,
            transcript: TranscriptInfo::read(fields.required("transcript", object)?)?,
            replaces: fields.required("replaces", sorted(SnapshotId::new))?,
            scope: fields.required("scope", parsed(Scope::parse))?,
        })
    }

    /// The canonical value of a record that has the entries of the body and those in `more`.
    pub(super) fn to_value(&self, more: impl IntoIterator<Item = Entry>) -> Value {
        let replaces = self.replaces().iter().map(SnapshotId::as_str);
        let entries = [
            ("session", Some(to_text(self.session().as_str()))),
            ("parent", self.parent().map(|key| to_text(key.native()))),
            ("provider", Some(self.provider().to_value())),
            (
                "started",
                self.started().map(|time| Value::Int(time.seconds())),
            ),
            ("ended", Some(Value::Int(self.ended().seconds()))),
            ("stats", Some(self.stats().to_value())),
            ("transcript", Some(self.transcript().to_value())),
            ("replaces", Some(to_array(replaces))),
            ("scope", Some(to_text(self.scope().as_str()))),
        ];
        to_object(entries.into_iter().chain(more))
    }
}

/// Describes one snapshot of a session in the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEntry {
    snapshot: SnapshotId,
    body: SessionBody,
}

impl SessionEntry {
    /// The entry of `snapshot`, unless the body says that it replaces itself.
    pub fn new(snapshot: SnapshotId, body: SessionBody) -> Result<SessionEntry, RecordError> {
        if body.replaces().contains(&snapshot) {
            return Err(RecordError::Rule("a snapshot must not replace itself"));
        }
        Ok(SessionEntry { snapshot, body })
    }

    /// The snapshot.
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }

    /// What the entry shares with the manifest of the snapshot.
    pub fn body(&self) -> &SessionBody {
        &self.body
    }

    /// The entry that the fields of a record of version 1 describe.
    pub(super) fn read(fields: Fields<'_>) -> Result<SessionEntry, RecordError> {
        let body = SessionBody::read(fields, &["snapshot", "t", "v"])?;
        SessionEntry::new(fields.required("snapshot", parsed(SnapshotId::new))?, body)
    }

    /// The canonical value of the record.
    pub(super) fn to_value(&self) -> Value {
        self.body.to_value([
            ("t", Some(to_text("session"))),
            ("v", Some(Value::Int(1))),
            ("snapshot", Some(to_text(self.snapshot.as_str()))),
        ])
    }
}
