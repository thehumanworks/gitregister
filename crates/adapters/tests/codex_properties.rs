//! Properties of the Codex reader over generated rollout files.

mod support;

use std::cell::Cell;

use register_adapters::{Entry, Format, Kind, Limits, detect, entries, facts};
use support::{Rng, check, ensure};

const CODEX: Format = Format::CodexJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;

/// A value, often of the wrong type for where it stands.
fn any_value(rng: &mut Rng) -> String {
    let values = [
        "null",
        "true",
        "-1",
        "1.5",
        "7",
        "99999999999999999999",
        r#""""#,
        r#""x""#,
        r#""/w/a""#,
        r#""file:///%""#,
        "[]",
        r#"[{"type":"text"}]"#,
        r#"{"type":"text","text":"a"}"#,
    ];
    rng.pick(&values).to_string()
}

/// `fits`, or now and then something that does not.
fn mostly(rng: &mut Rng, fits: &str) -> String {
    if rng.one_in(25) {
        any_value(rng)
    } else {
        fits.to_string()
    }
}

/// An object with these members, whose values fit most of the time.
fn object(rng: &mut Rng, members: &[(&str, &str)]) -> String {
    let members: Vec<String> = members
        .iter()
        .map(|(key, value)| format!("{key:?}:{}", mostly(rng, value)))
        .collect();
    format!("{{{}}}", members.join(","))
}

fn line(rng: &mut Rng, kind: &str, payload: &str) -> String {
    let time = format!(
        r#""2026-11-03T08:{:02}:{:02}.{:03}Z""#,
        rng.below(60),
        rng.below(60),
        rng.below(1000)
    );
    let kind = format!("{kind:?}");
    object(
        rng,
        &[("timestamp", &time), ("type", &kind), ("payload", payload)],
    )
}

fn event(rng: &mut Rng, kind: &str, members: &[(&str, &str)]) -> String {
    let kind = format!("{kind:?}");
    let payload = object(rng, &[&[("type", kind.as_str())], members].concat());
    line(rng, "event_msg", &payload)
}

