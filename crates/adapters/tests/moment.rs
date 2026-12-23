//! Times: a table of the forms at every boundary, every day of the calendar, and a second reader that counts days
//! in a loop.

mod support;

use register_adapters::Moment;
use support::{check, ensure};

/// 9999-12-31T23:59:59Z.
const LAST: u64 = 253_402_300_799;

/// Seconds and milliseconds.
type Parts = (u64, Option<u16>);

fn read(text: &str) -> Option<Parts> {
    Moment::parse(text).map(|moment| (moment.seconds(), moment.millis()))
}

// REQ-CAPTURE-003
#[test]
fn a_time_is_read_strictly() {
    let whole = |seconds: u64| Some((seconds, None));
    let split = |seconds: u64, millis: u16| Some((seconds, Some(millis)));
    let cases: &[(&str, Option<Parts>)] = &[
        ("1970-01-01T00:00:00Z", whole(0)),
        ("1970-01-01T00:00:01Z", whole(1)),
        ("1970-01-01T00:01:00Z", whole(60)),
        ("1970-01-01T01:00:00Z", whole(3600)),
        ("1970-01-01T23:59:59Z", whole(86_399)),
        ("1970-01-02T00:00:00Z", whole(86_400)),
        // From section 5.8 of RFC 3339.
        ("1985-04-12T23:20:50.52Z", split(482_196_050, 520)),
        ("1996-12-19T16:39:57-08:00", whole(851_042_397)),
        ("1990-12-31T23:59:60Z", whole(662_688_000)),
        ("1990-12-31T15:59:60-08:00", whole(662_688_000)),
        ("2026-09-29t17:38:18z", whole(1_790_703_498)),
        ("9999-12-31T23:59:59Z", whole(LAST)),
        ("9999-12-31T23:59:59.999Z", split(LAST, 999)),
        // One second later, in three ways.
        ("9999-12-31T23:59:60Z", None),
        ("9999-12-31T22:59:60-01:00", None),
        ("10000-01-01T00:00:00Z", None),
        ("9999-12-31T23:59:59-00:01", None),
        ("9999-12-31T23:59:59+00:01", whole(LAST - 60)),
        // The first second, and the one before.
        ("1970-01-01T00:59:59+01:00", None),
        ("1970-01-01T01:00:00+01:00", whole(0)),
        ("1969-12-31T23:00:00-01:00", whole(0)),
        ("1969-12-31T22:59:59-01:00", None),
        ("1969-12-31T23:59:59Z", None),
        ("1969-12-31T23:59:59.999Z", None),
        ("1968-12-31T23:59:59-23:59", None),
        ("0000-01-01T00:00:00Z", None),
        // Months and days.
        ("2026-00-01T00:00:00Z", None),
        ("2026-13-01T00:00:00Z", None),
        ("2026-01-00T00:00:00Z", None),
        ("2026-01-31T00:00:00Z", whole(1_769_817_600)),
        ("2026-01-32T00:00:00Z", None),
        ("2026-04-30T00:00:00Z", whole(1_777_507_200)),
        ("2026-04-31T00:00:00Z", None),
        ("2026-02-28T00:00:00Z", whole(1_772_236_800)),
        ("2026-02-29T00:00:00Z", None),
        ("2024-02-29T00:00:00Z", whole(1_709_164_800)),
        ("2024-02-30T00:00:00Z", None),
        ("2000-02-29T00:00:00Z", whole(951_782_400)),
        ("2100-02-29T00:00:00Z", None),
        // Hours, minutes, seconds.
        ("1970-01-01T24:00:00Z", None),
        ("1970-01-01T00:60:00Z", None),
        ("1970-01-01T00:00:60Z", None),
        ("1970-01-01T23:58:60Z", None),
        ("1970-01-01T22:59:60Z", None),
        ("1970-01-01T23:59:61Z", None),
        // The leap second is at 23:59 in UTC, whatever the local time is.
        ("1970-01-02T23:59:60+01:00", None),
        ("1970-01-02T00:59:60+01:00", whole(86_400)),
        ("1970-01-01T23:59:60.25Z", split(86_400, 250)),
        // Fractions: three digits are kept, and not rounded.
        ("1970-01-01T00:00:00.0Z", split(0, 0)),
        ("1970-01-01T00:00:00.6Z", split(0, 600)),
        ("1970-01-01T00:00:00.06Z", split(0, 60)),
        ("1970-01-01T00:00:00.006Z", split(0, 6)),
        (
            "1970-01-01T00:00:00.0069999999999999999999999Z",
            split(0, 6),
        ),
        ("1970-01-01T00:00:00.999999Z", split(0, 999)),
        ("1970-01-01T00:00:00.Z", None),
        ("1970-01-01T00:00:00,5Z", None),
        ("1970-01-01T00:00:00.5", None),
        // Offsets.
        ("1970-01-01T00:00:00+00:00", whole(0)),
        ("1970-01-01T00:00:00-00:00", whole(0)),
        ("1970-01-01T00:00:00-23:59", whole(86_340)),
        ("1970-01-01T00:00:00-24:00", None),
        ("1970-01-01T00:00:00-01:60", None),
        ("1970-01-01T00:00:00-0100", None),
        ("1970-01-01T00:00:00-01", None),
        ("1970-01-01T00:00:00-1:00", None),
        ("1970-01-01T00:00:00\u{2212}01:00", None),
        ("1970-01-01T00:00:00", None),
        ("1970-01-01T00:00:00ZZ", None),
        ("1970-01-01T00:00:00Z ", None),
        (" 1970-01-01T00:00:00Z", None),
        // Everything else that ISO 8601 allows and RFC 3339 does not.
        ("1970-01-01 00:00:00Z", None),
        ("1970-01-01_00:00:00Z", None),
        ("1970-01-01T00:00Z", None),
        ("1970-01-01T000000Z", None),
        ("19700101T000000Z", None),
        ("1970-001T00:00:00Z", None),
        ("1970-01-01", None),
        ("+1970-01-01T00:00:00Z", None),
        ("+197-01-01T00:00:00Z", None),
        ("1970-+1-01T00:00:00Z", None),
        ("70-01-01T00:00:00Z", None),
        ("1970/01/01T00:00:00Z", None),
        ("1970-01-01T00.00.00Z", None),
        ("١٩٧٠-01-01T00:00:00Z", None),
        ("0", None),
        ("", None),
    ];
    for (row, (text, expected)) in cases.iter().enumerate() {
        assert_eq!(read(text), *expected, "row {row}");
    }
}

