//! Snapshot manifests and their titles (FORMATS section 4). Their prompts are in `prompt`.

use std::fmt;

use register_kernel::canonical::{self, Value};
use register_kernel::sha256::hex_digest;

use super::characters::{is_control, is_whitespace};
use super::fields::{object, text, to_text};
use super::{Envelope, Prompt, RecordError, SessionBody, SessionEntry};
use crate::ids::SnapshotId;

/// The most bytes in a title.
const MAX_TITLE_BYTES: usize = 200;

/// The manifest of a snapshot, with its canonical bytes, its ID and its ledger record.
#[derive(Clone, PartialEq, Eq)]
pub struct Manifest {
    title: Option<String>,
    prompt: Option<Prompt>,
    bytes: Vec<u8>,
    entry: SessionEntry,
}

// The title and the prompt are text of the transcript, and the canonical bytes hold them. No message may show it.
impl fmt::Debug for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Manifest")
            .field("title", &self.title.as_deref().map(str::len))
            .field("prompt", &self.prompt)
            .field("bytes", &self.bytes.len())
            .field("entry", &self.entry)
            .finish()
    }
}

impl Manifest {
    /// The manifest of a session without a prompt, if the title follows the title rule.
    pub fn new(body: SessionBody, title: Option<String>) -> Result<Manifest, RecordError> {
        Manifest::with_prompt(body, title, None)
    }

    /// The manifest, if the title follows the title rule.
    pub fn with_prompt(
        body: SessionBody,
        title: Option<String>,
        prompt: Option<Prompt>,
    ) -> Result<Manifest, RecordError> {
        if title.as_deref().is_some_and(|title| !is_title(title)) {
            return Err(RecordError::BadValue("title"));
        }
        let value = body.to_value([
            ("t", Some(to_text("snapshot"))),
            ("v", Some(Value::Int(1))),
            ("title", title.as_deref().map(to_text)),
            ("prompt", prompt.as_ref().map(Prompt::to_value)),
        ]);
        let bytes = canonical::encode(&value).map_err(|_| RecordError::NO_CANONICAL_FORM)?;
        let snapshot =
            SnapshotId::new(&hex_digest(&bytes)).ok_or(RecordError::NO_CANONICAL_FORM)?;
        let entry = SessionEntry::new(snapshot, body)?;
        Ok(Manifest {
            title,
            prompt,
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
        let body = SessionBody::read(fields, &["prompt", "t", "title", "v"])?;
        let title = fields.optional("title", text)?;
        let prompt = fields.optional("prompt", object)?.map(Prompt::read);
        Manifest::with_prompt(body, title.map(str::to_string), prompt.transpose()?)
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

    /// How the session began, when a person typed anything.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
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
fn separates_words(c: char) -> bool {
    is_control(c) || is_whitespace(c)
}
