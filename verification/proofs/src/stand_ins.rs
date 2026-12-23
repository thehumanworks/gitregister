//! Stand-ins for functions of std that the harnesses share, each next to the harness that
//! compares it with its original.
//!
//! The solver explores every way through a function that it cannot rule out at once, and some
//! functions of std hide from it what it knew: that a vector does not grow, that a text ends here.
//! A stand-in gives the answer of the original in a form that keeps this, and fails the harness
//! for inputs that it is not made for. The comparisons state their bounds. `push_within`,
//! `reserve_within` and `push_ascii` are also used after more content; it makes no difference.
//!
//! Not compared are `text_made_before`, which hands back a text that was one before, and
//! `leak_items` and `leak_entries`, which do less than their originals; see there.

use std::alloc::{Allocator, AllocatorClone};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};

use core::ascii::Char;
use core::str::pattern::{Pattern, Utf8Pattern};
use core::str::{Chars, Utf8Error};

// ---- Vectors that never move their content

/// The bytes that a vector has room for: the most that CBMC, the engine of Kani, tracks as single
/// values. In a longer array it loses the elements that it knows.
const ROOM: usize = 64;

/// Stands in for `Vec::new`: an empty vector with room for 64 bytes. The original gives an empty
/// vector too; they differ in the capacity, which the kernel never asks for.
pub fn with_room<T>() -> Vec<T> {
    Vec::with_capacity(ROOM / size_of::<T>())
}

/// Stands in for `Vec::push`: appends `value` where there is room, and fails where there is none.
pub fn push_within<T, A: Allocator>(vec: &mut Vec<T, A>, value: T) {
    assert!(vec.len() < vec.capacity());
    // What comes back is the value when it was refused, which the line above excludes.
    core::mem::forget(vec.push_within_capacity(value));
}

/// Stands in for `Vec::reserve`: there is room already, and fails where there is not.
pub fn reserve_within<T, A: Allocator>(vec: &mut Vec<T, A>, additional: usize) {
    assert!(additional <= vec.capacity() - vec.len());
}

/// The most elements in the vectors with which the stand-ins are compared.
const MAX_ELEMENTS: usize = 3;

/// Two vectors with the same content, up to three elements of any value.
fn twins<T: kani::Arbitrary + Copy>() -> (Vec<T>, Vec<T>) {
    let content: [T; MAX_ELEMENTS] = kani::any();
    let len: usize = kani::any();
    let content = if len < MAX_ELEMENTS {
        &content[..len]
    } else {
        &content
    };
    let mut ours = with_room();
    let mut theirs = Vec::new();
    let mut at = 0;
    while at < content.len() {
        ours.push(content[at]);
        theirs.push(content[at]);
        at += 1;
    }
    (ours, theirs)
}

/// Whether both hold the same values in the same order.
fn same<T: PartialEq>(ours: &[T], theirs: &[T]) -> bool {
    let mut same = ours.len() == theirs.len();
    let mut at = 0;
    while at < ours.len() && at < theirs.len() {
        same &= ours[at] == theirs[at];
        at += 1;
    }
    same
}

/// Compares the stand-ins with their originals on vectors of `T`.
fn vectors_agree<T: kani::Arbitrary + Copy + PartialEq>() {
    assert!(with_room::<T>().is_empty() && Vec::<T>::new().is_empty());

    let (mut ours, mut theirs) = twins::<T>();
    let value: T = kani::any();
    push_within(&mut ours, value);
    theirs.push(value);
    assert!(same(&ours, &theirs));

    let additional: usize = kani::any();
    if additional <= ours.capacity() - ours.len() {
        let mut reserved = ours.clone();
        reserve_within(&mut ours, additional);
        reserved.reserve(additional);
        assert!(same(&ours, &reserved));
    }
}

/// Each stand-in leaves a vector with the content that its original leaves. Bound: vectors of up
/// to three elements of any value, for elements of one and of two bytes. What the functions do
/// does not depend on the elements, nor on how many are there already.
#[kani::proof]
#[kani::unwind(5)]
fn vectors_with_room_hold_what_others_hold() {
    vectors_agree::<u8>();
    vectors_agree::<(u8, u8)>();
}

/// Stands in for the `Drop` of a vector: does nothing.
///
/// This one is not equal to its original, which drops the items and frees their memory, so there
/// is no harness that compares them. In the kernel the difference cannot be seen: dropping a
/// `Value` runs no code but that of std, and nothing asks what memory is in use. What a
/// harness with this stand-in leaves out is that dropping a value that was read does not panic.
/// The harness `nested_arrays_end_at_the_ceiling` runs with the originals.
pub fn leak_items<T, A: Allocator>(_: &mut Vec<T, A>) {}

