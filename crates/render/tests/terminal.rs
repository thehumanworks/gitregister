//! What may reach a terminal.

use register_core::json::{Json, Limits, parse};
use register_render::terminal::{Colour, Safe};

/// The first and the last of each range of characters that ARCHITECTURE section 7.6 lists, copied from there and not
/// from the code, with the line feed, the carriage return and the tab, which are not text on one line either.
const LISTED: [(u32, u32); 17] = [
    (0x00, 0x1f),
    (0x7f, 0x7f),
    (0x80, 0x9f),
    (0x2028, 0x2028),
    (0x2029, 0x2029),
    (0x061c, 0x061c),
    (0x200e, 0x200e),
    (0x200f, 0x200f),
    (0x202a, 0x202e),
    (0x2066, 0x2069),
    (0x00ad, 0x00ad),
    (0x180e, 0x180e),
    (0x200b, 0x200b),
    (0x2060, 0x2064),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0xe0000, 0xe007f),
];

/// Whether the character does something else on a terminal than stand in its place, or hides there.
fn is_listed(c: char) -> bool {
    let code = u32::from(c);
    LISTED
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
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
        if is_listed(c) {
            escaped += 1;
            assert_eq!(shown.as_str(), format!("a\\u{{{:x}}}b", u32::from(c)));
        } else {
            assert_eq!(shown.as_str(), format!("a{c}b"));
        }
    }
    assert_eq!(escaped, 32 + 33 + 2 + 3 + 5 + 4 + 3 + 5 + 1 + 3 + 128);
}

// REQ-QUERY-003, REQ-NFR-008: a line of a file keeps its tabs, and nothing else of what the list has.
#[test]
fn a_line_of_a_file_keeps_its_tabs_and_no_other_control() {
    let shown = Safe::line("\t\tif x {\t// \u{1b}[31m\r");
    assert_eq!(shown.as_str(), "\t\tif x {\t// \\u{1b}[31m\\u{d}");
    for c in every_character() {
        let text = format!("a{c}b");
        let expected = match c {
            '\t' => text.clone(),
            _ => Safe::escape(&text).to_string(),
        };
        assert_eq!(Safe::line(&text).as_str(), expected);
    }
}

// REQ-NFR-008: every byte, as the text that a tolerant reader makes of it.
#[test]
fn no_byte_reaches_a_terminal_as_a_control() {
    for byte in 0..=u8::MAX {
        for bytes in [vec![byte], vec![b'x', byte, b'['], vec![0xc2, byte]] {
            let shown = Safe::escape(&String::from_utf8_lossy(&bytes));
            assert!(!shown.as_str().chars().any(is_listed), "{bytes:?}");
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
                1 => {
                    let (first, last) = LISTED[next(17) as usize];
                    char::from_u32(first + next(u64::from(last - first) + 1) as u32).unwrap()
                }
                2 => char::from_u32(next(0x11_0000) as u32).unwrap_or('\\'),
                _ => ['a', ' ', '\\', '{', 'u', '}'][next(6) as usize],
            })
            .collect();
        let shown = Safe::escape(&text);
        assert!(!shown.as_str().chars().any(is_listed), "{text:?}");
        let expected: String = text
            .chars()
            .map(|c| match is_listed(c) {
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
        ("push\u{200b}ed\u{feff}", "push\\u{200b}ed\\u{feff}"),
        ("a\u{e0041}\u{2028}b", "a\\u{e0041}\\u{2028}b"),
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
        assert!(!shown.as_str().chars().any(is_listed), "{c:?}");
        let read = parse(shown.as_str().as_bytes(), Limits::TRANSCRIPT_LINE);
        assert_eq!(read, Ok(value), "{c:?}");
    }
    let value = Json::String("\u{9b}\u{202e}é".to_string());
    assert_eq!(Safe::json(&value).as_str(), "\"\\u009b\\u202eé\"");
    // Above U+FFFF there are two escapes, as JSON writes such a character. An emoji stands for itself.
    let value = Json::String("\u{e0001}\u{e007f}\u{1f600}\n".to_string());
    let shown = "\"\\udb40\\udc01\\udb40\\udc7f\u{1f600}\\n\"";
    assert_eq!(Safe::json(&value).as_str(), shown);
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
