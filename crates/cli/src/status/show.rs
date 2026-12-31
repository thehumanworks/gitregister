//! The words and the JSON of `status`.

use register_core::json::Json;
use register_render::terminal::Safe;

use super::events::Waiting;
use super::recorded::{MAX_OPENED, Recorded};
use super::{Count, Counted, Facts};
use crate::output::{Answer, Status, integer, object};
use crate::place::StoreState;
use crate::view::present;
use crate::words::{self, size};

pub fn answer(facts: Facts, program: &str) -> Answer {
    let (lines, json) = (lines(&facts, program), json(&facts));
    let (problem, status) = match facts.recorded {
        Counted::Recorded(_) => (None, Status::Done),
        Counted::Unknown { problem, .. } => (Some(problem), Status::Failed),
    };
    Answer {
        lines,
        json,
        problem,
        status,
        ..Answer::done(Vec::new())
    }
}

fn lines(facts: &Facts, program: &str) -> Vec<Safe> {
    let mut rows: Vec<(&str, String)> = Vec::new();
    rows.push((
        "store",
        match facts.store {
            StoreState::Absent => {
                format!("absent, so nothing is recorded here (run '{program} init')")
            }
            StoreState::Broken => format!("damaged (run '{program} doctor')"),
            StoreState::Present => format!(
                "{} ({})",
                facts.layout.store(),
                facts.layout.object_format.as_str()
            ),
        },
    ));
    let capture = if facts.paused { "paused" } else { "on" };
    let hooked = match facts.hooked.as_slice() {
        [] => "no agent hooks installed".to_string(),
        names => format!("agent hooks: {}", names.join(", ")),
    };
    rows.push(("capture", format!("{capture}; {hooked}")));
    match &facts.recorded {
        Counted::Recorded(recorded) => rows.extend(recorded_lines(recorded)),
        Counted::Unknown { .. } => rows.push(("recorded", "unknown".to_string())),
    }
    rows.push((
        "waiting",
        format!(
            "{}, {} failed",
            some(facts.waiting.events, "event"),
            number(facts.waiting.failed)
        ),
    ));
    let details = waiting_lines(&facts.waiting, program).into_iter();
    rows.extend(details.map(|text| ("", text)));
    if let Some(age) = facts.draining {
        let minutes = age / 60_000_000_000;
        let since = match minutes {
            0 => "less than a minute".to_string(),
            1 => "1 minute".to_string(),
            _ => format!("{minutes} minutes"),
        };
        rows.push((
            "",
            format!(
                "a drain or another gitregister command seems to have been running for {since}"
            ),
        ));
    }
    if let Some(path) = &facts.blocked {
        rows.push(("",format!("a drain cannot remove {path:?}. Check its contents and permissions, then run '{program} repair'")));
    }
    if let Some(path) = &facts.ref_lock {
        rows.push(("",format!("Git cannot write beside {path:?}. When no other gitregister or Git command is at work here, run '{program} repair --nothing-running'")));
    }
    if facts.waiting.others.number > 0 {
        rows.push(("", others(facts.waiting.others)));
    }
    let mut deletions = Vec::new();
    if facts.purging.elsewhere() > 0 {
        let sessions = some(exact(facts.purging.elsewhere()), "session");
        deletions.push(format!(
            "{sessions} not deleted on every remote yet: '{program} sync' tries again"
        ));
    }
    if facts.purging.here() > 0 {
        let sessions = some(exact(facts.purging.here()), "purged session");
        deletions.push(format!(
            "{sessions} not known to be gone from this clone: '{program} sync' tries again, '{program} purge <session>' says why"
        ));
    }
    let names = ["deletions", ""].into_iter();
    rows.extend(names.zip(deletions));
    rows.extend(
        facts
            .remotes
            .iter()
            .map(|row| ("remote", row.line(program))),
    );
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

/// What the events are about and what becomes of them, as far as there is something to say.
fn waiting_lines(waiting: &Waiting, program: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let is_there = |count: Count| count.number > 0 || !count.is_exact;
    if waiting.events.number > 0 {
        let mut kinds = format!(
            "{} of sessions, {} of commits, {} of rewrites",
            number(waiting.sessions),
            number(waiting.commits),
            number(waiting.rewrites)
        );
        if is_there(waiting.pushes) {
            kinds.push_str(&format!(", {} of pushes", number(waiting.pushes)));
        }
        rows.push(kinds);
        if waiting.pushes.number > 0 {
            rows.push(
                "a push waits for a successful sync of its remote after the push ends".to_string(),
            );
            if waiting.without_process {
                rows.push("a push without a process number stays for at least an hour".to_string());
            }
        }
        if is_there(waiting.tried_again) {
            let failed = some(waiting.tried_again, "event");
            rows.push(format!(
                "{failed} failed before, tried again by the next drain"
            ));
        }
        if is_there(waiting.unwritten) {
            let events = some(waiting.unwritten, "event");
            rows.push(match waiting.unwritten.number {
                1 => format!(
                    "{events} waits because the state file of its session cannot be written"
                ),
                _ => format!(
                    "{events} wait because the state files of their sessions cannot be written"
                ),
            });
        }
        if is_there(waiting.undecided) {
            let commits = some(waiting.undecided, "commit");
            rows.push(format!("{commits} waiting for a transcript"));
        }
    }
    if waiting.failed.number > 0 {
        let failed = number(waiting.failed);
        rows.push(format!(
            "{failed} failed and set aside: run '{program} repair' to try them again"
        ));
    }
    rows
}

/// The rows of the ledger. By name they make no statement about pairs or current snapshots: a name does not say.
fn recorded_lines(recorded: &Recorded) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    match recorded {
        Recorded::Opened {
            tally,
            without_transcript,
            is_settled,
            ..
        } => {
            let sessions = some(exact(tally.sessions.len()), "session");
            let without = number(count(*without_transcript, *is_settled));
            let lacking = match recorded.older() {
                None => format!("{without} without a transcript here"),
                Some(older) => {
                    let has = if older == 1 { "has" } else { "have" };
                    let older = number(exact(older));
                    format!(
                        "{without} without its current transcript here ({older} {has} an older state)"
                    )
                }
            };
            rows.extend([
                format!("{sessions}, {lacking}"),
                format!(
                    "{} of a commit and a session, {} withdrawn",
                    some(exact(tally.links), "link"),
                    number(exact(tally.withdrawn))
                ),
            ]);
            if tally.newer_format > 0 {
                let newer = some(exact(tally.newer_format), "record");
                rows.push(format!("{newer} of a newer format: update gitregister"));
            }
        }
        Recorded::Named {
            tally,
            with_content,
            is_settled,
        } => {
            rows.extend([
                format!(
                    "counted by name, because there are more than {} records:",
                    words::digits(MAX_OPENED as u64)
                ),
                format!(
                    "{} named, {} with content here",
                    some(exact(tally.sessions.len()), "session"),
                    number(count(*with_content, *is_settled))
                ),
                format!(
                    "{} on {}",
                    some(exact(tally.links), "link record"),
                    some(exact(tally.commits_with_links), "commit")
                ),
                format!(
                    "{}, {}",
                    some(exact(tally.voids), "void record"),
                    some(exact(tally.tombstones), "tombstone")
                ),
            ]);
            let buried = tally.sessions_with_tombstones_alone.len();
            if buried > 0 {
                let buried = some(exact(buried), "session");
                rows.push(format!("{buried} named by tombstones alone"));
            }
            if tally.unknown_class > 0 {
                let unknown = some(exact(tally.unknown_class), "record");
                rows.push(format!(
                    "{unknown} of a class that this version does not know: update gitregister"
                ));
            }
        }
    }
    let names = std::iter::once("recorded").chain(std::iter::repeat(""));
    names.zip(rows).collect()
}

