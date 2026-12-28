//! The one pass that every search begins with: the places in a text at which a detector has something to look at.
//!
//! Two bytes next to each other are enough to rule out nearly every place. The tables below are not a part of a grammar:
//! what they let through is looked at by the detector, and what they stop is nothing that a grammar of `DETECTORS.md`
//! allows. A new prefix of a token needs its first two bytes in `PAIRS`; a test asks for that.

use super::assignment::has_secret_ending;

/// The first bytes and the second bytes of what is looked for, by group.
const PAIRS: [(&[u8], &[u8]); 11] = [
    // What starts at a left boundary: rows 2 to 7, 9 to 12 and 15 to 17.
    (b"g", b"hil"),
    (b"rs", b"k"),
    (b"x", b"o"),
    (b"n", b"p"),
    (b"ep", b"y"),
    (b"h", b"f"),
    (b"A", b"IKSUu"),
    (b"a", b"Uu"),
    // The last letter of a name that says its value is secret, and what can stand between the two.
    (b"DENSTYdensty", b"\t \"':=\\"),
    // `://`
    (b":", b"/"),
    // `-----BEGIN `
    (b"-", b"B"),
];
const NAME_END: u16 = 1 << 8;
const SCHEME_END: u16 = 1 << 9;
const BEGIN_LINE: u16 = 1 << 10;

/// The groups that each byte is a first one of, and a second one of.
static FIRST: [u16; 256] = table(false);
static SECOND: [u16; 256] = table(true);

const fn table(is_second: bool) -> [u16; 256] {
    let mut table = [0; 256];
    let mut slots = table.as_mut_slice();
    let mut byte: u8 = 0;
    while let [slot, others @ ..] = slots {
        let mut pairs = PAIRS.as_slice();
        let mut group = 1_u16;
        while let [(first, second), rest @ ..] = pairs {
            if has(if is_second { second } else { first }, byte) {
                *slot |= group;
            }
            group = group.wrapping_shl(1);
            pairs = rest;
        }
        byte = byte.wrapping_add(1);
        slots = others;
    }
    table
}

const fn has(mut bytes: &[u8], wanted: u8) -> bool {
    while let [byte, rest @ ..] = bytes {
        if *byte == wanted {
            return true;
        }
        bytes = rest;
    }
    false
}

fn groups(table: &[u16; 256], byte: u8) -> u16 {
    table.get(usize::from(byte)).copied().unwrap_or_default()
}

/// Where the detectors look in a piece of text without markers. Each list is in the order of the text.
#[derive(Default)]
pub(super) struct Places {
    /// The places at a left boundary where the first two bytes are those of a token or of `authorization`.
    pub(super) openings: Vec<usize>,
    /// The ends of the names that say that their value is secret, where something can follow that leads to a value.
    pub(super) names: Vec<usize>,
    /// Where `://` stands.
    pub(super) schemes: Vec<usize>,
    /// Where `-----BEGIN ` stands.
    pub(super) begins: Vec<usize>,
}

impl Places {
    /// Those of `text`. `after_marker` says that a marker stands directly before it.
    pub(super) fn of(text: &[u8], after_marker: bool) -> Places {
        let mut places = Places::default();
        for (at, (first, second)) in text.iter().zip(text.iter().skip(1)).enumerate() {
            let group = groups(&FIRST, *first) & groups(&SECOND, *second);
            if group != 0 {
                places.add(text, at, group, after_marker);
            }
        }
        places
    }

    /// Adds the place `at` if what stands around its two bytes is as it must be too.
    fn add(&mut self, text: &[u8], at: usize, group: u16, after_marker: bool) {
        let Some((before, rest)) = text.split_at_checked(at) else {
            return;
        };
        match group {
            NAME_END => {
                let end = at.saturating_add(1);
                if text.get(..end).is_some_and(has_secret_ending) {
                    self.names.push(end);
                }
            }
            SCHEME_END => {
                if rest.starts_with(b"://") {
                    self.schemes.push(at);
                }
            }
            BEGIN_LINE => {
                if rest.starts_with(b"-BEGIN ") && before.ends_with(b"----") {
                    self.begins.push(at.saturating_sub(4));
                }
            }
            _ => {
                if is_boundary(before, after_marker) {
                    self.openings.push(at);
                }
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.openings.is_empty()
            && self.names.is_empty()
            && self.schemes.is_empty()
            && self.begins.is_empty()
    }
}

/// True when the place after `before` is a left boundary.
///
/// The letter or digit before it can end an escape such as `\n` or `\u000a`. A JSON line that is searched as text,
/// because it is cut off or too long, still has its escapes, and so has a string that was escaped twice: there
/// `\nghp_…` is a token on a new line.
fn is_boundary(before: &[u8], after_marker: bool) -> bool {
    match before {
        [] => !after_marker,
        [.., last] if !last.is_ascii_alphanumeric() => true,
        [.., b'\\', b'b' | b'f' | b'n' | b'r' | b't'] => true,
        [.., b'\\', b'u', a, b, c, d] => [a, b, c, d].iter().all(|byte| byte.is_ascii_hexdigit()),
        _ => false,
    }
}
