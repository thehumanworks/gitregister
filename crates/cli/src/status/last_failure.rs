//! The newest line of the log.

use register_adapters::Moment;
use register_host::log::{MAX_LOG_BYTES, Synced};
use register_host::{Host, HostError};

/// How much of the log is read. It can be a little over its limit when two processes write at once.
const MAX_READ: u64 = 4 * MAX_LOG_BYTES;

/// The longest word of a line.
const MAX_WORD: usize = 32;

/// What failed last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// In UTC.
    pub time: String,
    pub operation: String,
    pub kind: String,
}

/// The newest failure in the log, or in the older half of it when the log is new.
pub fn read(host: &mut impl Host, register: &str) -> Result<Option<Failure>, HostError> {
    for name in ["log", "log.1"] {
        match host.read_file(&format!("{register}/{name}"), MAX_READ) {
            Ok(log) => {
                let mut lines = log.split(|byte| *byte == b'\n');
                if let Some(failure) = lines.by_ref().rev().find_map(failure) {
                    return Ok(Some(failure));
                }
            }
            Err(error) if error.is_not_found() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

/// Reads `<seconds since 1970> <operation> <kind>` at the start of a line. Whatever else a line holds is never shown:
/// each of the three has a form that leaves no room for text from elsewhere.
fn failure(line: &[u8]) -> Option<Failure> {
    let mut words = std::str::from_utf8(line).ok()?.split(' ');
    let seconds = words.next()?;
    if !seconds.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let time = Moment::from_seconds(seconds.parse().ok()?)?.to_rfc3339();
    let mut word = || {
        let word = words.next()?;
        let is_name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        let is_word = (1..=MAX_WORD).contains(&word.len()) && word.bytes().all(is_name);
        is_word.then(|| word.to_string())
    };
    let failure = Failure {
        time,
        operation: word()?,
        kind: word()?,
    };
    // The sync that follows a push has a line when it did all that it should too.
    (!Synced::is_good_word(&failure.kind)).then_some(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_host::fake::FakeHost;

    fn found(log: Option<&str>, older: Option<&str>) -> Option<(String, String, String)> {
        let mut host = FakeHost::new();
        for (name, text) in [("log", log), ("log.1", older)] {
            if let Some(text) = text {
                host.write_file_atomic(&format!("/r/{name}"), text.as_bytes())
                    .unwrap();
            }
        }
        let failure = read(&mut host, "/r").unwrap()?;
        Some((failure.time, failure.operation, failure.kind))
    }

    fn is(time: &str, operation: &str, kind: &str) -> Option<(String, String, String)> {
        Some((time.into(), operation.into(), kind.into()))
    }

    // REQ-QUERY-009
    #[test]
    fn the_newest_line_is_shown() {
        let newest = is("2025-12-22T19:00:01Z", "drain", "io");
        let two = "1766430000 scan git\n1766430001 drain io os=28 session=ab\n";
        assert_eq!(found(Some(two), None), newest);
        assert_eq!(found(Some(two), Some("1 old git\n")), newest);
        assert_eq!(found(Some(""), Some(two)), newest);
        assert_eq!(found(None, Some(two)), newest);
        // A line that was cut off by a full disk.
        assert_eq!(found(Some(&format!("{two}17664")), None), newest);
        assert_eq!(found(Some(&format!("{two}1766430009 drain")), None), newest);
        assert_eq!(found(None, None), None);
    }

    // REQ-QUERY-009, REQ-SYNC-008: a sync that follows a push has a line also when nothing went wrong.
    #[test]
    fn a_sync_that_ended_well_is_no_failure() {
        for good in ["done", "nothing-to-send", "not-shared", "left-to-another"] {
            let log = format!("1766430001 drain io os=28\n1766430002 auto-sync {good}\n");
            let failed = is("2025-12-22T19:00:01Z", "drain", "io");
            assert_eq!(found(Some(&log), None), failed, "{good}");
        }
        let failed = is("2025-12-22T19:00:02Z", "auto-sync", "refused");
        assert_eq!(found(Some("1766430002 auto-sync refused\n"), None), failed);
    }

    // REQ-NFR-006: nothing but the three words, and no line that does not have them.
    #[test]
    fn free_text_in_the_log_is_not_shown() {
        for line in [
            "the prompt was: hello",
            "1766430000 the prompt: hello",
            "1766430000 drain pass=word",
            "1766430000 \u{1b}[2J io",
            "1766430000  io",
            "+1766430000 drain io",
            "-1 drain io",
            " drain io",
            "99999999999999999999 drain io",
            "999999999999 drain io",
            "1766430000 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa io",
        ] {
            assert_eq!(found(Some(line), None), None, "{line}");
        }
        let longest = "a".repeat(32);
        let line = format!("0 {longest} program-not-found secret");
        let shown = is("1970-01-01T00:00:00Z", &longest, "program-not-found");
        assert_eq!(found(Some(&line), None), shown);
    }

    // REQ-QUERY-009: two processes that write at once can make the log longer than its limit.
    #[test]
    fn a_log_over_its_limit_is_read() {
        let line = "1766430001 drain io\n";
        let lines = 2 * MAX_LOG_BYTES as usize / line.len();
        let log = line.repeat(lines);
        let newest = is("2025-12-22T19:00:01Z", "drain", "io");
        assert_eq!(found(Some(&log), None), newest);
    }

    // REQ-NFR-008
    #[test]
    fn a_log_of_any_bytes_is_read() {
        let mut host = FakeHost::new();
        host.write_file_atomic("/r/log", b"5 drain io\n\xff\xfe\n\n")
            .unwrap();
        assert_eq!(read(&mut host, "/r").unwrap().unwrap().operation, "drain");
    }
}
