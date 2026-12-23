//! Numbers, sizes and repeated arguments as the commands print them.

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
}
