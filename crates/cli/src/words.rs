//! Numbers, sizes and repeated arguments as the commands print them.

use register_adapters::Moment;
use register_core::ids::Time;
use register_render::terminal::Safe;

/// The most characters of an argument that a message repeats, as they are printed.
const MAX_REPEATED: usize = 64;

/// The start of an argument for a message, with an ellipsis when it is not all of it. It is not escaped yet, but it is
/// cut where what the terminal shows has its most characters, and no escape is cut apart.
pub fn repeated(given: &str) -> String {
    let mut shown = 0;
    for (at, c) in given.char_indices() {
        let escaped = Safe::escape(c.encode_utf8(&mut [0; 4]));
        shown += escaped.as_str().chars().count();
        if shown > MAX_REPEATED {
            return format!("{}…", &given[..at]);
        }
    }
    given.to_string()
}

/// `1,234`.
pub fn digits(number: u64) -> String {
    let digits = number.to_string();
    let mut shown = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            shown.push(',');
        }
        shown.push(digit);
    }
    shown
}

/// A number of things, by their name for one of them.
pub fn things(number: u64, thing: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {thing}{plural}", digits(number))
}

/// A number of bytes in a unit that suits it, rounded down.
pub fn size(bytes: u64) -> String {
    let mut unit = 1;
    let mut name = "bytes";
    for larger in ["KiB", "MiB", "GiB", "TiB"] {
        if bytes / unit < 1024 {
            break;
        }
        unit *= 1024;
        name = larger;
    }
    if unit == 1 {
        let plural = if bytes == 1 { "byte" } else { name };
        return format!("{bytes} {plural}");
    }
    format!("{}.{} {name}", bytes / unit, bytes % unit * 10 / unit)
}

/// A time to read, to the minute: `2026-09-29 17:39 UTC`.
pub fn minute(time: Time) -> String {
    let time = Moment::from_seconds(time.seconds()).map(Moment::to_rfc3339);
    // `2026-09-29T17:39:12Z`. Every time that a record can hold is one of these.
    let time = time.unwrap_or_default();
    let minute = time.get(..16).unwrap_or_default();
    format!("{} UTC", minute.replace('T', " "))
}

/// A length of time in the two largest units that it has, rounded down: `2 h 5 min`.
pub fn duration(seconds: u64) -> String {
    let units = [(86_400, "d"), (3_600, "h"), (60, "min"), (1, "s")];
    let first = units.iter().position(|(size, _)| seconds >= *size);
    let first = first.unwrap_or(units.len() - 1);
    let mut left = seconds;
    let mut parts = Vec::new();
    for (size, name) in units.iter().skip(first).take(2) {
        if left >= *size || parts.is_empty() {
            parts.push(format!("{} {name}", digits(left / size)));
        }
        left %= size;
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-009
    #[test]
    fn sizes_have_a_unit_that_suits_them() {
        let cases = [
            (0, "0 bytes"),
            (1, "1 byte"),
            (1023, "1023 bytes"),
            (1024, "1.0 KiB"),
            (1536, "1.5 KiB"),
            (1024 * 1024 - 1, "1023.9 KiB"),
            (1024 * 1024, "1.0 MiB"),
            (5 * 1024 * 1024 * 1024, "5.0 GiB"),
            (1024u64.pow(4), "1.0 TiB"),
            (u64::MAX, "16777215.9 TiB"),
        ];
        for (bytes, shown) in cases {
            assert_eq!(size(bytes), shown);
        }
    }

    // REQ-QUERY-001
    #[test]
    fn lengths_of_time_have_the_two_largest_units() {
        let cases = [
            (0, "0 s"),
            (54, "54 s"),
            (60, "1 min"),
            (3_599, "59 min 59 s"),
            (3_600, "1 h"),
            // The seconds are too small to be said beside hours.
            (3_659, "1 h"),
            (7_500, "2 h 5 min"),
            (90_061, "1 d 1 h"),
            (99_999_999_999, "1,157,407 d 9 h"),
        ];
        for (seconds, shown) in cases {
            assert_eq!(duration(seconds), shown);
        }
    }

    // REQ-QUERY-001
    #[test]
    fn a_time_is_shown_to_the_minute() {
        for (seconds, shown) in [
            (0, "1970-01-01 00:00 UTC"),
            (1_790_703_552, "2026-09-29 17:39 UTC"),
            (99_999_999_999, "5138-11-16 09:46 UTC"),
        ] {
            assert_eq!(minute(Time::new(seconds).unwrap()), shown);
        }
    }
}
