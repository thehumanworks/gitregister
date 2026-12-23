//! Snapshot manifests and their titles (FORMATS section 4).

use std::fmt;

use register_kernel::canonical::{self, Value};
use register_kernel::sha256::hex_digest;

use super::fields::{text, to_text};
use super::{Envelope, RecordError, SessionBody, SessionEntry};
use crate::ids::SnapshotId;

/// The most bytes in a title.
const MAX_TITLE_BYTES: usize = 200;

/// The manifest of a snapshot, with its canonical bytes, its ID and its ledger record.
#[derive(Clone, PartialEq, Eq)]
pub struct Manifest {
    title: Option<String>,
    bytes: Vec<u8>,
    entry: SessionEntry,
}

// The title is text of the first prompt, and the canonical bytes hold it. No message may show it.
impl fmt::Debug for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Manifest")
            .field("title", &self.title.as_deref().map(str::len))
            .field("bytes", &self.bytes.len())
            .field("entry", &self.entry)
            .finish()
    }
}

impl Manifest {
    /// The manifest, if the title follows the title rule.
    pub fn new(body: SessionBody, title: Option<String>) -> Result<Manifest, RecordError> {
        if title.as_deref().is_some_and(|title| !is_title(title)) {
            return Err(RecordError::BadValue("title"));
        }
        let value = body.to_value([
            ("t", Some(to_text("snapshot"))),
            ("v", Some(Value::Int(1))),
            ("title", title.as_deref().map(to_text)),
        ]);
        let bytes = canonical::encode(&value).map_err(|_| RecordError::NO_CANONICAL_FORM)?;
        let snapshot =
            SnapshotId::new(&hex_digest(&bytes)).ok_or(RecordError::NO_CANONICAL_FORM)?;
        let entry = SessionEntry::new(snapshot, body)?;
        Ok(Manifest {
            title,
            bytes,
            entry,
        })
    }

    /// The manifest that `bytes` holds.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, RecordError> {
        let value = canonical::decode(bytes).map_err(RecordError::NotCanonical)?;
        let Envelope { t, v, fields } = Envelope::read(&value)?;
        if t != "snapshot" {
            return Err(RecordError::UnknownType);
        }
        if v != 1 {
            return Err(RecordError::NewerVersion);
        }
        let body = SessionBody::read(fields, &["t", "title", "v"])?;
        let title = fields.optional("title", text)?;
        Manifest::new(body, title.map(str::to_string))
    }

    /// The canonical bytes.
    pub fn encode(&self) -> &[u8] {
        &self.bytes
    }

    /// The SHA-256 of the canonical bytes.
    pub fn snapshot_id(&self) -> &SnapshotId {
        self.entry.snapshot()
    }

    /// The ledger record that describes this snapshot.
    pub fn entry(&self) -> &SessionEntry {
        &self.entry
    }

    /// What the manifest shares with its ledger record.
    pub fn body(&self) -> &SessionBody {
        self.entry.body()
    }

    /// The title, when the first prompt gave one.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

/// True for 1 to 200 bytes without control characters below U+0020, without U+007F, and without a space at
/// either end.
fn is_title(text: &str) -> bool {
    (1..=MAX_TITLE_BYTES).contains(&text.len())
        && !text.bytes().any(|byte| matches!(byte, 0..=0x1f | 0x7f))
        && !text.starts_with(' ')
        && !text.ends_with(' ')
}

/// The title of FORMATS section 4 for the redacted text of a first prompt, or `None` when nothing is left.
pub fn derive_title(redacted_prompt: &str) -> Option<String> {
    let mut title = String::new();
    for word in redacted_prompt.split(separates_words) {
        if word.is_empty() {
            continue;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    title.truncate(title.floor_char_boundary(MAX_TITLE_BYTES));
    // The cut can fall behind a space.
    title.truncate(title.trim_end_matches(' ').len());
    (!title.is_empty()).then_some(title)
}

/// True for the control characters and the whitespace of FORMATS section 4.
///
/// The lists are part of the format. The functions of `char` follow the Unicode version of the toolchain,
/// and a change there would give the same capture another snapshot ID.
fn separates_words(c: char) -> bool {
    matches!(
        c,
        '\0'..='\u{20}'
            | '\u{7f}'..='\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}
