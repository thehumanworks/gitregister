//! K2: the canonical encoding (FORMATS §1).
//!
//! The harnesses go through the texts by the kind of value that the first byte starts, each kind up
//! to the longest text that the solver gets through:
//!
//! | The text starts with | Bytes | What is accepted among them |
//! |---|---|---|
//! | none of the below | 0 to 8 | `true`, `false` |
//! | a digit | 1 to 5; of digits only also 16 and 17 | integers |
//! | `"` | 1 to 6 | strings of up to four bytes, with the escapes of `"` and `\` |
//! | `{` | 1 to 5, ASCII; `{"":d}` | `{}` and `{"":d}` with a digit d |
//! | `[` | 1 to 4, ASCII; `[x,y]` | `[]`, `[d]`, `[dd]`, `[""]`, `[[]]`, `[{}]`, `[d,d]`, `[","]` |
//!
//! For each of these texts the reader does not panic. It accepts the text exactly when it is
//! canonical, by a second reading of FORMATS §1 that is written in the harness, and gives the
//! value that the text stands for. And this value is encoded as the same bytes again, but for
//! the integers of 16 digits and for `[","]`, which are only read. So `encode(decode(b)) = b` for
//! all others of these texts, and `decode(encode(v)) = v` for the values that they stand for. (For
//! `[x,y]` and `{"":d}` reading and writing are two harnesses.)
//!
//! A value is taken apart and put together again before it is encoded, kind by kind, so that the
//! solver knows its kind. A text stands in an array with one more byte after it: a pointer to the
//! end of an array is one that the solver cannot tell from null, and the reader would be lost at
//! the end of the text. The stand-ins are explained in `stand_ins`.

use std::alloc::Global;
use std::collections::BTreeMap;

use core::ascii::Char;

use register_kernel::canonical::{DecodeError, Limits, Value, decode_with, encode_with};

use crate::stand_ins::{
    bytes_of, has_nul, is_boundary, known_not_text, known_text, leak_entries, leak_items,
    next_ascii, push_ascii, push_within, reserve_within, settle, strip_from_flat, strip_settled,
    text_at_start, text_made_before, too_short, with_room,
};

/// The array that a text of up to eight bytes stands in.
type Buffer = [u8; 9];

/// The longest text that starts neither a string, an array or object, nor a number.
const MAX_FLAT: usize = 8;

/// The longest text that starts with a digit and goes on with any bytes.
const MAX_NUMBER: usize = 5;

/// Limits that no text here reaches, but for the levels.
fn levels(max_depth: usize) -> Limits {
    Limits {
        max_bytes: 99,
        max_depth,
    }
}

/// Any `LEN` bytes, and zeros after them.
fn any_bytes<const LEN: usize>() -> Buffer {
    let bytes: [u8; 8] = kani::any();
    let on = |at: usize| if at < LEN { bytes[at] } else { 0 };
    [on(0), on(1), on(2), on(3), on(4), on(5), on(6), on(7), 0]
}

/// `first`, then any `LEN - 1` bytes, then a zero. `ROOM` is `LEN + 1`, which Rust does not compute
/// in this place.
fn begins_with<const LEN: usize, const ROOM: usize>(first: u8) -> [u8; ROOM] {
    assert!(ROOM == LEN + 1);
    let mut text: [u8; ROOM] = kani::any();
    text[0] = first;
    text[LEN] = 0;
    text
}

/// Whether all of the bytes, up to eight, are ASCII. Asked of all of them at once.
fn is_ascii<const ROOM: usize>(text: &[u8; ROOM]) -> bool {
    let on = |at: usize| if at < ROOM { text[at] } else { 0 };
    let bytes = [on(0), on(1), on(2), on(3), on(4), on(5), on(6), on(7)];
    ROOM <= 8 && u64::from_ne_bytes(bytes) & 0x8080_8080_8080_8080 == 0
}

/// Whether both are the same bytes. No loop: a loop here would raise the bound of all loops.
fn same(a: &[u8], b: &[u8]) -> bool {
    let at = |i: usize| i >= a.len() || a[i] == b[i];
    a.len() == b.len()
        && a.len() <= 8
        && (at(0) && at(1) && at(2) && at(3) && at(4) && at(5) && at(6) && at(7))
}