#[test]
fn seconds_end_with_the_year_9999() {
    let read = |seconds| Moment::from_seconds(seconds).map(|moment| moment.seconds());
    assert_eq!(read(0), Some(0));
    assert_eq!(read(LAST), Some(LAST));
    assert_eq!(read(LAST + 1), None);
    assert_eq!(read(u64::MAX), None);
}

#[test]
fn milliseconds_end_with_the_year_9999() {
    let read = |millis| {
        let moment = Moment::from_millis(millis)?;
        Some((moment.seconds(), moment.millis()))
    };
    assert_eq!(read(0), Some((0, Some(0))));
    assert_eq!(read(1_793_692_801_009), Some((1_793_692_801, Some(9))));
    assert_eq!(read(LAST * 1000 + 999), Some((LAST, Some(999))));
    assert_eq!(read(LAST * 1000 + 1000), None);
    assert_eq!(read(u64::MAX), None);
}

#[test]
fn a_record_holds_times_up_to_its_own_limit() {
    let time = |seconds| {
        let time = Moment::from_seconds(seconds).unwrap().time();
        time.map(|time| time.seconds())
    };
    assert_eq!(time(1_790_703_498), Some(1_790_703_498));
    assert_eq!(time(99_999_999_999), Some(99_999_999_999));
    assert_eq!(time(100_000_000_000), None);
    let split = Moment::parse("1970-01-01T00:00:01.999Z").unwrap();
    assert_eq!(split.time().map(|time| time.seconds()), Some(1));
}

#[test]
fn a_time_is_written_in_utc_with_the_milliseconds_it_came_with() {
    for (text, expected) in [
        ("2026-09-29T17:38:18Z", "2026-09-29T17:38:18Z"),
        ("2026-09-29T17:38:18.0Z", "2026-09-29T17:38:18.000Z"),
        ("2026-09-29T17:38:18.655Z", "2026-09-29T17:38:18.655Z"),
        ("2026-09-29T17:38:18.0559Z", "2026-09-29T17:38:18.055Z"),
        ("2026-09-29T01:02:03+05:30", "2026-09-28T19:32:03Z"),
        ("2016-12-31T23:59:60Z", "2017-01-01T00:00:00Z"),
    ] {
        assert_eq!(Moment::parse(text).unwrap().to_rfc3339(), expected);
    }
}

fn is_leap(year: u64) -> bool {
    year.is_multiple_of(400) || year.is_multiple_of(4) && !year.is_multiple_of(100)
}

fn days_in_month(year: u64, month: u64) -> u64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Goes through the calendar from its first day to its last.
#[test]
fn every_day_from_1970_to_9999_is_read_and_written() {
    let mut days = 0;
    for year in 1970..=9999 {
        for month in 1..=12 {
            for day in 1..=31 {
                let text = format!("{year}-{month:02}-{day:02}T00:00:00Z");
                if day > days_in_month(year, month) {
                    assert_eq!(read(&text), None, "{text}");
                    continue;
                }
                assert_eq!(read(&text), Some((days * 86_400, None)), "{text}");
                let moment = Moment::from_seconds(days * 86_400).unwrap();
                assert_eq!(moment.to_rfc3339(), text);
                days += 1;
            }
        }
    }
    assert_eq!(days * 86_400, LAST + 1);
}

