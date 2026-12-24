//! K6: the names of temporary refs (ARCHITECTURE §5.1). Their grammar is the one in the comments of
//! `names::temp_ref`: `refs/register/tmp/<nanoseconds>-<process>-<number>/<of>`, where `<of>` is
//! `ledger` or a session ID.
//!
//! The three numbers are decimal: digits, at least one, and no zero before another digit. This is
//! written here a second time, as `number_in`.
//!
//! - The builder gets any three numbers. Their digits come from `to_string` of std, and there the
//!   solver does not get through a long number: for each division by 10,000 it would have to show
//!   that no other quotient fits. So a stand-in gives any digits, and the builder has to put those
//!   of each number where they belong. Harnesses of their own show that std writes a number of up
//!   to eight digits with the digits from which `number_in` reads it.
//! - The parser is checked in the two steps that `k6_names` explains: whatever parts it gets, it
//!   accepts exactly those that are three numbers and `ledger` or a session ID, and gives back
//!   what they stand for.
//!
//! Together: digits have no `-` and no `/`, so the parser cuts a built name where the builder joined
//! it, and gives back its parts. And a name that the parser accepts is the one that the builder
//! gives for these parts, because without a zero in front a number has only one text. For numbers
//! of more than eight digits both rest on std writing them right, which the property tests of the
//! kernel try with numbers of every length.

use std::cell::Cell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use core::ascii::Char;
use core::str::pattern::{Pattern, Utf8Pattern};

use register_kernel::names::{TempRef, parse_temp_ref, temp_ref};

use crate::k6_names::{Built, DIGITS, SHORT, an_id, any_text, is, is_hex, part_up_to, stands};
use crate::stand_ins::is_same;

/// What the name of every temporary ref begins with.
const PREFIX: &str = "refs/register/tmp/";

/// The number that `text` is in decimal, if that is how a name has it: digits only, at least one,
/// no zero before another digit, and the number at most `max`.
fn number_in(text: &[u8], max: u64) -> Option<u64> {
    let mut right = !text.is_empty() && (text.len() == 1 || text[0] != b'0');
    let mut number: u64 = 0;
    let mut at = 0;
    while at < text.len() {
        let digit = text[at];
        let (tens, too_large) = number.overflowing_mul(10);
        let (sum, still_too_large) = tens.overflowing_add(u64::from(digit & 0x0f));
        right &= digit.is_ascii_digit() && !too_large && !still_too_large;
        number = sum;
        at += 1;
    }
    if right && number <= max {
        Some(number)
    } else {
        None
    }
}

/// The same for a process and for a number, which are at most 2^32 - 1.
fn small_number_in(text: &[u8]) -> Option<u64> {
    number_in(text, u64::from(u32::MAX))
}

// ---- The builder

/// Any `LEN` digits.
fn any_digits<const LEN: usize>() -> [Char; LEN] {
    let mut digits = [Char::Digit0; LEN];
    let mut at = 0;
    while at < LEN {
        digits[at] = Char::digit(kani::any()).unwrap_or(Char::Digit0);
        at += 1;
    }
    digits
}

/// Any 1 to `MAX` digits that stay for the whole run.
fn digits_up_to<const MAX: usize>() -> &'static str {
    let digits: &'static [Char; MAX] = Box::leak(Box::new(any_digits::<MAX>()));
    let len: usize = kani::any();
    if 1 <= len && len < MAX {
        digits[..len].as_str()
    } else {
        digits.as_str()
    }
}

/// The numbers that the builder gets, each with the digits that std is to write for it.
#[derive(Clone, Copy)]
struct Numbers {
    nanoseconds: (u64, &'static str),
    process: (u32, &'static str),
    number: (u32, &'static str),
}

thread_local! {
    static NUMBERS: Cell<Numbers> = const {
        Cell::new(Numbers { nanoseconds: (0, ""), process: (0, ""), number: (0, "") })
    };
}

/// How many processes and numbers were written.
static WRITTEN: AtomicUsize = AtomicUsize::new(0);

/// Stands in for `u64::_fmt`, the part of `to_string` that finds the digits. It gives any answer:
/// digits that the harness chose, whatever the number is. Fails when it is asked about another
/// number than the nanoseconds.
fn long_digits<'a>(number: u64, _: &'a mut [MaybeUninit<u8>]) -> &'a str {
    let (nanoseconds, digits) = NUMBERS.get().nanoseconds;
    assert!(number == nanoseconds);
    digits
}

/// The same for `u32::_fmt`, which has to be asked about the process first and then about the
/// number.
fn short_digits<'a>(number: u32, _: &'a mut [MaybeUninit<u8>]) -> &'a str {
    let numbers = NUMBERS.get();
    let (next, digits) = match WRITTEN.fetch_add(1, Relaxed) {
        0 => numbers.process,
        1 => numbers.number,
        _ => panic!("a name has one process and one number"),
    };
    assert!(number == next);
    digits
}