/// Stands in for the `Drop` of a map: does nothing. What is said for `leak_items` holds here too.
pub fn leak_entries<K, V, A: AllocatorClone>(_: &mut BTreeMap<K, V, A>) {}

// ---- Texts

/// The longest text with which the stand-ins for functions of texts are compared.
const MAX_TEXT: usize = 8;

/// The text at the start of `bytes`: all of them, or those before the first that is not UTF-8.
pub fn text_at_start(bytes: &[u8]) -> &str {
    match bytes.utf8_chunks().next() {
        None => "",
        Some(chunk) => chunk.valid(),
    }
}

/// The length of the text that is being read, or `usize::MAX`.
static WHOLE: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Stands in for `str::is_char_boundary`. That a text ends at a boundary is settled at once for
/// the text that `known_text` cuts out, and the assertion makes sure of it.
pub fn is_boundary(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let whole = WHOLE.load(Relaxed);
    if at == whole && whole != usize::MAX {
        assert!(at == bytes.len());
        return true;
    }
    at == 0 || at == bytes.len() || at < bytes.len() && bytes[at] & 0xc0 != 0x80
}

/// Stands in for `str::from_utf8` where the bytes are a text, and fails where they are not.
pub fn known_text(bytes: &[u8]) -> Result<&str, Utf8Error> {
    let text = text_at_start(bytes);
    assert!(text.len() == bytes.len());
    // The same text, with a length that the solver knows.
    WHOLE.store(bytes.len(), Relaxed);
    let text = text.get(..bytes.len());
    WHOLE.store(usize::MAX, Relaxed);
    match text {
        Some(text) => Ok(text),
        None => panic!("a text ends at a boundary"),
    }
}

/// Stands in for `str::from_utf8` where the bytes are no text, up to 8 of them: gives the error of
/// the original, which only std can make, by way of `str::from_utf8_mut` on a copy. Fails where
/// the bytes are a text.
pub fn known_not_text(bytes: &[u8]) -> Result<&str, Utf8Error> {
    let mut copy = [0; MAX_TEXT];
    copy[..bytes.len()].copy_from_slice(bytes);
    match core::str::from_utf8_mut(&mut copy[..bytes.len()]) {
        Err(error) => Err(error),
        Ok(_) => panic!("this is a text"),
    }
}

thread_local! {
    /// The text that a harness made last.
    static MADE: Cell<&'static str> = const { Cell::new("") };
}

/// The bytes of `text`, which `text_made_before` then knows for a text.
pub fn bytes_of(text: &'static str) -> &'static [u8] {
    MADE.set(text);
    text.as_bytes()
}

/// Stands in for `str::from_utf8` where the bytes are those that `bytes_of` gave last: gives their
/// text, and fails for other bytes. The original gives it too, because a `&str` holds UTF-8 by its
/// type; that is why no harness compares the two for the long texts that this is for. (For up to
/// 8 bytes `known_text_is_text_to_std` does.)
pub fn text_made_before(bytes: &[u8]) -> Result<&str, Utf8Error> {
    let text = MADE.get();
    assert!(bytes.as_ptr() == text.as_ptr() && bytes.len() == text.len());
    Ok(text)
}

/// Stands in for `str::split_at_checked` where the text is too short for the split.
pub fn too_short(text: &str, at: usize) -> Option<(&str, &str)> {
    assert!(text.len() < at);
    None
}

/// Stands in for `str::contains` where NUL is looked for in up to 8 bytes, which is all that the
/// kernel looks for, and fails for all else. It has no loop.
pub fn has_nul<P: Pattern>(text: &str, needle: P) -> bool {
    assert!(matches!(
        needle.as_utf8_pattern(),
        Some(Utf8Pattern::CharPattern('\0'))
    ));
    let bytes = text.as_bytes();
    assert!(bytes.len() <= MAX_TEXT);
    let is = |at: usize| at < bytes.len() && bytes[at] == 0;
    is(0) || is(1) || is(2) || is(3) || is(4) || is(5) || is(6) || is(7)
}

/// The first bytes of `bytes`, any number of them.
fn any_part(bytes: &[u8; MAX_TEXT]) -> &[u8] {
    let len: usize = kani::any();
    if len < MAX_TEXT { &bytes[..len] } else { bytes }
}

/// Whether both are the same text: the same bytes in the same place, or both empty. Where an empty
/// text stands is the one thing in which a stand-in can differ from its original.
pub fn is_same(a: &str, b: &str) -> bool {
    a.len() == b.len() && (a.is_empty() || a.as_ptr() == b.as_ptr())
}

/// `text_at_start` gives all of the bytes exactly when they are a text to `str::from_utf8`.
/// `known_text` gives its answer if they are, and `known_not_text` if they are not. Bound: every
/// byte string of 0 to 8 bytes.
#[kani::proof]
#[kani::unwind(10)]
fn known_text_is_text_to_std() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    let bytes = any_part(&bytes);
    let ours = text_at_start(bytes);
    match core::str::from_utf8(bytes) {
        Ok(theirs) => {
            assert!(is_same(ours, theirs));
            assert!(matches!(known_text(bytes), Ok(ours) if is_same(ours, theirs)));
        }
        Err(theirs) => {
            assert!(ours.len() == theirs.valid_up_to() && ours.len() < bytes.len());
            assert!(matches!(known_not_text(bytes), Err(ours) if ours == theirs));
        }
    }
}

