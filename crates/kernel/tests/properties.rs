//! Kernel properties K2, K5 and K7 of ARCHITECTURE section 8.3 over random inputs.
//!
//! Each case has its own seed. A failure prints the seed and the smallest failing case.

mod support;

use register_kernel::canonical::{Value, decode, encode};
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