/// Checks `temp_ref` for any three numbers, with any digits that they can have: 2^64 - 1 has 20 of
/// them and 2^32 - 1 has 10.
fn builds(session: Option<&str>) {
    let (nanoseconds, n) = (kani::any(), digits_up_to::<20>());
    let (process, p) = (kani::any(), digits_up_to::<10>());
    let (number, m) = (kani::any(), digits_up_to::<10>());
    NUMBERS.set(Numbers {
        nanoseconds: (nanoseconds, n),
        process: (process, p),
        number: (number, m),
    });
    let name = temp_ref(TempRef {
        nanoseconds,
        process,
        number,
        session,
    });
    let of = session.unwrap_or("ledger");
    assert!(name.is_some() == (session.is_none() || is_hex(of.as_bytes(), 64)));
    if let Some(name) = name {
        let name = Built::new(&name).then(PREFIX).then(n).then("-");
        let name = name.then(p).then("-").then(m).then("/");
        assert!(name.then(of).is_right());
    }
}

/// `temp_ref` gives `refs/register/tmp/<nanoseconds>-<process>-<number>/ledger` where there is no
/// session. Bound: every value of the three numbers, and for each any digits, 1 to 20 of them for
/// the first and 1 to 10 for the others, all lengths at once.
#[kani::proof]
#[kani::unwind(22)]
#[kani::stub(u64::_fmt, long_digits)]
#[kani::stub(u32::_fmt, short_digits)]
fn a_temp_ref_of_the_ledger_is_built_as_stated() {
    builds(None);
}

/// For a session, the session ID stands in the place of `ledger`, and there is no name for text that
/// is no session ID. Bound: the numbers as above with every text of 64 characters that `an_id`
/// gives, and one fixed name each with 0, 40, 63 and 65 digits.
#[kani::proof]
#[kani::unwind(66)]
#[kani::stub(u64::_fmt, long_digits)]
#[kani::stub(u32::_fmt, short_digits)]
fn a_temp_ref_of_a_session_is_built_as_stated() {
    match kani::any() {
        0 => has_no_name(""),
        1 => has_no_name(SHORT),
        2 => has_no_name(&DIGITS[..63]),
        3 => has_no_name(DIGITS),
        _ => builds(Some(an_id::<64>().as_str())),
    }
}

/// Checks that `temp_ref` gives no name for this text in the place of a session ID.
fn has_no_name(session: &str) {
    // The numbers that `NUMBERS` starts with.
    let name = temp_ref(TempRef {
        nanoseconds: 0,
        process: 0,
        number: 0,
        session: Some(session),
    });
    assert!(name.is_none());
}

/// Checks that std writes `number` with these digits and nothing else.
fn is_written<T: ToString>(number: T, digits: &[u8]) {
    let text = number.to_string();
    assert!(text.len() == digits.len() && stands(text.as_bytes(), 0, digits));
}

/// Checks that std writes every `u64` of `LEN` digits with those from which `number_in` reads it.
fn writes_long<const LEN: usize>() {
    let digits = any_digits::<LEN>();
    let digits = digits.as_str().as_bytes();
    // There is no number where a zero stands before another digit.
    if let Some(number) = number_in(digits, u64::MAX) {
        is_written(number, digits);
    }
}

/// The same for every `u32`.
fn writes_short<const LEN: usize>() {
    let digits = any_digits::<LEN>();
    let digits = digits.as_str().as_bytes();
    if let Some(number) = small_number_in(digits) {
        is_written(number as u32, digits);
    }
}

/// `to_string` writes a `u64` with the digits from which `number_in` reads it, and so a `u32`.
/// Bound: every number of 1 to 6 digits, one length after the other.
///
/// This and the next three harnesses check the originals of `long_digits` and `short_digits`. Std
/// writes four digits in each round of a loop, and then the 0 to 3 that are left. With up to 6
/// digits the loop makes one round or none.
#[kani::proof]
#[kani::unwind(8)]
fn a_number_is_written_as_it_is_read() {
    writes_long::<1>();
    writes_long::<2>();
    writes_long::<3>();
    writes_long::<4>();
    writes_long::<5>();
    writes_long::<6>();
    writes_short::<1>();
    writes_short::<2>();
    writes_short::<3>();
    writes_short::<4>();
    writes_short::<5>();
    writes_short::<6>();
}

/// The same for every number of 7 digits: one round, and the most digits that can be left.
#[kani::proof]
#[kani::unwind(9)]
fn a_number_of_seven_digits_is_written_as_it_is_read() {
    writes_long::<7>();
    writes_short::<7>();
}

/// The same for every `u64` of 8 digits, the first ones for which the loop makes a second round.
/// Longer ones take up to five, each depending only on what the last one left. At 9 digits a `u64`
/// took six minutes and a `u32` more than ten. The 19 of today's nanoseconds are out of reach.
#[kani::proof]
#[kani::unwind(10)]
#[kani::solver(kissat)]
fn a_long_number_of_eight_digits_is_written_as_it_is_read() {
    writes_long::<8>();
}

