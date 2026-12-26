//! Text of ours: fixed words, numbers and times.

use std::borrow::Cow;

use register_adapters::Moment;

/// Text that holds nothing from outside, so that a page can take it as it is.
///
/// It is made from words of the program, numbers and times only, and its characters mean nothing in Markdown or HTML.
pub(crate) struct Words(Cow<'static, str>);

impl Words {
    pub(crate) fn fixed(words: &'static str) -> Words {
        Words(Cow::Borrowed(words))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The digits of a number, for a name.
    pub(crate) fn number(number: u64) -> Words {
        Words(Cow::Owned(number.to_string()))
    }

    /// A number to read: `1,234,567`.
    pub(crate) fn count(number: u64) -> Words {
        let digits = number.to_string();
        let mut words = String::new();
        for (index, digit) in digits.chars().enumerate() {
            let left = digits.len().saturating_sub(index);
            if index > 0 && left.is_multiple_of(3) {
                words.push(',');
            }
            words.push(digit);
        }
        Words(Cow::Owned(words))
    }

    /// A time as RFC 3339, for a program.
    pub(crate) fn rfc3339(moment: Moment) -> Words {
        Words(Cow::Owned(moment.to_rfc3339()))
    }

    /// A time to read: `2026-09-29 17:38:18 UTC`.
    pub(crate) fn time(moment: Moment) -> Words {
        let words = moment.to_rfc3339().replace('T', " ").replace('Z', " UTC");
        Words(Cow::Owned(words))
    }

    /// A length of time to read, with nothing lost: `3 h 2 min 5.250 s`.
    pub(crate) fn duration(millis: u64) -> Words {
        let (seconds, fraction) = (millis / 1000, millis % 1000);
        let (minutes, seconds) = (seconds / 60, seconds % 60);
        let (hours, minutes) = (minutes / 60, minutes % 60);
        let mut parts = Vec::new();
        if hours > 0 {
            parts.push(format!("{} h", Words::count(hours).as_str()));
        }
        if minutes > 0 {
            parts.push(format!("{minutes} min"));
        }
        if fraction > 0 {
            parts.push(format!("{seconds}.{fraction:03} s"));
        } else if seconds > 0 || parts.is_empty() {
            parts.push(format!("{seconds} s"));
        }
        Words(Cow::Owned(parts.join(" ")))
    }

    /// The number of steps and what they are: `4 (1 prompt, 2 tool calls, 1 response)`.
    pub(crate) fn steps(prompts: u64, tools: u64, responses: u64) -> Words {
        let count = |number: u64, one: &str, more: &str| {
            let noun = if number == 1 { one } else { more };
            format!("{} {noun}", Words::count(number).as_str())
        };
        let all = prompts.saturating_add(tools).saturating_add(responses);
        Words(Cow::Owned(format!(
            "{} ({}, {}, {})",
            Words::count(all).as_str(),
            count(prompts, "prompt", "prompts"),
            count(tools, "tool call", "tool calls"),
            count(responses, "response", "responses"),
        )))
    }

    /// How many sessions a session started: `started 2 sessions`.
    pub(crate) fn started(sessions: u64) -> Words {
        let noun = if sessions == 1 { "session" } else { "sessions" };
        let count = Words::count(sessions);
        Words(Cow::Owned(format!("started {} {noun}", count.as_str())))
    }

    /// How much of a text is not shown: `(1,234 bytes left out)`.
    pub(crate) fn left_out(bytes: usize) -> Words {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        let count = Words::count(bytes);
        let noun = if bytes == 1 { "byte" } else { "bytes" };
        Words(Cow::Owned(format!("({} {noun} left out)", count.as_str())))
    }
}
