//! Row 14: values given to names that say they are secret (DETECTORS section 3).

use super::unit::{Gap, Memo, Unit};
use super::value::{Quote, Value, is_blank, quote_at, skip_blanks, skip_quote};
use super::{ASSIGNMENT, Finding};

/// What the name of a secret ends in, whatever stands before it.
const ENDINGS: &[&str] = &["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE"];

/// The same after `_` or `-` only: `PWD` alone is the working directory.
const SHORT_ENDINGS: &[&str] = &["PASS", "PWD"];

/// What stands before `KEY` when the key is a secret.
const KEYS: &[&str] = &[
    "API",
    "ACCESS",
    "PRIVATE",
    "SECRET",
    "SIGNING",
    "ENCRYPTION",
    "AUTH",
    "MASTER",
];

/// Shorter values without quotes are more often words than secrets after `:` or a flag.
const MIN_LEN: usize = 6;

/// True when `key` is a name whose value is a secret (DETECTORS section 3, "Name").
pub fn is_secret_name(key: &str) -> bool {
    let key = key.as_bytes();
    key.iter().all(|byte| is_name_byte(*byte)) && has_secret_ending(key)
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-')
}

fn has_secret_ending(name: &[u8]) -> bool {
    let before = |endings: &[&str]| endings.iter().find_map(|ending| before(name, ending));
    let is_joint = |byte: &u8| matches!(byte, b'_' | b'-');
    let is_key = |rest: &[u8]| {
        let rest = match rest {
            [rest @ .., last] if is_joint(last) => rest,
            _ => rest,
        };
        KEYS.iter().any(|word| self::before(rest, word).is_some())
    };
    before(ENDINGS).is_some()
        || before(SHORT_ENDINGS).is_some_and(|rest| rest.last().is_some_and(is_joint))
        || before(&["KEY"]).is_some_and(is_key)
}

/// What stands before `ending`, if `name` ends in it in any letter case.
fn before<'n>(name: &'n [u8], ending: &str) -> Option<&'n [u8]> {
    let (rest, end) = name.split_at_checked(name.len().checked_sub(ending.len())?)?;
    end.eq_ignore_ascii_case(ending.as_bytes()).then_some(rest)
}

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    for gap in &unit.gaps {
        let mut ends = Ends::default();
        let mut at = 0;
        loop {
            let start = gap.find(at, is_name_byte);
            at = gap.find(start, |byte| !is_name_byte(byte));
            if at == start {
                break;
            }
            let name = gap.bytes().get(start..at).unwrap_or_default();
            if (start == 0 && gap.after_marker) || !has_secret_ending(name) {
                continue;
            }
            let value = separator(gap, start, at)
                .and_then(|(separator, value)| ends.value(gap, start, &separator, value));
            if let Some(value) = value {
                found.push(gap.finding(value.start, value.end, ASSIGNMENT));
            }
        }
    }
    found
}

/// The string that a JSON object holds under the name of a secret, unless it is none.
pub(super) fn find_in_member(unit: &Unit) -> Option<Finding> {
    let gap = unit.gaps.first()?;
    let value = Value::new(gap, 0, gap.text.len());
    is_secret(&value).then(|| gap.finding(value.start, value.end, ASSIGNMENT))
}

fn is_secret(value: &Value) -> bool {
    !value.text.is_empty() && !value.is_word() && !value.is_reference()
}

/// What stands between a name and its value.
struct Separator {
    /// It is `=` with no blank on either side.
    is_tight: bool,
    /// It is `:`, or the blanks after a flag. Prose has those too.
    is_weak: bool,
}

/// The separator after the name from `start` up to `end`, and the place of the value.
fn separator(gap: &Gap, start: usize, end: usize) -> Option<(Separator, usize)> {
    let blanks = skip_quote(gap, end);
    let at = skip_blanks(gap, blanks)?;
    let sign = ["===", "==", ":=", "=>", "=", ":"]
        .iter()
        .find_map(|sign| Some((*sign, gap.skip(at, sign)?)))
        .filter(|(sign, after)| *sign != ":" || gap.byte(*after) != Some(b':'));
    match sign {
        Some((sign, after)) => {
            let value = skip_blanks(gap, after)?;
            let separator = Separator {
                is_tight: sign == "=" && at == blanks && value == after,
                is_weak: sign == ":",
            };
            Some((separator, value))
        }
        // A flag of a command: `--password hunter2`. What starts with a dash is the next flag.
        None => {
            let is_flag = gap.byte(start) == Some(b'-') && at > blanks;
            let separator = Separator {
                is_tight: false,
                is_weak: true,
            };
            (is_flag && gap.byte(at) != Some(b'-')).then_some((separator, at))
        }
    }
}

