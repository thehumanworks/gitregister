//! What may reach a terminal.

use register_core::json::{Json, Limits, parse};
use register_render::terminal::{Colour, Safe};

/// The bidirectional formatting characters, written out here and not taken from the code.
const DIRECTIONS: [u32; 12] = [
    0x061c, 0x200e, 0x200f, 0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2066, 0x2067, 0x2068, 0x2069,
];

/// Whether a terminal would act on the character: the controls below U+0020, U+007F to U+009F, and the above.
fn acts(c: char) -> bool {
    let code = u32::from(c);
    code < 0x20 || (0x7f..=0x9f).contains(&code) || DIRECTIONS.contains(&code)
}

fn every_character() -> impl Iterator<Item = char> {
    (0..=0x10_ffff).filter_map(char::from_u32)
}

// REQ-NFR-008: every character of Unicode, between others.
#[test]
fn every_character_is_shown_as_it_is_or_as_its_number() {
    let mut escaped = 0;
    for c in every_character() {
        let shown = Safe::escape(&format!("a{c}b"));
        if acts(c) {
            escaped += 1;
            assert_eq!(shown.as_str(), format!("a\\u{{{:x}}}b", u32::from(c)));
        } else {
            assert_eq!(shown.as_str(), format!("a{c}b"));
        }
    }
    assert_eq!(escaped, 32 + 33 + 12);
}

// REQ-NFR-008: every byte, as the text that a tolerant reader makes of it.
#[test]
fn no_byte_reaches_a_terminal_as_a_control() {
    for byte in 0..=u8::MAX {
        for bytes in [vec![byte], vec![b'x', byte, b'['], vec![0xc2, byte]] {
            let shown = Safe::escape(&String::from_utf8_lossy(&bytes));
            assert!(!shown.as_str().chars().any(acts), "{bytes:?}");
            assert!(!shown.as_str().is_empty());
        }
    }
}

// REQ-NFR-008: generated texts.
#[test]
fn escaping_leaves_nothing_that_acts_and_changes_nothing_else() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    for _ in 0..5_000 {
        let text: String = (0..next(20))
            .map(|_| match next(4) {
                0 => char::from_u32(next(0xa0) as u32).unwrap(),
                1 => char::from_u32(DIRECTIONS[next(12) as usize]).unwrap(),
                2 => char::from_u32(next(0x11_0000) as u32).unwrap_or('\\'),
                _ => ['a', ' ', '\\', '{', 'u', '}'][next(6) as usize],
            })
            .collect();
        let shown = Safe::escape(&text);
        assert!(!shown.as_str().chars().any(acts), "{text:?}");
        let expected: String = text
            .chars()
            .map(|c| match acts(c) {
                true => format!("\\u{{{:x}}}", u32::from(c)),
                false => c.to_string(),
            })
            .collect();
        assert_eq!(shown.as_str(), expected);
        assert_eq!(shown.to_string(), expected);
        // What was escaped once is text without such characters.
        assert_eq!(Safe::escape(shown.as_str()), shown);
    }
}

// REQ-NFR-008: sequences that a terminal would run.
#[test]
fn a_sequence_becomes_text() {
    let cases = [
        (
            "\u{1b}[2J\u{1b}]0;title\u{7}",
            "\\u{1b}[2J\\u{1b}]0;title\\u{7}",
        ),
        ("one\ntwo\r\tx", "one\\u{a}two\\u{d}\\u{9}x"),
        ("\u{9b}31m", "\\u{9b}31m"),
        ("abc\u{202e}cba", "abc\\u{202e}cba"),
        ("", ""),
        ("grüße 日本 👩‍💻", "grüße 日本 👩‍💻"),
    ];
    for (text, shown) in cases {
        assert_eq!(Safe::escape(text).as_str(), shown);
    }
}

// REQ-NFR-008: JSON is safe to print and still says exactly the same.
#[test]
fn json_on_a_terminal_is_safe_and_means_the_same() {
    for c in every_character() {
        let text = format!("a{c}\\u{{1b}}\"");
        let value = Json::Object(vec![(text.clone(), Json::Array(vec![Json::String(text)]))]);
        let shown = Safe::json(&value);
        assert!(!shown.as_str().chars().any(acts), "{c:?}");
        let read = parse(shown.as_str().as_bytes(), Limits::TRANSCRIPT_LINE);
        assert_eq!(read, Ok(value), "{c:?}");
    }
    let value = Json::String("\u{9b}\u{202e}é".to_string());
    assert_eq!(Safe::json(&value).as_str(), "\"\\u009b\\u202eé\"");
}

// REQ-NFR-008: colour is the one thing that adds a control, around text that is escaped already.
#[test]
fn colour_goes_around_the_text() {
    let cases = [
        (Colour::Green, "\u{1b}[32mok\\u{1b}\u{1b}[0m"),
        (Colour::Yellow, "\u{1b}[33mok\\u{1b}\u{1b}[0m"),
        (Colour::Red, "\u{1b}[31mok\\u{1b}\u{1b}[0m"),
    ];
    for (colour, expected) in cases {
        let painted = Safe::escape("ok\u{1b}").painted(colour);
        assert_eq!(painted.as_str(), expected);
    }
}

// REQ-NFR-008
#[test]
fn safe_texts_join_to_a_safe_text() {
    let mut line = Safe::escape("a\n");
    line.push(&Safe::escape("b\u{7f}"));
    assert_eq!(line.as_str(), "a\\u{a}b\\u{7f}");
}
