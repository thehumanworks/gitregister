//! Properties of the Claude Code reader over generated session files.

mod support;

use register_adapters::{
    Entry, Format, Kind, Known, Limits, Status, detect, entries, facts, session_known,
};
use register_core::json::{self, Json, write};
use support::{Rng, check, ensure};

const CLAUDE: Format = Format::ClaudeCodeJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;

fn string(text: &str) -> Json {
    Json::String(text.to_string())
}

fn object(members: Vec<(&str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

/// Any value, often of the wrong type for where it stands.
fn any_value(rng: &mut Rng, depth: usize) -> Json {
    match rng.below(if depth == 0 { 5 } else { 7 }) {
        0 => Json::Null,
        1 => Json::Bool(rng.one_in(2)),
        2 => Json::Number(
            rng.pick(&["-1", "1.5", "7", "99999999999999999999"])
                .to_string(),
        ),
        3 | 4 => string(rng.pick(&["", "x", "é\n\"\\\u{1}", "/w/a", "user", "text"])),
        5 => Json::Array(
            (0..rng.below(3))
                .map(|_| any_value(rng, depth - 1))
                .collect(),
        ),
        _ => {
            let key = *rng.pick(&["type", "text", "id", "a"]);
            object(vec![(key, any_value(rng, depth - 1))])
        }
    }
}

/// `fits`, or now and then something that does not.
fn mostly(rng: &mut Rng, fits: Json) -> Json {
    if rng.one_in(25) {
        any_value(rng, 2)
    } else {
        fits
    }
}

/// The members of a line of the conversation.
fn line(rng: &mut Rng, kind: &str, message: Vec<(&str, Json)>) -> Vec<(&'static str, Json)> {
    let (minute, second, millis) = (rng.below(60), rng.below(60), rng.below(1000));
    let time = format!("2026-11-03T08:{minute:02}:{second:02}.{millis:03}Z");
    let uuid = format!("u{}", rng.below(1000));
    let cwd = *rng.pick(&["/w", "/w", "/w/sub"]);
    let mut members = vec![("type", string(kind)), ("sessionId", string("s"))];
    for (key, fits) in [
        ("uuid", string(&uuid)),
        ("timestamp", string(&time)),
        ("cwd", string(cwd)),
        ("message", object(message)),
    ] {
        let value = mostly(rng, fits);
        members.push((key, value));
    }
    members
}

fn id(rng: &mut Rng) -> Json {
    let id = format!("t{}", rng.below(4));
    mostly(rng, string(&id))
}

fn text_item(rng: &mut Rng) -> Json {
    let text = string(rng.pick(&["", "do it", "ünï\nx"]));
    object(vec![("type", string("text")), ("text", mostly(rng, text))])
}

fn reply(rng: &mut Rng, item: Json) -> Json {
    let tokens = |rng: &mut Rng| {
        let number = Json::Number(rng.below(3000).to_string());
        mostly(rng, number)
    };
    let usage = object(vec![
        ("input_tokens", tokens(rng)),
        ("output_tokens", tokens(rng)),
    ]);
    let reply = format!("m{}", rng.below(5));
    let message = vec![
        ("id", mostly(rng, string(&reply))),
        ("model", string(rng.pick(&["m-1", "<synthetic>", "m-2"]))),
        ("usage", mostly(rng, usage)),
        ("content", mostly(rng, Json::Array(vec![item]))),
    ];
    object(line(rng, "assistant", message))
}

fn thinking_line(rng: &mut Rng) -> Json {
    let item = vec![("type", string("thinking")), ("thinking", string("hm"))];
    reply(rng, object(item))
}

fn call_line(rng: &mut Rng) -> Json {
    let input = object(vec![
        ("command", string("ls")),
        ("file_path", string("/w/a")),
        ("description", string("d")),
    ]);
    let name = string(rng.pick(&["Bash", "Edit", "Read"]));
    let item = vec![
        ("type", string("tool_use")),
        ("id", id(rng)),
        ("name", mostly(rng, name)),
        ("input", mostly(rng, input)),
    ];
    reply(rng, object(item))
}

fn result_line(rng: &mut Rng) -> Json {
    let is_error = Json::Bool(rng.one_in(3));
    let text = Json::Array(vec![text_item(rng)]);
    let item = object(vec![
        ("type", string("tool_result")),
        ("tool_use_id", id(rng)),
        ("content", mostly(rng, text)),
        ("is_error", mostly(rng, is_error)),
    ]);
    let content = mostly(rng, Json::Array(vec![item]));
    let mut members = line(rng, "user", vec![("content", content)]);
    let changed = Json::Array(vec![string("/w/b"), string("/w/b")]);
    let diff = object(vec![
        ("changedFiles", changed),
        ("shared", Json::Bool(rng.one_in(3))),
    ]);
    let extra = object(vec![
        ("interrupted", Json::Bool(rng.one_in(3))),
        ("bashEditDiff", diff),
    ]);
    members.push(("toolUseResult", mostly(rng, extra)));
    object(members)
}

fn prompt_line(rng: &mut Rng) -> Json {
    let content = if rng.one_in(2) {
        string("typed")
    } else {
        Json::Array(vec![text_item(rng), text_item(rng)])
    };
    let mut members = line(rng, "user", vec![("content", content)]);
    let flags = ["isMeta", "isCompactSummary", "isSidechain", "x", "x", "x"];
    members.push((*rng.pick(&flags), Json::Bool(rng.one_in(2))));
    object(members)
}

/// A line that is no part of the conversation.
fn bookkeeping(rng: &mut Rng) -> String {
    let kind = *rng.pick(&[
        "mode",
        "attachment",
        "system",
        "queue-operation",
        "User",
        "",
    ]);
    match rng.below(6) {
        0 => rng
            .pick(&["", "not JSON", "[]", "null", "{\"type\":\"user\""])
            .to_string(),
        1 => write(&object(vec![
            ("type", string(kind)),
            ("sessionId", string("s")),
        ])),
        _ => {
            let message = vec![("content", Json::Array(vec![text_item(rng)]))];
            write(&object(line(rng, kind, message)))
        }
    }
}

const START: &str = r#"{"type":"user","sessionId":"s","uuid":"u","cwd":"/w","isMeta":true,"message":{"content":"x"}}"#;

fn conversation(rng: &mut Rng) -> String {
    write(&match rng.below(7) {
        0 | 1 => call_line(rng),
        2 | 3 => result_line(rng),
        4 => prompt_line(rng),
        5 => thinking_line(rng),
        _ => {
            let item = text_item(rng);
            reply(rng, item)
        }
    })
}

/// A first line, and up to `size` lines after it.
fn session(rng: &mut Rng, size: usize) -> Vec<String> {
    let mut lines = vec![START.to_string()];
    for _ in 0..rng.below(size + 1) {
        lines.push(if rng.one_in(5) {
            bookkeeping(rng)
        } else {
            conversation(rng)
        });
    }
    lines
}

fn entries_of(lines: &[String]) -> Vec<Entry> {
    let bytes = lines.join("\n");
    entries(CLAUDE, bytes.as_bytes(), LIMITS)
        .expect("a session")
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
        let mut input = session(rng, size).join("\n").into_bytes();
        for _ in 0..rng.below(2 * size) {
            let at = rng.below(input.len() + 1);
            let byte = if rng.one_in(2) {
                *rng.pick(b"\n\r\"\\{}[]:,0")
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
        let is_found = detect(&input, limits) == Some(CLAUDE);
        let found = facts(CLAUDE, &input, limits);
        ensure(found.is_err() || is_found, "read and not recognised")?;
        let reader = entries(CLAUDE, &input, limits);
        let expected = reader.as_ref().map(|r| &r.header().session);
        let key = session_known(CLAUDE, &input, limits, Known::default());
        ensure(key.as_ref() == expected, "session or error differs")?;
        match reader {
            Ok(entries) => {
                ensure(found.is_ok(), "only `facts` refuses")?;
                entries.for_each(drop);
                Ok(())
            }
            Err(error) => ensure(found == Err(error), "the errors differ"),
        }
    });
}

// REQ-CAPTURE-001
#[test]
fn every_line_is_one_entry_or_one_other_line() {
    check(5_000, 40, |rng, size| {
        let lines = session(rng, size);
        let bytes = lines.join("\n");
        // No line starts after the last line feed.
        let count = bytes.split_inclusive('\n').count() as u64;
        let facts = facts(CLAUDE, bytes.as_bytes(), LIMITS).unwrap();
        let entries = entries_of(&lines);
        let shown = entries.len() as u64;
        ensure(
            shown + facts.other_lines == count,
            "a line is not counted once",
        )?;
        let sum = facts.prompts + facts.responses + facts.tools;
        ensure(sum == shown, "the counts of the facts")?;
        let mut ended = entries.iter().filter(|entry| entry.end.is_some());
        ensure(ended.all(|entry| entry.kind == Kind::Tool), "an end")
    });
}

/// Which calls have a result, by a plain search over the whole file: a result belongs to the first call before it that
/// has its ID and none yet. A call with the ID of one that still waits gets none.
fn paired_by_hand(lines: &[String]) -> Vec<bool> {
    let value = |line: &String| json::parse(line.as_bytes(), LIMITS.line).ok();
    let item = |line: &Json, kind: &str, key: &str| -> Option<Option<String>> {
        let items = line.get("message")?.get("content")?.as_array()?;
        let has = |item: &&Json| item.get("type").and_then(Json::as_str) == Some(kind);
        let item = items.iter().find(has)?;
        Some(item.get(key).and_then(Json::as_str).map(str::to_string))
    };
    let mut calls: Vec<(Option<String>, bool)> = Vec::new();
    for line in lines.iter().filter_map(value) {
        if line.get("isSidechain") == Some(&Json::Bool(true)) {
            continue;
        }
        let waits = |calls: &[(Option<String>, bool)], id: &Option<String>| {
            id.is_some() && calls.iter().any(|(other, done)| !done && other == id)
        };
        match line.get("type").and_then(Json::as_str) {
            Some("assistant") => {
                if let Some(id) = item(&line, "tool_use", "id") {
                    let id = if waits(&calls, &id) { None } else { id };
                    calls.push((id, false));
                }
            }
            Some("user") => {
                if let Some(id @ Some(_)) = item(&line, "tool_result", "tool_use_id") {
                    for (other, done) in &mut calls {
                        if !*done && *other == id {
                            *done = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    calls.into_iter().map(|(_, done)| done).collect()
}

// REQ-CAPTURE-001
#[test]
fn a_call_is_paired_as_a_plain_search_would() {
    let seen = std::cell::Cell::new(0);
    check(5_000, 40, |rng, size| {
        let lines = session(rng, size);
        let tools = entries_of(&lines)
            .into_iter()
            .filter_map(|entry| entry.tool);
        let got: Vec<bool> = tools.map(|tool| tool.status != Status::Pending).collect();
        seen.set(seen.get() + got.iter().filter(|paired| **paired).count());
        ensure(got == paired_by_hand(&lines), "the pairs differ")
    });
    assert!(seen.get() > 2_000, "{}", seen.get());
}

// REQ-NFR-007
#[test]
fn bookkeeping_lines_change_no_entry() {
    check(3_000, 30, |rng, size| {
        let mut plain = vec![START.to_string()];
        for _ in 0..rng.below(size + 1) {
            plain.push(conversation(rng));
        }
        let mut mixed = plain.clone();
        for _ in 0..rng.below(2 * size) {
            let line = bookkeeping(rng);
            mixed.insert(rng.below(mixed.len() + 1), line);
        }
        let same = without_lines(entries_of(&plain)) == without_lines(entries_of(&mixed));
        ensure(same, "an entry changed")
    });
}

// REQ-CAPTURE-006: also the tokens of a reply, which stand at its first line that is shown.
#[test]
fn thinking_lines_change_no_entry() {
    check(3_000, 30, |rng, size| {
        let with = session(rng, size);
        let mut without = with.clone();
        without.retain(|line| !line.contains(r#""type":"thinking""#));
        let same = without_lines(entries_of(&with)) == without_lines(entries_of(&without));
        ensure(same, "an entry changed")
    });
}

// REQ-CAPTURE-006: the view reads the entries twice.
#[test]
fn a_clone_goes_on_from_the_same_place() {
    check(3_000, 30, |rng, size| {
        let bytes = session(rng, size).join("\n");
        let mut reader = entries(CLAUDE, bytes.as_bytes(), LIMITS).expect("a session");
        for _ in 0..rng.below(size + 1) {
            reader.next();
        }
        let mut clone = reader.clone();
        let same = reader.by_ref().eq(clone.by_ref());
        ensure(same, "the entries differ")?;
        ensure(reader.other_lines() == clone.other_lines(), "the counts")
    });
}
