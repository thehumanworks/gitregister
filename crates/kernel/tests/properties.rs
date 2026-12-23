//! Kernel properties K1, K2, K5 and K7 of ARCHITECTURE section 8.3 over random inputs.
//!
//! Each case has its own seed. A failure prints the seed and the smallest failing case.

mod support;

use register_kernel::canonical::{Value, decode, encode};
use register_kernel::hex;
use register_kernel::limits::{MAX_INT, bounded_add};
use register_kernel::sha256::{Sha256, digest};
use support::{Rng, check, smaller_bytes};

const CASES: u64 = 10_000;

/// Characters that a codec can get wrong: escapes, controls, and the edges of the UTF-8 lengths.
const CHARS: &[char] = &[
    'a',
    'b',
    'u',
    '0',
    ' ',
    '/',
    '"',
    '\\',
    '\u{1}',
    '\t',
    '\n',
    '\u{1f}',
    '\u{7f}',
    '\u{80}',
    'é',
    '\u{7ff}',
    '\u{800}',
    '\u{d7ff}',
    '\u{e000}',
    '\u{ffff}',
    '\u{10000}',
    '\u{10ffff}',
];

/// Pieces of canonical text, so that random strings of them get past the first byte.
const PIECES: &[&[u8]] = &[
    b"{",
    b"}",
    b"[",
    b"]",
    b",",
    b":",
    b"\"",
    b"\"a\"",
    b"\"b\":",
    b"true",
    b"false",
    b"null",
    b"0",
    b"1",
    b"12",
    b"-",
    b".",
    b"e",
    b" ",
    b"\n",
    b"\\",
    b"\\\"",
    b"\\\\",
    b"\\u001f",
    b"\\u0000",
    b"\\n",
    b"\x01",
    b"\xc3\xa9",
    b"\xc3",
    b"\xff",
    b"\xed\xa0\x80",
];

fn random_text(rng: &mut Rng) -> String {
    (0..rng.below(6)).map(|_| rng.pick(CHARS)).collect()
}

/// A value of at most `depth` levels. Inner values are mostly scalars, so it stays far below the size limit.
fn random_value(rng: &mut Rng, depth: usize) -> Value {
    let kinds = if depth > 1 { 7 } else { 3 };
    match rng.below(kinds) {
        0 => Value::Bool(rng.below(2) == 0),
        1 => Value::Int(match rng.below(3) {
            0 => rng.next() % 20,
            1 => MAX_INT - rng.next() % 3,
            _ => rng.next() % (MAX_INT + 1),
        }),
        2 => Value::Str(random_text(rng)),
        3 | 4 => {
            let count = rng.below(4);
            Value::Array((0..count).map(|_| random_value(rng, depth - 1)).collect())
        }
        _ => {
            let count = rng.below(4);
            let entry = |rng: &mut Rng| (random_text(rng), random_value(rng, depth - 1));
            Value::Object((0..count).map(|_| entry(rng)).collect())
        }
    }
}

/// The parts of a value, and the value without one of its parts.
fn smaller_value(value: &Value) -> Vec<Value> {
    match value {
        Value::Bool(_) => vec![],
        Value::Int(0) => vec![],
        Value::Int(value) => vec![Value::Int(value / 2)],
        Value::Str(text) => (0..text.chars().count())
            .map(|skip| {
                let kept = text.chars().enumerate().filter(|(at, _)| *at != skip);
                Value::Str(kept.map(|(_, c)| c).collect())
            })
            .collect(),
        Value::Array(items) => {
            let without = (0..items.len()).map(|skip| {
                let mut items = items.clone();
                items.remove(skip);
                Value::Array(items)
            });
            items.iter().cloned().chain(without).collect()
        }
        Value::Object(entries) => {
            let without = entries.keys().map(|key| {
                let mut entries = entries.clone();
                entries.remove(key);
                Value::Object(entries)
            });
            entries.values().cloned().chain(without).collect()
        }
    }
}

