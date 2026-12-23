//! Kernel property K2 of ARCHITECTURE section 8.3 for every text of three small sets: what the model checker does not
//! reach. The texts that `decode` accepts are those of a grammar that is written here, apart from the codec.
//!
//! A failure names the pieces of the text by their places in the alphabet.

use std::collections::HashMap;

use register_kernel::canonical::{Value, decode, encode};

/// Calls `check` with every sequence of up to `left` more pieces after `text`, and with the places of its pieces.
fn every(
    pieces: &[&str],
    left: usize,
    places: &mut Vec<usize>,
    text: &mut Vec<u8>,
    check: &mut dyn FnMut(&[u8], &[usize]),
) {
    check(text, places);
    if left == 0 {
        return;
    }
    for (place, piece) in pieces.iter().enumerate() {
        let len = text.len();
        text.extend_from_slice(piece.as_bytes());
        places.push(place);
        every(pieces, left - 1, places, text, check);
        places.pop();
        text.truncate(len);
    }
}

/// The canonical texts over a few tokens, by how many tokens they have, each with the value that it stands for.
struct Grammar {
    scalars: Vec<(&'static str, Value)>,
    /// In their order.
    keys: Vec<&'static str>,
    has_arrays: bool,
    /// The texts of `n` tokens at place `n`.
    texts: Vec<Vec<(String, Value)>>,
}

impl Grammar {
    /// All texts of up to `max` tokens. Those of `n` tokens are made from shorter ones.
    fn new(
        scalars: Vec<(&'static str, Value)>,
        keys: &[&'static str],
        has_arrays: bool,
        max: usize,
    ) -> Grammar {
        assert!(keys.is_sorted_by(|a, b| a < b));
        let mut grammar = Grammar {
            scalars,
            keys: keys.to_vec(),
            has_arrays,
            texts: vec![vec![]],
        };
        for tokens in 1..=max {
            let texts = grammar.of(tokens);
            grammar.texts.push(texts);
        }
        grammar
    }

    fn of(&self, tokens: usize) -> Vec<(String, Value)> {
        if tokens == 1 {
            let scalars = self.scalars.iter();
            return scalars.map(|(t, v)| (t.to_string(), v.clone())).collect();
        }
        // Without the two brackets.
        let inner = tokens - 2;
        let objects = self.entries(inner, &self.keys).into_iter();
        let objects = objects.map(|(text, entries)| {
            let entries = entries.into_iter().collect();
            (format!("{{{text}}}"), Value::Object(entries))
        });
        let arrays = if self.has_arrays {
            self.items(inner)
        } else {
            vec![]
        };
        let arrays = arrays
            .into_iter()
            .map(|(text, items)| (format!("[{text}]"), Value::Array(items)));
        objects.chain(arrays).collect()
    }

    /// Every list of values with commas between them that has `tokens` tokens.
    fn items(&self, tokens: usize) -> Vec<(String, Vec<Value>)> {
        if tokens == 0 {
            return vec![(String::new(), vec![])];
        }
        let mut lists = Vec::new();
        for first in 1..=tokens {
            for (after, rest) in self.after_comma(tokens - first, |left| self.items(left)) {
                for (text, value) in &self.texts[first] {
                    let items = [vec![value.clone()], rest.clone()].concat();
                    lists.push((format!("{text}{after}"), items));
                }
            }
        }
        lists
    }

    /// Every list of entries with commas between them that has `tokens` tokens and whose keys are some of `keys`, in
    /// this order.
    fn entries(&self, tokens: usize, keys: &[&str]) -> Vec<(String, Vec<(String, Value)>)> {
        if tokens == 0 {
            return vec![(String::new(), vec![])];
        }
        let mut lists = Vec::new();
        // The key and the colon come before the value.
        for first in 1..=tokens.saturating_sub(2) {
            for (place, key) in keys.iter().enumerate() {
                let later = &keys[place + 1..];
                let rest = self.after_comma(tokens - 2 - first, |left| self.entries(left, later));
                for (after, rest) in rest {
                    for (text, value) in &self.texts[first] {
                        let entry = (key.to_string(), value.clone());
                        let entries = [vec![entry], rest.clone()].concat();
                        lists.push((format!("\"{key}\":{text}{after}"), entries));
                    }
                }
            }
        }
        lists
    }

    /// What can follow a member in `tokens` tokens: nothing, or a comma and a list that is not empty.
    fn after_comma<T>(
        &self,
        tokens: usize,
        list: impl Fn(usize) -> Vec<(String, Vec<T>)>,
    ) -> Vec<(String, Vec<T>)> {
        match tokens {
            0 => list(0),
            1 => vec![],
            _ => {
                let lists = list(tokens - 1).into_iter();
                lists.map(|(text, all)| (format!(",{text}"), all)).collect()
            }
        }
    }
}

/// Every text of the grammar is read as its value and written again, and no other sequence of up to `max` tokens is
/// accepted.
fn only_the_grammar_is_accepted(name: &str, tokens: &[&str], grammar: Grammar, max: usize) {
    let mut expected = HashMap::new();
    for (tokens, texts) in grammar.texts.into_iter().enumerate() {
        for (at, (text, value)) in texts.into_iter().enumerate() {
            let bytes = text.into_bytes();
            let read = decode(&bytes).as_ref() == Ok(&value);
            assert!(read, "{name}: text {at} of {tokens} tokens is not read");
            let written = encode(&value).as_ref() == Ok(&bytes);
            assert!(written, "{name}: text {at} of {tokens} tokens is not kept");
            let is_new = expected.insert(bytes, value).is_none();
            assert!(is_new, "{name}: the grammar gives a text twice");
        }
    }
    let (mut texts, mut accepted) = (0u64, 0);
    every(
        tokens,
        max,
        &mut vec![],
        &mut vec![],
        &mut |text, places| {
            texts += 1;
            if decode(text).is_ok() {
                accepted += 1;
                let is_canonical = expected.contains_key(text);
                assert!(is_canonical, "{name}: accepted the tokens {places:?}");
            }
        },
    );
    // Each text of the grammar was accepted above, so it must have come by here.
    assert_eq!(accepted, expected.len(), "{name}");
    println!("{name}: {accepted} of {texts} texts of up to {max} tokens accepted");
}

fn text(text: &str) -> Value {
    Value::Str(text.to_string())
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k2_every_short_object_is_read_only_if_canonical() {
    let max = 9;
    let scalars = vec![
        ("0", Value::Int(0)),
        ("\"a\"", text("a")),
        ("\"b\"", text("b")),
    ];
    let grammar = Grammar::new(scalars, &["a", "b"], false, max);
    let tokens = ["{", "}", ",", ":", "\"a\"", "\"b\"", "0"];
    only_the_grammar_is_accepted("objects", &tokens, grammar, max);
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k2_every_short_nesting_is_read_only_if_canonical() {
    let max = 8;
    let scalars = vec![("0", Value::Int(0)), ("\"a\"", text("a"))];
    let grammar = Grammar::new(scalars, &["a"], true, max);
    let tokens = ["[", "]", "{", "}", ",", ":", "\"a\"", "0"];
    only_the_grammar_is_accepted("arrays and objects", &tokens, grammar, max);
}

/// What the characters between the quotes of a canonical string stand for (FORMATS section 1).
fn body(mut rest: &str) -> Option<String> {
    let mut text = String::new();
    while let Some(first) = rest.chars().next() {
        let (stands_for, len) = match first {
            '\\' => match rest.get(1..2)? {
                "\"" => ('"', 2),
                "\\" => ('\\', 2),
                _ => {
                    let is_it = |code: &u8| rest.get(..6) == Some(&format!("\\u{code:04x}"));
                    (char::from((0x01..=0x1f).find(is_it)?), 6)
                }
            },
            '"' | '\0'..='\x1f' => return None,
            other => (other, other.len_utf8()),
        };
        text.push(stands_for);
        rest = &rest[len..];
    }
    Some(text)
}

// REQ-STORE-006, REQ-NFR-008, REQ-VER-002
#[test]
fn k2_every_short_string_is_read_only_if_canonical() {
    let max = 7;
    let characters = ["\\", "u", "0", "1", "a", "f", "\"", "\u{1f}", "\0", "é"];
    let (mut texts, mut accepted) = (0u64, 0u64);
    every(
        &characters,
        max,
        &mut vec![],
        &mut vec![],
        &mut |inner, places| {
            texts += 1;
            let quoted = [b"\"", inner, b"\""].concat();
            let expected = body(std::str::from_utf8(inner).unwrap()).map(Value::Str);
            let read = decode(&quoted).ok();
            assert!(read == expected, "strings: the characters {places:?}");
            if let Some(value) = read {
                accepted += 1;
                let is_same = encode(&value).as_ref() == Ok(&quoted);
                assert!(is_same, "strings: written again, the characters {places:?}");
            }
        },
    );
    println!("strings: {accepted} of {texts} bodies of up to {max} characters accepted");
}
