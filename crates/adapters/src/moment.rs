//! Times as transcripts write them: RFC 3339, or whole seconds.

use register_core::ids::Time;

/// 9999-12-31T23:59:59Z, the last second that RFC 3339 can write.
const MAX_SECONDS: u64 = 253_402_300_799;
const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;
/// The days of 400 years, after which the calendar repeats.
const DAYS_IN_400_YEARS: i64 = 146_097;
/// From 0000-03-01 to 1970-01-01. A year that starts in March has its leap day at the end.
const DAYS_TO_1970: i64 = 719_468;

/// A time from 1970 to the end of 9999, with the milliseconds that its source gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    seconds: u64,
    millis: Option<u16>,
}

impl Moment {
    /// The time that many seconds after 1970-01-01 UTC, up to the end of 9999.
    pub fn from_seconds(seconds: u64) -> Option<Moment> {
        (seconds <= MAX_SECONDS).then_some(Moment {
            seconds,
            millis: None,
        })
    }

    /// The time that many milliseconds after 1970-01-01 UTC, up to the end of 9999.
    pub fn from_millis(millis: u64) -> Option<Moment> {
        let moment = Moment::from_seconds(millis / 1000)?;
        let millis = u16::try_from(millis % 1000).ok();
        Some(Moment { millis, ..moment })
    }

    /// The time that `text` is in RFC 3339, if it is one.
    ///
    /// A fraction is cut to milliseconds. A leap second can only be 23:59:60 in UTC and is the second after
    /// 23:59:59, as in every count of seconds since 1970.
    pub fn parse(text: &str) -> Option<Moment> {
        let mut rest = text.as_bytes();
        let year = number(&mut rest, 4)?;
        one_of(&mut rest, b"-")?;
        let month = number(&mut rest, 2)?;
        one_of(&mut rest, b"-")?;
        let day = number(&mut rest, 2)?;
        one_of(&mut rest, b"Tt")?;
        let hour = number(&mut rest, 2)?;
        one_of(&mut rest, b":")?;
        let minute = number(&mut rest, 2)?;
        one_of(&mut rest, b":")?;
        let second = number(&mut rest, 2)?;
        let millis = match one_of(&mut rest, b".") {
            Some(_) => Some(fraction(&mut rest)?),
            None => None,
        };
        let offset = offset(&mut rest)?;
        if !rest.is_empty() || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        let start_of_minute = days_since_1970(year, month, day)?
            .saturating_mul(DAY)
            .saturating_add(clock(hour, minute))
            .saturating_sub(offset);
        let is_last_minute = start_of_minute.rem_euclid(DAY) == DAY.saturating_sub(MINUTE);
        if second == 60 && !is_last_minute {
            return None;
        }
        // A time before 1970 is negative here.
        let seconds = start_of_minute.saturating_add(i64::from(second));
        let moment = Moment::from_seconds(u64::try_from(seconds).ok()?)?;
        Some(Moment { millis, ..moment })
    }

    /// Whole seconds since 1970-01-01 UTC.
    pub fn seconds(self) -> u64 {
        self.seconds
    }

    /// The milliseconds after the second, when the source has a fraction.
    pub fn millis(self) -> Option<u16> {
        self.millis
    }

    /// The second as a record states it. `None` past the last time that a record can hold, in the year 5138.
    pub fn time(self) -> Option<Time> {
        Time::new(self.seconds)
    }

    /// Milliseconds since 1970-01-01 UTC.
    pub(crate) fn total_millis(self) -> u64 {
        let millis = u64::from(self.millis.unwrap_or(0));
        self.seconds.saturating_mul(1000).saturating_add(millis)
    }

    /// The time in UTC as RFC 3339, with milliseconds only when the source has a fraction.
    pub fn to_rfc3339(self) -> String {
        // At most `MAX_SECONDS`, which fits.
        let seconds = i64::try_from(self.seconds).unwrap_or_default();
        let (year, month, day) = date(seconds / DAY);
        let (hour, minute, second) = (seconds / HOUR % 24, seconds / MINUTE % 60, seconds % 60);
        let fraction = match self.millis {
            Some(millis) => format!(".{millis:03}"),
            None => String::new(),
        };
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{fraction}Z")
    }
}

