//! The words and the JSON of `status`.

use register_core::json::Json;
use register_render::terminal::Safe;

use super::recorded::Recorded;
use super::{Count, Facts};
use crate::advice;
use crate::output::{Answer, Status};
use crate::place::StoreState;

pub fn answer(facts: &Facts, program: &str) -> Answer {
    let problem = facts.recorded.as_ref().err();
    let problem = problem.map(|error| advice::of_store(error, program));
    let status = match problem {
        Some(_) => Status::Failed,
        None => Status::Done,
    };
    Answer {
        lines: lines(facts, program),
        json: json(facts),
        problem,
        status,
    }
}

fn lines(facts: &Facts, program: &str) -> Vec<Safe> {
    let mut rows: Vec<(&str, String)> = Vec::new();
    rows.push((
        "store",
        match facts.store {
            StoreState::Absent => format!("absent (run '{program} init')"),
            StoreState::Broken => format!("damaged (run '{program} doctor')"),
            StoreState::Present => format!(
                "{} ({})",
                facts.layout.store(),
                facts.layout.object_format.as_str()
            ),
        },
    ));
    let capture = if facts.paused { "paused" } else { "on" };
    rows.push(("capture", format!("{capture}; no agent hooks installed")));
    match &facts.recorded {
        Ok(recorded) => rows.extend(recorded_lines(recorded)),
        Err(_) => rows.push(("recorded", "cannot be counted, see below".to_string())),
    }
    rows.push((
        "waiting",
        format!(
            "{}, {} failed",
            some(facts.events, "event"),
            number(facts.failed_events)
        ),
    ));
    rows.push((
        "last failure",
        match &facts.last_failure {
            Some(last) => format!("{} {}: {}", last.time, last.operation, last.kind),
            None => "none".to_string(),
        },
    ));
    let more = if facts.disk.is_exact {
        ""
    } else {
        "more than "
    };
    rows.push(("disk", format!("{more}{}", size(facts.disk.number))));

    let line = |(name, text): (&str, String)| Safe::escape(&format!("{name:<13} {text}"));
    rows.into_iter().map(line).collect()
}

fn recorded_lines(recorded: &Recorded) -> Vec<(&'static str, String)> {
    let tally = &recorded.tally;
    let count = |number: usize, has_more: bool| Count {
        number: number as u64,
        is_exact: !has_more,
    };
    let mut rows = vec![
        (
            "recorded",
            format!(
                "{}, {} without a transcript here",
                some(count(tally.sessions.len(), tally.more_sessions), "session"),
                number(count(
                    recorded.without_transcript,
                    recorded.more_without_transcript
                ))
            ),
        ),
        (
            "",
            format!(
                "{} of a commit and a session, {} withdrawn",
                some(count(tally.linked, tally.more_linked), "link"),
                number(count(tally.withdrawn, tally.more_withdrawn))
            ),
        ),
    ];
    if tally.newer > 0 {
        let newer = some(count(tally.newer, false), "record");
        rows.push(("", format!("{newer} of a newer format: update gitregister")));
    }
    if tally.not_opened > 0 {
        let not_opened = some(count(tally.not_opened, false), "record");
        rows.push((
            "",
            format!("({not_opened} counted by name; a newer format in them would not show)"),
        ));
    }
    rows
}

fn json(facts: &Facts) -> Vec<(String, Json)> {
    let store = match facts.store {
        StoreState::Present => object([
            ("path", Json::String(facts.layout.store())),
            (
                "objectFormat",
                Json::String(facts.layout.object_format.as_str().to_string()),
            ),
        ]),
        StoreState::Absent | StoreState::Broken => Json::Null,
    };
    let recorded = match &facts.recorded {
        Ok(recorded) => recorded_json(recorded),
        Err(_) => Json::Null,
    };
    let waiting = object([
        ("events", integer(facts.events.number)),
        ("failed", integer(facts.failed_events.number)),
        (
            "lowerBounds",
            lower_bounds([
                ("events", !facts.events.is_exact),
                ("failed", !facts.failed_events.is_exact),
            ]),
        ),
    ]);
    let last_failure = match &facts.last_failure {
        Some(last) => object([
            ("time", Json::String(last.time.clone())),
            ("operation", Json::String(last.operation.clone())),
            ("kind", Json::String(last.kind.clone())),
        ]),
        None => Json::Null,
    };
    let is_damaged = facts.store == StoreState::Broken;
    let capture = object([
        ("isPaused", Json::Bool(facts.paused)),
        ("hasAgentHooks", Json::Bool(false)),
    ]);
    let disk = object([
        ("bytes", integer(facts.disk.number)),
        (
            "lowerBounds",
            lower_bounds([("bytes", !facts.disk.is_exact)]),
        ),
    ]);
    let members = [
        ("store", store),
        ("isStoreDamaged", Json::Bool(is_damaged)),
        ("capture", capture),
        ("recorded", recorded),
        ("waiting", waiting),
        ("lastFailure", last_failure),
        ("disk", disk),
    ];
    members
        .map(|(name, value)| (name.to_string(), value))
        .into()
}

