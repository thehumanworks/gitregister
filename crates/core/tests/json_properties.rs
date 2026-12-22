//! Properties of `register_core::json` over generated input.

mod support;

use std::cell::Cell;

use register_core::json::{Json, Limits, parse, write};
use support::{Rng, check};

const LIMITS: Limits = Limits::TRANSCRIPT_LINE;
const CASES: u64 = 6000;
const MAX_SIZE: usize = 60;

const NUMBERS: &[&str] = &[
    "0",
    "-0",
    "7",
    "-42",
    "1.0",
    "1e3",
    "1E+2",
    "-1.50e-3",
    "0.000",
    "0e0",
    "18446744073709551616",
];

const TOKENS: &[&str] = &[
    "{", "}", "[", "]", ",", ":", "\"", "\\", "\\u", "\\ud83d", "\\ude00", "\\n", "\"a\"", "null",
    "true", "false", "-", "0", "1", ".", "e", "+", " ", "\n", "\u{0}", "é", "\u{feff}", "/",
];

fn text(rng: &mut Rng, size: usize) -> String {
    let len = rng.below(size.min(12) + 1);
    (0..len)
        .map(|_| match rng.below(6) {
            0 => *rng.pick(&[
                '"',
                '\\',
                '/',
                'u',
                '\u{7f}',
                '\u{2028}',
                '\u{feff}',
                '\u{10ffff}',
            ]),
            1 => char::from(rng.below(0x20) as u8),
            2 => char::from_u32(rng.below(0x11_0000) as u32).unwrap_or('\u{fffd}'),
            _ => char::from(b'a' + rng.below(4) as u8),
        })
        .collect()
}

fn number(rng: &mut Rng) -> String {
    if rng.below(2) == 0 {
        return rng.pick(NUMBERS).to_string();
    }
    let sign = rng.pick(&["", "-"]);
    let whole = rng.next() >> rng.below(64);
    let fraction = match rng.below(3) {
        0 => format!(".{:03}", rng.below(1000)),
        _ => String::new(),
    };
    let exponent = match rng.below(3) {
        0 => format!(
            "{}{}{:02}",
            rng.pick(&["e", "E"]),
            rng.pick(&["", "+", "-"]),
            rng.below(100)
        ),
        _ => String::new(),
    };
    format!("{sign}{whole}{fraction}{exponent}")
}

/// A value of about `size` nodes.
fn tree(rng: &mut Rng, size: usize) -> Json {
    let kinds = if size > 1 { 8 } else { 4 };
    match rng.below(kinds) {
        0 => Json::Null,
        1 => Json::Bool(rng.below(2) == 0),
        2 => Json::Number(number(rng)),
        3 => Json::String(text(rng, size)),
        kind => {
            let len = rng.below(5);
            let share = (size - 1) / len.max(1);
            if kind < 6 {
                Json::Array((0..len).map(|_| tree(rng, share)).collect())
            } else {
                Json::Object(
                    (0..len)
                        .map(|_| (text(rng, size), tree(rng, share)))
                        .collect(),
                )
            }
        }
    }
}

/// A `tree`, sometimes far down in other containers but never too deep to be read.
fn value(rng: &mut Rng, size: usize) -> Json {
    let mut value = tree(rng, size);
    if rng.below(4) == 0 {
        for _ in 0..rng.below(size.min(50)) {
            value = match rng.below(2) {
                0 => Json::Array(vec![value]),
                _ => Json::Object(vec![(text(rng, size), value)]),
            };
        }
    }
    value
}

fn space(rng: &mut Rng, out: &mut String) {
    while rng.below(4) == 0 {
        out.push(*rng.pick(&[' ', '\t', '\n', '\r']));
    }
}

/// One of the ways to write `text` as a JSON string.
fn loose_string(rng: &mut Rng, text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        let short = match c {
            '"' => Some("\\\""),
            '\\' => Some("\\\\"),
            '/' => Some("\\/"),
            '\u{8}' => Some("\\b"),
            '\u{c}' => Some("\\f"),
            '\n' => Some("\\n"),
            '\r' => Some("\\r"),
            '\t' => Some("\\t"),
            _ => None,
        };
        let must_escape = c == '"' || c == '\\' || c < ' ';
        match (rng.below(3), short) {
            (0, Some(escape)) => out.push_str(escape),
            (1, _) if !must_escape => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    match rng.below(2) {
                        0 => out.push_str(&format!("\\u{unit:04x}")),
                        _ => out.push_str(&format!("\\u{unit:04X}")),
                    }
                }
            }
        }
    }
    out.push('"');
}