/// Whether every byte is a digit, for up to five bytes. No loop, for the same reason.
fn all_digits(bytes: &[u8]) -> bool {
    let at = |i: usize| i >= bytes.len() || bytes[i].is_ascii_digit();
    bytes.len() <= MAX_NUMBER && at(0) && at(1) && at(2) && at(3) && at(4)
}

/// The number that up to five digits stand for. No loop, for the same reason.
fn number(digits: &[u8]) -> u64 {
    let on = |number: u64, i: usize| {
        if i < digits.len() {
            number * 10 + u64::from(digits[i] - b'0')
        } else {
            number
        }
    };
    on(on(on(on(on(0, 0), 1), 2), 3), 4)
}

/// `value` is encoded as `bytes`.
fn encodes_to(value: &Value, bytes: &[u8], limits: Limits) {
    let encoded = encode_with(value, limits);
    assert!(matches!(&encoded, Ok(encoded) if same(encoded, bytes)));
    core::mem::forget(encoded);
}

/// 66 times `{"":`. Made while the harnesses are compiled, because the solver does not keep track
/// of the bytes of so long a text while it is made.
const BRACES: [u8; 264] = {
    let mut text = [b'{'; 264];
    let mut at = 0;
    while at < 264 {
        text[at + 1] = b'"';
        text[at + 2] = b'"';
        text[at + 3] = b':';
        at += 4;
    }
    text
};

/// The nested texts, checked by the original `str::from_utf8` while the harnesses are compiled.
static NESTED: [&str; 2] = [
    match core::str::from_utf8(&[b'['; 66]) {
        Ok(text) => text,
        Err(_) => panic!("ASCII is a text"),
    },
    match core::str::from_utf8(&BRACES) {
        Ok(text) => text,
        Err(_) => panic!("ASCII is a text"),
    },
];

/// The largest limits there are.
const NO_LIMITS: Limits = Limits {
    max_bytes: usize::MAX,
    max_depth: usize::MAX,
};

/// The nesting of values ends at 64 levels, whatever limit the caller passes: the reader gives up
/// at the start of the 65th value and does not go deeper. Bound: one concrete text, 66 brackets,
/// at the real ceiling, with the largest limits there are. The reader looks at the level before it
/// looks at the text, so what follows a bracket makes no difference. This harness runs with the
/// original `Drop` of the values.
#[kani::proof]
#[kani::unwind(68)]
#[kani::stub(core::str::from_utf8, text_made_before)]
fn nested_arrays_end_at_the_ceiling() {
    let result = decode_with(bytes_of(NESTED[0]), NO_LIMITS);
    assert!(matches!(result, Err(DecodeError::TooDeep { at: 64 })));
}

/// The same for objects: 66 times `{"":`, four bytes each.
#[kani::proof]
#[kani::unwind(68)]
#[kani::stub(core::str::from_utf8, text_made_before)]
fn nested_objects_end_at_the_ceiling() {
    let result = decode_with(bytes_of(NESTED[1]), NO_LIMITS);
    assert!(matches!(result, Err(DecodeError::TooDeep { at: 256 })));
}

/// Reads any text of 0 to `MAX` bytes that starts no string, array or object, with any limits.
/// `digit` says whether the text starts with a digit; the solver takes the two apart.
fn flat<const MAX: usize>(digit: bool) {
    let text = any_bytes::<MAX>();
    let len: usize = kani::any();
    let len = if len < MAX { len } else { MAX };
    let bytes = &text[..len];
    if text_at_start(bytes).len() < len {
        // Not a text: `bytes_that_are_no_text_are_refused`.
        return;
    }
    let first = if len > 0 { text[0] } else { 0 };
    if matches!(first, b'"' | b'[' | b'{') || first.is_ascii_digit() != digit {
        return;
    }
    let canonical = if digit {
        all_digits(bytes) && (len == 1 || first != b'0')
    } else {
        same(bytes, b"true") || same(bytes, b"false")
    };
    let limits = Limits {
        max_bytes: kani::any(),
        max_depth: kani::any(),
    };
    match decode_with(bytes, limits) {
        Ok(Value::Bool(truth)) => {
            assert!(canonical && !digit);
            encodes_to(&Value::Bool(truth), bytes, limits);
        }
        Ok(Value::Int(read)) => {
            assert!(canonical && digit);
            assert!(read == number(bytes));
            encodes_to(&Value::Int(read), bytes, limits);
        }
        Ok(_) => panic!("nothing in the text opens such a value"),
        Err(DecodeError::TooLarge { at }) => assert!(at == limits.max_bytes && at < len),
        Err(DecodeError::TooDeep { at }) => assert!(at == 0 && limits.max_depth == 0),
        Err(error) => {
            assert!(!canonical && len <= limits.max_bytes && limits.max_depth > 0);
            core::mem::forget(error);
        }
    }
}