fn item(rng: &mut Rng) -> String {
    let status = *rng.pick(&[r#""completed""#, r#""failed""#]);
    let code = *rng.pick(&["0", "1", "-1"]);
    let text = *rng.pick(&["a", "<x>", "ünï", ""]);
    let content = format!(r#"[{{"type":"text","text":{text:?}}}]"#);
    let (kind, members): (&str, Vec<(&str, &str)>) = match rng.below(6) {
        0 => ("UserMessage", vec![("content", &content)]),
        1 => ("AgentMessage", vec![("content", &content)]),
        2 => (
            "CommandExecution",
            vec![
                ("command", r#"["sh","-c","it's"]"#),
                ("cwd", r#""file:///w/a%20b""#),
                ("aggregated_output", r#""abcdef12""#),
                ("exit_code", code),
                ("status", status),
            ],
        ),
        3 => (
            "FileChange",
            vec![
                (
                    "changes",
                    r#"{"/w/a":{"type":"update","move_path":"/w/b"}}"#,
                ),
                ("status", status),
            ],
        ),
        4 => (
            "McpToolCall",
            vec![("server", r#""s""#), ("tool", r#""t""#), ("status", status)],
        ),
        _ => ("Reasoning", vec![]),
    };
    let kind = format!("{kind:?}");
    let duration = r#"{"secs":1,"nanos":5000000}"#;
    let common = [
        ("type", kind.as_str()),
        ("id", r#""i""#),
        ("duration", duration),
    ];
    let item = object(rng, &[&common[..], &members].concat());
    let start = rng.below(9_000_000).to_string();
    let end = rng.below(9_000_000).to_string();
    let mut times = vec![("item", item.as_str()), ("completed_at_ms", &end)];
    if rng.one_in(2) {
        times.push(("started_at_ms", &start));
    }
    event(rng, "item_completed", &times)
}

fn tokens(rng: &mut Rng) -> String {
    let total = rng.below(4).to_string();
    let total = format!(r#"{{"total_tokens":{total}}}"#);
    let last = [5, 3, 9].map(|bound| rng.below(bound).to_string());
    let last = object(
        rng,
        &[
            ("input_tokens", &last[0]),
            ("cached_input_tokens", &last[1]),
            ("output_tokens", &last[2]),
        ],
    );
    let info = object(
        rng,
        &[("total_token_usage", &total), ("last_token_usage", &last)],
    );
    event(rng, "token_count", &[("info", &info)])
}

/// A line that is read in a file with items.
fn happened(rng: &mut Rng) -> String {
    match rng.below(8) {
        0 => {
            let trigger = *rng.pick(&["user", "guardian_review"]);
            let turn = format!(r#"{{"turn_trigger":{trigger:?}}}"#);
            event(rng, "task_started", &[("turn_attribution", &turn)])
        }
        1 => {
            let model = format!(r#"{{"model":"m-{}"}}"#, rng.below(3));
            line(rng, "turn_context", &model)
        }
        2 => tokens(rng),
        _ => item(rng),
    }
}

/// A line of what went to the model or came from it.
fn sent(rng: &mut Rng) -> String {
    let id = format!(r#""c{}""#, rng.below(4));
    let role = *rng.pick(&[r#""user""#, r#""assistant""#, r#""developer""#]);
    let payload = match rng.below(5) {
        0 => {
            let content = r#"[{"type":"input_text","text":"a"}]"#;
            let members = [
                ("type", r#""message""#),
                ("role", role),
                ("content", content),
            ];
            object(rng, &members)
        }
        1 | 2 => {
            let kind = *rng.pick(&[r#""function_call""#, r#""custom_tool_call""#]);
            let members = [
                ("type", kind),
                ("call_id", &id),
                ("name", r#""n""#),
                ("arguments", r#""{}""#),
            ];
            object(rng, &members)
        }
        _ => {
            let kind = *rng.pick(&[r#""function_call_output""#, r#""custom_tool_call_output""#]);
            object(
                rng,
                &[("type", kind), ("call_id", &id), ("output", r#""o""#)],
            )
        }
    };
    line(rng, "response_item", &payload)
}

/// A line that is never read in a file with items.
fn bookkeeping(rng: &mut Rng) -> String {
    match rng.below(4) {
        0 => rng
            .pick(&["", "not JSON", "[]", "null", r#"{"type":"event_msg""#])
            .to_string(),
        1 => r#"{"type":"world_state","payload":{"type":"item_completed","item":{}}}"#.to_string(),
        // Built whole: a value that does not fit could make it a line of another type.
        2 => r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#.to_string(),
        _ => {
            let line = sent(rng);
            let is_whole = line.contains(r#""type":"response_item""#);
            if is_whole { line } else { String::new() }
        }
    }
}

const START: &str = r#"{"ordinal":0,"type":"session_meta","payload":{"id":"t","cwd":"/w"}}"#;
/// An item that is no entry.
const ITEM: &str =
    r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Reasoning"}}}"#;

/// A first line, and up to `size` lines after it. One in three files has no items.
fn thread(rng: &mut Rng, size: usize) -> Vec<String> {
    let has_items = !rng.one_in(3);
    let mut lines = vec![START.to_string()];
    for _ in 0..rng.below(size + 1) {
        lines.push(match rng.below(8) {
            0 => bookkeeping(rng),
            1 => tokens(rng),
            2 | 3 => sent(rng),
            4 if rng.one_in(8) => START.replace("\"t\"", "\"other\""),
            _ if has_items => happened(rng),
            _ => sent(rng),
        });
    }
    lines
}

fn entries_of(lines: &[String]) -> Vec<Entry> {
    let bytes = lines.join("\n");
    entries(CODEX, bytes.as_bytes(), LIMITS)
        .expect("a thread")
        .collect()
}

/// The entries as they are wherever their lines stand.
fn without_lines(mut entries: Vec<Entry>) -> Vec<Entry> {
    for entry in &mut entries {
        entry.line = 0;
    }
    entries
}

// REQ-NFR-008
#[test]
fn no_bytes_make_it_panic() {
    check(20_000, 12, |rng, size| {
        let mut input = thread(rng, size).join("\n").into_bytes();
        for _ in 0..rng.below(2 * size) {
            let at = rng.below(input.len() + 1);
            let byte = if rng.one_in(2) {
                *rng.pick(b"\n\r\"\\{}[]:,0%'")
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
        let is_found = detect(&input, limits) == Some(CODEX);
        let found = facts(CODEX, &input, limits);
        ensure(found.is_err() || is_found, "read and not recognised")?;
        match entries(CODEX, &input, limits) {
            Ok(entries) => {
                ensure(found.is_ok(), "only `facts` refuses")?;
                entries.for_each(drop);
                Ok(())
            }
            Err(error) => ensure(found == Err(error), "the errors differ"),
        }
    });
}

// REQ-CAPTURE-002
#[test]
fn every_line_after_the_first_is_one_entry_or_one_other_line() {
    let seen = Cell::new(0);
    check(5_000, 40, |rng, size| {
        let lines = thread(rng, size);
        let bytes = lines.join("\n");
        // No line starts after the last line feed.
        let count = bytes.split_inclusive('\n').count() as u64;
        let facts = facts(CODEX, bytes.as_bytes(), LIMITS).unwrap();
        let entries = entries_of(&lines);
        let shown = entries.len() as u64;
        seen.set(seen.get() + shown);
        ensure(
            1 + shown + facts.other_lines == count,
            "a line is not counted once",
        )?;
        let sum = facts.prompts + facts.responses + facts.tools;
        ensure(sum == shown, "the counts of the facts")?;
        let stated = entries.iter().filter(|entry| entry.tokens.is_some());
        ensure(stated.count() <= 1, "the tokens stand twice")?;
        let mut ended = entries.iter().filter(|entry| entry.end.is_some());
        ensure(ended.all(|entry| entry.kind == Kind::Tool), "an end")
    });
    assert!(seen.get() > 10_000, "{}", seen.get());
}

// REQ-CAPTURE-006, REQ-NFR-007: also what was sent, which states again what happened.
#[test]
fn other_lines_change_no_entry() {
    check(3_000, 30, |rng, size| {
        let mut plain = vec![START.to_string(), ITEM.to_string()];
        for _ in 0..rng.below(size + 1) {
            plain.push(happened(rng));
        }
        let mut mixed = plain.clone();
        for _ in 0..rng.below(2 * size) {
            let line = bookkeeping(rng);
            mixed.insert(1 + rng.below(mixed.len()), line);
        }
        let same = without_lines(entries_of(&plain)) == without_lines(entries_of(&mixed));
        ensure(same, "an entry changed")
    });
}

// REQ-CAPTURE-010: whatever another thread did before this one began, it changes nothing here.
#[test]
fn carried_history_changes_nothing() {
    check(3_000, 30, |rng, size| {
        // Both files have items, or neither has: the lines that are read depend on it.
        let has_items = rng.one_in(2);
        let lines = |rng: &mut Rng| -> Vec<String> {
            let count = rng.below(size + 1);
            let one = |_| if has_items { happened(rng) } else { sent(rng) };
            (0..count).map(one).collect()
        };
        let (theirs, ours) = (lines(rng), lines(rng));
        let marked = if has_items { ITEM } else { "{}" }.to_string();
        let plain = [vec![START.to_string(), marked], ours.clone()].concat();
        let start = START.replacen("\"id\"", r#""subagent_history_start_ordinal":9,"id""#, 1);
        let numbered = if has_items {
            ITEM.replacen('{', r#"{"ordinal":9,"#, 1)
        } else {
            r#"{"ordinal":9}"#.to_string()
        };
        let by_number = [vec![start], theirs, vec![numbered], ours].concat();
        let summary = |lines: &[String]| {
            let mut facts = facts(CODEX, lines.join("\n").as_bytes(), LIMITS).expect("a thread");
            facts.other_lines = 0;
            (facts, without_lines(entries_of(lines)))
        };
        let expected = summary(&plain);
        ensure(summary(&by_number) == expected, "history counts")
    });
}

/// Which calls have an output, by a plain search over the whole file: an output belongs to the first call before it that
/// has its ID and none yet. A call with the ID of one that still waits gets none.
fn paired_by_hand(lines: &[String]) -> Vec<bool> {
    let id = |line: &str| {
        let (_, rest) = line.split_once(r#""call_id":""#)?;
        rest.split_once('"').map(|(id, _)| id.to_string())
    };
    let mut calls: Vec<(Option<String>, bool)> = Vec::new();
    for line in lines {
        let id = id(line);
        let waiting = |calls: &[(Option<String>, bool)]| {
            let place = calls.iter().position(|(other, done)| !done && *other == id);
            place.filter(|_| id.is_some())
        };
        if line.contains(r#"_call""#) {
            let id = id.clone().filter(|_| waiting(&calls).is_none());
            calls.push((id, false));
        } else if line.contains(r#"_call_output""#)
            && let Some(place) = waiting(&calls)
        {
            calls[place].1 = true;
        }
    }
    calls.into_iter().map(|(_, done)| done).collect()
}

// REQ-CAPTURE-002
#[test]
fn a_call_that_was_sent_is_paired_as_a_plain_search_would() {
    let seen = Cell::new(0);
    check(5_000, 40, |rng, size| {
        let mut lines = vec![START.to_string()];
        for _ in 0..rng.below(size + 1) {
            let line = sent(rng);
            if line.contains(r#""type":"response_item""#) {
                lines.push(line);
            }
        }
        let tools = entries_of(&lines)
            .into_iter()
            .filter_map(|entry| entry.tool);
        let got: Vec<bool> = tools
            .map(|tool| tool.status != register_adapters::Status::Pending)
            .collect();
        seen.set(seen.get() + got.iter().filter(|paired| **paired).count());
        ensure(got == paired_by_hand(&lines), "the pairs differ")
    });
    assert!(seen.get() > 2_000, "{}", seen.get());
}

// REQ-CAPTURE-006: the view reads the entries twice.
#[test]
fn a_clone_goes_on_from_the_same_place() {
    check(3_000, 30, |rng, size| {
        let bytes = thread(rng, size).join("\n");
        let mut reader = entries(CODEX, bytes.as_bytes(), LIMITS).expect("a thread");
        for _ in 0..rng.below(size + 1) {
            reader.next();
        }
        let mut clone = reader.clone();
        let same = reader.by_ref().eq(clone.by_ref());
        ensure(same, "the entries differ")?;
        ensure(reader.other_lines() == clone.other_lines(), "the counts")
    });
}