/// The same for every `u32` of 8 digits.
#[kani::proof]
#[kani::unwind(10)]
#[kani::solver(kissat)]
fn a_short_number_of_eight_digits_is_written_as_it_is_read() {
    writes_short::<8>();
}

// ---- The parser

/// One cut that the parser has to make: of which text, at which delimiter, and what it gets.
#[derive(Clone, Copy)]
struct Cut {
    text: &'static str,
    delimiter: char,
    parts: Option<(&'static str, &'static str)>,
}

const NO_CUT: Cut = Cut {
    text: "",
    delimiter: '/',
    parts: None,
};

thread_local! {
    static CUTS: Cell<[Cut; 3]> = const { Cell::new([NO_CUT; 3]) };
}

/// How many cuts were made.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// Stands in for `str::split_once`. It gives any answer: the parts that the harness chose, whatever
/// the text is. Fails unless it is asked for the cuts of `CUTS`, in this order and no others. That
/// std cuts at the first delimiter is shown by `a_text_is_cut_at_the_first_delimiter`.
fn cut_as_told<P: Pattern>(text: &str, delimiter: P) -> Option<(&str, &str)> {
    let made = MADE.fetch_add(1, Relaxed);
    assert!(made < 3);
    let cut = CUTS.get()[made];
    let at_delimiter = matches!(
        delimiter.as_utf8_pattern(),
        Some(Utf8Pattern::CharPattern(delimiter)) if delimiter == cut.delimiter
    );
    assert!(at_delimiter && is_same(text, cut.text));
    cut.parts
}

/// The texts of a harness, each any ASCII text of 0 to 176 characters: the name, and what is left
/// between two cuts. The parser hands what is left on to the next cut and may do nothing else with
/// it, so it can be any text, whatever the parts are.
fn texts() -> [&'static str; 3] {
    [any_text(), any_text(), any_text()]
}

/// Checks `parse_temp_ref` for a name of which the text after the prefix is cut into these parts.
/// Only the first `found` cuts find their delimiter; when it is all three, no part is missing.
fn reads(
    [name, run, rest]: [&'static str; 3],
    [nanoseconds, process, number, of]: [&'static str; 4],
    found: usize,
) {
    let began = stands(name.as_bytes(), 0, PREFIX.as_bytes());
    let after = if began { &name[PREFIX.len()..] } else { "" };
    let cut = |at, text, delimiter, parts| Cut {
        text,
        delimiter,
        parts: if at < found { Some(parts) } else { None },
    };
    CUTS.set([
        cut(0, after, '/', (run, of)),
        cut(1, run, '-', (nanoseconds, rest)),
        cut(2, rest, '-', (process, number)),
    ]);
    let read = parse_temp_ref(name);

    let n = number_in(nanoseconds.as_bytes(), u64::MAX);
    let p = small_number_in(process.as_bytes());
    let m = small_number_in(number.as_bytes());
    let (ledger, session) = (is(of, b"ledger"), is_hex(of.as_bytes(), 64));
    let numbers = n.is_some() && p.is_some() && m.is_some();
    let valid = began && found == 3 && numbers && (ledger || session);
    let right = match read {
        Some(read) => {
            valid
                && Some(read.nanoseconds) == n
                && Some(u64::from(read.process)) == p
                && Some(u64::from(read.number)) == m
                && match read.session {
                    Some(id) => session && is_same(id, of),
                    None => ledger,
                }
        }
        None => !valid,
    };
    assert!(right);
}

/// `parse_temp_ref` reads each of the three numbers exactly when it is decimal, has no zero before
/// another digit and is not too large, and gives it back. Bound: every ASCII name of 0 to 176
/// characters, and after the prefix any ASCII text of 0 to 21 characters for the nanoseconds and any
/// of 0 to 11 for the process and for the number, all at once: one character more than the largest
/// number has. The last part is `ledger`.
#[kani::proof]
#[kani::unwind(22)]
#[kani::stub(str::split_once, cut_as_told)]
fn the_numbers_of_a_temp_ref_are_read_as_built() {
    let (nanoseconds, process, number) =
        (part_up_to::<21>(), part_up_to::<11>(), part_up_to::<11>());
    reads(texts(), [nanoseconds, process, number, "ledger"], 3);
}

/// `parse_temp_ref` takes `ledger` and a session ID after the numbers and nothing else, tells them
/// apart, and gives back the session ID. Bound: every ASCII name of 0 to 176 characters, and after
/// the prefix three fixed numbers and any ASCII text of 0 to 65 characters, or fewer parts than a
/// name has.
#[kani::proof]
#[kani::unwind(67)]
#[kani::stub(str::split_once, cut_as_told)]
fn a_temp_ref_is_read_as_built() {
    let texts = texts();
    match kani::any() {
        0 => reads(texts, ["1", "2", "3", "ledger"], 0),
        1 => reads(texts, ["1", "2", "3", "ledger"], 1),
        2 => reads(texts, ["1", "2", "3", "ledger"], 2),
        _ => reads(texts, ["1", "2", "3", part_up_to::<65>()], 3),
    }
}
