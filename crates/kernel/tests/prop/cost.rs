//! What the kernel spends on its largest inputs. Each number is the best of a few runs, as other programs run too, and
//! each test compares two of them, so that the speed of the machine does not matter.

use std::time::{Duration, Instant};

use register_kernel::canonical::{EncodeError, Limits, Value, encode_with};
use register_kernel::redact::{AssembleError, Assembler, Span, replace};

use crate::support::Rng;

const MIB: usize = 1 << 20;

/// The shortest time that `work` takes in `runs` runs.
fn best_of(runs: usize, mut work: impl FnMut()) -> Duration {
    let time = |_| {
        let start = Instant::now();
        work();
        start.elapsed()
    };
    (0..runs).map(time).min().unwrap()
}

/// Every character takes six bytes when it is escaped.
fn controls() -> String {
    "\u{1}".repeat(4 * MIB)
}

fn limits(max_bytes: usize) -> Limits {
    let max_depth = Limits::DEFAULT.max_depth;
    Limits {
        max_bytes,
        max_depth,
    }
}

/// To refuse a string is far less work than to write it, so the writer cannot have written it first.
fn is_refused_early(refused: Duration, written: Duration) {
    println!("refused in {refused:?}, written in {written:?}");
    assert!(
        refused * 8 < written,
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
        assert!(size > 24 * MIB);
        let refused = best_of(5, || {
            let answer = encode_with(&value, limits(16));
            assert!(answer == Err(EncodeError::TooLarge));
        });
        let written = best_of(3, || {
            assert!(encode_with(&value, limits(size)).is_ok());
        });
        is_refused_early(refused, written);
    }
}

// REQ-STORE-005
#[test]
fn a_json_string_over_the_limit_is_not_written_first() {
    let piece = replace(&controls(), &[]).unwrap();
    let refused = best_of(5, || {
        let answer = Assembler::new(16).json_string(&piece);
        assert_eq!(answer, Err(AssembleError::TooLarge));
    });
    let written = best_of(3, || {
        assert_eq!(Assembler::new(usize::MAX).json_string(&piece), Ok(()));
    });
    is_refused_early(refused, written);
}

/// How long `replace` takes for a text of `len` bytes with a span on every other byte, in shuffled order.
fn replacing(len: usize) -> Duration {
    let text = "a".repeat(len);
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
    best_of(3, || {
        let redacted = replace(&text, &spans).unwrap();
        assert_eq!(usize::try_from(redacted.count()), Ok(len / 2));
    })
}

// REQ-REDACT-001, REQ-VER-002
#[test]
fn k4_replacement_takes_one_pass_after_sorting() {
    let (small, large) = (replacing(MIB), replacing(8 * MIB));
    println!("1 MiB in {small:?}, 8 MiB in {large:?}");
    // Eight times the text, and a little more for the sorting. Work that grows with the square takes 64 times as long.
    assert!(large < small * 16, "1 MiB in {small:?}, 8 MiB in {large:?}");
}
