//! The barrier between transcript text and storage: `Redacted` is the only form in which transcript
//! bytes are stored, and only this module can build one.
//!
//! What the types guarantee: every byte of an assembled transcript came from `replace` or is a
//! structural byte of the alphabet of `Assembler::structural`.
//!
//! What they do not guarantee: that a detector ran (`replace(text, &[])` is allowed and returns the
//! text), or that the assembled structure is valid JSON. The tests of `core` show those.

use std::cmp::Ordering;
use std::fmt;

use crate::hex;
use crate::limits::{MAX_KIND_BYTES, bounded_add};
use crate::names::is_made_of;

/// Text that has been through redaction. Only this module can build one.
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted {
    /// Always valid UTF-8.
    bytes: Vec<u8>,
    count: u32,
}

impl Redacted {
    /// The redacted text as bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The redacted text.
    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.bytes).unwrap_or_default()
    }

    /// How many markers were written.
    pub fn count(&self) -> u32 {
        self.count
    }
}

/// Shows the size only: what redaction missed must not reach a log.
impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Redacted")
            .field("len", &self.bytes.len())
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

/// The bytes from `start` up to `end` of a text, to be replaced by a marker that names `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span<'k> {
    pub start: usize,
    pub end: usize,
    pub kind: &'k str,
}

/// What is wrong with a span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanProblem {
    /// It ends where it starts.
    Empty,
    /// It ends before it starts.
    Reversed,
    /// It ends after the text.
    OutOfRange,
    /// It starts or ends inside a character.
    SplitsCharacter,
    /// Its kind may not appear in a marker.
    BadKind,
}

/// The first span, in input order, that is not valid, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanError {
    pub index: usize,
    pub problem: SpanProblem,
}

impl fmt::Display for SpanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let problem = match self.problem {
            SpanProblem::Empty => "is empty",
            SpanProblem::Reversed => "ends before it starts",
            SpanProblem::OutOfRange => "ends after the text",
            SpanProblem::SplitsCharacter => "starts or ends inside a character",
            SpanProblem::BadKind => "has a kind that a marker cannot name",
        };
        write!(
            f,
            "span {} {problem}, so the text was not redacted and must not be stored; this is a bug in a detector, please report it",
            self.index
        )
    }
}

impl std::error::Error for SpanError {}

/// `text` with every span replaced by `[REDACTED:<kind>]`.
///
/// Spans may come in any order. Spans that overlap or touch give one marker, with the kind of the
/// one that starts first, then of the longest, then of the one given first.
pub fn replace(text: &str, spans: &[Span<'_>]) -> Result<Redacted, SpanError> {
    for (index, span) in spans.iter().enumerate() {
        if let Some(problem) = span_problem(text, span) {
            return Err(SpanError { index, problem });
        }
    }
    let mut bytes = Vec::new();
    let mut count: u32 = 0;
    // What follows the last marker. Merged spans come in order and lie in the text, so there always is a part to copy.
    let mut from = 0;
    for span in merge(spans) {
        bytes.extend_from_slice(text.as_bytes().get(from..span.start).unwrap_or_default());
        bytes.extend_from_slice(b"[REDACTED:");
        bytes.extend_from_slice(span.kind.as_bytes());
        bytes.push(b']');
        count = count.saturating_add(1);
        from = span.end;
    }
    bytes.extend_from_slice(text.as_bytes().get(from..).unwrap_or_default());
    Ok(Redacted { bytes, count })
}

/// True when `kind` may appear in a marker: `[a-z0-9-]{1,24}`.
pub fn is_kind(kind: &str) -> bool {
    is_made_of(
        kind,
        MAX_KIND_BYTES,
        |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'),
    )
}

/// Why `span` cannot be replaced in `text`, if so.
fn span_problem(text: &str, span: &Span<'_>) -> Option<SpanProblem> {
    match span.start.cmp(&span.end) {
        Ordering::Equal => return Some(SpanProblem::Empty),
        Ordering::Greater => return Some(SpanProblem::Reversed),
        Ordering::Less => {}
    }
    if span.end > text.len() {
        Some(SpanProblem::OutOfRange)
    } else if !text.is_char_boundary(span.start) || !text.is_char_boundary(span.end) {
        Some(SpanProblem::SplitsCharacter)
    } else if !is_kind(span.kind) {
        Some(SpanProblem::BadKind)
    } else {
        None
    }
}

/// The spans in the order of the text, with those that overlap or touch made one.
fn merge<'k>(spans: &[Span<'k>]) -> Vec<Span<'k>> {
    let mut sorted = spans.to_vec();
    // The longer one first when two start together. The sort is stable, so equal spans keep their order.
    sorted.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut merged: Vec<Span<'k>> = Vec::new();
    for span in sorted {
        match merged.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

/// Builds a stored transcript from redacted pieces and JSON structure.
///
/// A call that fails changes nothing.
pub struct Assembler {
    max_bytes: usize,
    output: Redacted,
}

/// Why a piece was not appended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssembleError {
    /// The byte at `offset` of the piece is not JSON structure.
    NotStructural { offset: usize },
    /// The output would be longer than its limit.
    TooLarge,
}

