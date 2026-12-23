//! The behaviour of `register_kernel::canonical` (kernel property K2 of ARCHITECTURE section 8.3), by test.

use std::collections::BTreeMap;

use register_kernel::canonical::{
    DecodeError, EncodeError, Limits, Value, decode, decode_with, encode, encode_with, write_string,
};
use register_kernel::hex;
use register_kernel::limits::MAX_INT;
use register_kernel::sha256::hex_digest;

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/canonical.txt"
));

/// The fields after `kind` of each vector of that kind.
fn vectors(kind: &str) -> Vec<Vec<&'static str>> {
    VECTORS
        .lines()
        .map(|line| line.split(' ').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .map(|fields| fields[1..].to_vec())
        .collect()
}

fn text(text: &str) -> Value {
    Value::Str(text.to_string())
}

fn object<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Object(entries.map(|(key, value)| (key.to_string(), value)).into())
}

/// `inner` inside `count` arrays.
fn nested(count: usize, inner: Value) -> Value {
    (0..count).fold(inner, |value, _| Value::Array(vec![value]))
}

// REQ-STORE-006
#[test]
fn accepted_vectors_round_trip_and_hash() {
    let accepted = vectors("accept");
    assert_eq!(accepted.len(), 12, "vectors read");
    for fields in accepted {
        let bytes = hex::decode(fields[0]).unwrap();
        let shown = String::from_utf8_lossy(&bytes);
        let value = decode(&bytes).unwrap_or_else(|error| panic!("{shown}: {error}"));
        assert_eq!(encode(&value).as_ref(), Ok(&bytes), "{shown}");
        assert_eq!(hex_digest(&bytes), fields[1], "{shown}");
    }
}

// REQ-STORE-006, REQ-NFR-008
#[test]
fn rejected_vectors_do_not_decode() {
    let rejected = vectors("reject");
    assert_eq!(rejected.len(), 43, "vectors read");
    for fields in rejected {
        let bytes = hex::decode(if fields[0] == "-" { "" } else { fields[0] }).unwrap();
        let shown = String::from_utf8_lossy(&bytes);
        assert!(decode(&bytes).is_err(), "{shown:?} was accepted");
    }
}

