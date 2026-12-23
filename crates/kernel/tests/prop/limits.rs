//! K2 and K4: the two writers that stop at a size limit give the answers of the ones before them, which wrote a whole
//! string and measured it afterwards.

use std::collections::BTreeMap;
use std::fmt;

use register_kernel::canonical::{EncodeError, Limits, Value, encode_with};
use register_kernel::limits::{MAX_DEPTH_CEILING, MAX_INT};
use register_kernel::redact::{AssembleError, Assembler, Redacted, Span, replace};

use crate::CASES;
use crate::support::{Rng, check};

/// `text` between quotes, with the escapes that `short` has and `\u00XX` for the other control characters.
fn quoted(text: &str, short: &[(char, &str)]) -> Vec<u8> {
    let escape = |c: char| match short.iter().find(|(escaped, _)| *escaped == c) {
        Some((_, escape)) => escape.to_string(),
        None if c < ' ' => format!("\\u{:04x}", u32::from(c)),
        None => c.to_string(),
    };
    let body: String = text.chars().map(escape).collect();
    format!("\"{body}\"").into_bytes()
}

const CANONICAL: &[(char, &str)] = &[('"', "\\\""), ('\\', "\\\\")];
const STORED: &[(char, &str)] = &[
    ('"', "\\\""),
    ('\\', "\\\\"),
    ('\u{8}', "\\b"),
    ('\u{c}', "\\f"),
    ('\n', "\\n"),
    ('\r', "\\r"),
    ('\t', "\\t"),
];

fn old_string(text: &str, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    if text.contains('\0') {
        return Err(EncodeError::NulInString);
    }
    out.extend(quoted(text, CANONICAL));
    Ok(())
}

/// The canonical writer in its old order of work: the size counts once a value is written.
fn old_value(
    value: &Value,
    depth: usize,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<(), EncodeError> {
    let below = depth.checked_sub(1).ok_or(EncodeError::TooDeep)?;
    match value {
        Value::Bool(value) => out.extend(value.to_string().as_bytes()),
        Value::Int(value) if *value > MAX_INT => return Err(EncodeError::IntTooLarge),
        Value::Int(value) => out.extend(value.to_string().as_bytes()),
        Value::Str(text) => old_string(text, out)?,
        Value::Array(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                old_value(item, below, max_bytes, out)?;
            }
            out.push(b']');
        }
        Value::Object(entries) => {
            out.push(b'{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                old_string(key, out)?;
                out.push(b':');
                old_value(item, below, max_bytes, out)?;
            }
            out.push(b'}');
        }
    }
    if out.len() > max_bytes {
        return Err(EncodeError::TooLarge);
    }
    Ok(())
}

fn old_encode(value: &Value, limits: Limits) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    let depth = limits.max_depth.min(MAX_DEPTH_CEILING);
    old_value(value, depth, limits.max_bytes, &mut out)?;
    Ok(out)
}

struct Encoding {
    value: Value,
    limits: Limits,
}

/// Shows the kinds of the values, the lengths of the texts and the limits.
impl fmt::Debug for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} within {:?}", outline(&self.value), self.limits)
    }
}

fn outline(value: &Value) -> String {
    let all = |parts: Vec<String>| parts.join(", ");
    match value {
        Value::Bool(_) => "bool".to_string(),
        Value::Int(value) if *value > MAX_INT => "int too large".to_string(),
        Value::Int(value) => format!("int of {}", value.to_string().len()),
        Value::Str(text) => {
            let nul = if text.contains('\0') { " with NUL" } else { "" };
            format!("string of {}{nul}", text.len())
        }
        Value::Array(items) => format!("[{}]", all(items.iter().map(outline).collect())),
        Value::Object(entries) => {
            let entry = |(key, value): (&String, &Value)| {
                let key = outline(&Value::Str(key.clone()));
                format!("{key}: {}", outline(value))
            };
            format!("{{{}}}", all(entries.iter().map(entry).collect()))
        }
    }
}

fn random_text(rng: &mut Rng, chars: &[char]) -> String {
    let max = rng.pick(&[3, 3, 12]);
    (0..rng.below(max)).map(|_| rng.pick(chars)).collect()
}

/// A value that may have what the encoding refuses: U+0000, integers over the limit, too many levels.
fn random_value(rng: &mut Rng, depth: usize) -> Value {
    let chars = ['a', '"', '\\', '\u{1}', '\n', '\u{1f}', 'é', '😀'];
    let text = |rng: &mut Rng| {
        let mut text = random_text(rng, &chars);
        if rng.below(20) == 0 {
            text.push('\0');
        }
        text
    };
    let kinds = if depth > 1 { 9 } else { 4 };
    match rng.below(kinds) {
        0 => Value::Bool(rng.below(2) == 0),
        1 if rng.below(10) == 0 => Value::Int(MAX_INT + 1 + rng.next() % 3),
        1 => Value::Int((rng.next() % (MAX_INT + 1)) >> rng.below(54)),
        2 | 3 => Value::Str(text(rng)),
        4..=6 => {
            let items = 0..rng.below(4);
            Value::Array(items.map(|_| random_value(rng, depth - 1)).collect())
        }
        _ => {
            let entries = 0..rng.below(4);
            let entry = |_| (text(rng), random_value(rng, depth - 1));
            Value::Object(entries.map(entry).collect::<BTreeMap<_, _>>())
        }
    }
}

