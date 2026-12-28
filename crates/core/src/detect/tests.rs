//! What cannot be tested from outside: the detectors by themselves.

use super::assignment::{ENDINGS, KEYS, SHORT_ENDINGS};
use super::places::Places;
use super::tokens::TOKENS;
use super::unit::Unit;
use super::{DETECTORS, Finding, KINDS};

/// A text in which findings of many kinds stand next to and inside each other.
fn text() -> String {
    let access = format!("AK{}{}", "IA", "A1B2".repeat(4));
    let google = format!("AI{}{}ab-", "za", "aB1-".repeat(8));
    let github = format!("gh{}_{}", "p", "a1B2".repeat(9));
    format!(
        "TOKEN={google}{access} {secret} https://u:{github}@h\nAuthorization: Bearer {github}\n[REDACTED:jwt]{access}",
        secret = "aB3/".repeat(10),
    )
}

// REQ-REDACT-002: DETECTORS section 1. No detector is given what another one found, and no kind comes from two of
// them, so sorting by kind gives the same list for every order.
#[test]
fn the_order_of_the_detectors_makes_no_difference() {
    let text = text();
    let unit = Unit::new(&text);
    let sorted = |order: &[usize]| -> Vec<Finding> {
        let mut found: Vec<Finding> = order.iter().flat_map(|at| DETECTORS[*at](&unit)).collect();
        found.sort_by_key(|finding| KINDS.iter().position(|kind| *kind == finding.kind));
        found
    };
    let mut order: Vec<usize> = (0..DETECTORS.len()).collect();
    let expected = sorted(&order);
    assert!(expected.len() >= 6);
    for _ in 0..DETECTORS.len() {
        order.rotate_left(1);
        assert!(sorted(&order) == expected);
        let reversed: Vec<usize> = order.iter().rev().copied().collect();
        assert!(sorted(&reversed) == expected);
    }
    let mut owners = Vec::new();
    for kind in KINDS {
        let finds = |find: &&fn(&Unit) -> Vec<Finding>| find(&unit).iter().any(|f| f.kind == *kind);
        owners.push(DETECTORS.iter().filter(finds).count());
    }
    assert!(owners.iter().all(|owners| *owners <= 1));
}

// REQ-REDACT-002: DETECTORS section 2. The one pass over the text stops at every place where a detector could find something:
// at each prefix that the table of tokens has, and at each of the names that are followed by a secret.
#[test]
fn the_one_pass_stops_at_every_prefix() {
    let of_tokens = TOKENS.iter().flat_map(|token| token.prefixes);
    let others = ["AIza", "eyJ", "AKIA", "ASIA"];
    for prefix in of_tokens.chain(&others) {
        for (text, at) in [(prefix.to_string(), 0), (format!("a {prefix}"), 2)] {
            assert_eq!(Places::of(text.as_bytes(), false).openings, [at], "{text}");
        }
        let after_a_letter = format!("a{prefix}");
        assert!(
            Places::of(after_a_letter.as_bytes(), false)
                .openings
                .is_empty()
        );
    }
    for name in [
        "authorization",
        "Authorization",
        "AUTHORIZATION",
        "aUTHORIZATION",
    ] {
        assert_eq!(Places::of(name.as_bytes(), false).openings, [0], "{name}");
    }
}

// REQ-REDACT-002: DETECTORS section 3. The same for each name that says its value is a secret, in any letter case, before
// everything that the grammar lets follow it, and for no other byte.
#[test]
fn the_one_pass_stops_at_every_name() {
    let mut names: Vec<String> = ENDINGS.iter().map(|name| name.to_string()).collect();
    names.extend(SHORT_ENDINGS.iter().map(|name| format!("_{name}")));
    names.extend(SHORT_ENDINGS.iter().map(|name| format!("-{name}")));
    for joint in ["", "_", "-"] {
        names.extend(KEYS.iter().map(|word| format!("{word}{joint}KEY")));
    }
    for name in names {
        let (first, last) = name.split_at(name.len() - 1);
        for name in [
            name.clone(),
            name.to_lowercase(),
            first.to_lowercase() + last,
            first.to_string() + &last.to_lowercase(),
        ] {
            for next in 0..=127_u8 {
                let text = format!("x{name}{}", char::from(next));
                // A quote, the backslashes before one, a blank or a separator.
                let expected = match next {
                    b'"' | b'\'' | b'\\' | b' ' | b'\t' | b'=' | b':' => vec![text.len() - 1],
                    _ => Vec::new(),
                };
                assert_eq!(
                    Places::of(text.as_bytes(), false).names,
                    expected,
                    "{text:?}"
                );
            }
        }
    }
}

// REQ-REDACT-002: DETECTORS section 1, "Left boundary", for every byte before a token, and for a marker there.
#[test]
fn the_one_pass_knows_a_left_boundary() {
    let is_opening = |before: &str, after_marker| {
        let text = format!("{before}ghp_");
        Places::of(text.as_bytes(), after_marker).openings == [before.len()]
    };
    assert!(is_opening("", false) && !is_opening("", true));
    for byte in 0..=127_u8 {
        let c = char::from(byte);
        let is_plain = !c.is_ascii_alphanumeric();
        for after_marker in [false, true] {
            assert_eq!(is_opening(&format!("{c}"), after_marker), is_plain, "{c:?}");
        }
        assert_eq!(
            is_opening(&format!("\\{c}"), false),
            is_plain || "bfnrt".contains(c),
            "{c:?}"
        );
        let is_hex = c.is_ascii_hexdigit();
        for digits in [format!("{c}00a"), format!("00{c}A"), format!("00a{c}")] {
            let expected = is_hex || !digits.ends_with(|c: char| c.is_ascii_alphanumeric());
            assert_eq!(
                is_opening(&format!("\\u{digits}"), false),
                expected,
                "{digits:?}"
            );
        }
    }
    assert!(
        is_opening("\u{e9}", false) && !is_opening("\\u00", false) && !is_opening("u000a", false)
    );
}