/// `bytes` with one byte changed, added or removed.
fn mutate(rng: &mut Rng, mut bytes: Vec<u8>) -> Vec<u8> {
    let new = if rng.below(2) == 0 {
        rng.byte()
    } else {
        rng.pick(PIECES)[0]
    };
    let at = rng.below(bytes.len());
    match rng.below(4) {
        0 => bytes[at] = new,
        1 => bytes[at] ^= 1 << rng.below(8),
        2 => bytes.insert(rng.below(bytes.len() + 1), new),
        _ => {
            bytes.remove(at);
        }
    }
    bytes
}

/// K2, second half: what decodes is the canonical form of its value. A panic counts as a failure.
fn accepts_only_canonical(bytes: &[u8]) -> bool {
    match decode(bytes) {
        Ok(value) => encode(&value).as_deref() == Ok(bytes),
        Err(_) => true,
    }
}

/// The digits of lowercase hex; the place of each is its value.
const DIGITS: &str = "0123456789abcdef";

/// The values of the digits, when every character of `text` is one.
fn digits(text: &str) -> Option<Vec<usize>> {
    text.chars().map(|c| DIGITS.find(c)).collect()
}

/// What `text` stands for: any number of pairs of digits, the high one first.
fn pairs(text: &str) -> Option<Vec<u8>> {
    let digits = digits(text).filter(|digits| digits.len() % 2 == 0)?;
    let pair = |pair: &[usize]| u8::try_from(16 * pair[0] + pair[1]).unwrap();
    Some(digits.chunks(2).map(pair).collect())
}

/// Digits, with up to two characters among them that may be something else.
fn almost_hex(rng: &mut Rng) -> String {
    // Most are short, so that the edges come up often; some are as long as those of the first property.
    let max = rng.pick(&[4, 80, 80, 600]);
    let len = rng.below(max);
    let digit = |rng: &mut Rng| char::from(rng.pick(DIGITS.as_bytes()));
    let mut text: Vec<char> = (0..len).map(|_| digit(rng)).collect();
    for _ in 0..rng.below(3) {
        let other = match rng.below(5) {
            0 => digit(rng),
            1 => rng.pick(&['A', 'B', 'C', 'D', 'E', 'F']),
            // The neighbours of the digits in ASCII.
            2 => rng.pick(&['/', ':', '@', 'G', '`', 'g']),
            3 => char::from(rng.byte() % 128),
            // The low byte of some of these is a digit.
            _ => rng.pick(&['\u{80}', 'é', '\u{130}', '\u{661}', '\u{ff11}', '\u{1d7d8}']),
        };
        let at = rng.below(text.len() + 1);
        if rng.below(2) == 0 || at == text.len() {
            text.insert(at, other);
        } else {
            text[at] = other;
        }
    }
    text.into_iter().collect()
}

// REQ-STORE-006, REQ-VER-002
#[test]
fn k1_bytes_survive_encoding_as_lowercase_hex() {
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let bytes: Vec<u8> = (0..rng.below(4_097)).map(|_| rng.byte()).collect();
        check(
            seed,
            bytes,
            |bytes| smaller_bytes(bytes),
            |bytes| {
                let text = hex::encode(bytes);
                text.len() == 2 * bytes.len()
                    && text.bytes().all(|c| DIGITS.as_bytes().contains(&c))
                    && hex::decode(&text).as_ref() == Some(bytes)
            },
        );
    }
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k1_only_the_grammar_of_hex_is_read() {
    let (mut read, mut odd) = (0, 0);
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let text = almost_hex(rng);
        let near = rng.below(3);
        read += u32::from(pairs(&text).is_some_and(|bytes| !bytes.is_empty()));
        odd += u32::from(digits(&text).is_some_and(|digits| digits.len() % 2 == 1));
        let smaller = |text: &String| {
            let variants = smaller_bytes(text.as_bytes()).into_iter();
            variants.filter_map(|v| String::from_utf8(v).ok()).collect()
        };
        check(seed, text, smaller, |text| {
            let is_hex = |len: usize| {
                !text.is_empty() && digits(text).is_some_and(|digits| digits.len() == len)
            };
            // The length in bytes and in characters, one that is near, and none.
            let lens = [text.len(), text.chars().count(), text.len() + near, 0];
            hex::decode(text) == pairs(text)
                && lens
                    .into_iter()
                    .all(|len| hex::is_lower_hex(text, len) == is_hex(len))
        });
    }
    assert!(read > 1_000, "only {read} texts are hex");
    assert!(odd > 1_000, "only {odd} have digits only, one too many");
}