/// One of the ways to write `value` as JSON. It shares no code with `write`.
fn loose(rng: &mut Rng, value: &Json, out: &mut String) {
    space(rng, out);
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Json::Number(text) => out.push_str(text),
        Json::String(text) => loose_string(rng, text, out),
        Json::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                loose(rng, item, out);
            }
            space(rng, out);
            out.push(']');
        }
        Json::Object(members) => {
            out.push('{');
            for (index, (key, item)) in members.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                space(rng, out);
                loose_string(rng, key, out);
                space(rng, out);
                out.push(':');
                loose(rng, item, out);
            }
            space(rng, out);
            out.push('}');
        }
    }
    space(rng, out);
}

fn loose_document(rng: &mut Rng, size: usize) -> (Json, String) {
    let value = value(rng, size);
    let mut text = String::new();
    loose(rng, &value, &mut text);
    (value, text)
}

/// A valid document with a few bytes changed, removed or added, or cut short.
fn mutated(rng: &mut Rng, size: usize) -> Vec<u8> {
    let mut bytes = loose_document(rng, size).1.into_bytes();
    for _ in 0..=rng.below(3) {
        let at = rng.below(bytes.len() + 1);
        let end = (at + rng.below(4)).min(bytes.len());
        match rng.below(5) {
            0 if at < bytes.len() => bytes[at] = rng.next() as u8,
            1 => drop(bytes.drain(at..end)),
            2 => bytes.truncate(at),
            3 => drop(bytes.splice(at..end, rng.pick(TOKENS).bytes())),
            _ => drop(bytes.splice(at..at, rng.pick(TOKENS).bytes())),
        }
    }
    bytes
}

/// Any input at all: random bytes, random JSON tokens or a damaged document.
fn anything(rng: &mut Rng, size: usize) -> Vec<u8> {
    match rng.below(4) {
        0 => (0..size).map(|_| rng.next() as u8).collect(),
        1 => (0..size).flat_map(|_| rng.pick(TOKENS).bytes()).collect(),
        _ => mutated(rng, size),
    }
}

// REQ-NFR-008, REQ-REDACT-004: what is written reads back as the same value.
#[test]
fn a_written_value_parses_to_itself() {
    check(CASES, MAX_SIZE, value, |value| {
        parse(write(value).as_bytes(), LIMITS).as_ref() == Ok(value)
    });
}

// REQ-NFR-008: whitespace and the choice of escapes make no difference.
#[test]
fn every_way_to_write_a_value_parses_to_it() {
    check(CASES, MAX_SIZE, loose_document, |(value, text)| {
        parse(text.as_bytes(), LIMITS).as_ref() == Ok(value)
    });
}

// REQ-NFR-008: any input gives a value or an error, and the error points into the input.
#[test]
fn no_input_makes_the_reader_panic() {
    let (accepted, refused) = (Cell::new(0), Cell::new(0));
    check(4 * CASES, MAX_SIZE, anything, |bytes| {
        match parse(bytes, LIMITS) {
            Ok(_) => accepted.set(accepted.get() + 1),
            Err(error) => {
                refused.set(refused.get() + 1);
                let message = error.to_string();
                let (_, offset) = message.split_once("byte offset ").unwrap();
                let digits = offset.trim_end_matches(')');
                return digits.parse::<usize>().unwrap() <= bytes.len();
            }
        }
        true
    });
    // Both outcomes must be common, or the generator tests nothing.
    assert!(accepted.get() > 1000, "only {} accepted", accepted.get());
    assert!(refused.get() > 1000, "only {} refused", refused.get());
}

// REQ-NFR-008, REQ-REDACT-004: rewriting a line keeps its value, and a second time changes nothing.
#[test]
fn whatever_parses_survives_rewriting() {
    let accepted = Cell::new(0);
    check(4 * CASES, MAX_SIZE, anything, |bytes| {
        let Ok(value) = parse(bytes, LIMITS) else {
            return true;
        };
        accepted.set(accepted.get() + 1);
        let written = write(&value);
        let again = parse(written.as_bytes(), LIMITS);
        again.as_ref() == Ok(&value) && again.is_ok_and(|value| write(&value) == written)
    });
    assert!(accepted.get() > 1000, "only {} accepted", accepted.get());
}