/// Reads the next byte if it is one of `choices`.
fn one_of(rest: &mut &[u8], choices: &[u8]) -> Option<u8> {
    let (first, after) = rest.split_first()?;
    choices.contains(first).then(|| {
        *rest = after;
        *first
    })
}

/// Reads exactly `len` ASCII digits.
fn number(rest: &mut &[u8], len: usize) -> Option<u32> {
    let (digits, after) = rest.split_at_checked(len)?;
    *rest = after;
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    str::from_utf8(digits).ok()?.parse().ok()
}

/// Reads one or more digits after a decimal point, as milliseconds.
fn fraction(rest: &mut &[u8]) -> Option<u16> {
    let len = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let (digits, after) = rest.split_at_checked(len)?;
    digits.first()?;
    *rest = after;
    let millis: Vec<u8> = digits.iter().chain(b"00").copied().take(3).collect();
    str::from_utf8(&millis).ok()?.parse().ok()
}

/// Reads `Z` or an offset from UTC, as seconds.
fn offset(rest: &mut &[u8]) -> Option<i64> {
    let sign = one_of(rest, b"Zz+-")?;
    if sign.eq_ignore_ascii_case(&b'z') {
        return Some(0);
    }
    let hours = number(rest, 2)?;
    one_of(rest, b":")?;
    let minutes = number(rest, 2)?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    let seconds = clock(hours, minutes);
    Some(if sign == b'-' {
        seconds.saturating_neg()
    } else {
        seconds
    })
}

/// Hours and minutes in seconds.
fn clock(hours: u32, minutes: u32) -> i64 {
    let hours = i64::from(hours).saturating_mul(HOUR);
    hours.saturating_add(i64::from(minutes).saturating_mul(MINUTE))
}

/// Days from 1970-01-01 to a date of 1969 or later. `None` for an earlier one, which no offset takes into 1970,
/// and for a day that is not in the calendar.
fn days_since_1970(year: u32, month: u32, day: u32) -> Option<i64> {
    let is_leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let days_in_month = match month {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if year < 1969 || !(1..=12).contains(&month) || !(1..=days_in_month).contains(&day) {
        return None;
    }
    let [year, month, day] = [year, month, day].map(i64::from);
    let (year, month) = if month > 2 {
        (year, month.saturating_sub(3))
    } else {
        (year.saturating_sub(1), month.saturating_add(9))
    };
    let days = days_before_year(year)
        .saturating_add(days_before_month(month))
        .saturating_add(day.saturating_sub(1));
    Some(days.saturating_sub(DAYS_TO_1970))
}

/// Days from the first of March of the year 0 to that of a year.
fn days_before_year(year: i64) -> i64 {
    let leap_days = (year / 4)
        .saturating_sub(year / 100)
        .saturating_add(year / 400);
    year.saturating_mul(365).saturating_add(leap_days)
}

/// Days from the first of March to the first day of a month. March is 0, February of the next year is 11.
fn days_before_month(month: i64) -> i64 {
    // Five months from March, and five from August, have 153 days, and this spreads them as the calendar does.
    month.saturating_mul(153).saturating_add(2) / 5
}

/// The year, month and day that many days after 1970-01-01.
fn date(days: i64) -> (i64, i64, i64) {
    let days = days.saturating_add(DAYS_TO_1970);
    let (cycle, day) = (days / DAYS_IN_400_YEARS, days % DAYS_IN_400_YEARS);
    // Without the leap days before it, the day falls into years of 365 days.
    let leap_days = (day / 1460)
        .saturating_sub(day / 36_524)
        .saturating_add(day / 146_096);
    let year = day.saturating_sub(leap_days) / 365;
    let day_of_year = day.saturating_sub(days_before_year(year));
    let month = day_of_year.saturating_mul(5).saturating_add(2) / 153;
    let day_of_month = day_of_year
        .saturating_sub(days_before_month(month))
        .saturating_add(1);
    let year = year.saturating_add(cycle.saturating_mul(400));
    // Back to years and months from January on.
    if month < 10 {
        (year, month.saturating_add(3), day_of_month)
    } else {
        (
            year.saturating_add(1),
            month.saturating_sub(9),
            day_of_month,
        )
    }
}
