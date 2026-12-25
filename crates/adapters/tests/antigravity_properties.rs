//! Properties of the Antigravity reader over generated transcripts.

mod support;

use std::cell::Cell;

use register_adapters::{
    AdapterError, Entry, Format, Kind, Known, Limits, Status, detect, entries_known, facts_known,
};
use support::{Rng, check, ensure};

const ANTIGRAVITY: Format = Format::AntigravityJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
const KNOWN: Known<'_> = Known {
    session: Some("c"),
    path: None,
    directory: Some("/w"),
};
/// The first line of every file. It is an other line, and its type has no place in the order.
const START: &str =
    r#"{"step_index":0,"source":"s","type":"START","created_at":"2026-12-01T10:00:00Z"}"#;

/// A line, and what the specification makes of it.
struct Made {
    text: String,
    /// The number in the line, if it has a place in the order.
    index: Option<u64>,
    /// Its time, if it can be read.
    second: Option<u64>,
    /// Whether it is a prompt or a response by its type, even one that says nothing.
    ends_waiting: bool,
    says: Says,
}

/// What a line says when its number is higher than those before it.
enum Says {
    Prompt,
    Reply { has_text: bool, calls: usize },
    Result { text: String, has_failed: bool },
    Nothing,
}

fn step(index: u64, kind: &str, second: Option<u64>, members: &str) -> String {
    // Two digits, or none.
    let second = second.map_or(String::new(), |second| format!("{second:02}"));
    format!(
        r#"{{"step_index":{index},"source":"MODEL","type":"{kind}","created_at":"2026-12-01T10:00:{second}Z"{members}}}"#
    )
}

fn call(rng: &mut Rng) -> String {
    let calls = [
        r#"{"name":"run_command","args":{"CommandLine":"ls"}}"#,
        r#"{"name":"run_command","args":{"CommandLine":"\"ls\""}}"#,
        r#"{"name":"edit_file","args":{"Path":"/w/a"}}"#,
        r#"{"name":"edit_file","args":{"Path":"a"}}"#,
        r#"{"name":"read_file"}"#,
        r#"{"name":"","args":[]}"#,
    ];
    rng.pick(&calls).to_string()
}