/// A text that starts neither with a digit nor with a byte that opens a string, an array or an
/// object is refused, or it is `true` or `false` and becomes the same bytes again. Bound: every
/// such text of 0 to 8 bytes, with every pair of limits. The words have four and five bytes; the
/// rest shows that nothing may follow them.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_from_flat)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn a_word_comes_back_or_is_refused() {
    flat::<MAX_FLAT>(false);
}

/// A text that starts with a digit is refused, or it is an integer and becomes the same bytes
/// again. Bound: every such text of 1 to 5 bytes, with every pair of limits.
#[kani::proof]
#[kani::unwind(7)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_from_flat)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn a_number_comes_back_or_is_refused() {
    flat::<MAX_NUMBER>(true);
}

/// Reads `LEN` digits, of any values: the integer that they stand for, unless they start with a
/// zero or stand for more than the largest integer that the format allows.
fn digits<const LEN: usize>() {
    let mut text = [Char::Digit0; 18];
    let mut number: u64 = 0;
    let mut at = 0;
    while at < LEN {
        let digit: u8 = kani::any();
        let digit = if digit < 10 { digit } else { 0 };
        text[at] = Char::digit(digit).unwrap_or(Char::Digit0);
        number = number * 10 + u64::from(digit);
        at += 1;
    }
    let text: &'static [Char; 18] = Box::leak(Box::new(text));
    let expected = if text[0] == Char::Digit0 {
        Err(DecodeError::LeadingZero { at: 0 })
    } else if number > 9_007_199_254_740_991 {
        Err(DecodeError::IntTooLarge { at: 0 })
    } else {
        Ok(number)
    };
    match (
        decode_with(bytes_of(text[..LEN].as_str()), levels(1)),
        expected,
    ) {
        (Ok(Value::Int(read)), Ok(number)) => assert!(read == number),
        (Err(DecodeError::LeadingZero { at: 0 }), Err(DecodeError::LeadingZero { .. })) => {}
        (Err(DecodeError::IntTooLarge { at: 0 }), Err(DecodeError::IntTooLarge { .. })) => {}
        (other, _) => {
            core::mem::forget(other);
            panic!("not what the digits stand for");
        }
    }
}

/// Sixteen digits, the length of the largest integer: read as the number that they stand for up
/// to 2^53 - 1, and refused above it or with a zero at the start. Bound: every such text. That
/// the integer is encoded as the same digits is left to tests for more than five digits.
#[kani::proof]
#[kani::unwind(18)]
#[kani::stub(core::str::from_utf8, text_made_before)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_from_flat)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn sixteen_digits_are_read_to_the_last() {
    digits::<16>();
}

/// Seventeen digits are always refused. The reader gives up at the digit with which the number
/// gets too large, so more digits than these it never reads. Bound: every text of 17 digits.
#[kani::proof]
#[kani::unwind(19)]
#[kani::stub(core::str::from_utf8, text_made_before)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_from_flat)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn seventeen_digits_are_too_many() {
    digits::<17>();
}

/// The text that a canonical string of up to six bytes stands for, and its length: `None` unless
/// the bytes are quotes with nothing between them that has to be escaped and is not, and no
/// backslash but in the escapes of a quote and of itself. The escapes of control characters do not
/// fit into so few bytes. `bytes` start with a quote.
fn unquoted(bytes: &[u8]) -> Option<([u8; 4], usize)> {
    let mut text = [0; 4];
    let mut len = 0;
    let mut canonical = bytes.len() >= 2 && bytes[bytes.len() - 1] == b'"';
    let mut escaped = false;
    let mut at = 1;
    while at + 1 < bytes.len() {
        let byte = bytes[at];
        let special = byte == b'"' || byte == b'\\';
        if !escaped && byte == b'\\' {
            escaped = true;
        } else {
            canonical &= special == escaped && byte >= 0x20;
            text[len] = byte;
            len += 1;
            escaped = false;
        }
        at += 1;
    }
    if canonical && !escaped {
        Some((text, len))
    } else {
        None
    }
}

