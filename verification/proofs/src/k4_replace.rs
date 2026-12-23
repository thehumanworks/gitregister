//! K4: replacing spans of a text by markers, and the assembler of transcripts.
//!
//! Texts are arbitrary bytes that pass std's UTF-8 check, so they hold characters of every
//! size; bytes that do not pass are no `&str` and cannot reach the code. Spans have arbitrary
//! bounds, valid or not. Nothing else is assumed.
//!
//! The vectors that `replace` builds have room from the start (`stand_ins`) where a harness says
//! so. With the original functions of `Vec` the main harness takes more than 12 GB at a
//! text of four bytes.

use core::ascii::Char;

use register_kernel::redact::{
    AssembleError, Assembler, Redacted, Span, SpanError, SpanProblem, is_kind, replace,
};

use crate::stand_ins::{push_within, reserve_within, with_room};

/// The longest text in which spans are replaced.
const MAX_TEXT: usize = 6;

/// The longest text that is redacted without spans.
const MAX_TEXT_WITHOUT_SPANS: usize = 8;

/// The longest kind that is checked with any characters, ASCII or not.
const MAX_KIND: usize = 6;

/// The most structural bytes that go to the assembler in one piece.
const MAX_PIECE: usize = 4;

/// The first bytes of `bytes`, any number of them.
fn any_part<const MAX: usize>(bytes: &[u8; MAX]) -> &[u8] {
    let len: usize = kani::any();
    if len < MAX { &bytes[..len] } else { bytes }
}

/// UTF-8 as RFC 3629 defines it, read one byte at a time.
struct Utf8 {
    /// How many more bytes the character takes.
    due: u8,
    /// The least and the greatest that the next of them can be.
    low: u8,
    high: u8,
    valid: bool,
}

impl Utf8 {
    fn new() -> Self {
        Utf8 {
            due: 0,
            low: 0x80,
            high: 0xbf,
            valid: true,
        }
    }

    fn read(&mut self, byte: u8) {
        if self.due > 0 {
            self.valid &= self.low <= byte && byte <= self.high;
            self.due -= 1;
            (self.low, self.high) = (0x80, 0xbf);
            return;
        }
        match byte {
            0x00..=0x7f => {}
            0xc2..=0xdf => self.due = 1,
            0xe0 => (self.due, self.low) = (2, 0xa0),
            0xed => (self.due, self.high) = (2, 0x9f),
            0xe1..=0xef => self.due = 2,
            0xf0 => (self.due, self.low) = (3, 0x90),
            0xf1..=0xf3 => self.due = 3,
            0xf4 => (self.due, self.high) = (3, 0x8f),
            _ => self.valid = false,
        }
    }

    /// Whether what was read is valid UTF-8 and ends with a whole character.
    fn is_whole(&self) -> bool {
        self.valid && self.due == 0
    }
}

/// `Utf8` says of a byte string what `core::str::from_utf8` says. The harness below uses it on the
/// output of `replace`, where the check of std does not end. Bound: every byte string of 0 to
/// 6 bytes. `Utf8` keeps nothing from one character to the next, and no character is longer
/// than 4 bytes.
#[kani::proof]
#[kani::unwind(8)]
fn utf8_is_read_as_std_reads_it() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    let bytes = any_part(&bytes);
    let mut utf8 = Utf8::new();
    let mut at = 0;
    while at < bytes.len() {
        utf8.read(bytes[at]);
        at += 1;
    }
    assert!(utf8.is_whole() == core::str::from_utf8(bytes).is_ok());
}

/// Whether `at` is the start of a character or the end of the text.
fn is_boundary(text: &[u8], at: usize) -> bool {
    at == text.len() || text[at] & 0xc0 != 0x80
}

/// What is wrong with the bounds of `span`, in the order in which `SpanProblem` lists it.
fn problem(text: &[u8], span: &Span<'_>) -> Option<SpanProblem> {
    if span.start == span.end {
        Some(SpanProblem::Empty)
    } else if span.start > span.end {
        Some(SpanProblem::Reversed)
    } else if span.end > text.len() {
        Some(SpanProblem::OutOfRange)
    } else if !is_boundary(text, span.start) || !is_boundary(text, span.end) {
        Some(SpanProblem::SplitsCharacter)
    } else {
        None
    }
}