/// `is_boundary`, `too_short` and `has_nul` give the answers of their originals. Bound: every
/// text of 0 to 8 bytes, every position.
#[kani::proof]
#[kani::unwind(10)]
fn texts_are_cut_and_searched_as_by_std() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    let text = text_at_start(any_part(&bytes));
    let at: usize = kani::any();
    if kani::any() {
        WHOLE.store(text.len(), Relaxed);
    }
    assert!(is_boundary(text, at) == text.is_char_boundary(at));
    if text.len() < at {
        assert!(too_short(text, at).is_none() && text.split_at_checked(at).is_none());
    }
    assert!(has_nul(text, '\0') == text.contains('\0'));
}

// ---- What comes next in a canonical text

/// The first byte of the token that the reader asks for. The size of the pattern tells the
/// solver at once whether it is a character; the only one that the reader asks for is `u`.
fn first_byte<P: Pattern>(token: &P) -> u8 {
    if size_of::<P>() == size_of::<char>() {
        assert!(matches!(
            token.as_utf8_pattern(),
            Some(Utf8Pattern::CharPattern('u'))
        ));
        return b'u';
    }
    match token.as_utf8_pattern() {
        Some(Utf8Pattern::StringPattern(token)) => token.as_bytes()[0],
        _ => panic!("not a token of the reader"),
    }
}

/// Stands in for `str::strip_prefix` in the reader of texts in which no string, array or object
/// starts. When the reader asks for a quote or an opening bracket, the answer is `None` at once,
/// and the assertion makes sure of it. All other questions get the answer of the original:
/// the last line is its body.
pub fn strip_from_flat<P: Pattern>(text: &str, token: P) -> Option<&str> {
    if matches!(first_byte(&token), b'"' | b'[' | b'{') {
        assert!(!token.is_prefix_of(text));
        return None;
    }
    token.strip_prefix_of(text)
}

/// What cannot come any more once the reader has begun this many values, because the text is
/// too short for it: a comma, the words `true` and `false`, a quote or bracket that opens a value.
static NO_COMMA: AtomicUsize = AtomicUsize::new(usize::MAX);
static NO_WORD: AtomicUsize = AtomicUsize::new(usize::MAX);
static NO_OPENER: AtomicUsize = AtomicUsize::new(usize::MAX);
/// The values that the reader has begun, and the token that it asked for last.
static BEGUN: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU8 = AtomicU8::new(0);

/// Says for the next text what `strip_settled` may take for settled.
pub fn settle(no_comma: usize, no_word: usize, no_opener: usize) {
    NO_COMMA.store(no_comma, Relaxed);
    NO_WORD.store(no_word, Relaxed);
    NO_OPENER.store(no_opener, Relaxed);
    BEGUN.store(0, Relaxed);
    LAST.store(0, Relaxed);
}

/// Stands in for `str::strip_prefix` in the reader of short texts with an array or an object.
/// Where the harness said with `settle` that a token cannot come any more, the answer is `None`
/// at once, and the assertion makes sure of it. All other questions get the answer of the
/// original: the last line is its body.
///
/// The reader asks for `true` first whenever it begins a value, then for `false`, a quote and
/// the two brackets, so a quote after `false` is one that would open a value. It stops when a
/// comma is missing; the panic makes sure of that too, and tells the solver.
pub fn strip_settled<P: Pattern>(text: &str, token: P) -> Option<&str> {
    let first = first_byte(&token);
    let last = LAST.swap(first, Relaxed);
    if last == b',' && BEGUN.load(Relaxed) >= NO_COMMA.load(Relaxed) {
        panic!("the reader went on without its comma");
    }
    if first == b't' {
        BEGUN.fetch_add(1, Relaxed);
    }
    let begun = BEGUN.load(Relaxed);
    let opens = matches!(first, b'[' | b'{') || first == b'"' && last == b'f';
    let settled = first == b',' && begun >= NO_COMMA.load(Relaxed)
        || matches!(first, b't' | b'f') && begun >= NO_WORD.load(Relaxed)
        || opens && begun >= NO_OPENER.load(Relaxed);
    if settled {
        assert!(!token.is_prefix_of(text));
        return None;
    }
    token.strip_prefix_of(text)
}

