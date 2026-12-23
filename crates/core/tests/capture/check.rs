//! What `redact --check` finds.

use register_core::capture::{Limits, Refusal, check};
use register_core::detect::Custom;
use register_core::redaction::{Found, RedactionError, redact_text};

use crate::support::{Rng, check as holds};
use crate::world::{LIMITS, TOKEN};

fn found(text: &str) -> Vec<(&'static str, u64, u64)> {
    let found = check(text.as_bytes(), &Custom::none(), LIMITS).unwrap();
    let row = |one: Found| (one.kind, one.line, one.bytes);
    found.into_iter().map(row).collect()
}

const KEY: &str =
    "-----BEGIN RSA PRIVATE KEY-----\nMIIBOgIBAAJB\nAKj34GkxFhD9\n-----END RSA PRIVATE KEY-----";

// REQ-REDACT-005: a transcript line by line, with the escapes of JSON decoded, and any other file as one text.
#[test]
fn a_transcript_and_a_text_are_searched_each_in_its_way() {
    assert_eq!(found(""), []);
    assert_eq!(found("nothing\nhere\n"), []);
    let token = ("github-token", 2, 40);
    assert_eq!(
        found(&format!("{{}}\n[\"{TOKEN}\"]\n{TOKEN}")),
        [token, ("github-token", 3, 40)]
    );
    assert_eq!(
        found(&format!("text\n{TOKEN}\n\n x {TOKEN}")),
        [token, ("github-token", 4, 40)]
    );
    // In a text the key is one finding. In a transcript it is one when it stands in one string.
    let length = KEY.len() as u64;
    let text = format!("a\n{KEY}\nb {TOKEN}\n");
    assert_eq!(
        found(&text),
        [("private-key", 2, length), ("github-token", 6, 40)]
    );
    let line = format!("{{}}\n[\"{}\"]\n", KEY.replace('\n', "\\n"));
    assert_eq!(found(&line), [("private-key", 2, length)]);
}

// REQ-REDACT-005: findings that become one marker are one finding, with the kind that the marker names.
#[test]
fn one_marker_is_one_finding() {
    let custom = Custom::new(&["abcdef".into(), "cdefgh".into(), "ghij".into()], &[]).unwrap();
    let found = check(b"1\nabcdefghij abcdef", &custom, LIMITS).unwrap();
    let rows: Vec<_> = found
        .iter()
        .map(|one| (one.kind, one.line, one.bytes))
        .collect();
    assert_eq!(rows, [("literal", 2, 10), ("literal", 2, 6)]);
    // The assignment covers the token, and starts where it starts.
    let text = format!("x_token={TOKEN}+more");
    let found = check(text.as_bytes(), &Custom::none(), LIMITS).unwrap();
    assert_eq!(
        (found.len(), found[0].kind, found[0].bytes),
        (1, "assignment", 45)
    );
}

// REQ-REDACT-005, REQ-STORE-005
#[test]
fn a_file_over_a_limit_is_refused() {
    let small = |bytes, lines| Limits {
        bytes,
        lines,
        line: LIMITS.line,
    };
    let refused = |text: &str, limits| check(text.as_bytes(), &Custom::none(), limits).err();
    let too_large = Some(Refusal::Redaction(RedactionError::InputTooLarge));
    assert_eq!(refused("text", small(3, 9)), too_large);
    assert_eq!(refused("text", small(4, 9)), None);
    assert_eq!(refused("{} ", small(2, 9)), too_large);
    assert_eq!(refused("{}\n{}", small(5, 2)), None);
    let lines = Some(Refusal::TooManyLines { limit: 1 });
    assert_eq!(refused("{}\n{}", small(5, 1)), lines);
}

// REQ-REDACT-005: for any text there is one finding for each marker, on the line where it starts, and what is left is
// as long as the markers say.
#[test]
fn findings_agree_with_the_redacted_text() {
    const PIECES: [&str; 9] = [
        "\n",
        " ",
        "é",
        "abcd",
        "bcde",
        TOKEN,
        "password=",
        "x",
        "https://u:pw@h/",
    ];
    let custom = Custom::new(&["abcd".into(), "bcde".into()], &[]).unwrap();
    let text = |rng: &mut Rng, size: usize| -> String {
        // Never JSON: the first line starts with a word.
        let pieces = (0..size).map(|_| *rng.pick(&PIECES));
        ["w"].into_iter().chain(pieces).collect()
    };
    holds(3000, 30, text, |text| {
        let found = check(text.as_bytes(), &custom, LIMITS).unwrap();
        let redacted = redact_text(text, &custom).unwrap();
        let removed: u64 = found.iter().map(|one| one.bytes).sum();
        let written: usize = found.iter().map(|one| one.kind.len() + 11).sum();
        let markers = redacted.as_str().split("[REDACTED:").skip(1);
        let kinds = markers.map(|rest| rest.split(']').next().unwrap());
        redacted.count() as usize == found.len()
            && kinds.eq(found.iter().map(|one| one.kind))
            && text.len() as u64 - removed + written as u64 == redacted.as_bytes().len() as u64
            && found.is_sorted_by_key(|one| one.line)
            && found
                .iter()
                .all(|one| one.line <= text.split('\n').count() as u64)
    });
}
