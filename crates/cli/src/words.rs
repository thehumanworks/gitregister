//! Numbers, sizes and repeated arguments as the commands print them.

use register_adapters::Moment;
use register_core::ids::Time;
use register_core::sync::transport::shown_url;
use register_render::terminal::Safe;

/// The most characters of an argument that a message repeats, as they are printed.
const MAX_REPEATED: usize = 64;

/// The start of an argument for a message, without a login and with an ellipsis when it is not all of it. It is not escaped
/// yet, but it is cut where what the terminal shows has its most characters, and no escape is cut apart.
pub fn repeated(given: &str) -> String {
    let given = without_login(given);
    let mut shown = 0;
    for (at, c) in given.char_indices() {
        let escaped = Safe::escape(c.encode_utf8(&mut [0; 4]));
        shown += escaped.as_str().chars().count();
        if shown > MAX_REPEATED {
            return format!("{}…", &given[..at]);
        }
    }
    given
}

/// An argument for a message in which every URL, wherever it begins, is as [`shown_url`] has it (REQ-NFR-006). The rest is
/// as it was typed. A message that has to repeat all of an argument takes this one, every other one takes [`repeated`].
pub fn without_login(given: &str) -> String {
    let mut shown = String::new();
    let mut rest = given;
    // Each round leaves at least the `://` behind.
    while let Some((before, address)) = rest.split_once("://") {
        let (before, scheme) = at_scheme(before);
        // With a `/` too many the login stands where a path does.
        let bare = address.trim_start_matches('/');
        let slashes = &address[..address.len() - bare.len()];
        let (this, after) = bare.split_at(end_of_url(bare));
        // `shown_url` knows by the scheme where Git ends the host. The sign of an option can stand directly before that.
        let name = scheme.to_ascii_lowercase();
        let read = match name.ends_with("ssh") || name.ends_with("git") {
            true => "ssh",
            false => "https",
        };
        let url = shown_url(&[read, "://", this].concat());
        let address = url.get(read.len()..).unwrap_or_default();
        shown.extend([before, scheme, "://", slashes]);
        let address = address.strip_prefix("://").unwrap_or_default();
        // Another URL without a `/` between them, or a `://` in a password: nothing tells which of it is a host.
        match address.split_once("://") {
            Some((host, _)) => shown.extend([host, "://…"]),
            None => shown.push_str(address),
        }
        rest = after;
    }
    shown + rest
}

/// Where a URL ends that has this behind its `://`: where another one begins in its path, but not in its query or fragment,
/// of which nothing is shown.
fn end_of_url(address: &str) -> usize {
    let all = address.len();
    let (host, path) = address.split_at(address.find('/').unwrap_or(all));
    match path.split_once("://") {
        Some((before, _)) if !before.contains(['?', '#']) => host.len() + at_scheme(before).0.len(),
        _ => all,
    }
}

/// What stands before the scheme of a URL, and the scheme, given what stands before the `://`. It begins with a letter, so the
/// signs of an option (`--ssh://…`) are no part of it, and neither is the `..` of a range.
fn at_scheme(before: &str) -> (&str, &str) {
    let is_of_scheme = |char: char| char.is_ascii_alphanumeric() || "+-.".contains(char);
    let run = before.trim_end_matches(is_of_scheme).len();
    let run = before[run..].rfind("..").map_or(run, |at| run + at + 2);
    let letter = before[run..].find(|char: char| char.is_ascii_alphabetic());
    before.split_at(letter.map_or(before.len(), |at| run + at))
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
    format!("{} UTC", start_of(time, 16).replace('T', " "))
}

/// The day of a time in UTC, as `scan --since` takes it: `2026-09-29`.
pub fn day(time: Time) -> String {
    start_of(time, 10)
}