impl fmt::Display for AssembleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssembleError::NotStructural { offset } => write!(
                f,
                "byte {offset} of a structural piece is not JSON structure, so the transcript must not be stored; this is a bug in gitregister, please report it"
            ),
            AssembleError::TooLarge => write!(
                f,
                "the redacted transcript is over the size limit and is not stored; raise the limit to keep it"
            ),
        }
    }
}

impl std::error::Error for AssembleError {}

impl Assembler {
    /// An empty output that may grow to `max_bytes`.
    pub fn new(max_bytes: usize) -> Self {
        let output = Redacted {
            bytes: Vec::new(),
            count: 0,
        };
        Assembler { max_bytes, output }
    }

    /// Appends redacted text as it is.
    pub fn text(&mut self, piece: &Redacted) -> Result<(), AssembleError> {
        self.append(&piece.bytes, piece.count)
    }

    /// Appends redacted text as a JSON string with its quotes, in the stored form of FORMATS section 5.
    ///
    /// Unlike the canonical form this has the five short escapes and allows U+0000.
    pub fn json_string(&mut self, piece: &Redacted) -> Result<(), AssembleError> {
        let before = self.output.bytes.len();
        let result = self.quoted(piece);
        if result.is_err() {
            self.output.bytes.truncate(before);
        }
        result
    }

    /// Appends JSON structure. Every byte must be one of `{}[]:,0123456789-+.eE`, a letter of `true`,
    /// `false` or `null`, or a newline.
    pub fn structural(&mut self, bytes: &[u8]) -> Result<(), AssembleError> {
        match bytes.iter().position(|&byte| !is_structural(byte)) {
            Some(offset) => Err(AssembleError::NotStructural { offset }),
            None => self.append(bytes, 0),
        }
    }

    /// The output.
    pub fn finish(self) -> Redacted {
        self.output
    }

    /// Appends the string of `json_string` up to the first part that has no room.
    fn quoted(&mut self, piece: &Redacted) -> Result<(), AssembleError> {
        self.append(b"\"", 0)?;
        let mut rest = piece.bytes.as_slice();
        // Everything up to the next byte that needs an escape stands for itself.
        while let Some(at) = rest.iter().position(|&byte| must_escape(byte)) {
            let (plain, others) = rest.split_at_checked(at).unwrap_or((rest, &[]));
            self.append(plain, 0)?;
            let Some((&byte, after)) = others.split_first() else {
                break;
            };
            match byte {
                b'"' => self.append(b"\\\"", 0)?,
                b'\\' => self.append(b"\\\\", 0)?,
                0x08 => self.append(b"\\b", 0)?,
                0x0c => self.append(b"\\f", 0)?,
                b'\n' => self.append(b"\\n", 0)?,
                b'\r' => self.append(b"\\r", 0)?,
                b'\t' => self.append(b"\\t", 0)?,
                _ => {
                    self.append(b"\\u00", 0)?;
                    self.append(hex::encode(&[byte]).as_bytes(), 0)?;
                }
            }
            rest = after;
        }
        self.append(rest, 0)?;
        self.append(b"\"", piece.count)
    }

    /// Appends `bytes`, which hold `count` markers, unless the output gets too long. Nothing else makes it longer.
    fn append(&mut self, bytes: &[u8], count: u32) -> Result<(), AssembleError> {
        if bounded_add(self.output.bytes.len(), bytes.len(), self.max_bytes).is_none() {
            return Err(AssembleError::TooLarge);
        }
        self.output.bytes.extend_from_slice(bytes);
        self.output.count = self.output.count.saturating_add(count);
        Ok(())
    }
}

/// True for a byte that a JSON string holds only behind a backslash.
fn must_escape(byte: u8) -> bool {
    matches!(byte, b'"' | b'\\' | 0x00..=0x1f)
}

/// True for a byte that JSON has outside its strings, but for spaces.
fn is_structural(byte: u8) -> bool {
    matches!(
        byte,
        b'{' | b'}' | b'[' | b']' | b':' | b',' | b'0'
            ..=b'9' | b'-' | b'+' | b'.' | b'E' | b'\n'
        // The letters of `true`, `false` and `null`, which include that of an exponent.
        | b't' | b'r' | b'u' | b'e' | b'f' | b'a' | b'l' | b's' | b'n'
    )
}
