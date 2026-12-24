//! The start of the first prompt, as a manifest keeps it (FORMATS section 4).

use std::fmt;

use register_kernel::canonical::Value;
use register_kernel::limits::MAX_INT;

use super::RecordError;
use super::characters::{is_control, is_whitespace};
use super::fields::{Fields, int, text, to_object, to_text};

/// The most bytes in the start of a prompt.
const MAX_START_BYTES: usize = 1024;

/// How a session began: the start of the first prompt that a person typed, and the length of that whole prompt.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    start: String,
    bytes: u64,
}

// The start is text of a transcript. No message may show it.
impl fmt::Debug for Prompt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prompt")
            .field("start", &self.start.len())
            .field("bytes", &self.bytes)
            .finish()
    }
}

impl Prompt {
    /// The prompt, if the start and the length follow the rules of the format: a start that is shorter than the whole was cut
    /// at 1,024 bytes.
    pub fn new(start: String, bytes: u64) -> Result<Prompt, RecordError> {
        if !is_start(&start) {
            return Err(RecordError::BadValue("start"));
        }
        let is_whole = u64::try_from(start.len()) == Ok(bytes);
        let is_cut = u64::try_from(MAX_START_BYTES).is_ok_and(|most| bytes > most);
        if !(is_whole || is_cut) || bytes > MAX_INT {
            return Err(RecordError::BadValue("bytes"));
        }
        Ok(Prompt { start, bytes })
    }

    /// The first lines of the prompt, at most 1,024 bytes.
    pub fn start(&self) -> &str {
        &self.start
    }

    /// The length of the whole prompt in bytes.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The prompt in the fields of an object that has no others.
    pub(super) fn read(fields: Fields<'_>) -> Result<Prompt, RecordError> {
        let fields = fields.only(&["bytes", "start"])?;
        let start = fields.required("start", text)?;
        Prompt::new(start.to_string(), fields.required("bytes", int)?)
    }

    /// The canonical value.
    pub(super) fn to_value(&self) -> Value {
        to_object([
            ("start", Some(to_text(&self.start))),
            ("bytes", Some(Value::Int(self.bytes))),
        ])
    }
}

/// True for 1 to 1,024 bytes without control characters but line feeds, and without whitespace at either end.
fn is_start(text: &str) -> bool {
    (1..=MAX_START_BYTES).contains(&text.len())
        && !text.contains(is_control_within)
        && !text.starts_with(is_whitespace)
        && !text.ends_with(is_whitespace)
}

/// True for a control character that no prompt has: any but the line feed.
fn is_control_within(c: char) -> bool {
    is_control(c) && c != '\n'
}

/// The prompt of FORMATS section 4 for the redacted text of a first prompt, or `None` when nothing is left.
pub fn derive_prompt(redacted_prompt: &str) -> Option<Prompt> {
    let mut clean = String::new();
    let mut rest = redacted_prompt.chars().peekable();
    while let Some(c) = rest.next() {
        if c == '\r' && rest.peek() == Some(&'\n') {
            continue;
        }
        clean.push(if is_control_within(c) { ' ' } else { c });
    }
    let whole = clean.trim_matches(is_whitespace);
    let start = whole.get(..whole.floor_char_boundary(MAX_START_BYTES))?;
    let bytes = u64::try_from(whole.len()).ok()?;
    // The cut can fall behind whitespace.
    Prompt::new(start.trim_end_matches(is_whitespace).to_string(), bytes).ok()
}
