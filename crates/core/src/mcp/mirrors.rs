//! HTTP admission shares the decoded body with the JSON-RPC classifier.

use super::{Json, Mirrors, VERSION};

impl Mirrors<'_> {
    pub(super) fn matches(self, method: &str, params: &Json, version: Option<&str>) -> bool {
        let version = version.unwrap_or(VERSION);
        if self.duplicate
            || self.method != Some(method)
            || self.version != Some(version)
            || [method, version]
                .iter()
                .any(|field| field.is_empty() || !field.bytes().all(|b| b.is_ascii_graphic()))
        {
            return false;
        }
        let field = match method {
            "tools/call" | "prompts/get" => "name",
            "resources/read" => "uri",
            _ => return self.name.is_none(),
        };
        match (self.name, params.get(field).and_then(Json::as_str)) {
            (Some(raw), Some(expected)) => match raw.strip_prefix("=?base64?") {
                Some(encoded) => encoded
                    .strip_suffix("?=")
                    .is_some_and(|data| matches_base64(data, expected.as_bytes())),
                // The HTTP reader trims outer whitespace. Even an internal tab requires Base64.
                None => raw == expected && raw.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
            },
            _ => false,
        }
    }
}

// Compare decoded bytes directly. Nonzero padding bits would allow a second
// representation of the same name, so require canonical final quanta.
fn matches_base64(encoded: &str, mut expected: &[u8]) -> bool {
    let mut rest = encoded.as_bytes();
    while let [a, b, c, d, tail @ ..] = rest {
        let (Some(a), Some(b)) = (digit(*a), digit(*b)) else {
            return false;
        };
        let first = a << 2 | b >> 4;
        if *c == b'=' && *d == b'=' {
            return tail.is_empty() && b & 15 == 0 && expected == [first];
        }
        let Some(c) = digit(*c) else { return false };
        let second = b << 4 | c >> 2;
        if *d == b'=' {
            return tail.is_empty() && c & 3 == 0 && expected == [first, second];
        }
        let Some(d) = digit(*d) else { return false };
        let Some(after) = expected.strip_prefix(&[first, second, c << 6 | d]) else {
            return false;
        };
        expected = after;
        rest = tail;
    }
    rest.is_empty() && expected.is_empty()
}

fn digit(byte: u8) -> Option<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    ALPHABET.iter().position(|b| *b == byte)?.try_into().ok()
}
