//! The behaviour of `register_kernel::redact` (kernel property K4 of ARCHITECTURE section 8.3), by example.

use register_kernel::canonical::write_string;
use register_kernel::redact::{
    AssembleError, Assembler, Redacted, Span, SpanError, SpanProblem, is_kind, replace,
};

fn span(start: usize, end: usize, kind: &str) -> Span<'_> {
    Span { start, end, kind }
}

/// `text` as redacted text without a finding.
fn plain(text: &str) -> Redacted {
    replace(text, &[]).unwrap()
}

/// What `json_string` writes for `text`.
fn json_string(text: &str) -> Vec<u8> {
    let mut assembler = Assembler::new(usize::MAX);
    assembler.json_string(&plain(text)).unwrap();
    assembler.finish().as_bytes().to_vec()
}

// REQ-REDACT-001
#[test]
fn spans_become_markers() {
    let cases: &[(&str, &str, &[Span<'_>], &str, u32)] = &[
        ("no spans", "abc", &[], "abc", 0),
        ("no text", "", &[], "", 0),
        ("one", "abcdef", &[span(2, 4, "k")], "ab[REDACTED:k]ef", 1),
        (
            "at the start",
            "abc",
            &[span(0, 1, "k")],
            "[REDACTED:k]bc",
            1,
        ),
        ("at the end", "abc", &[span(2, 3, "k")], "ab[REDACTED:k]", 1),
        (
            "out of order",
            "abcdef",
            &[span(4, 5, "second"), span(1, 2, "first")],
            "a[REDACTED:first]cd[REDACTED:second]f",
            2,
        ),
        (
            "overlapping",
            "abcdef",
            &[span(2, 5, "late"), span(1, 3, "early")],
            "a[REDACTED:early]f",
            1,
        ),
        (
            "touching",
            "abcdef",
            &[span(1, 3, "one"), span(3, 5, "two")],
            "a[REDACTED:one]f",
            1,
        ),
        (
            "one character apart",
            "abcdef",
            &[span(1, 3, "one"), span(4, 5, "two")],
            "a[REDACTED:one]d[REDACTED:two]f",
            2,
        ),
        (
            "nested",
            "abcdef",
            &[span(2, 3, "inner"), span(1, 5, "outer")],
            "a[REDACTED:outer]f",
            1,
        ),
        (
            "nested, then one that overlaps the outer",
            "abcdef",
            &[span(0, 4, "outer"), span(1, 2, "inner"), span(3, 5, "tail")],
            "[REDACTED:outer]f",
            1,
        ),
        (
            "same start, the longer one names the kind",
            "abcdef",
            &[span(1, 2, "short"), span(1, 4, "long")],
            "a[REDACTED:long]ef",
            1,
        ),
        (
            "identical",
            "abcdef",
            &[span(1, 2, "k"), span(1, 2, "k")],
            "a[REDACTED:k]cdef",
            1,
        ),
        (
            "equal ends, the one given first names the kind",
            "abcdef",
            &[span(1, 2, "zz"), span(1, 2, "aa")],
            "a[REDACTED:zz]cdef",
            1,
        ),
        ("whole text", "abc", &[span(0, 3, "k")], "[REDACTED:k]", 1),
        (
            "between characters of several bytes",
            "é€😀é",
            &[span(2, 5, "k")],
            "é[REDACTED:k]😀é",
            1,
        ),
        (
            "around characters of several bytes",
            "aé€b",
            &[span(1, 6, "k")],
            "a[REDACTED:k]b",
            1,
        ),
    ];
    for &(name, text, spans, expected, count) in cases {
        let redacted = replace(text, spans).unwrap();
        // A failure names the case and shows no text, as in every test about redaction.
        assert!(redacted.as_str() == expected, "{name}");
        assert!(redacted.as_bytes() == expected.as_bytes(), "{name}");
        assert_eq!(redacted.count(), count, "{name}");
    }
}

// REQ-REDACT-001
#[test]
fn the_first_bad_span_is_reported() {
    use SpanProblem::*;
    let good = span(0, 1, "k");
    // The text is five bytes long; `é` takes the second and the third.
    let cases: &[(&[Span<'_>], usize, SpanProblem)] = &[
        (&[span(1, 1, "k")], 0, Empty),
        (&[span(9, 9, "K")], 0, Empty),
        (&[span(3, 1, "k")], 0, Reversed),
        (&[span(9, 8, "k")], 0, Reversed),
        (&[span(0, 6, "k")], 0, OutOfRange),
        (&[span(2, 6, "K")], 0, OutOfRange),
        (&[span(0, usize::MAX, "k")], 0, OutOfRange),
        (&[span(2, 5, "k")], 0, SplitsCharacter),
        (&[span(0, 2, "K")], 0, SplitsCharacter),
        (&[span(0, 1, "")], 0, BadKind),
        (&[good, span(0, 1, "a]")], 1, BadKind),
        (&[good, good, span(4, 4, "k"), span(4, 1, "k")], 2, Empty),
        (&[good, span(0, 1, "K"), span(0, 9, "k")], 1, BadKind),
        (&[good, span(0, 9, "k"), span(0, 1, "K")], 1, OutOfRange),
    ];
    for &(spans, index, problem) in cases {
        let expected = Err(SpanError { index, problem });
        assert_eq!(replace("aébc", spans), expected, "{spans:?}");
    }
}

// REQ-REDACT-001
#[test]
fn a_kind_is_up_to_24_lowercase_letters_digits_and_dashes() {
    let longest = "a".repeat(24);
    let too_long = "a".repeat(25);
    for kind in ["a", "github-token", "k9", "-", &longest] {
        assert!(is_kind(kind), "{kind}");
        let expected = format!("[REDACTED:{kind}]");
        assert_eq!(
            replace("x", &[span(0, 1, kind)]).unwrap().as_str(),
            expected
        );
    }
    for kind in ["", "A", "a_b", "a b", "a]", "é", "a\n", &too_long] {
        assert!(!is_kind(kind), "{kind}");
        assert!(replace("x", &[span(0, 1, kind)]).is_err(), "{kind}");
    }
}

// REQ-REDACT-001
#[test]
fn debug_output_hides_the_text() {
    let shown = format!("{:?}", plain("hunter2"));
    assert!(shown.contains("len: 7,"), "no length");
    assert!(shown.contains("count: 0,"), "no count");
    assert!(!shown.contains("hunter2"), "the text");
    assert!(!shown.contains("104"), "the bytes as numbers");
    let marked = replace("hunter2 xyz", &[span(0, 7, "k")]).unwrap();
    let shown = format!("{marked:?}");
    assert!(shown.contains("len: 16,"), "no length");
    assert!(shown.contains("count: 1,"), "no count");
    assert!(!shown.contains("hunter2"), "what the marker replaced");
    assert!(!shown.contains("REDACTED"), "the marker");
    assert!(!shown.contains("xyz"), "the text beside the marker");
    assert!(!shown.contains("120"), "the bytes as numbers");
}

// REQ-REDACT-001
#[test]
fn a_line_is_assembled_from_structure_and_redacted_text() {
    let mut line = Assembler::new(100);
    line.structural(b"{").unwrap();
    line.json_string(&plain("k")).unwrap();
    line.structural(b":").unwrap();
    line.json_string(&plain("v")).unwrap();
    line.structural(b"}").unwrap();
    let line = line.finish();
    assert!(line.as_str() == r#"{"k":"v"}"#);
    assert_eq!(line.count(), 0);

    let mut empty = Assembler::new(0);
    assert_eq!(empty.text(&plain("")), Ok(()));
    assert_eq!(empty.finish(), plain(""));
}

// REQ-REDACT-001
#[test]
fn text_is_appended_as_it_is_and_counts_add_up() {
    let one = replace("a\"b", &[span(0, 1, "k")]).unwrap();
    let two = replace("a-b", &[span(0, 1, "k"), span(2, 3, "k")]).unwrap();
    let mut assembler = Assembler::new(1000);
    assembler.text(&one).unwrap();
    assembler.structural(b"\n").unwrap();
    assembler.json_string(&two).unwrap();
    assembler.text(&plain("\0\n")).unwrap();
    let whole = assembler.finish();
    let expected = "[REDACTED:k]\"b\n\"[REDACTED:k]-[REDACTED:k]\"\0\n";
    assert!(whole.as_str() == expected);
    assert_eq!(whole.count(), 3);

    // What was assembled can be a piece of the next one.
    let mut outer = Assembler::new(1000);
    outer.text(&whole).unwrap();
    outer.text(&one).unwrap();
    assert_eq!(outer.finish().count(), 4);
}

// REQ-REDACT-001
#[test]
fn json_strings_have_the_stored_form() {
    assert_eq!(
        json_string("\"\\\t\n\0\u{1f}\u{7f}é"),
        "\"\\\"\\\\\\t\\n\\u0000\\u001f\u{7f}é\"".as_bytes()
    );
    let escapes = [
        r"\u0000", r"\u0001", r"\u0002", r"\u0003", r"\u0004", r"\u0005", r"\u0006", r"\u0007",
        r"\b", r"\t", r"\n", r"\u000b", r"\f", r"\r", r"\u000e", r"\u000f", r"\u0010", r"\u0011",
        r"\u0012", r"\u0013", r"\u0014", r"\u0015", r"\u0016", r"\u0017", r"\u0018", r"\u0019",
        r"\u001a", r"\u001b", r"\u001c", r"\u001d", r"\u001e", r"\u001f",
    ];
    for (code, escape) in (0u8..0x20).zip(escapes) {
        let text = char::from(code).to_string();
        assert_eq!(json_string(&text), format!("\"{escape}\"").as_bytes());
        // The canonical form has no short escapes and no U+0000.
        let mut canonical = Vec::new();
        match write_string(&text, &mut canonical) {
            Ok(()) => assert_eq!(canonical, format!("\"\\u{code:04x}\"").as_bytes()),
            Err(_) => assert_eq!(code, 0),
        }
    }
}

// REQ-REDACT-001
#[test]
fn only_structural_bytes_are_structure() {
    let alphabet = b"{}[]:,0123456789-+.eEtrufalsn\n";
    for byte in 0..=u8::MAX {
        let mut assembler = Assembler::new(100);
        let expected = if alphabet.contains(&byte) {
            Ok(())
        } else {
            Err(AssembleError::NotStructural { offset: 0 })
        };
        assert_eq!(assembler.structural(&[byte]), expected, "{byte:#04x}");
        let written = if expected.is_ok() { vec![byte] } else { vec![] };
        assert_eq!(assembler.finish().as_bytes(), written, "{byte:#04x}");
    }
    let mut assembler = Assembler::new(100);
    let refused = Err(AssembleError::NotStructural { offset: 5 });
    assert_eq!(assembler.structural(b"[true\"x\""), refused);
}

// REQ-REDACT-001
#[test]
fn an_error_leaves_the_assembler_as_it_was() {
    let marked = replace("ab", &[span(0, 1, "k")]).unwrap();
    // After `[1]` there is room for 12 bytes, and every piece below takes 13 or more.
    let mut assembler = Assembler::new(15);
    assembler.structural(b"[1]").unwrap();
    assert_eq!(assembler.text(&marked), Err(AssembleError::TooLarge));
    assert_eq!(assembler.json_string(&marked), Err(AssembleError::TooLarge));
    assert_eq!(
        assembler.structural(&[b'1'; 13]),
        Err(AssembleError::TooLarge)
    );
    let refused = Err(AssembleError::NotStructural { offset: 1 });
    assert_eq!(assembler.structural(b"1x"), refused);
    let after = assembler.finish();
    assert!(after.as_str() == "[1]");
    assert_eq!(after.count(), 0);
}

// REQ-REDACT-001
#[test]
fn the_size_limit_is_exact() {
    let piece = plain("\n");
    let mut assembler = Assembler::new(6);
    assembler.text(&piece).unwrap();
    // The size that counts is that of the escaped form with its quotes.
    assembler.json_string(&piece).unwrap();
    assembler.structural(b"1").unwrap();
    assert_eq!(assembler.structural(b"1"), Err(AssembleError::TooLarge));
    assert_eq!(assembler.text(&piece), Err(AssembleError::TooLarge));
    assert_eq!(assembler.structural(b""), Ok(()));
    assert!(assembler.finish().as_str() == "\n\"\\n\"1");

    let mut small = Assembler::new(3);
    assert_eq!(small.json_string(&piece), Err(AssembleError::TooLarge));
    assert!(small.finish().as_str().is_empty());
}

// REQ-STORE-005, REQ-REDACT-001
#[test]
fn a_json_string_is_measured_in_its_escaped_form() {
    let controls = plain(&"\u{1}".repeat(500));
    let marked = replace("a\u{1}", &[span(0, 1, "k")]).unwrap();
    for (piece, size) in [(&controls, 3_002), (&marked, 20), (&plain(""), 2)] {
        for (room, fits) in [(size - 1, false), (size, true), (size + 1, true)] {
            // One byte is there before, and it stays.
            let mut assembler = Assembler::new(1 + room);
            assembler.structural(b"[").unwrap();
            let expected = if fits {
                Ok(())
            } else {
                Err(AssembleError::TooLarge)
            };
            assert_eq!(assembler.json_string(piece), expected, "{size} in {room}");
            // What was refused takes no room.
            let left = if fits { room - size } else { room };
            assert_eq!(assembler.structural(&vec![b'1'; left]), Ok(()));
            assert_eq!(
                assembler.structural(b"1"),
                Err(AssembleError::TooLarge),
                "{size} in {room}"
            );
            let output = assembler.finish();
            assert_eq!(output.as_bytes().len(), 1 + room, "{size} in {room}");
            let count = if fits { piece.count() } else { 0 };
            assert_eq!(output.count(), count, "{size} in {room}");
            let start = if fits { b"[\"" } else { b"[1" };
            assert!(room == 1 || output.as_bytes().starts_with(start));
        }
    }
}

// REQ-REDACT-001
#[test]
fn errors_say_what_is_wrong() {
    let problems = [
        SpanProblem::Empty,
        SpanProblem::Reversed,
        SpanProblem::OutOfRange,
        SpanProblem::SplitsCharacter,
        SpanProblem::BadKind,
    ];
    let shown = problems.map(|problem| SpanError { index: 7, problem }.to_string());
    for (at, message) in shown.iter().enumerate() {
        assert!(message.contains('7'), "{message}");
        assert!(!shown[..at].contains(message), "{message}");
    }
    let refused = AssembleError::NotStructural { offset: 42 }.to_string();
    assert!(refused.contains("42"), "{refused}");
    let large = AssembleError::TooLarge.to_string();
    assert!(large.contains("size limit"), "{large}");
}