// REQ-STORE-006
#[test]
fn values_have_the_expected_bytes() {
    let cases = [
        (Value::Bool(true), "true"),
        (Value::Bool(false), "false"),
        (Value::Int(0), "0"),
        (Value::Int(10), "10"),
        (Value::Int(MAX_INT), "9007199254740991"),
        (text(""), r#""""#),
        (text("a/b é \u{7f}\u{1f980}"), "\"a/b é \u{7f}\u{1f980}\""),
        (
            text("\"\\\u{1}\t\n\u{10}\u{1f} "),
            r#""\"\\\u0001\u0009\u000a\u0010\u001f ""#,
        ),
        (Value::Array(vec![]), "[]"),
        (object([]), "{}"),
        (
            Value::Array(vec![Value::Int(1), text("x"), Value::Array(vec![])]),
            r#"[1,"x",[]]"#,
        ),
        (
            // U+E000 sorts before U+10000 as UTF-8, and after it as UTF-16.
            object([
                ("\u{10000}", Value::Int(6)),
                ("\u{e000}", Value::Int(5)),
                ("b", Value::Int(4)),
                ("aa", Value::Int(3)),
                ("a\"", Value::Int(2)),
                ("B", object([("", Value::Bool(false))])),
            ]),
            "{\"B\":{\"\":false},\"a\\\"\":2,\"aa\":3,\"b\":4,\"\u{e000}\":5,\"\u{10000}\":6}",
        ),
    ];
    for (value, expected) in cases {
        assert_eq!(encode(&value).unwrap(), expected.as_bytes(), "{expected}");
        assert_eq!(decode(expected.as_bytes()), Ok(value), "{expected}");
    }
}

// REQ-STORE-006, REQ-NFR-008
#[test]
fn decode_errors_say_what_is_wrong_and_where() {
    let cases: [(&[u8], DecodeError); 31] = [
        (b"", DecodeError::UnexpectedEnd { at: 0 }),
        (b"[", DecodeError::UnexpectedEnd { at: 1 }),
        (b"[1", DecodeError::UnexpectedEnd { at: 2 }),
        (b"{\"a\"", DecodeError::UnexpectedEnd { at: 4 }),
        (b"\"ab", DecodeError::UnexpectedEnd { at: 3 }),
        (b" 1", DecodeError::UnexpectedByte { at: 0 }),
        (b"[1, 2]", DecodeError::UnexpectedByte { at: 3 }),
        (b"[1 ,2]", DecodeError::UnexpectedByte { at: 2 }),
        (b"[1,]", DecodeError::UnexpectedByte { at: 3 }),
        (b"[-1]", DecodeError::UnexpectedByte { at: 1 }),
        (b"[+1]", DecodeError::UnexpectedByte { at: 1 }),
        (b"{\"a\":null}", DecodeError::UnexpectedByte { at: 5 }),
        (b"{\"a\" :1}", DecodeError::UnexpectedByte { at: 4 }),
        (b"{a:1}", DecodeError::UnexpectedByte { at: 1 }),
        (b"{\"a\":1,}", DecodeError::UnexpectedByte { at: 7 }),
        (b"1\n", DecodeError::TrailingBytes { at: 1 }),
        (b"1.5", DecodeError::TrailingBytes { at: 1 }),
        (b"0x1", DecodeError::TrailingBytes { at: 1 }),
        (b"[00]", DecodeError::LeadingZero { at: 1 }),
        (b"[01]", DecodeError::LeadingZero { at: 1 }),
        (b"[9007199254740992]", DecodeError::IntTooLarge { at: 1 }),
        (b"18446744073709551617", DecodeError::IntTooLarge { at: 0 }),
        (b"\"a\\/\"", DecodeError::BadEscape { at: 2 }),
        (b"\"a\\", DecodeError::BadEscape { at: 2 }),
        (b"\"a\\u001\"", DecodeError::BadEscape { at: 2 }),
        (b"\"\\u00\xc3\xa9\"", DecodeError::BadEscape { at: 1 }),
        (b"\"a\x1fb\"", DecodeError::ControlByte { at: 2 }),
        (b"\"a\x00\"", DecodeError::ControlByte { at: 2 }),
        (b"[\"\\\\\xff\"]", DecodeError::NotUtf8 { at: 4 }),
        (b"{\"b\":1,\"a\":2}", DecodeError::KeyOrder { at: 7 }),
        (b"{\"a\":1,\"a\":1}", DecodeError::KeyOrder { at: 7 }),
    ];
    for (bytes, expected) in cases {
        let shown = String::from_utf8_lossy(bytes);
        assert_eq!(decode(bytes), Err(expected), "{shown:?}");
    }
}

// REQ-STORE-006
#[test]
fn only_the_canonical_escapes_decode() {
    for code in 0..=0xffu8 {
        for escape in [format!("\\u00{code:02x}"), format!("\\u00{code:02X}")] {
            let bytes = format!("\"{escape}\"");
            let canonical = (1..0x20).contains(&code) && escape == format!("\\u00{code:02x}");
            let expected = canonical.then(|| text(&char::from(code).to_string()));
            assert_eq!(decode(bytes.as_bytes()).ok(), expected, "{escape}");
        }
        let short = [b'"', b'\\', code, b'"'];
        let expected = matches!(code, b'"' | b'\\').then(|| text(&char::from(code).to_string()));
        assert_eq!(decode(&short).ok(), expected, "escape of byte {code}");
    }
    assert!(decode(br#""\u0101""#).is_err());
    assert!(decode(br#""\u1001""#).is_err());
}

// REQ-NFR-008
#[test]
fn encode_refuses_what_has_no_canonical_form() {
    let with_nul = text("a\0");
    let nul_key = object([("\0", Value::Int(1))]);
    let too_large = Value::Int(MAX_INT + 1);
    assert_eq!(encode(&too_large), Err(EncodeError::IntTooLarge));
    assert_eq!(encode(&Value::Int(u64::MAX)), Err(EncodeError::IntTooLarge));
    assert_eq!(encode(&with_nul), Err(EncodeError::NulInString));
    assert_eq!(encode(&nul_key), Err(EncodeError::NulInString));
    assert_eq!(encode(&nested(2, with_nul)), Err(EncodeError::NulInString));
    assert_eq!(encode(&nested(2, too_large)), Err(EncodeError::IntTooLarge));
}

// REQ-NFR-008
#[test]
fn depth_eight_is_the_deepest() {
    let empty = object([]);
    for inner in [Value::Int(1), empty.clone(), Value::Array(vec![])] {
        let deepest = nested(7, inner.clone());
        let bytes = encode(&deepest).unwrap();
        assert_eq!(decode(&bytes), Ok(deepest));

        let too_deep = nested(8, inner);
        assert_eq!(encode(&too_deep), Err(EncodeError::TooDeep));
        let bytes = [b"[", bytes.as_slice(), b"]"].concat();
        assert_eq!(decode(&bytes), Err(DecodeError::TooDeep { at: 8 }));
    }
    let objects = (0..7).fold(empty, |value, _| object([("k", value)]));
    let bytes = encode(&objects).unwrap();
    assert_eq!(decode(&bytes), Ok(objects.clone()));
    assert_eq!(encode(&object([("k", objects)])), Err(EncodeError::TooDeep));
    let bytes = [b"{\"k\":", bytes.as_slice(), b"}"].concat();
    assert_eq!(decode(&bytes), Err(DecodeError::TooDeep { at: 40 }));
    // A nesting bomb ends at the limit, not at the end of the stack.
    assert_eq!(decode(&[b'['; 65_536]), Err(DecodeError::TooDeep { at: 8 }));
}

// REQ-NFR-008
#[test]
fn a_value_takes_at_most_65536_bytes() {
    let filled = |len: usize| text(&"a".repeat(len));
    let largest = [
        filled(65_534),
        Value::Array(vec![Value::Int(1), filled(65_530)]),
        object([("k", filled(65_528))]),
        // Six bytes for each control character, and four more to fill up.
        text(&("\u{1}".repeat(10_922) + "aa")),
    ];
    for value in largest {
        let bytes = encode(&value).unwrap();
        assert_eq!(bytes.len(), 65_536);
        assert_eq!(decode(&bytes), Ok(value));
    }
    let too_large = [
        filled(65_535),
        Value::Array(vec![Value::Int(1), filled(65_531)]),
        Value::Array(vec![filled(65_531), Value::Int(1)]),
        object([("k", filled(65_529))]),
        object([(&"k".repeat(65_532), Value::Int(1))]),
        Value::Array(vec![Value::Int(1); 40_000]),
    ];
    for value in too_large {
        assert_eq!(encode(&value), Err(EncodeError::TooLarge));
    }
    let bytes = format!("\"{}\"", "a".repeat(65_535));
    let expected = DecodeError::TooLarge { at: 65_536 };
    assert_eq!(decode(bytes.as_bytes()), Err(expected));
}

// REQ-STORE-005, REQ-NFR-008
#[test]
fn the_size_that_counts_is_that_of_the_escaped_form() {
    let controls = "\u{1}".repeat(500);
    let cases = [
        (text(&controls), 2 + 3_000),
        (object([(&controls, Value::Int(7))]), 6 + 3_000),
        (Value::Array(vec![text(&controls), text("")]), 7 + 3_000),
        (text("\"\\é"), 8),
    ];
    for (value, size) in cases {
        for (max_bytes, fits) in [(size - 1, false), (size, true), (size + 1, true)] {
            let limits = Limits {
                max_bytes,
                max_depth: 2,
            };
            let expected = if fits {
                Ok(size)
            } else {
                Err(EncodeError::TooLarge)
            };
            let len = encode_with(&value, limits).map(|bytes| bytes.len());
            assert_eq!(len, expected, "{size} bytes within {max_bytes}");
        }
    }
}

// REQ-STORE-005, REQ-NFR-008
#[test]
fn what_else_is_wrong_with_a_value_is_said_as_before() {
    let long = "k".repeat(20);
    let too_large = Value::Int(MAX_INT + 1);
    let nested = |inner| Value::Array(vec![Value::Array(vec![inner])]);
    // The size of a value counts once it is written, so an error in the value that is being written comes first.
    let cases = [
        (text(&(long.clone() + "\0")), EncodeError::NulInString),
        (object([(&long, text("\0"))]), EncodeError::NulInString),
        (
            object([(&long, too_large.clone())]),
            EncodeError::IntTooLarge,
        ),
        (
            object([(&long, nested(Value::Int(1)))]),
            EncodeError::TooDeep,
        ),
        // Here a whole value was over the limit before.
        (
            Value::Array(vec![text(&long), text("\0")]),
            EncodeError::TooLarge,
        ),
        (
            object([(&long, Value::Array(vec![])), ("l", too_large)]),
            EncodeError::TooLarge,
        ),
    ];
    let limits = Limits {
        max_bytes: 10,
        max_depth: 3,
    };
    for (value, expected) in cases {
        assert_eq!(encode_with(&value, limits), Err(expected));
    }
}

// REQ-NFR-008
#[test]
fn smaller_limits_are_honoured() {
    let limits = Limits {
        max_bytes: 16,
        max_depth: 2,
    };
    let fits: [&[u8]; 4] = [b"\"aaaaaaaaaaaaaa\"", b"9007199254740991", b"[1]", b"[[]]"];
    for bytes in fits {
        let value = decode_with(bytes, limits).unwrap();
        assert_eq!(encode_with(&value, limits).as_deref(), Ok(bytes));
    }
    let long = b"\"aaaaaaaaaaaaaaa\"";
    let too_long = DecodeError::TooLarge { at: 16 };
    assert_eq!(decode_with(long, limits), Err(too_long));
    let value = decode(long).unwrap();
    assert_eq!(encode_with(&value, limits), Err(EncodeError::TooLarge));

    let too_deep = DecodeError::TooDeep { at: 2 };
    assert_eq!(decode_with(b"[[1]]", limits), Err(too_deep));
    let value = decode(b"[[1]]").unwrap();
    assert_eq!(encode_with(&value, limits), Err(EncodeError::TooDeep));
}

// REQ-NFR-008
#[test]
fn the_default_limits_are_those_of_the_format() {
    let expected = Limits {
        max_bytes: 65_536,
        max_depth: 8,
    };
    assert_eq!(Limits::DEFAULT, expected);
}

// REQ-STORE-006
#[test]
fn write_string_appends_or_changes_nothing() {
    let mut out = b"x".to_vec();
    assert_eq!(write_string("a\"\u{1f}é", &mut out), Ok(()));
    assert_eq!(out, "x\"a\\\"\\u001fé\"".as_bytes());
    let before = out.clone();
    assert_eq!(
        write_string("ab\0", &mut out),
        Err(EncodeError::NulInString)
    );
    assert_eq!(out, before);
    // It has no size limit of its own.
    let long = "a".repeat(70_000);
    assert_eq!(write_string(&long, &mut out), Ok(()));
    assert_eq!(out.len(), before.len() + 70_002);
}

// REQ-STORE-006
#[test]
fn accessors_return_only_their_own_kind() {
    let list = vec![Value::Int(1)];
    let entries = BTreeMap::from([("k".to_string(), Value::Int(7))]);
    let values = [
        Value::Bool(true),
        Value::Int(5),
        text("s"),
        Value::Array(list.clone()),
        Value::Object(entries.clone()),
    ];
    let expected = |index: usize, own: usize| index == own;
    for (index, value) in values.iter().enumerate() {
        assert_eq!(value.as_bool(), expected(index, 0).then_some(true));
        assert_eq!(value.as_u64(), expected(index, 1).then_some(5));
        assert_eq!(value.as_str(), expected(index, 2).then_some("s"));
        assert_eq!(
            value.as_array(),
            expected(index, 3).then_some(list.as_slice())
        );
        assert_eq!(value.as_object(), expected(index, 4).then_some(&entries));
        assert_eq!(value.get("k"), expected(index, 4).then_some(&Value::Int(7)));
        assert_eq!(value.get("other"), None);
    }
    assert_eq!(Value::Bool(false).as_bool(), Some(false));
}

// REQ-NFR-008
#[test]
fn errors_name_the_place_and_the_limit() {
    let error = decode(b"[1, 2]").unwrap_err().to_string();
    assert!(error.contains("byte 3"), "{error}");
    let error = encode(&Value::Int(u64::MAX)).unwrap_err().to_string();
    assert!(error.contains("9007199254740991"), "{error}");
}

// REQ-NFR-008, REQ-STORE-006
#[test]
fn no_caller_gets_more_than_64_levels() {
    for max_depth in [64, 65, 1_000, usize::MAX] {
        let limits = Limits {
            max_bytes: usize::MAX,
            max_depth,
        };
        let deepest = nested(63, Value::Int(1));
        let bytes = [&[b'['; 63][..], b"1", &[b']'; 63]].concat();
        assert_eq!(encode_with(&deepest, limits).as_ref(), Ok(&bytes));
        assert_eq!(decode_with(&bytes, limits), Ok(deepest));

        let too_deep = nested(64, Value::Int(1));
        let bytes = [&[b'['; 64][..], b"1", &[b']'; 64]].concat();
        assert_eq!(encode_with(&too_deep, limits), Err(EncodeError::TooDeep));
        let refused = Err(DecodeError::TooDeep { at: 64 });
        assert_eq!(decode_with(&bytes, limits), refused);
    }
    // A value so deep that reading it without the ceiling would overflow the stack.
    let limits = Limits {
        max_bytes: usize::MAX,
        max_depth: usize::MAX,
    };
    let refused = Err(DecodeError::TooDeep { at: 64 });
    assert_eq!(decode_with(&[b'['; 1_000_000], limits), refused);
}
