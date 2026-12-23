//! K4: span replacement and assembly.

use std::fmt;

use register_kernel::canonical::write_string;
use register_kernel::redact::{AssembleError, Assembler, Redacted, Span, replace};

use crate::CASES;
use crate::support::{Rng, check};

/// Characters of every UTF-8 length, and those that JSON escapes. None can be part of a marker.
const CHARS: &[char] = &[
    'a',
    'b',
    '"',
    '\\',
    '/',
    '\0',
    '\u{8}',
    '\t',
    '\n',
    '\u{c}',
    '\r',
    '\u{1f}',
    ' ',
    '\u{7f}',
    '\u{80}',
    'é',
    '€',
    '\u{ffff}',
    '😀',
    '\u{10ffff}',
];

const KINDS: &[&str] = &["k", "github-token", "aws-9", "abcdefghijklmnopqrstuvwx"];

/// A text and spans in it, each with its two ends counted in characters.
#[derive(Clone)]
struct Case {
    chars: Vec<char>,
    spans: Vec<(usize, usize, &'static str)>,
}

/// Shows the length of the text and the bounds of the spans. No test near transcripts prints a text.
impl fmt::Debug for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bounds = self.spans.iter().map(|&(start, end, _)| start..end);
        f.debug_struct("Case")
            .field("characters", &self.chars.len())
            .field("bytes", &self.text().len())
            .field("spans", &bounds.collect::<Vec<_>>())
            .finish()
    }
}

impl Case {
    fn random(rng: &mut Rng) -> Self {
        let chars: Vec<char> = (0..rng.below(24)).map(|_| rng.pick(CHARS)).collect();
        let count = if chars.is_empty() { 0 } else { rng.below(6) };
        let span = |rng: &mut Rng| {
            let start = rng.below(chars.len());
            let end = start + 1 + rng.below((chars.len() - start).min(5));
            (start, end, rng.pick(KINDS))
        };
        let spans = (0..count).map(|_| span(rng)).collect();
        Case { chars, spans }
    }

    /// The case without its last character, and without one of its spans.
    fn smaller(&self) -> Vec<Case> {
        let mut variants = Vec::new();
        for skip in 0..self.spans.len() {
            let mut variant = self.clone();
            variant.spans.remove(skip);
            variants.push(variant);
        }
        let mut shorter = self.clone();
        if shorter.chars.pop().is_some() {
            let len = shorter.chars.len();
            shorter.spans.retain(|span| span.1 <= len);
            variants.push(shorter);
        }
        variants
    }

    fn text(&self) -> String {
        self.chars.iter().collect()
    }

    fn replace(&self) -> Redacted {
        let text = self.text();
        let mut offsets: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
        offsets.push(text.len());
        let span = |&(start, end, kind): &(usize, usize, &'static str)| Span {
            start: offsets[start],
            end: offsets[end],
            kind,
        };
        replace(&text, &self.spans.iter().map(span).collect::<Vec<_>>()).unwrap()
    }

