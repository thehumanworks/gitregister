//! Lowercase hexadecimal text, the form of every identifier that the ledger stores.

/// Lowercase hexadecimal text of `bytes`.
pub fn encode(bytes: &[u8]) -> String {
    let mut text = String::new();
    for &byte in bytes {
        text.push(digit(byte >> 4));
        text.push(digit(byte & 0x0f));
    }
    text
}

/// The bytes that `text` encodes, or `None` unless `text` is lowercase hex of even length.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    // The first digit of a pair, until its second one comes.
    let mut pending: Option<u8> = None;
    for &digit in text.as_bytes() {
        let low = value(digit)?;
        match pending {
            None => pending = Some(low),
            Some(high) => {
                bytes.push((high << 4) | low);
                pending = None;
            }
        }
    }
    match pending {
        None => Some(bytes),
        Some(_) => None,
    }
}

/// True when `text` is non-empty lowercase hex of exactly `len` characters.
pub fn is_lower_hex(text: &str, len: usize) -> bool {
    // A character that takes more than one byte is no digit, so counting bytes is enough.
    let digits = text.as_bytes();
    if digits.is_empty() || digits.len() != len {
        return false;
    }
    for &digit in digits {
        if value(digit).is_none() {
            return false;
        }
    }
    true
}

/// The digit for a value below 16. `encode` passes no larger one; that would also give `f`.
fn digit(value: u8) -> char {
    match value {
        0 => '0',
        1 => '1',
        2 => '2',
        3 => '3',
        4 => '4',
        5 => '5',
        6 => '6',
        7 => '7',
        8 => '8',
        9 => '9',
        10 => 'a',
        11 => 'b',
        12 => 'c',
        13 => 'd',
        14 => 'e',
        _ => 'f',
    }
}

/// The value, below 16, of a lowercase hexadecimal digit.
fn value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => digit.checked_sub(b'0'),
        // The letters follow each other from 0x61, so the low four bits of `a` are 1, and its value is 10.
        b'a'..=b'f' => (digit & 0x0f).checked_add(9),
        _ => None,
    }
}