/// Walks through `text` and through `output` next to it. A byte that no span covers has to
/// stand in the output, at the next place. A run of covered bytes, from one or from both spans,
/// has to be one marker there, with the kind of the span that starts first, then of the longer
/// one, then of the one given first. At the end the output has to be over too.
fn is_redaction_of(text: &[u8], [a, b]: &[Span<'_>; 2], output: &Redacted) {
    let bytes = output.as_bytes();
    let mut utf8 = Utf8::new();
    let mut to = 0;
    let mut markers = 0;
    let mut inside = false;
    let mut at = 0;
    while at < text.len() {
        let in_a = a.start <= at && at < a.end;
        let in_b = b.start <= at && at < b.end;
        if !in_a && !in_b {
            assert!(bytes[to] == text[at]);
            utf8.read(bytes[to]);
            to += 1;
        } else if !inside {
            // The run starts here, so a span that covers this byte starts with it.
            let b_names_it = !in_a || in_b && b.end > a.end;
            let expected = if b_names_it {
                *b"[REDACTED:jwt]\0\0"
            } else {
                *b"[REDACTED:env]\0\0"
            };
            // Compared as one number: a loop over the marker would raise the bound of all loops.
            let mut marker = [0; 16];
            marker[..14].copy_from_slice(&bytes[to..to + 14]);
            assert!(u128::from_ne_bytes(marker) == u128::from_ne_bytes(expected));
            // A marker is ASCII, so the output stays UTF-8 if no character is cut before it.
            assert!(utf8.is_whole());
            to += 14;
            markers += 1;
        }
        inside = in_a || in_b;
        at += 1;
    }
    assert!(to == bytes.len());
    assert!(utf8.is_whole());
    assert!(output.count() == markers);
}

/// `replace` never panics. A span that is empty, reversed, out of range or not on character
/// boundaries is an error that names the first such span and what is wrong with it, and nothing
/// is produced. Otherwise the bytes outside the spans are in the output, unchanged and in order,
/// each run of covered bytes is one marker (so spans that overlap or touch give one), and there is
/// nothing else. The output is valid UTF-8, so that `Redacted::as_str`, which would show an
/// empty text otherwise, shows all of it.
///
/// Bound: every text of 0 to 6 bytes with every two spans, of the kinds `env` and `jwt`.
/// Two spans can miss, touch, overlap and hold each other, in both orders; six bytes leave
/// room for bytes before, between and after them, and for characters of every size.
#[kani::proof]
#[kani::unwind(8)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn two_spans_become_markers_and_the_rest_stays() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    let bytes = any_part(&bytes);
    let Ok(text) = core::str::from_utf8(bytes) else {
        return;
    };
    let spans = [
        Span {
            start: kani::any(),
            end: kani::any(),
            kind: "env",
        },
        Span {
            start: kani::any(),
            end: kani::any(),
            kind: "jwt",
        },
    ];
    let result = replace(text, &spans);
    let first_bad = match (problem(bytes, &spans[0]), problem(bytes, &spans[1])) {
        (Some(problem), _) => Some(SpanError { index: 0, problem }),
        (None, Some(problem)) => Some(SpanError { index: 1, problem }),
        (None, None) => None,
    };
    match (result, first_bad) {
        (Err(error), Some(first_bad)) => assert!(error == first_bad),
        (Ok(output), None) => is_redaction_of(bytes, &spans, &output),
        (Ok(_), Some(_)) => panic!("a bad span was replaced"),
        (Err(_), None) => panic!("good spans were refused"),
    }
}

/// A span that covers nothing, for `is_redaction_of` where there is only one.
const NOTHING: Span<'static> = Span {
    start: 0,
    end: 0,
    kind: "jwt",
};

/// The same for one span. Bound: every text of 0 to 6 bytes with every span, of the kind `env`.
#[kani::proof]
#[kani::unwind(8)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn one_span_becomes_a_marker_and_the_rest_stays() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    let bytes = any_part(&bytes);
    let Ok(text) = core::str::from_utf8(bytes) else {
        return;
    };
    let span = Span {
        start: kani::any(),
        end: kani::any(),
        kind: "env",
    };
    match (replace(text, &[span]), problem(bytes, &span)) {
        (Err(error), Some(problem)) => assert!(error == SpanError { index: 0, problem }),
        (Ok(output), None) => is_redaction_of(bytes, &[span, NOTHING], &output),
        (Ok(_), Some(_)) => panic!("a bad span was replaced"),
        (Err(_), None) => panic!("a good span was refused"),
    }
}

/// With no spans the output is the text, and no marker is counted. Bound: every text of 0 to 8
/// bytes, with the original functions of `Vec`, so the output outgrows its first allocation.
#[kani::proof]
#[kani::unwind(10)]
fn without_spans_the_text_stays() {
    let bytes: [u8; MAX_TEXT_WITHOUT_SPANS] = kani::any();
    let Ok(text) = core::str::from_utf8(any_part(&bytes)) else {
        return;
    };
    let result = replace(text, &[]);
    let Ok(output) = result else {
        panic!("no span is bad")
    };
    assert!(output.as_bytes() == text.as_bytes());
    assert!(output.count() == 0);
}

/// Whether a marker can name `kind`: `[a-z0-9-]{1,24}`, written a second time.
fn can_be_named(kind: &[u8]) -> bool {
    let mut only = true;
    let mut at = 0;
    while at < kind.len() {
        only &= matches!(kind[at], b'a'..=b'z' | b'0'..=b'9' | b'-');
        at += 1;
    }
    only && 1 <= kind.len() && kind.len() <= 24
}

