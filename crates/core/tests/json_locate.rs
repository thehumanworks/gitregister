//! `locate` against `parse`: the same inputs, the same values, and places that hold them.

mod support;

use std::cell::Cell;

use register_core::json::{Json, JsonError, Limits, Located, Shape, locate, parse};
use support::{Rng, check};

const LIMITS: Limits = Limits::TRANSCRIPT_LINE;

const TOKENS: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "\"a\"",
    "\"\\u0061\"",
    "\"b\\n\": ",
    "\"é\"",
    "null",
    "true",
    "-1.5e3",
    "0",
    " ",
    "\n",
    "\"",
    "x",
];

fn tokens(rng: &mut Rng, size: usize) -> String {
    (0..size).map(|_| *rng.pick(TOKENS)).collect()
}

/// A valid document with blanks everywhere, sometimes with one byte taken away.
fn document(rng: &mut Rng, size: usize) -> String {
    fn value(rng: &mut Rng, size: usize, out: &mut String) {
        let blank = |rng: &mut Rng| *rng.pick(&["", "", " ", "\n\t"]);
        out.push_str(blank(rng));
        let (brackets, is_object) = match rng.below(if size > 1 { 6 } else { 2 }) {
            0 | 1 => {
                out.push_str(rng.pick(&["\"é\\\"]\"", "12", "null", "false"]));
                out.push_str(blank(rng));
                return;
            }
            2 | 3 => ("[]", false),
            _ => ("{}", true),
        };
        out.push_str(&brackets[..1]);
        out.push_str(blank(rng));
        let count = rng.below(4);
        for number in 0..count {
            if number > 0 {
                out.push(',');
                out.push_str(blank(rng));
            }
            if is_object {
                out.push_str(rng.pick(&["\"a\"", "\"\\u0061\"", "\"é\""]));
                out.push_str(blank(rng));
                out.push(':');
            }
            value(rng, size / count, out);
        }
        out.push_str(&brackets[1..]);
        out.push_str(blank(rng));
    }
    let mut out = String::new();
    value(rng, size, &mut out);
    if rng.below(3) == 0 {
        let at = rng.below(out.len());
        if out.is_char_boundary(at) && out.is_char_boundary(at + 1) {
            out.remove(at);
        }
    }
    out
}

/// The value without the places, if every place holds what it says.
fn value(text: &str, located: &Located) -> Option<Json> {
    let value = match &located.shape {
        Shape::Scalar(value) => value.clone(),
        Shape::Array(items) => Json::Array(
            items
                .iter()
                .map(|item| value(text, item))
                .collect::<Option<_>>()?,
        ),
        Shape::Object(members) => {
            let members = members.iter().map(|member| {
                let key = text.get(member.start..member.value.start)?.trim_end();
                let key = parse(key.strip_suffix(':')?.as_bytes(), LIMITS).ok()?;
                let is_right = text[member.start..].starts_with('"')
                    && key == Json::String(member.key.clone());
                is_right.then_some((member.key.clone(), value(text, &member.value)?))
            });
            Json::Object(members.collect::<Option<_>>()?)
        }
    };
    let place = text.get(located.start..located.end)?;
    let is_right = place.trim() == place && parse(place.as_bytes(), LIMITS).as_ref() == Ok(&value);
    is_right.then_some(value)
}

// REQ-INST-002
#[test]
fn a_place_holds_what_the_reader_reads() {
    for generate in [tokens, document] {
        let accepted = Cell::new(0);
        check(8000, 30, generate, |text| {
            match (
                locate(text.as_bytes(), LIMITS),
                parse(text.as_bytes(), LIMITS),
            ) {
                (Ok(located), Ok(parsed)) => {
                    accepted.set(accepted.get() + 1);
                    value(text, &located) == Some(parsed)
                }
                (Err(error), Err(same)) => error == same,
                _ => false,
            }
        });
        assert!(accepted.get() > 100, "only {} accepted", accepted.get());
    }
}

#[test]
fn the_limits_are_those_of_the_reader() {
    let limits = Limits {
        max_bytes: 6,
        max_depth: 2,
    };
    for text in [
        "[[]]",
        "[[1]]",
        "[[",
        "[{\"",
        "[     ]",
        "[    ]",
        "\u{feff}1",
        "",
    ] {
        let place = locate(text.as_bytes(), limits).map(|_| ());
        assert_eq!(place, parse(text.as_bytes(), limits).map(|_| ()), "{text}");
    }
    assert_eq!(locate(b"\xff", limits), Err(JsonError::InvalidUtf8(0)));
    let deep = "[".repeat(65) + &"]".repeat(65);
    let limits = Limits {
        max_bytes: 200,
        max_depth: 200,
    };
    assert_eq!(locate(deep.as_bytes(), limits), Err(JsonError::TooDeep(64)));
}

#[test]
fn a_located_value_gives_its_parts() {
    let top = locate(b" {\"a\": [true, \"x\"], \"a\": 1}", LIMITS).unwrap();
    assert_eq!((top.start, top.end), (1, 27));
    let items = top.get("a").unwrap().as_array().unwrap();
    assert_eq!(items[1].as_str(), Some("x"));
    assert_eq!((items[1].start, items[1].end), (14, 17));
    assert_eq!(items[0].as_str(), None);
    assert_eq!(top.as_object().unwrap().len(), 2);
    assert!(top.get("b").is_none() && items[0].get("a").is_none());
    assert!(top.as_array().is_none() && top.as_str().is_none());
}