/// Reads a quote with any `LEN - 1` bytes after it.
fn string<const LEN: usize>() {
    let mut text = any_bytes::<LEN>();
    text[0] = b'"';
    let bytes = &text[..LEN];
    if text_at_start(bytes).len() < LEN {
        // Not a text: `bytes_that_are_no_text_are_refused`.
        return;
    }
    let expected = unquoted(bytes);
    match decode_with(bytes, levels(1)) {
        Ok(Value::Str(read)) => {
            let Some((text, len)) = expected else {
                panic!("only a canonical string is accepted")
            };
            assert!(same(read.as_bytes(), &text[..len]));
            let value = Value::Str(read);
            encodes_to(&value, bytes, levels(1));
            core::mem::forget(value);
        }
        Ok(_) => panic!("a quote opens a string"),
        Err(error) => {
            assert!(expected.is_none());
            core::mem::forget(error);
        }
    }
}

/// A text that starts with a quote is a canonical string, is read as the text that this stands
/// for, and becomes the same bytes again; or it is refused. Bound: every such text of 1 to 3
/// bytes.
#[kani::proof]
#[kani::unwind(5)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn a_string_of_up_to_three_bytes_comes_back() {
    string::<1>();
    string::<2>();
    string::<3>();
}

/// The same for every such text of exactly 4 bytes.
#[kani::proof]
#[kani::unwind(6)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn a_string_of_four_bytes_comes_back() {
    string::<4>();
}

/// The same for every such text of exactly 5 bytes.
#[kani::proof]
#[kani::unwind(7)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn a_string_of_five_bytes_comes_back() {
    string::<5>();
}

/// The same for every such text of exactly 6 bytes: two quotes and four bytes between them, which
/// is room for a character of any size and for two escapes. The escapes of control characters
/// take six bytes between the quotes and are not reached.
#[kani::proof]
#[kani::unwind(8)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn a_string_of_six_bytes_comes_back() {
    string::<6>();
}

/// Reads a brace with any `LEN - 1` ASCII characters after it, up to five bytes in all.
fn object<const LEN: usize, const ROOM: usize>() {
    let text = begins_with::<LEN, ROOM>(b'{');
    if !is_ascii(&text) {
        return;
    }
    let bytes = &text[..LEN];
    // `{"":0` has five bytes: no room for a word, nor for a comma after a value. With four bytes
    // the text is over where the value would begin.
    settle(0, 0, if LEN < 5 { 2 } else { usize::MAX });
    match decode_with(bytes, levels(2)) {
        Ok(Value::Object(entries)) => {
            // The smallest object with an entry is `{"":0}`.
            assert!(entries.is_empty() && same(bytes, b"{}"));
            encodes_to(&Value::Object(BTreeMap::new()), bytes, levels(2));
            core::mem::forget(entries);
        }
        Ok(_) => panic!("a brace opens an object"),
        Err(error) => {
            assert!(!same(bytes, b"{}"));
            core::mem::forget(error);
        }
    }
}

/// A text that starts with a brace is refused, or it is the empty object and becomes the same
/// bytes again. Bound: every such ASCII text of 1 to 4 bytes, with a limit of two levels.
#[kani::proof]
#[kani::unwind(6)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(<core::str::Chars<'_> as std::iter::Iterator>::next, next_ascii)]
#[kani::stub(std::string::String::push, push_ascii)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_settled)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn an_object_of_up_to_four_bytes_is_empty() {
    // One of these, and not one after the other: each would carry on what the last one left.
    match kani::any() {
        1 => object::<1, 2>(),
        2 => object::<2, 3>(),
        3 => object::<3, 4>(),
        4 => object::<4, 5>(),
        _ => {}
    }
}

/// The same for every such ASCII text of exactly 5 bytes, in which the reader gets as far as the
/// value of the first entry.
#[kani::proof]
#[kani::unwind(6)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(<core::str::Chars<'_> as std::iter::Iterator>::next, next_ascii)]
#[kani::stub(std::string::String::push, push_ascii)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_settled)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn an_object_of_five_bytes_is_refused() {
    object::<5, 6>();
}

/// An array with this one item is encoded as `bytes`.
fn holds_one(item: Value, bytes: &[u8]) {
    let mut items = Vec::new();
    items.push(item);
    let value = Value::Array(items);
    encodes_to(&value, bytes, levels(2));
    core::mem::forget(value);
}