/// `is_kind` is right about `kind`, and a span of this kind becomes `[REDACTED:<kind>]` or is
/// refused as `BadKind`.
fn marker_is_exact(kind: &str) {
    assert!(is_kind(kind) == can_be_named(kind.as_bytes()));
    let span = Span {
        start: 0,
        end: 1,
        kind,
    };
    match replace("a", &[span]) {
        Ok(output) => {
            assert!(can_be_named(kind.as_bytes()));
            let bytes = output.as_bytes();
            assert!(bytes.len() == 10 + kind.len() + 1);
            // As one number again, for the reason given above.
            let mut head = [0; 16];
            head[..10].copy_from_slice(&bytes[..10]);
            assert!(u128::from_ne_bytes(head) == u128::from_ne_bytes(*b"[REDACTED:\0\0\0\0\0\0"));
            let mut at = 0;
            while at < kind.len() {
                assert!(bytes[10 + at] == kind.as_bytes()[at]);
                at += 1;
            }
            assert!(bytes[10 + at] == b']');
            assert!(output.count() == 1);
        }
        Err(error) => {
            assert!(!can_be_named(kind.as_bytes()));
            let problem = SpanProblem::BadKind;
            assert!(error == SpanError { index: 0, problem });
        }
    }
}

/// A marker names the kind of its span, whatever the kind, and a kind outside `[a-z0-9-]{1,24}` is
/// refused. Bound: every kind of 0 to 6 bytes, ASCII or not.
#[kani::proof]
#[kani::unwind(8)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn a_short_kind_is_named_or_refused() {
    let bytes: [u8; MAX_KIND] = kani::any();
    if let Ok(kind) = core::str::from_utf8(any_part(&bytes)) {
        marker_is_exact(kind);
    }
}

/// Any ASCII text of exactly `LEN` characters. A byte that is not ASCII becomes NUL, which an
/// arbitrary byte can be anyway, so this leaves nothing out.
fn any_ascii<const LEN: usize>() -> [Char; LEN] {
    let mut text = [Char::Null; LEN];
    let mut at = 0;
    while at < LEN {
        text[at] = Char::from_u8(kani::any()).unwrap_or(Char::Null);
        at += 1;
    }
    text
}

/// The same at the longest kind that is allowed, 24 characters, and one more. Bound: every ASCII
/// text of exactly these lengths. The kinds of the product have 3 to 17 characters.
#[kani::proof]
#[kani::unwind(27)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn a_kind_ends_at_24_characters() {
    marker_is_exact(any_ascii::<24>().as_str());
    marker_is_exact(any_ascii::<25>().as_str());
}

/// The alphabet of ARCHITECTURE §6, written a second time: JSON punctuation, what numbers are made
/// of, the letters of `true`, `false` and `null`, and newline. No other white space.
fn is_structure(byte: u8) -> bool {
    match byte {
        b'{' | b'}' | b'[' | b']' | b':' | b',' | b'\n' => true,
        b'0' | b'1' | b'2' | b'3' | b'4' | b'5' | b'6' | b'7' | b'8' | b'9' => true,
        b'-' | b'+' | b'.' | b'e' | b'E' => true,
        // true, false, null
        b't' | b'r' | b'u' | b'f' | b'a' | b'l' | b's' | b'n' => true,
        _ => false,
    }
}

/// The assembler never panics. `structural` refuses a piece with a byte outside the alphabet and
/// names the first such byte; it refuses a piece that would make the output longer than the
/// limit; and a call that is refused changes nothing. What is accepted stands in the output in the
/// order of the calls. Bound: a redacted text of two bytes, then every piece of 0 to 4 bytes,
/// with every limit a `usize` can hold. The alphabet is asked about one byte at a time, so four
/// bytes put a wrong one first, last and between others.
#[kani::proof]
#[kani::unwind(10)]
fn the_assembler_takes_structure_and_nothing_else() {
    let first: [u8; 2] = kani::any();
    let Ok(text) = core::str::from_utf8(&first) else {
        return;
    };
    let result = replace(text, &[]);
    let Ok(text) = result else {
        panic!("no span is bad")
    };
    let piece: [u8; MAX_PIECE] = kani::any();
    let piece = any_part(&piece);
    let max_bytes: usize = kani::any();

    let mut assembler = Assembler::new(max_bytes);
    let text_fits = max_bytes >= 2;
    let expected = if text_fits {
        Ok(())
    } else {
        Err(AssembleError::TooLarge)
    };
    assert!(assembler.text(&text) == expected);
    let before = if text_fits { 2 } else { 0 };

    let mut wrong = None;
    let mut at = piece.len();
    while at > 0 {
        at -= 1;
        if !is_structure(piece[at]) {
            wrong = Some(at);
        }
    }
    let expected = match wrong {
        Some(offset) => Err(AssembleError::NotStructural { offset }),
        None if before + piece.len() > max_bytes => Err(AssembleError::TooLarge),
        None => Ok(()),
    };
    let added = if expected.is_ok() { piece.len() } else { 0 };
    assert!(assembler.structural(piece) == expected);

    let output = assembler.finish();
    let bytes = output.as_bytes();
    assert!(bytes.len() == before + added);
    let mut at = 0;
    while at < bytes.len() {
        let expected = if at < before {
            first[at]
        } else {
            piece[at - before]
        };
        assert!(bytes[at] == expected);
        at += 1;
    }
    assert!(output.count() == 0);
}