fn recorded_json(recorded: &Recorded) -> Json {
    let Recorded {
        tally,
        without_transcript,
        more_without_transcript,
    } = recorded;
    object([
        ("sessions", count(tally.sessions.len())),
        ("sessionsWithoutTranscript", count(*without_transcript)),
        ("links", count(tally.linked)),
        ("withdrawn", count(tally.withdrawn)),
        ("newerFormat", count(tally.newer)),
        ("recordsNotOpened", count(tally.not_opened)),
        (
            "lowerBounds",
            lower_bounds([
                ("sessions", tally.more_sessions),
                ("sessionsWithoutTranscript", *more_without_transcript),
                ("links", tally.more_linked),
                ("withdrawn", tally.more_withdrawn),
            ]),
        ),
    ])
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    let members = members.map(|(name, value)| (name.to_string(), value));
    Json::Object(members.into())
}

/// The names of the members that can be larger than they say.
fn lower_bounds<const N: usize>(members: [(&str, bool); N]) -> Json {
    let has_more = members.into_iter().filter(|(_, has_more)| *has_more);
    Json::Array(
        has_more
            .map(|(name, _)| Json::String(name.to_string()))
            .collect(),
    )
}

fn integer(number: u64) -> Json {
    Json::Number(number.to_string())
}

fn count(number: usize) -> Json {
    integer(number as u64)
}

/// `1,234`, or `at least 1,234`.
fn number(count: Count) -> String {
    let digits = count.number.to_string();
    let mut shown = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            shown.push(',');
        }
        shown.push(digit);
    }
    if count.is_exact {
        shown
    } else {
        format!("at least {shown}")
    }
}

/// A number of things, by their name for one of them.
fn some(count: Count, thing: &str) -> String {
    let plural = if count.number == 1 { "" } else { "s" };
    format!("{} {thing}{plural}", number(count))
}

/// A number of bytes in a unit that suits it, rounded down.
fn size(bytes: u64) -> String {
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

    // REQ-QUERY-009: only the numbers that can be larger say so, in both forms.
    #[test]
    fn a_lower_bound_is_marked_where_it_is_one() {
        use crate::tally::Tally;
        let recorded = |more: [bool; 4]| Recorded {
            tally: Tally {
                linked: 50_000,
                withdrawn: 7,
                newer: 1,
                not_opened: 92_000,
                more_sessions: more[0],
                more_linked: more[2],
                more_withdrawn: more[3],
                ..Tally::default()
            },
            without_transcript: 3,
            more_without_transcript: more[1],
        };
        let texts = ["0 sessions", "3 without", "50,000 links", "7 withdrawn"];
        let names = [
            "sessions",
            "sessionsWithoutTranscript",
            "links",
            "withdrawn",
        ];
        for at in 0..4 {
            let mut more = [false; 4];
            more[at] = true;
            let rows = recorded_lines(&recorded(more));
            assert_eq!(rows.len(), 4);
            let text = format!("{} {}", rows[0].1, rows[1].1);
            assert_eq!(text.matches("at least").count(), 1);
            assert!(text.contains(&format!("at least {}", texts[at])), "{text}");
            assert_eq!(rows[2].1, "1 record of a newer format: update gitregister");
            assert!(rows[3].1.starts_with("(92,000 records counted by name;"));

            let bounds = recorded_json(&recorded(more));
            let expected = Json::Array(vec![Json::String(names[at].to_string())]);
            assert_eq!(bounds.get("lowerBounds"), Some(&expected));
        }
    }

    // REQ-QUERY-009
    #[test]
    fn numbers_have_separators_and_say_when_there_may_be_more() {
        let cases = [
            (0, "0 links"),
            (1, "1 link"),
            (999, "999 links"),
            (1000, "1,000 links"),
            (123_456, "123,456 links"),
            (1_234_567, "1,234,567 links"),
        ];
        for (number, shown) in cases {
            let is_exact = true;
            assert_eq!(some(Count { number, is_exact }, "link"), shown);
            let is_exact = false;
            let shown = format!("at least {shown}");
            assert_eq!(some(Count { number, is_exact }, "link"), shown);
        }
    }
}