/// Compares both stand-ins with `str::strip_prefix` for one token, wherever they answer.
fn tokens_agree<P: Pattern + Copy>(text: &str, token: P) {
    let theirs = text.strip_prefix(token);
    let agrees = |ours: Option<&str>| match (ours, theirs) {
        (None, None) => true,
        (Some(ours), Some(theirs)) => is_same(ours, theirs),
        _ => false,
    };
    // With no such token here, everything may be settled; otherwise nothing.
    let settled = if theirs.is_none() { 0 } else { usize::MAX };
    settle(settled, settled, settled);
    assert!(agrees(strip_settled(text, token)));
    if theirs.is_none() || !matches!(first_byte(&token), b'"' | b'[' | b'{') {
        assert!(agrees(strip_from_flat(text, token)));
    }
}

/// Compares them for every token that the reader asks for.
fn all_tokens_agree(text: &str) {
    tokens_agree(text, "true");
    tokens_agree(text, "false");
    tokens_agree(text, "\"");
    tokens_agree(text, "[");
    tokens_agree(text, "]");
    tokens_agree(text, "{");
    tokens_agree(text, "}");
    tokens_agree(text, ",");
    tokens_agree(text, ":");
    tokens_agree(text, "\\");
    tokens_agree(text, 'u');
}

/// `strip_from_flat` and `strip_settled` give the answers of `str::strip_prefix`. Bound: every
/// text of 0 to 8 bytes and every token that the reader asks for.
#[kani::proof]
#[kani::unwind(10)]
fn settled_answers_are_those_of_std() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    all_tokens_agree(text_at_start(any_part(&bytes)));
}

/// `is_boundary` and `strip_from_flat` give the answers of their originals for the longer texts too
/// with which the harnesses of 16 and 17 digits use them. Bound: every ASCII text of 16 and of
/// 17 characters, every position.
#[kani::proof]
#[kani::unwind(19)]
fn longer_texts_are_read_as_by_std() {
    let mut text = [Char::Null; 17];
    let mut at = 0;
    while at < 17 {
        text[at] = Char::from_u8(kani::any()).unwrap_or(Char::Null);
        at += 1;
    }
    let text = if kani::any() { &text[..16] } else { &text };
    let text = text.as_str();
    let at: usize = kani::any();
    assert!(is_boundary(text, at) == text.is_char_boundary(at));
    all_tokens_agree(text);
}

// ---- Characters, where all are ASCII

/// Stands in for `Chars::next` where the next character is ASCII, and fails where it is not.
pub fn next_ascii<'a>(chars: &mut Chars<'a>) -> Option<char>
where
    'a: 'a,
{
    let text = chars.as_str();
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let first = bytes[0];
    assert!(first.is_ascii());
    *chars = text[1..].chars();
    Some(first as char)
}

/// Stands in for `String::push` where the character is ASCII, and fails where it is not.
pub fn push_ascii(text: &mut String, new: char) {
    let Some(new) = new.as_ascii() else {
        panic!("not ASCII")
    };
    text.push_str(new.as_str());
}

/// `next_ascii` and `push_ascii` do what their originals do. Bound: every text of 0 to 8 bytes
/// that starts with an ASCII character, and every ASCII character after a text of two bytes.
#[kani::proof]
#[kani::unwind(10)]
fn ascii_is_read_and_written_as_by_std() {
    let bytes: [u8; MAX_TEXT] = kani::any();
    let text = text_at_start(any_part(&bytes));
    if text.is_empty() || text.as_bytes()[0].is_ascii() {
        let (mut ours, mut theirs) = (text.chars(), text.chars());
        assert!(next_ascii(&mut ours) == theirs.next());
        assert!(is_same(ours.as_str(), theirs.as_str()));
    }
    let new: char = kani::any();
    if new.is_ascii() {
        let (mut ours, mut theirs) = (String::from("ab"), String::from("ab"));
        push_ascii(&mut ours, new);
        theirs.push(new);
        assert!(same(ours.as_bytes(), theirs.as_bytes()));
    }
}