/// A second reader: it cuts the text at its separators and counts the days one year and one month at a time.
fn slow_read(text: &str) -> Option<Parts> {
    let digits = |text: &str, len: usize| {
        let is_number = text.len() == len && text.chars().all(|c| c.is_ascii_digit());
        is_number.then(|| text.parse::<i64>().unwrap())
    };
    let (date, time) = text.split_once(['T', 't'])?;
    let [year, month, day] = date.split('-').collect::<Vec<_>>().try_into().ok()?;
    let (year, month, day) = (digits(year, 4)?, digits(month, 2)?, digits(day, 2)?);
    let zone_at = time.find(['Z', 'z', '+', '-'])?;
    let (clock, zone) = time.split_at(zone_at);
    let offset = if zone.eq_ignore_ascii_case("z") {
        0
    } else {
        let (hours, minutes) = zone[1..].split_once(':')?;
        let (hours, minutes) = (digits(hours, 2)?, digits(minutes, 2)?);
        if hours > 23 || minutes > 59 {
            return None;
        }
        let sign = match &zone[..1] {
            "+" => 1,
            "-" => -1,
            _ => return None,
        };
        sign * (hours * 60 + minutes)
    };
    let (clock, millis) = match clock.split_once('.') {
        None => (clock, None),
        Some((clock, fraction)) => {
            if fraction.is_empty() || !fraction.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let millis: String = fraction.chars().chain("000".chars()).take(3).collect();
            (clock, Some(millis.parse().unwrap()))
        }
    };
    let [hour, minute, second] = clock.split(':').collect::<Vec<_>>().try_into().ok()?;
    let (hour, minute, second) = (digits(hour, 2)?, digits(minute, 2)?, digits(second, 2)?);
    if day < 1 || day > days_in_month(year as u64, month as u64) as i64 || hour > 23 || minute > 59
    {
        return None;
    }
    let mut days = day - 1;
    for earlier in 1..month {
        days += days_in_month(year as u64, earlier as u64) as i64;
    }
    for earlier in 1970..year {
        days += if is_leap(earlier as u64) { 366 } else { 365 };
    }
    for later in year..1970 {
        days -= if is_leap(later as u64) { 366 } else { 365 };
    }
    let minutes = days * 1440 + hour * 60 + minute - offset;
    let is_last_minute = minutes.rem_euclid(1440) == 1439;
    if second > 60 || second == 60 && !is_last_minute {
        return None;
    }
    let seconds = u64::try_from(minutes * 60 + second).ok()?;
    (seconds <= LAST).then_some((seconds, millis))
}

#[test]
fn the_reader_agrees_with_one_that_counts() {
    let taken = std::cell::Cell::new(0);
    check(60_000, 4, |rng, size| {
        let year = match rng.below(4) {
            0 => 1968 + rng.below(4),
            1 => 9998 + rng.below(2),
            _ => 1900 + rng.below(8100),
        };
        // Each number is now and then one that is just outside its range.
        let month = rng.below(14);
        let day = if rng.one_in(4) {
            28 + rng.below(5)
        } else {
            rng.below(30)
        };
        let hour = *rng.pick(&[0, 1, 12, 22, 23, 23, 24]);
        let minute = *rng.pick(&[0, 1, 30, 58, 59, 59, 60]);
        let second = *rng.pick(&[0, 1, 30, 59, 60, 60, 61]);
        let fraction = *rng.pick(&["", "", ".5", ".123", ".9999", "."]);
        let offset = format!(
            "{}{:02}:{:02}",
            rng.pick(&["+", "-"]),
            rng.pick(&[0, 1, 5, 23, 24]),
            rng.pick(&[0, 1, 30, 59, 60]),
        );
        let zone = *rng.pick(&["Z", "Z", "z", "", &offset, &offset]);
        let mut text = format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{fraction}{zone}"
        )
        .into_bytes();
        // A few characters are replaced, added or removed.
        for _ in 1..size {
            if rng.one_in(3) {
                let at = rng.below(text.len());
                match rng.below(3) {
                    0 => text[at] = *rng.pick(b"0129TtZz+-:. "),
                    1 => text.insert(at, *rng.pick(b"0129TtZz+-:. ")),
                    _ => drop(text.remove(at)),
                }
            }
        }
        let text = String::from_utf8(text).unwrap();
        let expected = slow_read(&text);
        taken.set(taken.get() + usize::from(expected.is_some()));
        ensure(read(&text) == expected, "the two readers disagree")?;
        if let Some(moment) = Moment::parse(&text) {
            let written = moment.to_rfc3339();
            ensure(
                slow_read(&written) == expected,
                "it is written as another time",
            )?;
        }
        Ok(())
    });
    // Enough of the generated texts are times for the comparison to mean something.
    assert!(taken.get() > 5_000, "{}", taken.get());
}