    /// The text outside all spans, and the kind of each merged span with the length of the text before it.
    fn model(&self) -> (String, Vec<(usize, &'static str)>) {
        let covered = |at: usize| self.spans.iter().any(|span| span.0 <= at && at < span.1);
        let mut kept = String::new();
        let mut markers = Vec::new();
        for (at, &c) in self.chars.iter().enumerate() {
            if !covered(at) {
                kept.push(c);
            } else if at == 0 || !covered(at - 1) {
                // `max_by_key` gives the last of equals, so the spans are read from the back.
                let starting = self.spans.iter().rev().filter(|span| span.0 == at);
                markers.push((kept.len(), starting.max_by_key(|span| span.1).unwrap().2));
            }
        }
        (kept, markers)
    }
}

/// `text` without its markers, and the kind of each with the length of the text before it.
fn take_markers(text: &str) -> (String, Vec<(usize, &str)>) {
    let mut pieces = text.split("[REDACTED:");
    let mut kept = pieces.next().unwrap().to_string();
    let mut markers = Vec::new();
    for piece in pieces {
        let (kind, after) = piece.split_once(']').unwrap();
        markers.push((kept.len(), kind));
        kept += after;
    }
    (kept, markers)
}

// REQ-REDACT-001, REQ-VER-002
#[test]
fn k4_replacement_changes_nothing_but_the_merged_spans() {
    let mut merged = 0;
    for seed in 0..CASES {
        let case = Case::random(&mut Rng::new(seed));
        check(seed, case.clone(), Case::smaller, |case| {
            let redacted = case.replace();
            let text = std::str::from_utf8(redacted.as_bytes()).unwrap();
            let (kept, markers) = case.model();
            text == redacted.as_str()
                && usize::try_from(redacted.count()) == Ok(markers.len())
                && take_markers(text) == (kept, markers)
                && (!case.spans.is_empty() || text == case.text())
        });
        merged += u32::from(case.model().1.len() < case.spans.len());
    }
    assert!(merged > 1_000, "only {merged} cases with spans to merge");
}

/// A JSON string in the stored form of FORMATS section 5.
fn stored_string(text: &str) -> String {
    let escape = |c: char| match c {
        '"' => "\\\"".to_string(),
        '\\' => "\\\\".to_string(),
        '\u{8}' => "\\b".to_string(),
        '\u{c}' => "\\f".to_string(),
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        c if c < ' ' => format!("\\u{:04x}", u32::from(c)),
        c => c.to_string(),
    };
    format!("\"{}\"", text.chars().map(escape).collect::<String>())
}

// REQ-REDACT-001, REQ-VER-002
#[test]
fn k4_the_two_string_writers_agree_without_control_characters() {
    for seed in 0..CASES {
        let mut case = Case::random(&mut Rng::new(seed));
        case.chars.retain(|&c| c >= ' ');
        case.spans.clear();
        check(seed, case, Case::smaller, |case| {
            let mut assembler = Assembler::new(usize::MAX);
            assembler.json_string(&case.replace()).unwrap();
            let mut canonical = Vec::new();
            write_string(&case.text(), &mut canonical).unwrap();
            assembler.finish().as_bytes() == canonical
        });
    }
}

// REQ-REDACT-001, REQ-VER-002
#[test]
fn k4_assembly_writes_a_whole_piece_or_nothing() {
    let mut refused = [0, 0];
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let max_bytes = rng.below(120);
        let mut assembler = Assembler::new(max_bytes);
        let (mut expected, mut count) = (String::new(), 0);
        for _ in 0..rng.below(8) {
            let piece = Case::random(rng).replace();
            let structure = rng.pick(&["{", "}\n", "[true,", "-1.5e+3", "nullx", "\"", " "]);
            let (result, written, markers) = match rng.below(3) {
                0 => (
                    assembler.text(&piece),
                    piece.as_str().to_string(),
                    piece.count(),
                ),
                1 => {
                    let result = assembler.json_string(&piece);
                    (result, stored_string(piece.as_str()), piece.count())
                }
                _ => {
                    let result = assembler.structural(structure.as_bytes());
                    (result, structure.to_string(), 0)
                }
            };
            if let Err(AssembleError::NotStructural { offset }) = result {
                let foreign = structure.find(['x', '"', ' ']);
                assert_eq!(foreign, Some(offset), "seed {seed}");
                refused[0] += 1;
            } else if expected.len() + written.len() > max_bytes {
                assert_eq!(result, Err(AssembleError::TooLarge), "seed {seed}");
                refused[1] += 1;
            } else {
                assert_eq!(result, Ok(()), "seed {seed}");
                expected += &written;
                count += markers;
            }
        }
        let output = assembler.finish();
        assert!(output.as_str() == expected, "seed {seed}");
        assert_eq!(output.count(), count, "seed {seed}");
    }
    assert!(refused.iter().all(|&count| count > 1_000), "{refused:?}");
}

// REQ-REDACT-001
#[test]
fn a_failing_case_shows_sizes_and_no_text() {
    let case = Case {
        chars: "hunter2é".chars().collect(),
        spans: vec![(0, 7, "github-token"), (1, 3, "k")],
    };
    let shown = format!("{case:?}");
    let expected = "Case { characters: 8, bytes: 9, spans: [0..7, 1..3] }";
    assert_eq!(shown, expected);
}