/// A line with a number near `next`: mostly this one, now and then an earlier or a later one.
fn made(rng: &mut Rng, next: u64) -> Made {
    let index = match rng.below(12) {
        0 => rng.next() % (next + 1),
        1 => next + 1 + rng.next() % 3,
        _ => next,
    };
    let second = (!rng.one_in(5)).then(|| rng.next() % 60);
    let (kind, members, says) = match rng.below(10) {
        0 if rng.one_in(4) => ("USER_INPUT", String::new(), Says::Nothing),
        0 => ("USER_INPUT", r#","content":"a""#.to_string(), Says::Prompt),
        1..=4 => {
            let has_text = rng.one_in(3);
            let mut calls: Vec<String> = (0..rng.below(4)).map(|_| call(rng)).collect();
            let count = calls.len();
            // What is no object with a name is no call.
            for odd in [r#"{"name":7,"args":[]}"#, "{}", "null", "0"] {
                if rng.one_in(6) {
                    calls.insert(rng.below(calls.len() + 1), odd.to_string());
                }
            }
            let mut members = r#","thinking":"t","output_tokens":3"#.to_string();
            if has_text {
                members.push_str(r#","content":"b""#);
            }
            if !calls.is_empty() || rng.one_in(2) {
                members.push_str(&format!(r#","tool_calls":[{}]"#, calls.join(",")));
            }
            let calls = count;
            ("PLANNER_RESPONSE", members, Says::Reply { has_text, calls })
        }
        5..=7 => {
            let has_failed = rng.one_in(3);
            let error = if has_failed { r#","error":"e""# } else { "" };
            // No two of one file are the same.
            let text = format!("result {next} {}", rng.next());
            let members = format!(r#","content":"{text}"{error}"#);
            ("GENERIC", members, Says::Result { text, has_failed })
        }
        8 => {
            let kind = *rng.pick(&["ERROR_MESSAGE", "CHECKPOINT"]);
            let members = r#","content":"d","tool_calls":[{"name":""}]"#;
            return Made {
                text: step(index + rng.next() % 9, kind, second, members),
                index: None,
                second,
                ends_waiting: false,
                says: Says::Nothing,
            };
        }
        _ => {
            let odd = [
                "",
                "no JSON",
                "[]",
                "{}",
                r#"{"type":"USER_INPUT","content":"a"}"#,
            ];
            return Made {
                text: rng.pick(&odd).to_string(),
                index: None,
                second,
                ends_waiting: false,
                says: Says::Nothing,
            };
        }
    };
    Made {
        text: step(index, kind, second, &members),
        index: Some(index),
        second,
        ends_waiting: ["USER_INPUT", "PLANNER_RESPONSE"].contains(&kind),
        says,
    }
}

fn conversation(rng: &mut Rng, size: usize) -> Vec<Made> {
    let mut lines = vec![Made {
        text: START.to_string(),
        index: None,
        second: Some(0),
        ends_waiting: false,
        says: Says::Nothing,
    }];
    let mut next = 1;
    for _ in 0..rng.below(size + 1) {
        let line = made(rng, next);
        next = line.index.map_or(next, |index| next.max(index + 1));
        lines.push(line);
    }
    lines
}

/// The line, the ID, the kind, and for a call how it ended.
type Shown = (u64, String, Kind, Option<Ended>);
/// The status, the text of the result, and the second of the end.
type Ended = (Status, Option<String>, Option<u64>);

/// What the specification makes of the lines, by plain lists: the entries, and how many lines are other ones.
fn by_hand(lines: &[Made]) -> (Vec<Shown>, u64) {
    let mut shown: Vec<Shown> = Vec::new();
    let mut others = 0;
    let mut highest = None;
    // The lines that have their place in the order.
    let mut counted = Vec::new();
    for (number, line) in (1..).zip(lines) {
        if line.index.is_some() && line.index > highest {
            highest = line.index;
            counted.push((number, line));
        } else {
            others += 1;
        }
    }
    // When a call ended that this line ended.
    let end_at = |number: u64| {
        let place = counted.iter().position(|one| one.0 == number).unwrap();
        let (before, after) = counted.split_at(place);
        let next = after.iter().find_map(|(_, line)| line.second);
        next.or_else(|| before.iter().rev().find_map(|(_, line)| line.second))
    };
    // Each response or prompt with the results up to the next one.
    let first = counted.iter().position(|(_, line)| line.ends_waiting);
    let first = first.unwrap_or(counted.len());
    others += first as u64;
    let parts = counted[first..].chunk_by(|_, (_, next)| !next.ends_waiting);
    let parts: Vec<_> = parts.collect();
    for (place, part) in parts.iter().enumerate() {
        let (number, line) = part[0];
        let results = &part[1..];
        let id = format!("step-{}", line.index.unwrap());
        let mut used = 0;
        match line.says {
            Says::Prompt => shown.push((number, id, Kind::Prompt, None)),
            Says::Reply { has_text, calls } => {
                if has_text {
                    shown.push((number, id.clone(), Kind::Response, None));
                }
                others += u64::from(!has_text && calls == 0);
                let is_whole = results.len() >= calls;
                let end = parts.get(place + 1).and_then(|next| end_at(next[0].0));
                for call in 0..calls {
                    let ended = match results.get(call).filter(|_| is_whole) {
                        Some((number, line)) => {
                            used += 1;
                            let Says::Result { text, has_failed } = &line.says else {
                                panic!("only results stand between two responses");
                            };
                            let status = match has_failed {
                                true => Status::Failure,
                                false => Status::Success,
                            };
                            (status, Some(text.clone()), end_at(*number))
                        }
                        None => (Status::Unknown, None, end),
                    };
                    shown.push((number, format!("{id}-{call}"), Kind::Tool, Some(ended)));
                }
            }
            _ => others += 1,
        }
        others += (results.len() - used) as u64;
    }
    (shown, others)
}

fn joined(lines: &[Made]) -> String {
    let lines: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    lines.join("\n") + "\n"
}

fn shown(entries: &[Entry]) -> Vec<Shown> {
    let shown = |entry: &Entry| {
        let id = entry.id.clone().unwrap_or_default();
        let ended = entry.tool.as_ref().map(|tool| {
            let end = entry.end.map(|end| end.seconds() % 60);
            (tool.status, tool.result.clone(), end)
        });
        (entry.line, id, entry.kind, ended)
    };
    entries.iter().map(shown).collect()
}

// REQ-CAPTURE-004: every call of a line that counts is one entry with the text, the end and the status of its own result, and
// no other line is an entry, however the numbers of calls and results differ.
#[test]
fn the_entries_are_those_of_a_plain_reading() {
    let (tools, others) = (Cell::new(0), Cell::new(0));
    check(8_000, 40, |rng, size| {
        let lines = conversation(rng, size);
        let bytes = joined(&lines);
        let mut read = entries_known(ANTIGRAVITY, bytes.as_bytes(), LIMITS, KNOWN).unwrap();
        let entries: Vec<Entry> = read.by_ref().collect();
        let (expected, other_lines) = by_hand(&lines);
        ensure(shown(&entries) == expected, "the entries differ")?;
        ensure(read.other_lines() == other_lines, "the other lines differ")?;
        let calls = expected.iter().filter(|one| one.2 == Kind::Tool).count();
        tools.set(tools.get() + calls);
        others.set(others.get() + other_lines);

        let facts = facts_known(ANTIGRAVITY, bytes.as_bytes(), LIMITS, KNOWN).unwrap();
        ensure(facts.tools == calls as u64, "the calls of the facts")?;
        let sum = facts.prompts + facts.responses + facts.tools;
        ensure(sum == expected.len() as u64, "the counts of the facts")?;
        let ended = |entry: &Entry| entry.tool.is_some() || entry.end.is_none();
        ensure(entries.iter().all(ended), "an end")?;
        // Every response has 3 tokens, also one that is no entry.
        let mut highest = None;
        let mut replies = 0;
        for line in lines.iter().filter(|line| line.index.is_some()) {
            if line.index > highest {
                highest = line.index;
                replies += u64::from(matches!(line.says, Says::Reply { .. }));
            }
        }
        ensure(facts.tokens.unwrap_or(0) == 3 * replies, "the tokens")?;
        // The tokens of a line stand on one entry of it.
        let of_lines = |entry: &Entry| entry.tokens.is_some().then_some(entry.line);
        let mut stated: Vec<u64> = entries.iter().filter_map(of_lines).collect();
        let count = stated.len();
        stated.dedup();
        ensure(stated.len() == count, "the tokens stand twice")
    });
    assert!(tools.get() > 10_000 && others.get() > 10_000);
}

// REQ-NFR-008
#[test]
fn no_bytes_make_it_panic() {
    check(20_000, 12, |rng, size| {
        let mut input = joined(&conversation(rng, size)).into_bytes();
        for _ in 0..rng.below(2 * size) {
            let at = rng.below(input.len() + 1);
            let byte = if rng.one_in(2) {
                *rng.pick(b"\n\r\"\\{}[]:,09-")
            } else {
                rng.next() as u8
            };
            if at < input.len() && rng.one_in(2) {
                input[at] = byte;
            } else {
                input.insert(at, byte);
            }
        }
        let limits = Limits {
            lines: rng.next() % 20,
            calls: rng.below(4),
            edits: rng.below(3),
            ..LIMITS
        };
        let is_found = detect(&input, limits) == Some(ANTIGRAVITY);
        let found = facts_known(ANTIGRAVITY, &input, limits, KNOWN);
        let is_refused = match &found {
            Err(AdapterError::TooManyEntries { limit }) => *limit == limits.lines,
            found => found.is_ok(),
        };
        ensure(is_refused == is_found, "read and not recognised")?;
        if let Ok(facts) = &found {
            let entries = facts.prompts + facts.responses + facts.tools;
            ensure(entries <= limits.lines, "more entries than lines")?;
        }
        match entries_known(ANTIGRAVITY, &input, limits, KNOWN) {
            Ok(entries) => {
                ensure(found.is_ok(), "only `facts` refuses")?;
                entries.for_each(drop);
                Ok(())
            }
            Err(error) => ensure(found == Err(error), "the errors differ"),
        }
    });
}

// REQ-CAPTURE-006: the view reads the entries twice. A clone can be made between two calls of one line.
#[test]
fn a_clone_goes_on_from_the_same_place() {
    check(3_000, 30, |rng, size| {
        let bytes = joined(&conversation(rng, size));
        let mut reader = entries_known(ANTIGRAVITY, bytes.as_bytes(), LIMITS, KNOWN).unwrap();
        for _ in 0..rng.below(size + 1) {
            reader.next();
        }
        let mut clone = reader.clone();
        let same = reader.by_ref().eq(clone.by_ref());
        ensure(same, "the entries differ")?;
        ensure(reader.other_lines() == clone.other_lines(), "the counts")
    });
}

// REQ-CAPTURE-005: a conversation that goes on keeps its entries. Only a call that waited can get its result,
// and only where a line has no time can an end move to the time of a line that came later.
#[test]
fn what_is_read_stays_when_the_file_grows() {
    check(3_000, 30, |rng, size| {
        let lines = conversation(rng, size);
        let some = 1 + rng.below(lines.len());
        let read = |lines: &[Made]| {
            let bytes = joined(lines);
            let entries = entries_known(ANTIGRAVITY, bytes.as_bytes(), LIMITS, KNOWN);
            entries.unwrap().collect::<Vec<Entry>>()
        };
        let (before, after) = (read(&lines[..some]), read(&lines));
        ensure(before.len() <= after.len(), "an entry is gone")?;
        let is_timeless = |line: &Made| line.index.is_some() && line.second.is_none();
        let has_gap = lines[..some].iter().any(is_timeless);
        let is_moved = |before: &Entry, after: &Entry| {
            let moved = Entry {
                end: after.end,
                ..before.clone()
            };
            has_gap && before.kind == Kind::Tool && moved == *after
        };
        let mut pairs = before.iter().zip(&after);
        let same = pairs.all(|(before, after)| {
            let waited = before.tool.as_ref().map(|tool| tool.status) == Some(Status::Unknown);
            before == after || is_moved(before, after) || (waited && before.id == after.id)
        });
        ensure(same, "an entry changed")
    });
}