// REQ-STORE-006, REQ-VER-002
#[test]
fn k2_values_survive_encoding() {
    for seed in 0..CASES {
        let value = random_value(&mut Rng::new(seed), 8);
        check(seed, value, smaller_value, |value| {
            encode(value).is_ok_and(|bytes| decode(&bytes).as_ref() == Ok(value))
        });
    }
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k2_random_bytes_decode_only_if_canonical() {
    let mut accepted = 0;
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let bytes: Vec<u8> = match rng.below(4) {
            0 => (0..rng.below(40)).map(|_| rng.byte()).collect(),
            // Objects whose keys come in any order and repeat.
            1 => {
                let count = rng.below(4);
                let keys: Vec<&str> = (0..count).map(|_| rng.pick(&["", "a", "b"])).collect();
                let entries: Vec<String> = keys.iter().map(|key| format!("\"{key}\":0")).collect();
                format!("{{{}}}", entries.join(",")).into_bytes()
            }
            _ => {
                let count = rng.below(12);
                (0..count).flat_map(|_| rng.pick(PIECES).to_vec()).collect()
            }
        };
        check(
            seed,
            bytes.clone(),
            |b| smaller_bytes(b),
            |b| accepts_only_canonical(b),
        );
        accepted += u32::from(decode(&bytes).is_ok());
    }
    // The property says nothing about rejected input, so some of it has to be accepted.
    assert!(accepted > 100, "only {accepted} inputs decoded");
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k2_mutated_canonical_bytes_decode_only_if_canonical() {
    let mut accepted = 0;
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let canonical = encode(&random_value(rng, 8)).unwrap();
        let bytes = mutate(rng, canonical);
        check(
            seed,
            bytes.clone(),
            |b| smaller_bytes(b),
            |b| accepts_only_canonical(b),
        );
        accepted += u32::from(decode(&bytes).is_ok());
    }
    assert!(accepted > 1_000, "only {accepted} inputs decoded");
}

// REQ-STORE-006, REQ-VER-002
#[test]
fn k5_the_digest_does_not_depend_on_the_split() {
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let data: Vec<u8> = (0..rng.below(301)).map(|_| rng.byte()).collect();
        let cuts = rng.below(6);
        let sizes: Vec<usize> = (0..cuts).map(|_| rng.below(150)).collect();
        check(
            seed,
            data,
            |data| smaller_bytes(data),
            |data| {
                let mut hash = Sha256::new();
                let mut rest = data.as_slice();
                for &size in &sizes {
                    let (chunk, tail) = rest.split_at(size.min(rest.len()));
                    hash.update(chunk);
                    rest = tail;
                }
                hash.update(rest);
                hash.finish() == digest(data)
            },
        );
    }
}

// REQ-NFR-008, REQ-VER-002
#[test]
fn k7_bounded_add_agrees_with_wide_arithmetic() {
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        // Numbers near zero and near the largest one, where the edges are.
        let mut number = || match rng.below(3) {
            0 => rng.below(8),
            1 => usize::MAX - rng.below(8),
            _ => usize::MAX / 2 + rng.below(8),
        };
        let case = (number(), number(), number());
        check(
            seed,
            case,
            |_| vec![],
            |&(a, b, limit)| {
                let sum = a as u128 + b as u128;
                let expected = (sum <= limit as u128).then_some(sum);
                bounded_add(a, b, limit).map(|sum| sum as u128) == expected
            },
        );
    }
}
