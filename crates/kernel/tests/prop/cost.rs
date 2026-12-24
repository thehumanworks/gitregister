//! What the kernel spends on an input, as a comparison of two times, so that the speed of the machine does not matter.
//!
//! These tests must also hold on a busy machine. Other programs only ever add time, so each time is the best of several
//! runs. A run takes a few milliseconds at most, so that most runs end before the system gives the processor to
//! another program. And each bound is far both from what the right work takes and from what the wrong work takes.

use std::time::{Duration, Instant};

use register_kernel::canonical::{EncodeError, Limits, Value, encode_with};
use register_kernel::redact::{AssembleError, Assembler, Span, replace};

use crate::support::Rng;

const KIB: usize = 1 << 10;

/// How often each of two works runs.
const ROUNDS: usize = 10;

/// The shortest time of each work. They take turns, so that a busy moment does not fall on all runs of one of them.
fn best_of_each(mut one: impl FnMut(), mut other: impl FnMut()) -> (Duration, Duration) {
    let time = |work: &mut dyn FnMut()| {
        let start = Instant::now();
        work();
        start.elapsed()
    };
    let mut best = (Duration::MAX, Duration::MAX);
    for _ in 0..ROUNDS {
        best.0 = best.0.min(time(&mut one));
        best.1 = best.1.min(time(&mut other));
    }
    best
}

/// Every character takes six bytes when it is escaped.
fn controls() -> String {
    "\u{1}".repeat(256 * KIB)
}

fn limits(max_bytes: usize) -> Limits {
    let max_depth = Limits::DEFAULT.max_depth;
    Limits {
        max_bytes,
        max_depth,
    }
}

/// To refuse a string is far less work than to write it, so the writer cannot have written it first.
///
/// To refuse it early takes less than a 400th of the time; to write it first takes all of it.
fn is_refused_early((refused, written): (Duration, Duration)) {
    println!("refused in {refused:?}, written in {written:?}");
    assert!(
        refused * 16 < written,
        "refused in {refused:?}, written in {written:?}"
    );
}

// REQ-STORE-005, REQ-NFR-008
#[test]
fn a_value_over_the_limit_is_not_written_first() {
    let text = Value::Str(controls());
    let key = Value::Object([(controls(), Value::Int(1))].into());
    for value in [text, key] {
        let size = encode_with(&value, limits(usize::MAX)).unwrap().len();
        assert!(size > 6 * controls().len());
        let refuse = || {
            let answer = encode_with(&value, limits(16));
            assert!(answer == Err(EncodeError::TooLarge));
        };
        let write = || assert!(encode_with(&value, limits(size)).is_ok());
        is_refused_early(best_of_each(refuse, write));
    }
}

// REQ-STORE-005
#[test]
fn a_json_string_over_the_limit_is_not_written_first() {
    let piece = replace(&controls(), &[]).unwrap();
    let refuse = || {
        let answer = Assembler::new(16).json_string(&piece);
        assert_eq!(answer, Err(AssembleError::TooLarge));
    };
    let write = || assert_eq!(Assembler::new(usize::MAX).json_string(&piece), Ok(()));
    is_refused_early(best_of_each(refuse, write));
}

/// A span on every other byte of a text of `len` bytes, in shuffled order.
fn every_other_byte(len: usize) -> Vec<Span<'static>> {
    let span = |start| Span {
        start,
        end: start + 1,
        kind: "k",
    };
    let mut spans: Vec<Span<'_>> = (0..len).step_by(2).map(span).collect();
    let rng = &mut Rng::new(1);
    for at in (1..spans.len()).rev() {
        spans.swap(at, rng.below(at + 1));
    }
    spans
}

// REQ-REDACT-001, REQ-VER-002
#[test]
fn k4_replacement_takes_one_pass_after_sorting() {
    let replacing = |len: usize| {
        let (text, spans) = ("a".repeat(len), every_other_byte(len));
        move || {
            let redacted = replace(&text, &spans).unwrap();
            assert_eq!(usize::try_from(redacted.count()), Ok(len / 2));
        }
    };
    let (small, large) = best_of_each(replacing(KIB), replacing(128 * KIB));
    println!("1 KiB in {small:?}, 128 KiB in {large:?}");
    // One pass over 128 times the text takes 100 to 200 times as long, sorting included. Work that grows with the square
    // takes about 16,000 times as long.
    assert!(
        large < small * 1_536,
        "1 KiB in {small:?}, 128 KiB in {large:?}"
    );
}