/// Where values end. Each answer is remembered, because the values of many names can end at one place.
#[derive(Default)]
struct Ends {
    word: Memo,
    unquoted: Memo,
    quotes: Vec<(Quote, Memo)>,
}

impl Ends {
    /// The secret at `at`, after the name that starts at `name`.
    fn value<'t>(
        &mut self,
        gap: &Gap<'t>,
        name: usize,
        separator: &Separator,
        at: usize,
    ) -> Option<Value<'t>> {
        let value = if let Some((quote, start)) = quote_at(gap, at, b"\"'`") {
            Value::new(gap, start, self.quoted(gap, quote, start))
        } else if separator.is_tight && starts_line(gap, name) {
            let end = self.word.get(at, |at| gap.find(at, is_whitespace));
            let value = Value::new(gap, at, end);
            // A marker in place of the start of the line would leave the unquoted value, so that decides too.
            if is_secret(&self.unquoted(gap, at)) {
                return Some(value);
            }
            value
        } else {
            let value = self.unquoted(gap, at);
            if separator.is_weak && value.text.len() < MIN_LEN {
                return None;
            }
            value
        };
        is_secret(&value).then_some(value)
    }

    fn unquoted<'t>(&mut self, gap: &Gap<'t>, at: usize) -> Value<'t> {
        let end = self.unquoted.get(at, |at| gap.find(at, ends_unquoted));
        Value::new(gap, at, end)
    }

    /// The end of a value that starts at `start`, after `quote`: before the same quote on the same line, or the end
    /// of the line.
    fn quoted(&mut self, gap: &Gap, quote: Quote, start: usize) -> usize {
        let memo = match self.quotes.iter().position(|(known, _)| *known == quote) {
            Some(at) => self.quotes.get_mut(at),
            None => {
                self.quotes.push((quote, Memo::new()));
                self.quotes.last_mut()
            }
        };
        let Some((_, memo)) = memo else {
            return start;
        };
        let stop = memo.get(start, |start| {
            let mut at = start;
            loop {
                at = gap.find(at, |byte| {
                    byte == quote.byte || matches!(byte, b'\r' | b'\n')
                });
                let backslashes = gap.before(at).iter().rev().take(8);
                let backslashes = backslashes.take_while(|byte| **byte == b'\\').count();
                if gap.byte(at) != Some(quote.byte) || backslashes == quote.backslashes {
                    return at;
                }
                at = at.saturating_add(1);
            }
        });
        if gap.byte(stop) == Some(quote.byte) {
            stop.saturating_sub(quote.backslashes)
        } else {
            stop
        }
    }
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b'\t'..=b'\r' | b' ')
}

fn ends_unquoted(byte: u8) -> bool {
    is_whitespace(byte)
        || matches!(byte, b'"' | b'\'' | b'`' | b';' | b',' | b'&')
        || matches!(byte, b')' | b'}' | b']' | b'<' | b'>')
}

/// True when only blanks and `export` stand before `at` on its line.
fn starts_line(gap: &Gap, at: usize) -> bool {
    let line = trim_blanks(gap.before(at));
    let is_start = |before: &[u8]| match before {
        [] => !gap.after_marker,
        [.., last] => *last == b'\n',
    };
    // A name begins at `at`, so what ends in `export` before it ends in a blank after that.
    let export = line.strip_suffix(b"export").map(trim_blanks);
    is_start(line) || export.is_some_and(is_start)
}

fn trim_blanks(mut text: &[u8]) -> &[u8] {
    while let [rest @ .., last] = text {
        if !is_blank(*last) {
            break;
        }
        text = rest;
    }
    text
}
