//! What a ledger and a session tree store (FORMATS sections 3 and 4), as types that hold only valid values.
//!
//! A value encodes to exactly one byte string. Bytes become a value only through `parse` or
//! `Manifest::parse`, which refuse everything that the format does not allow.

mod characters;
mod error;
mod fields;
mod link;
mod manifest;
mod prompt;
mod provider;
mod removal;
mod session;

pub use error::RecordError;
pub use link::{Evidence, Forge, Link, LinkKind, Rewrite};
pub use manifest::{Manifest, derive_title};
pub use prompt::{Prompt, derive_prompt};
pub use provider::Provider;
pub use removal::{Tombstone, Void};
pub use session::{
    Scope, SessionBody, SessionEntry, SessionParts, Stats, StatsParts, TranscriptInfo,
};

use register_kernel::canonical::{self, Value};
use register_kernel::names::{self, LedgerPath};

use crate::ids::{CommitId, RecordId, SessionKey};
use fields::{Fields, int, parsed, text};

/// What a ledger record says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Link(Link),
    Void(Void),
    Session(SessionEntry),
    Tombstone(Tombstone),
}

/// A valid record with its canonical bytes, its ID and its ledger path, all computed once when it is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    body: Body,
    bytes: Vec<u8>,
    id: RecordId,
    path: String,
}

impl Record {
    /// The record of `body`.
    pub fn new(body: Body) -> Result<Record, RecordError> {
        let value = match &body {
            Body::Link(link) => link.to_value(),
            Body::Void(void) => void.to_value(),
            Body::Session(entry) => entry.to_value(),
            Body::Tombstone(tombstone) => tombstone.to_value(),
        };
        let bytes = canonical::encode(&value).map_err(|_| RecordError::NO_CANONICAL_FORM)?;
        Record::of(body, bytes)
    }

    /// The record of `body`, which `bytes` is the canonical form of.
    fn of(body: Body, bytes: Vec<u8>) -> Result<Record, RecordError> {
        let id = RecordId::of(&bytes);
        let record = id.as_str();
        let path = names::ledger_path(match &body {
            Body::Link(link) => LedgerPath::Link {
                commit: link.commit().as_str(),
                record,
            },
            Body::Void(void) => LedgerPath::Void {
                commit: void.commit().as_str(),
                record,
            },
            Body::Session(entry) => LedgerPath::Session {
                session: entry.body().session().id().as_str(),
                record,
            },
            Body::Tombstone(tombstone) => LedgerPath::Tombstone {
                session: tombstone.session().id().as_str(),
                record,
            },
        })
        .ok_or(RecordError::NO_CANONICAL_FORM)?;
        Ok(Record {
            body,
            bytes,
            id,
            path,
        })
    }

    /// What the record says.
    pub fn body(&self) -> &Body {
        &self.body
    }

    /// The canonical bytes.
    pub fn encode(&self) -> &[u8] {
        &self.bytes
    }

    /// The SHA-256 of the canonical bytes.
    pub fn id(&self) -> &RecordId {
        &self.id
    }

    /// The ledger tree path of FORMATS section 3.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// The field that fixes where a record of a known type lives, whatever its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvelopeKey {
    /// Of a link or a void.
    Commit(CommitId),
    /// Of a session entry or a tombstone.
    Session(SessionKey),
}

/// What bytes in a ledger hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    /// A record that this version understands.
    Known(Record),
    /// A record of unknown format (FORMATS section 3.0), to be kept as bytes and never interpreted.
    Unknown {
        /// The type.
        t: String,
        /// The version.
        v: u64,
        /// The key field of a newer version of a known type; `None` for a type that this version does not know.
        key: Option<EnvelopeKey>,
    },
}

/// The record that `bytes` holds.
pub fn parse(bytes: &[u8]) -> Result<Parsed, RecordError> {
    let value = canonical::decode(bytes).map_err(RecordError::NotCanonical)?;
    let Envelope { t, v, fields } = Envelope::read(&value)?;
    let body = match (t, v) {
        ("link", 1) => Body::Link(Link::read(fields)?),
        ("void", 1) => Body::Void(Void::read(fields)?),
        ("session", 1) => Body::Session(SessionEntry::read(fields)?),
        ("tombstone", 1) => Body::Tombstone(Tombstone::read(fields)?),
        _ => {
            let key = match t {
                "link" | "void" => Some(EnvelopeKey::Commit(
                    fields.required("commit", parsed(CommitId::new))?,
                )),
                "session" | "tombstone" => Some(EnvelopeKey::Session(
                    fields.required("session", parsed(SessionKey::new))?,
                )),
                _ => None,
            };
            let t = t.to_string();
            return Ok(Parsed::Unknown { t, v, key });
        }
    };
    // `decode` takes only canonical bytes, and what `read` takes of a value is all of it. So they need not be made again.
    Record::of(body, bytes.to_vec()).map(Parsed::Known)
}

/// What every record of every type and version has.
struct Envelope<'a> {
    /// The type, `[a-z]{1,16}`.
    t: &'a str,
    /// The version, 1 or more.
    v: u64,
    /// All fields, `t` and `v` among them.
    fields: Fields<'a>,
}

impl<'a> Envelope<'a> {
    fn read(value: &'a Value) -> Result<Self, RecordError> {
        let fields = Fields::new(value)?;
        let t = fields.required("t", text)?;
        // A type may have any name of the grammar, also `format`, which no class directory has.
        if !names::is_record_type(t) {
            return Err(RecordError::BadValue("t"));
        }
        let v = fields.required("v", int)?;
        if v == 0 {
            return Err(RecordError::BadVersion);
        }
        Ok(Envelope { t, v, fields })
    }
}
