//! The behaviour of `register_kernel::hex` (kernel contract K1 of ARCHITECTURE section 8.3), by test.

use register_kernel::hex::{decode, encode, is_lower_hex};

const VECTORS: &[(&[u8], &str)] = &[
    (b"", ""),
    (b"\x00", "00"),
    (b"\x09\x0a\x0f\x10", "090a0f10"),
    (b"\x9f\xa0\xff", "9fa0ff"),
    (b"\xde\xad\xbe\xef", "deadbeef"),
    (b"\x01\x23\x45\x67\x89\xab\xcd\xef", "0123456789abcdef"),
    (b"hex", "686578"),
];

// REQ-STORE-006
#[test]
fn known_vectors_encode_and_decode() {
    for &(bytes, text) in VECTORS {
        assert_eq!(encode(bytes), text);
        assert_eq!(decode(text).as_deref(), Some(bytes), "{text:?}");
    }
}

// REQ-STORE-006
#[test]
fn every_byte_value_round_trips() {
    for byte in 0..=u8::MAX {
        let text = encode(&[byte]);
        assert_eq!(text, format!("{byte:02x}"));
        assert_eq!(decode(&text), Some(vec![byte]));
    }
}

// REQ-STORE-006
#[test]
fn every_length_round_trips() {
    for len in [0u8, 1, 2, 31, 32, 33] {
        let bytes: Vec<u8> = (0..len)
            .map(|index| index.wrapping_mul(151) ^ 0xa5)
            .collect();
        let text = encode(&bytes);
        assert_eq!(text.len(), usize::from(len) * 2);
        assert_eq!(decode(&text), Some(bytes));
    }
}

// REQ-STORE-006
#[test]
fn a_pair_decodes_only_if_both_are_lowercase_digits() {
    for high in 0..=0x7fu8 {
        for low in 0..=0x7fu8 {
            let text = String::from_utf8(vec![high, low]).unwrap();
            let expected = format!("{:02x}", u8::from_str_radix(&text, 16).unwrap_or(0));
            match decode(&text) {
                Some(bytes) => assert_eq!(encode(&bytes), text),
                None => assert_ne!(expected, text, "{text:?} is lowercase hex"),
            }
        }
    }
}

// REQ-STORE-006
#[test]
fn decode_rejects_everything_else() {
    let rejected = [
        "0", "abc", "AB", "aB", "Ab", "0g", "g0", "/0", ":0", "`0", "0G", " 0", "0 ", "00 ", "0x",
        "0x00", "+1", "-1", "00\n", "é0", "é", "0é", "éé", "００", "\0\0", "deadbeeF",
    ];
    for text in rejected {
        assert_eq!(decode(text), None, "{text:?}");
    }
}

// REQ-STORE-006
#[test]
fn is_lower_hex_checks_length_and_digits() {
    for len in [40usize, 64] {
        let text = "0123456789abcdef".repeat(4)[..len].to_string();
        assert!(is_lower_hex(&text, len));
        assert!(!is_lower_hex(&text, len - 1));
        assert!(!is_lower_hex(&text, len + 1));
        assert!(!is_lower_hex(&text[1..], len));
        assert!(!is_lower_hex(&text.to_uppercase(), len));
        for position in [0, len / 2, len - 1] {
            let mut wrong = text.clone();
            wrong.replace_range(position..=position, "g");
            assert!(!is_lower_hex(&wrong, len), "position {position}");
        }
        // As many bytes as asked for, but fewer characters.
        assert!(!is_lower_hex(&format!("é{}", &text[2..]), len));
    }
    assert!(!is_lower_hex(&"a".repeat(40), 64));
    assert!(!is_lower_hex(&"a".repeat(64), 40));
}

// REQ-STORE-006
#[test]
fn is_lower_hex_takes_odd_lengths_but_not_the_empty_text() {
    assert!(is_lower_hex("abc", 3));
    assert!(is_lower_hex("0", 1));
    assert!(!is_lower_hex("", 0));
    assert!(!is_lower_hex("", 1));
}
