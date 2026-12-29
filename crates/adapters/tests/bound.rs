//! What `--since` takes.

mod support;

use register_adapters::{Moment, NoBound, bound};
use register_core::ids::Time;
use register_core::scan::Bound;
use support::{check, ensure};

fn from(seconds: u64) -> Result<Bound, NoBound> {
    Ok(Bound::From(Time::new(seconds).unwrap()))
}

// REQ-CAPTURE-007 (ARCHITECTURE section 5.10): a day from 00:00 UTC, a time with any offset, or `all`.
#[test]
fn a_bound_has_one_of_three_forms() {
    for (text, expected) in [
        ("all", Ok(Bound::All)),
        ("1970-01-01", from(0)),
        ("2026-12-01", from(1_796_083_200)),
        ("2024-02-29", from(1_709_164_800)),
        ("2026-12-01T00:00:00Z", from(1_796_083_200)),
        ("2026-12-01T00:00:01z", from(1_796_083_201)),
        ("2026-12-01T09:30:00+01:00", from(1_796_113_800)),
        ("2026-11-30t19:00:00-05:00", from(1_796_083_200)),
        // The whole second counts.
        ("2026-12-01T00:00:00.999Z", from(1_796_083_200)),
        ("5138-11-16T09:46:39Z", from(99_999_999_999)),
        // The first second that no record can hold.
        ("5138-11-16T09:46:40Z", Err(NoBound)),
        ("9999-12-31", Err(NoBound)),
        ("1969-12-31", Err(NoBound)),
    ] {
        assert_eq!(bound(text), expected, "{text}");
    }
    for text in [
        "",
        " ",
        "ALL",
        "all ",
        "allT00:00:00Z",
        "yesterday",
        "2 weeks ago",
        "1796083200",
        "@1796083200",
        "2026-12",
        "2026-12-1",
        "2026-12-00",
        "2026-12-32",
        "2026-13-01",
        "2026-02-29",
        "26-12-01",
        "20261201",
        "2026/12/01",
        "01.12.2026",
        " 2026-12-01",
        "2026-12-01 ",
        "2026-12-01\n",
        "2026-12-01Z",
        "2026-12-01T",
        "2026-12-01 09:30:00Z",
        "2026-12-01T09:30",
        "2026-12-01T09:30:00",
        "2026-12-01T24:00:00Z",
        "2026-12-01T09:30:00+0100",
        "2026-12-01T00:00:00ZT00:00:00Z",
        "２０２６-12-01",
        "2026-12-01\0",
    ] {
        assert_eq!(bound(text), Err(NoBound), "{text:?}");
    }
}

// REQ-INST-005: the error names the three forms, and each example in it is one.
#[test]
fn the_error_names_the_three_forms() {
    let words = NoBound.to_string();
    for example in ["2026-12-01", "2026-12-01T09:30:00+01:00", "all"] {
        assert!(words.contains(example));
        assert!(bound(example).is_ok());
    }
}

// REQ-CAPTURE-007, REQ-NFR-008: every time that is written as RFC 3339 is its bound, and its day alone is the start of that day. Nothing
// else that is near it makes the reader panic.
#[test]
fn a_time_and_its_day_are_bounds() {
    check(4000, 8, |rng, size| {
        let seconds = rng.next() % 100_000_000_000;
        let text = Moment::from_seconds(seconds).unwrap().to_rfc3339();
        let day = seconds - seconds % 86_400;
        ensure(bound(&text) == from(seconds), "the time is another one")?;
        ensure(bound(&text[..10]) == from(day), "the day is another one")?;
        let mut bytes = text.into_bytes();
        for _ in 0..size {
            let place = rng.below(bytes.len());
            bytes[place] = *rng.pick(b"0123456789-:+TZ. al\xc3");
        }
        let _ = bound(&String::from_utf8_lossy(&bytes));
        Ok(())
    });
}