// REQ-STORE-005, REQ-NFR-008, REQ-VER-002
#[test]
fn k2_a_limit_gives_the_answer_that_measuring_afterwards_gave() {
    // Taken, over the size, and what else `encode` refuses while the text is over the size.
    let mut seen = [0; 3];
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let value = random_value(rng, 5);
        let max_depth = rng.pick(&[2, 4, 8, 100]);
        let whole = Limits {
            max_bytes: usize::MAX,
            max_depth,
        };
        // Around the exact size when there is one.
        let max_bytes = match old_encode(&value, whole) {
            Ok(bytes) if rng.below(3) > 0 => (bytes.len() + 2).saturating_sub(rng.below(5)),
            Ok(bytes) => rng.below(bytes.len() + 1),
            Err(_) => rng.below(30),
        };
        let limits = Limits {
            max_bytes,
            max_depth,
        };
        let expected = old_encode(&value, limits);
        let kind = match &expected {
            Ok(_) => 0,
            Err(EncodeError::TooLarge) => 1,
            Err(_) => 2,
        };
        seen[kind] += 1;
        check(
            seed,
            Encoding { value, limits },
            |_| vec![],
            |case| encode_with(&case.value, case.limits) == old_encode(&case.value, case.limits),
        );
    }
    assert!(seen.iter().all(|&count| count > 500), "{seen:?}");
}

/// An assembler in its old order of work: a string is written whole and then measured.
struct Old {
    max_bytes: usize,
    bytes: Vec<u8>,
    count: u32,
}

impl Old {
    fn json_string(&mut self, piece: &Redacted) -> Result<(), AssembleError> {
        let quoted = quoted(piece.as_str(), STORED);
        if self.bytes.len() + quoted.len() > self.max_bytes {
            return Err(AssembleError::TooLarge);
        }
        self.bytes.extend(quoted);
        self.count += piece.count();
        Ok(())
    }
}

/// Texts, each with whether its first character is redacted, and a limit.
struct Assembly {
    texts: Vec<(String, bool)>,
    max_bytes: usize,
}

impl fmt::Debug for Assembly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lengths = self.texts.iter().map(|(text, marked)| (text.len(), marked));
        let lengths: Vec<_> = lengths.collect();
        write!(f, "pieces of {lengths:?} within {}", self.max_bytes)
    }
}

/// The case without one of its texts, for each of them.
fn fewer(case: &Assembly) -> Vec<Assembly> {
    let without = |skip: usize| {
        let mut texts = case.texts.clone();
        texts.remove(skip);
        let max_bytes = case.max_bytes;
        Assembly { texts, max_bytes }
    };
    (0..case.texts.len()).map(without).collect()
}

// REQ-STORE-005, REQ-REDACT-001, REQ-VER-002
#[test]
fn k4_a_json_string_has_the_answer_that_measuring_afterwards_gave() {
    let chars = [
        'a', '"', '\\', '\0', '\u{1}', '\u{8}', '\t', '\n', '\u{c}', '\r', '\u{1f}', 'é', '😀',
    ];
    let (mut taken, mut refused) = (0, 0);
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let texts = 0..rng.below(8);
        let texts: Vec<(String, bool)> = texts
            .map(|_| (random_text(rng, &chars), rng.below(8) == 0))
            .collect();
        let whole = |(text, _): &(String, bool)| quoted(text, STORED).len();
        let sizes: usize = texts.iter().map(whole).sum();
        let max_bytes = rng.below(sizes + 8);
        let case = Assembly { texts, max_bytes };
        let mut answers = Vec::new();
        let run = |case: &Assembly, answers: &mut Vec<bool>| {
            let mut new = Assembler::new(case.max_bytes);
            let mut old = Old {
                max_bytes: case.max_bytes,
                bytes: vec![],
                count: 0,
            };
            let is_same = case.texts.iter().all(|(text, marked)| {
                let end = text.chars().next().map_or(0, char::len_utf8);
                let first = Span {
                    start: 0,
                    end,
                    kind: "k",
                };
                let spans = if *marked && end > 0 {
                    vec![first]
                } else {
                    vec![]
                };
                let piece = replace(text, &spans).unwrap();
                let answer = new.json_string(&piece);
                answers.push(answer.is_ok());
                answer == old.json_string(&piece)
            });
            let new = new.finish();
            is_same && new.as_bytes() == old.bytes && new.count() == old.count
        };
        run(&case, &mut answers);
        taken += answers.iter().filter(|ok| **ok).count();
        refused += answers.iter().filter(|ok| !**ok).count();
        check(seed, case, fewer, |case| run(case, &mut vec![]));
    }
    assert!(
        taken > 1_000 && refused > 1_000,
        "{taken} taken, {refused} refused"
    );
}