/// `item` is what stands between the brackets of `bytes`, a canonical array of three or four
/// bytes, and an array that holds it is encoded as these bytes.
fn holds_the_item_of(bytes: &[u8], item: Option<Value>) {
    let four = bytes.len() == 4;
    match item {
        Some(Value::Int(read)) => {
            assert!(read == number(&bytes[1..bytes.len() - 1]));
            holds_one(Value::Int(read), bytes);
        }
        Some(Value::Str(read)) if four => {
            assert!(read.is_empty());
            core::mem::forget(read);
            holds_one(Value::Str(String::new()), bytes);
        }
        Some(Value::Array(inner)) if four => {
            assert!(inner.is_empty());
            core::mem::forget(inner);
            holds_one(Value::Array(Vec::new()), bytes);
        }
        Some(Value::Object(inner)) if four => {
            assert!(inner.is_empty());
            core::mem::forget(inner);
            holds_one(Value::Object(BTreeMap::new()), bytes);
        }
        _ => panic!("nothing else is this short"),
    }
}

/// Whether `bytes`, up to four, are a canonical array: one of `[]`, `[d]`, `[dd]` without a zero
/// at the start, `[""]`, `[[]]` and `[{}]`.
fn is_array(bytes: &[u8]) -> bool {
    match bytes {
        [b'[', b']'] => true,
        [b'[', d, b']'] => d.is_ascii_digit(),
        [b'[', b'"', b'"', b']'] | [b'[', b'[', b']', b']'] | [b'[', b'{', b'}', b']'] => true,
        [b'[', d, e, b']'] => matches!(d, b'1'..=b'9') && e.is_ascii_digit(),
        _ => false,
    }
}

/// Reads a bracket with any `LEN - 1` ASCII characters after it, up to four bytes in all.
fn array<const LEN: usize, const ROOM: usize>() {
    let text = begins_with::<LEN, ROOM>(b'[');
    if !is_ascii(&text) {
        return;
    }
    let bytes = &text[..LEN];
    // Four bytes have no room for a word after the bracket, nor for a comma after a second value.
    // In three bytes nothing opens after a second value either.
    settle(3, 0, if LEN < 4 { 3 } else { usize::MAX });
    match decode_with(bytes, levels(2)) {
        Ok(Value::Array(mut items)) => {
            assert!(is_array(bytes));
            // `[]` has two bytes, and every longer one here holds one item.
            assert!(items.len() == usize::from(LEN > 2));
            if LEN > 2 {
                holds_the_item_of(bytes, items.pop());
            } else {
                encodes_to(&Value::Array(Vec::new()), bytes, levels(2));
            }
            core::mem::forget(items);
        }
        Ok(_) => panic!("a bracket opens an array"),
        Err(error) => {
            assert!(!is_array(bytes));
            core::mem::forget(error);
        }
    }
}

/// A text that starts with a bracket is refused, or it is an array and becomes the same bytes
/// again. Bound: every such ASCII text of 1 to 3 bytes, with a limit of two levels.
#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(<core::str::Chars<'_> as std::iter::Iterator>::next, next_ascii)]
#[kani::stub(std::string::String::push, push_ascii)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_settled)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn an_array_of_up_to_three_bytes_comes_back() {
    match kani::any() {
        1 => array::<1, 2>(),
        2 => array::<2, 3>(),
        3 => array::<3, 4>(),
        _ => {}
    }
}

/// The same for every such ASCII text of exactly 4 bytes. They hold no item or one: a number of
/// two digits, the empty string, the empty array, the empty object.
#[kani::proof]
#[kani::unwind(5)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(<core::str::Chars<'_> as std::iter::Iterator>::next, next_ascii)]
#[kani::stub(std::string::String::push, push_ascii)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_settled)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn an_array_of_four_bytes_comes_back() {
    array::<4, 5>();
}

/// Two items of one byte: `[x,y]` is an array of two integers in this order when both bytes are
/// digits, and otherwise no array of two. Bound: every ASCII character for x and for y. How such an
/// array is encoded is checked by `two_items_are_written_in_order`.
#[kani::proof]
#[kani::unwind(6)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(<core::str::Chars<'_> as std::iter::Iterator>::next, next_ascii)]
#[kani::stub(std::string::String::push, push_ascii)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_settled)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn two_items_are_read_in_order() {
    let (x, y): (u8, u8) = (kani::any(), kani::any());
    if !x.is_ascii() || !y.is_ascii() {
        return;
    }
    let text = [b'[', x, b',', y, b']', 0];
    let digits = x.is_ascii_digit() && y.is_ascii_digit();
    settle(3, 0, usize::MAX);
    match decode_with(&text[..5], levels(2)) {
        Ok(Value::Array(items)) => {
            if digits {
                assert!(items.len() == 2);
                assert!(matches!(items[0], Value::Int(read) if read == u64::from(x - b'0')));
                assert!(matches!(items[1], Value::Int(read) if read == u64::from(y - b'0')));
            } else {
                // `[","]`
                assert!(items.len() == 1 && x == b'"' && y == b'"');
            }
            core::mem::forget(items);
        }
        Ok(_) => panic!("a bracket opens an array"),
        Err(error) => {
            assert!(!digits);
            core::mem::forget(error);
        }
    }
}