fn count(number: usize, is_exact: bool) -> Count {
    let number = number as u64;
    Count { number, is_exact }
}

fn exact(number: usize) -> Count {
    count(number, true)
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
        Counted::Recorded(recorded) => recorded_json(recorded),
        Counted::Unknown { .. } => Json::Null,
    };
    let waiting = &facts.waiting;
    let waiting = object([
        ("events", integer(waiting.events.number)),
        ("failed", integer(waiting.failed.number)),
        ("otherEntries", integer(waiting.others.number)),
        ("sessionEvents", integer(waiting.sessions.number)),
        ("commitEvents", integer(waiting.commits.number)),
        ("rewriteEvents", integer(waiting.rewrites.number)),
        ("pushEvents", integer(waiting.pushes.number)),
        ("triedAgain", integer(waiting.tried_again.number)),
        ("waitingForStateFile", integer(waiting.unwritten.number)),
        ("waitingForTranscript", integer(waiting.undecided.number)),
        (
            "lowerBounds",
            lower_bounds([
                ("events", !waiting.events.is_exact),
                ("failed", !waiting.failed.is_exact),
                ("otherEntries", !waiting.others.is_exact),
                ("sessionEvents", !waiting.sessions.is_exact),
                ("commitEvents", !waiting.commits.is_exact),
                ("rewriteEvents", !waiting.rewrites.is_exact),
                ("pushEvents", !waiting.pushes.is_exact),
                ("triedAgain", !waiting.tried_again.is_exact),
                ("waitingForStateFile", !waiting.unwritten.is_exact),
                ("waitingForTranscript", !waiting.undecided.is_exact),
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
    let drain = facts.draining.map_or(Json::Null, |age| {
        object([("runningSeconds", integer(age / 1_000_000_000))])
    });
    let is_damaged = matches!(
        facts.recorded,
        Counted::Unknown {
            is_damaged: true,
            ..
        }
    );
    let capture = object([
        ("isPaused", Json::Bool(facts.paused)),
        ("hasAgentHooks", Json::Bool(!facts.hooked.is_empty())),
    ]);
    let disk = object([
        ("bytes", integer(facts.disk.number)),
        (
            "lowerBounds",
            lower_bounds([("bytes", !facts.disk.is_exact)]),
        ),
    ]);
    let remotes = facts.remotes.iter().map(super::remotes::Row::json);
    let members = [
        ("store", store),
        ("isStoreDamaged", Json::Bool(is_damaged)),
        ("capture", capture),
        ("recorded", recorded),
        ("waiting", waiting),
        ("drain", drain),
        ("lastFailure", last_failure),
        ("disk", disk),
        ("purgingHere", integer(facts.purging.here() as u64)),
        ("remotes", Json::Array(remotes.collect())),
    ];
    members
        .map(|(name, value)| (name.to_string(), value))
        .into()
}

fn recorded_json(recorded: &Recorded) -> Json {
    let count = |number: usize| integer(number as u64);
    match recorded {
        Recorded::Opened {
            tally,
            without_transcript,
            with_older,
            is_settled,
        } => Json::Object(present([
            ("sessions", Some(count(tally.sessions.len()))),
            (
                "sessionsWithoutTranscript",
                Some(count(*without_transcript)),
            ),
            ("sessionsWithOlderTranscript", with_older.map(count)),
            ("links", Some(count(tally.links))),
            ("withdrawn", Some(count(tally.withdrawn))),
            ("newerFormat", Some(count(tally.newer_format))),
            // In this form every record was opened.
            ("recordsNotOpened", Some(count(0))),
            (
                "lowerBounds",
                Some(lower_bounds([("sessionsWithoutTranscript", !is_settled)])),
            ),
        ])),
        Recorded::Named {
            tally,
            with_content,
            is_settled,
        } => object([
            ("countedByName", Json::Bool(true)),
            ("sessionsNamed", count(tally.sessions.len())),
            ("sessionsWithContentHere", count(*with_content)),
            (
                "sessionsWithTombstonesOnly",
                count(tally.sessions_with_tombstones_alone.len()),
            ),
            ("linkRecords", count(tally.links)),
            ("commitsWithLinkRecords", count(tally.commits_with_links)),
            ("voidRecords", count(tally.voids)),
            ("tombstones", count(tally.tombstones)),
            ("unknownClassRecords", count(tally.unknown_class)),
            (
                "lowerBounds",
                lower_bounds([("sessionsWithContentHere", !is_settled)]),
            ),
        ]),
    }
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

/// What is in the directories of the events and is none.
fn others(count: Count) -> String {
    let (noun, verb) = match count.number {
        1 => ("entry", "is"),
        _ => ("entries", "are"),
    };
    let number = number(count);
    format!("({number} other {noun} in the directory of the events {verb} not counted)")
}

/// `1,234`, or `at least 1,234`.
fn number(count: Count) -> String {
    let shown = words::digits(count.number);
    if count.is_exact {
        shown
    } else {
        format!("at least {shown}")
    }
}

/// A number of things, by their name for one of them.
fn some(count: Count, thing: &str) -> String {
    let shown = words::things(count.number, thing);
    if count.is_exact {
        shown
    } else {
        format!("at least {shown}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