/// The first signs of a time as RFC 3339 writes it: `2026-09-29T17:39:12Z`. Every time that a record can hold has one.
fn start_of(time: Time, signs: usize) -> String {
    let time = Moment::from_seconds(time.seconds()).map(Moment::to_rfc3339);
    let time = time.unwrap_or_default();
    time.get(..signs).unwrap_or_default().to_string()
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

    // REQ-NFR-006: wherever the URL stands, and whatever a password that is not written as it has to be has in it.
    #[test]
    fn a_repeated_argument_has_no_login_of_a_url() {
        for (given, shown) in [
            ("https://ada:pw@host.test/x", "https://host.test/x"),
            ("https://token@host.test", "https://host.test"),
            ("HTTPS://ada:pw@host.test/x", "HTTPS://host.test/x"),
            ("https://host.test/x?token=pw", "https://host.test/x"),
            ("https://host.test/x#pw", "https://host.test/x"),
            ("--https://ada:pw@host.test/", "--https://host.test/"),
            ("-Chttps://ada:pw@host.test/", "-Chttps://host.test/"),
            (
                "--option=https://ada:pw@host.test/x",
                "--option=https://host.test/x",
            ),
            (
                "forge:https://ada:pw@host.test/x",
                "forge:https://host.test/x",
            ),
            (
                "ext::https://ada:pw@host.test/x",
                "ext::https://host.test/x",
            ),
            ("://ada:pw@host.test/x", "://host.test/x"),
            ("é://ada:pw@host.test/x", "é://host.test/x"),
            // Git reads the whole of these, so a `?` is a part of the password, also behind the signs of an option.
            ("ssh://ada:12?pw@host.test/x", "ssh://host.test/x"),
            ("--ssh://ada:12?pw@host.test/x", "--ssh://host.test/x"),
            ("SSH://ada:12?pw@host.test/x", "SSH://host.test/x"),
            // More than one.
            (
                "https://a:pw@one.test/,https://b:pw@two.test/x",
                "https://one.test/,https://two.test/x",
            ),
            (
                "https://a:pw@one.test..b://c:pw@d/",
                "https://one.test..b://…",
            ),
            (
                "https://one.test..ssh://c:12?pw@d/",
                "https://one.test..ssh://…",
            ),
            (
                "https://a:pw@one.test/,ssh://b:12?pw@two.test/x",
                "https://one.test/,ssh://two.test/x",
            ),
            (
                "https://host.test/x?to=https://ada:pw@two.test/",
                "https://host.test/x",
            ),
            ("-Cssh://ada:12?pw@host.test/x", "-Cssh://host.test/x"),
            ("git+ssh://ada:12#pw@host.test/x", "git+ssh://host.test/x"),
            (
                "https://a..b://c:pw@one.test/,https://d:pw@two.test/x",
                "https://a..b://…https://two.test/x",
            ),
            (
                "main..ssh://ada:12?pw@host.test/x",
                "main..ssh://host.test/x",
            ),
            // Of what is no URL as it stands, less is shown.
            ("https://ada:p/w@host.test/x", "https://ada"),
            ("https://ada:p w@host.test/x", "https://host.test/x"),
            ("https://ada:a://pw@host.test/x", "https://ada"),
            ("https:///ada:pw@host.test/x", "https:///host.test/x"),
        ] {
            assert_eq!(repeated(given), shown, "{given}");
            assert_eq!(repeated(shown), shown, "again: {given}");
        }
    }

    // REQ-NFR-006: the login goes before the text is cut, so no length of what stands before it leaves a part of it.
    #[test]
    fn a_login_is_not_cut_apart() {
        for length in 0..80 {
            let given = [&"x".repeat(length), "=https://ada:pw@host.test/"].concat();
            let shown = repeated(&given);
            assert!(!shown.contains("ada") && !shown.contains("pw"), "{shown}");
        }
    }

    // REQ-INST-005: everything else is repeated as it was typed.
    #[test]
    fn what_has_no_url_is_repeated_as_it_is() {
        for given in [
            "",
            "origin",
            "--jsno",
            "my-agent:run_42",
            "main..feature/x@y",
            "src/a:b@c.rs",
            "https:/ada",
            "https://host.test/x",
            "https://host.test:8443/x/y.git",
            "https://[::1]:80/x",
            "file:///srv/x.git",
            "://",
            "https://",
        ] {
            assert_eq!(repeated(given), given);
        }
        let long = "y".repeat(65);
        assert_eq!(repeated(&long), format!("{}…", "y".repeat(64)));
    }
}