/// The smallest object that holds something, `{"":d}`: read as an object with this one entry when d
/// is a digit, and otherwise refused. Bound: every ASCII character for d, with a limit of two
/// levels. How such an object is encoded is checked by `an_entry_is_written_after_its_key`.
#[kani::proof]
#[kani::unwind(7)]
#[kani::stub(core::str::from_utf8, known_text)]
#[kani::stub(<core::str::Chars<'_> as std::iter::Iterator>::next, next_ascii)]
#[kani::stub(std::string::String::push, push_ascii)]
#[kani::stub(str::is_char_boundary, is_boundary)]
#[kani::stub(str::strip_prefix, strip_settled)]
#[kani::stub(str::split_at_checked, too_short)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
#[kani::stub(<std::vec::Vec<Value, Global> as std::ops::Drop>::drop, leak_items)]
#[kani::stub(<BTreeMap<std::string::String, Value, Global> as std::ops::Drop>::drop, leak_entries)]
fn an_object_with_one_entry_is_read() {
    let d: u8 = kani::any();
    if !d.is_ascii() {
        return;
    }
    let text = [b'{', b'"', b'"', b':', d, b'}', 0];
    settle(0, 0, usize::MAX);
    match decode_with(&text[..6], levels(2)) {
        Ok(Value::Object(entries)) => {
            assert!(d.is_ascii_digit() && entries.len() == 1);
            let Some((key, value)) = entries.first_key_value() else {
                panic!("an entry was counted")
            };
            assert!(key.is_empty());
            assert!(matches!(value, Value::Int(read) if *read == u64::from(d - b'0')));
            core::mem::forget(entries);
        }
        Ok(_) => panic!("a brace opens an object"),
        Err(error) => {
            assert!(!d.is_ascii_digit());
            core::mem::forget(error);
        }
    }
}

/// An array of two integers is encoded as `[x,y]`, in its order. Bound: every two integers of one
/// digit.
#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn two_items_are_written_in_order() {
    let (x, y): (u8, u8) = (kani::any(), kani::any());
    if x > 9 || y > 9 {
        return;
    }
    let mut items = Vec::new();
    items.push(Value::Int(u64::from(x)));
    items.push(Value::Int(u64::from(y)));
    let value = Value::Array(items);
    encodes_to(&value, &[b'[', b'0' + x, b',', b'0' + y, b']'], levels(2));
    core::mem::forget(value);
}

/// An object with one entry is encoded as `{"":d}`. Bound: every integer of one digit, under the
/// empty key. The solver does not get through the writer with two entries, so the order in which
/// it writes them is left to tests.
#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(str::contains, has_nul)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn an_entry_is_written_after_its_key() {
    let d: u8 = kani::any();
    if d > 9 {
        return;
    }
    let mut entries = BTreeMap::new();
    entries.insert(String::new(), Value::Int(u64::from(d)));
    let value = Value::Object(entries);
    encodes_to(&value, &[b'{', b'"', b'"', b':', b'0' + d, b'}'], levels(2));
    core::mem::forget(value);
}

/// Bytes that are not UTF-8 are refused, with the offset of the first one that is wrong. Bound:
/// every such byte string of 1 to 8 bytes.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(core::str::from_utf8, known_not_text)]
fn bytes_that_are_no_text_are_refused() {
    let bytes = any_bytes::<MAX_FLAT>();
    let len: usize = kani::any();
    let len = if len < MAX_FLAT { len } else { MAX_FLAT };
    let bytes = &bytes[..len];
    let valid = text_at_start(bytes).len();
    if valid < len {
        let result = decode_with(bytes, levels(1));
        assert!(matches!(&result, Err(DecodeError::NotUtf8 { at }) if *at == valid));
        core::mem::forget(result);
    }
}
