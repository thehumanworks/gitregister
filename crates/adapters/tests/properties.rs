//! Properties of the generic reader and the view over generated transcripts.

mod support;

use std::cell::Cell;

use register_adapters::{
    AdapterError, Entry, Facts, Format, Kind, Limits, Moment, detect, entries, facts, write_view,
};
use register_core::detect::Custom;
use register_core::json::{Json, write};
use register_core::record::derive_prompt;
use register_core::redaction::{Options, redact_transcript};
use support::{HEADER, Rng, check, ensure, facts_json, links, manifest, parse_json};

const GENERIC: Format = Format::GenericJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;

fn string(text: &str) -> Json {
    Json::String(text.to_string())
}

fn number(value: usize) -> Json {
    Json::Number(value.to_string())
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
    match rng.below(if depth == 0 { 6 } else { 8 }) {
        0 => Json::Null,
        1 => Json::Bool(rng.one_in(2)),
        2 => number(rng.below(3000)),
        3 => Json::Number(
            rng.pick(&["-1", "1.5", "1e3", "-0", "99999999999999999999"])
                .to_string(),
        ),
        4 | 5 => string(rng.pick(&["", "x", "two words", "é\n\"\\\u{1}", "/w/a", "prompt"])),
        6 => Json::Array(
            (0..rng.below(3))
                .map(|_| any_value(rng, depth - 1))
                .collect(),
        ),
        _ => object(vec![
            (
                *rng.pick(&["command", "name", "a"]),
                any_value(rng, depth - 1),
            ),
            (*rng.pick(&["b", "API_KEY", "a"]), any_value(rng, depth - 1)),
        ]),
    }
}

fn time(rng: &mut Rng) -> Json {
    let second = rng.below(60);
    match rng.below(4) {
        0 => number(1000 + rng.below(2000)),
        1 => string(&format!(
            "1970-01-01T00:{:02}:{second:02}Z",
            16 + rng.below(30)
        )),
        2 => string(&format!(
            "1970-01-01T01:20:{second:02}.{:03}+01:00",
            rng.below(1000)
        )),
        _ => any_value(rng, 1),
    }
}

/// A line of the generic format: any of its keys, with a value that mostly fits.
fn entry_line(rng: &mut Rng) -> Json {
    let kind = *rng.pick(&["prompt", "tool", "tool", "response"]);
    let mut members = vec![("kind", string(kind))];
    let add = |members: &mut Vec<(&str, Json)>, rng: &mut Rng, key, fits: Json| {
        if rng.one_in(2) {
            let value = if rng.one_in(5) {
                any_value(rng, 2)
            } else {
                fits
            };
            members.push((key, value));
        }
    };
    let at = time(rng);
    add(&mut members, rng, "at", at);
    let end = time(rng);
    add(&mut members, rng, "end", end);
    let text = string(rng.pick(&["", "do it", "line\nline", "ünï"]));
    add(&mut members, rng, "text", text);
    let command = string(rng.pick(&["git commit", "ls"]));
    let status = string(rng.pick(&["pending", "success", "failure", "cancelled", "other"]));
    let mut tool = vec![("status", status)];
    add(&mut tool, rng, "name", string("Bash"));
    add(&mut tool, rng, "args", object(vec![("command", command)]));
    add(&mut tool, rng, "summary", string("sum"));
    add(&mut tool, rng, "result", string("ok"));
    add(&mut members, rng, "tool", object(tool));
    let files = (0..rng.below(3)).map(|n| string(&format!("/w/{n}")));
    let files = Json::Array(files.collect());
    add(&mut members, rng, "files", files);
    add(&mut members, rng, "shell", Json::Bool(true));
    let cwd = string(rng.pick(&["/w", "/w/sub", "/other"]));
    add(&mut members, rng, "cwd", cwd);
    let tokens = number(rng.below(5000));
    add(&mut members, rng, "tokens", tokens);
    let mut line = object(members);
    if let Json::Object(members) = &mut line {
        let last = members.len() - 1;
        members.swap(rng.below(last + 1), last);
    }
    line
}

/// A header and up to `size` lines, some of which are no entries.
fn transcript(rng: &mut Rng, size: usize) -> Vec<Json> {
    let mut header = vec![
        ("gitregister", string("transcript")),
        ("v", number(1)),
        ("provider", string("a")),
        ("session", string("s")),
    ];
    if rng.one_in(2) {
        header.push(("parent", string("r")));
    }
    for key in ["agent", "client", "model", "version", "cwd"] {
        if rng.one_in(2) {
            let value = string(rng.pick(&["/w", "m-1", "My Agent"]));
            header.push((key, value));
        }
    }
    let mut lines = vec![object(header)];
    for _ in 0..rng.below(size + 1) {
        lines.push(match rng.below(8) {
            0 => any_value(rng, 2),
            1 => unknown_line(rng),
            _ => entry_line(rng),
        });
    }
    lines
}

/// An entry with a kind that the format does not have.
fn unknown_line(rng: &mut Rng) -> Json {
    let mut line = entry_line(rng);
    let unknown = [
        string("step"),
        string("Prompt"),
        string(""),
        Json::Null,
        number(1),
    ];
    if let Json::Object(members) = &mut line {
        for (key, value) in members {
            if key == "kind" {
                *value = rng.pick(&unknown).clone();
            }
        }
    }
    line
}

fn bytes(lines: &[Json]) -> Vec<u8> {
    let lines: Vec<String> = lines.iter().map(write).collect();
    lines.join("\n").into_bytes()
}

fn facts_of(bytes: &[u8]) -> Facts {
    facts(GENERIC, bytes, LIMITS).expect("a transcript")
}

fn entries_of(bytes: &[u8]) -> Vec<Entry> {
    entries(GENERIC, bytes, LIMITS)
        .expect("a transcript")
        .collect()
}

fn view_of(bytes: &[u8], facts: &Facts) -> String {
    let mut out = String::new();
    let entries = entries(GENERIC, bytes, LIMITS).expect("a transcript");
    write_view(&manifest(facts), &links(), Some(entries), &mut out).unwrap();
    out
}

// REQ-NFR-008
#[test]
fn no_bytes_make_it_panic() {
    let manifest = manifest(&facts_of(HEADER.as_bytes()));
    check(20_000, 12, |rng, size| {
        let mut input = if rng.one_in(3) {
            Vec::new()
        } else {
            bytes(&transcript(rng, size))
        };
        for _ in 0..rng.below(2 * size) {
            let at = rng.below(input.len() + 1);
            let byte = if rng.one_in(2) {
                *rng.pick(b"\n\r\"\\{}[]:,0-9TZ. ")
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
            edits: rng.below(3),
            calls: rng.below(3),
            directories: rng.below(3),
            ..LIMITS
        };
        detect(&input, limits);
        let found = facts(GENERIC, &input, limits);
        match entries(GENERIC, &input, limits) {
            Ok(entries) => {
                ensure(found.is_ok(), "only `facts` refuses")?;
                let mut out = String::new();
                write_view(&manifest, &[], Some(entries), &mut out).map_err(|_| "no view")?;
            }
            Err(error) => ensure(found == Err(error), "the errors differ")?,
        }
        Moment::parse(&String::from_utf8_lossy(&input));
        Ok(())
    });
}

// REQ-CAPTURE-003
#[test]
fn facts_and_entries_agree() {
    check(5_000, 30, |rng, size| {
        let lines = transcript(rng, size);
        let input = bytes(&lines);
        let (facts, entries) = (facts_of(&input), entries_of(&input));
        let count = |kind| entries.iter().filter(|entry| entry.kind == kind).count() as u64;
        ensure(facts.prompts == count(Kind::Prompt), "prompts")?;
        ensure(facts.responses == count(Kind::Response), "responses")?;
        ensure(facts.tools == count(Kind::Tool), "tools")?;
        let all = facts.prompts + facts.responses + facts.tools + facts.other_lines;
        ensure(all == lines.len() as u64 - 1, "a line is not counted once")?;
        let tokens: Vec<u64> = entries.iter().filter_map(|entry| entry.tokens).collect();
        let sum = (!tokens.is_empty()).then(|| tokens.iter().sum());
        ensure(facts.tokens == sum, "tokens")?;
        let mut times: Vec<u64> = entries
            .iter()
            .flat_map(|entry| [entry.at, entry.end])
            .filter_map(|at| Some(at?.seconds()))
            .collect();
        times.sort();
        let ends = facts
            .times
            .map(|t| (t.started.seconds(), t.ended.seconds()));
        ensure(
            ends == times.first().copied().zip(times.last().copied()),
            "times",
        )?;
        let files: usize = entries.iter().map(|entry| entry.files.len()).sum();
        ensure(facts.edits.items.len() == files, "edits")?;
        let calls = entries.iter().filter(|entry| entry.shell).count();
        ensure(facts.calls.items.len() == calls, "calls")?;
        let first = entries.iter().find(|entry| entry.kind == Kind::Prompt);
        let first = first.and_then(|entry| entry.text.as_ref());
        ensure(facts.title.as_ref() == first, "the title")?;
        let prompts = entries.iter().filter(|entry| entry.kind == Kind::Prompt);
        let mut texts = prompts.filter_map(|entry| entry.text.as_deref());
        ensure(facts.prompt == texts.find_map(derive_prompt), "the prompt")?;
        let is_listed = |entry: &Entry| match &entry.cwd {
            Some(cwd) => facts.directories.items.contains(cwd),
            None => facts.cwd.is_none(),
        };
        ensure(entries.iter().all(is_listed), "directories")
    });
}

// REQ-NFR-007
#[test]
fn unknown_keys_change_nothing() {
    check(3_000, 20, |rng, size| {
        let lines = transcript(rng, size);
        let before = bytes(&lines);
        let mut more = lines;
        let add = |members: &mut Vec<(String, Json)>, rng: &mut Rng| {
            for _ in 0..rng.below(3) {
                let key = *rng.pick(&["", "Kind", "kind ", "id", "subType", "time", "actor"]);
                let at = rng.below(members.len() + 1);
                members.insert(at, (key.to_string(), any_value(rng, 2)));
            }
        };
        for line in &mut more {
            if let Json::Object(members) = line {
                add(members, rng);
                for (key, value) in members {
                    if let (true, Json::Object(tool)) = (key == "tool", value) {
                        add(tool, rng);
                    }
                }
            }
        }
        let after = bytes(&more);
        let (facts, facts_after) = (facts_of(&before), facts_of(&after));
        ensure(facts == facts_after, "the facts changed")?;
        let same = view_of(&before, &facts) == view_of(&after, &facts_after);
        ensure(same, "the view changed")
    });
}

/// The view without the IDs of its entries, which are line numbers in this format.
fn without_ids(view: &str) -> Json {
    let mut view = parse_json(view);
    if let Json::Object(members) = &mut view {
        for (key, value) in members {
            if let (true, Json::Array(entries)) = (key == "transcript", value) {
                for entry in entries {
                    if let Json::Object(members) = entry {
                        members.retain(|(key, _)| key != "id");
                    }
                }
            }
        }
    }
    view
}

// REQ-NFR-007
#[test]
fn lines_of_an_unknown_kind_change_only_their_count() {
    check(3_000, 20, |rng, size| {
        let lines = transcript(rng, size);
        let before = bytes(&lines);
        let added = 1 + rng.below(4);
        let mut more = lines.clone();
        for _ in 0..added {
            let at = 1 + rng.below(more.len());
            more.insert(at, unknown_line(rng));
        }
        let after = bytes(&more);
        let (facts, mut facts_after) = (facts_of(&before), facts_of(&after));
        let view = view_of(&before, &facts);
        let same = without_ids(&view) == without_ids(&view_of(&after, &facts_after));
        ensure(same, "the view changed")?;
        let expected = facts.other_lines + added as u64;
        ensure(facts_after.other_lines == expected, "the count is wrong")?;
        facts_after.other_lines = facts.other_lines;
        ensure(facts == facts_after, "the facts changed")?;

        let mut more = lines;
        more.push(unknown_line(rng));
        let at_the_end = view_of(&bytes(&more), &facts);
        ensure(view == at_the_end, "a last line changed the view")
    });
}

/// Checks the shape of the contract: the keys of each object, in order, and the types of what is not free.
fn is_contract(view: &Json) -> Result<(), &'static str> {
    let keys = |value: &Json| -> Vec<String> {
        let members = value.as_object().unwrap_or_default();
        members.iter().map(|(key, _)| key.clone()).collect()
    };
    let is_text_or_null =
        |value: Option<&Json>| matches!(value, Some(Json::String(_) | Json::Null));
    let expected = [
        "contractVersion",
        "id",
        "title",
        "status",
        "statusLabel",
        "provider",
        "actor",
        "startedAt",
        "endedAt",
        "summary",
        "links",
        "metrics",
        "transcript",
        "access",
        "origin",
    ];
    ensure(keys(view) == expected, "the keys of the view")?;
    let get = |key| view.get(key).unwrap_or(&Json::Null);
    let provider = ["kind", "label", "agent", "model", "client", "version"];
    ensure(
        keys(get("provider")) == provider,
        "the keys of the provider",
    )?;
    let metrics = ["steps", "tokens", "costUsd", "activeDurationMs"];
    ensure(keys(get("metrics")) == metrics, "the keys of the metrics")?;
    let access = ["level", "reason", "transcriptAvailable", "redacted"];
    ensure(keys(get("access")) == access, "the keys of the access")?;
    let origin = ["adapter", "nativeId", "url"];
    ensure(keys(get("origin")) == origin, "the keys of the origin")?;
    for link in get("links").as_array().ok_or("the links")? {
        ensure(
            keys(link) == ["type", "ref", "title", "url"],
            "the keys of a link",
        )?;
    }
    for entry in get("transcript").as_array().ok_or("the transcript")? {
        let expected = ["id", "kind", "at", "actor", "text", "tool", "subType"];
        ensure(keys(entry) == expected, "the keys of an entry")?;
        ensure(entry.get("id").and_then(Json::as_str).is_some(), "an ID")?;
        ensure(entry.get("text").and_then(Json::as_str).is_some(), "a text")?;
        ensure(is_text_or_null(entry.get("at")), "a time")?;
        match entry.get("tool") {
            Some(Json::Null) => {}
            Some(tool) => {
                let expected = ["name", "args", "summary", "result", "status"];
                ensure(keys(tool) == expected, "the keys of a tool call")?;
                ensure(is_text_or_null(tool.get("name")), "a name")?;
                ensure(is_text_or_null(tool.get("summary")), "a summary")?;
                ensure(is_text_or_null(tool.get("result")), "a result")?;
                ensure(
                    tool.get("status").and_then(Json::as_str).is_some(),
                    "a status",
                )?;
            }
            None => return Err("no tool"),
        }
    }
    Ok(())
}

// REQ-CAPTURE-006
#[test]
fn the_view_is_json_with_the_keys_of_the_contract() {
    check(3_000, 20, |rng, size| {
        let input = bytes(&transcript(rng, size));
        let facts = facts_of(&input);
        let view = view_of(&input, &facts);
        let value = parse_json(&view);
        ensure(write(&value) == view, "the view is not compact")?;
        is_contract(&value)?;
        let entries = value.get("transcript").and_then(Json::as_array).unwrap();
        let steps = value.get("metrics").and_then(|m| m.get("steps")).unwrap();
        ensure(steps.as_u64() == Some(entries.len() as u64), "steps")
    });
}

/// Secrets of several kinds, in two pieces each so that no scanner takes this file for a leak.
const SECRETS: &[(&str, &str)] = &[
    ("gh", "p_a1B2c3D4e5F6a1B2c3D4e5F6a1B2c3D4e5F6"),
    ("gl", "pat-a1B2c3D4e5F6a1B2c3D4"),
    ("sk-", "ant-api03-a1B2c3D4e5F6a1B2c3D4e5F6a1B2c3D4e5F6"),
    ("AKI", "AQ3EGRZ7TKPLW2XVB"),
    ("wxyzzy ", "é \"quoted\" \\ literal"),
];

/// Puts a secret into every string below `value`, keys of `args` too. The words that make a line an entry with a
/// time and a status stay, apart from a few: those lines lose the same thing before and after redaction.
fn plant(rng: &mut Rng, value: &mut Json, key: &str, keys_too: bool) {
    match value {
        Json::String(text) => {
            let fixed = [
                "gitregister",
                "provider",
                "session",
                "parent",
                "kind",
                "at",
                "end",
                "status",
            ];
            let in_entries = ["kind", "at", "end", "status"];
            if !fixed.contains(&key) || in_entries.contains(&key) && rng.one_in(20) {
                let (a, b) = rng.pick(SECRETS);
                *text = match rng.below(3) {
                    0 => format!("{a}{b}"),
                    1 => format!("{text} {a}{b}"),
                    _ => format!("{a}{b} {text} {a}{b}"),
                };
            }
        }
        Json::Array(items) => {
            for item in items {
                plant(rng, item, key, keys_too);
            }
        }
        Json::Object(members) => {
            for (name, member) in members {
                plant(rng, member, name, keys_too || name == "args");
                if keys_too && rng.one_in(3) {
                    let (a, b) = rng.pick(SECRETS);
                    *name = format!("{a}{b}");
                }
            }
        }
        _ => {}
    }
}

fn redact(input: &[u8], custom: &Custom) -> Vec<u8> {
    let options = Options {
        custom,
        max_bytes: usize::MAX,
        line: LIMITS.line,
    };
    let outcome = redact_transcript(input, &options).expect("redacted");
    outcome.transcript.as_bytes().to_vec()
}

fn literals() -> Custom {
    let (a, b) = SECRETS[SECRETS.len() - 1];
    Custom::new(&[format!("{a}{b}")], &[]).expect("a literal")
}

/// True when the text of a JSON value holds one of the secrets.
fn holds_a_secret(text: &str) -> bool {
    SECRETS.iter().any(|(a, b)| {
        let in_json = write(&string(&[*a, *b].concat()));
        text.contains(&in_json[1..in_json.len() - 1])
    })
}

// REQ-REDACT-001, REQ-CAPTURE-006
#[test]
fn redacting_first_changes_no_count_time_or_kind_and_leaves_no_secret() {
    let custom = literals();
    let seen = Cell::new([0; 2]);
    check(3_000, 20, |rng, size| {
        let mut lines = transcript(rng, size);
        for line in &mut lines {
            plant(rng, line, "", false);
        }
        let mut source = bytes(&lines);
        if rng.one_in(3) {
            let (a, b) = rng.pick(SECRETS);
            source.extend_from_slice(format!("\nno JSON: {a}{b}").as_bytes());
        }
        let redacted = redact(&source, &custom);
        let (before, after) = (facts_of(&source), facts_of(&redacted));
        ensure(before.session == after.session, "the session")?;
        ensure(before.parent == after.parent, "the parent")?;
        ensure(before.times == after.times, "the first and last time")?;
        let counts = |facts: &Facts| {
            let Facts {
                prompts,
                responses,
                tools,
                tokens,
                other_lines,
                edits,
                calls,
                ..
            } = facts;
            let lists = (edits.items.len(), calls.items.len());
            (*prompts, *responses, *tools, *tokens, *other_lines, lists)
        };
        ensure(counts(&before) == counts(&after), "a count")?;
        let same_times = before
            .edits
            .items
            .iter()
            .zip(&after.edits.items)
            .all(|(a, b)| a.at == b.at)
            && before
                .calls
                .items
                .iter()
                .zip(&after.calls.items)
                .all(|(a, b)| (a.start, a.end) == (b.start, b.end));
        ensure(same_times, "the time of an edit or a call")?;

        let (entries, redacted_entries) = (entries_of(&source), entries_of(&redacted));
        ensure(
            entries.len() == redacted_entries.len(),
            "the number of entries",
        )?;
        for (a, b) in entries.iter().zip(&redacted_entries) {
            ensure((a.line, a.kind) == (b.line, b.kind), "a line or a kind")?;
            ensure((a.at, a.end) == (b.at, b.end), "a time")?;
            ensure(
                (a.shell, a.tokens) == (b.shell, b.tokens),
                "shell or tokens",
            )?;
            let status = |entry: &Entry| entry.tool.as_ref().map(|tool| tool.status);
            ensure(status(a) == status(b), "a status")?;
        }

        let in_source = [write(&facts_json(&before)), view_of(&source, &before)];
        let in_redacted = [write(&facts_json(&after)), view_of(&redacted, &after)];
        let [facts, view] = seen.get();
        let found = in_source.map(|text| usize::from(holds_a_secret(&text)));
        seen.set([facts + found[0], view + found[1]]);
        ensure(!holds_a_secret(&in_redacted[0]), "a secret in the facts")?;
        ensure(!holds_a_secret(&in_redacted[1]), "a secret in the view")
    });
    // Without redaction they are there, so the check can see them.
    assert!(
        seen.get().iter().all(|&count| count > 1_500),
        "{:?}",
        seen.get()
    );
}

// REQ-REDACT-001: the key of a session goes into records, so one that is a secret is refused and not repaired.
#[test]
fn a_session_id_that_is_a_secret_is_refused_once_it_is_redacted() {
    let secret = SECRETS[0].0.to_string() + SECRETS[0].1;
    let header = HEADER.replace(r#""s""#, &format!("{secret:?}"));
    assert!(facts(GENERIC, header.as_bytes(), LIMITS).is_ok());
    let redacted = redact(header.as_bytes(), &Custom::none());
    let error = facts(GENERIC, &redacted, LIMITS).expect_err("refused");
    assert_eq!(error, AdapterError::BadValue("session"));
}

// REQ-CAPTURE-010, REQ-REDACT-001: the same for the ID of its parent.
#[test]
fn a_parent_that_is_a_secret_is_refused_once_it_is_redacted() {
    let secret = SECRETS[0].0.to_string() + SECRETS[0].1;
    let header = HEADER.replace('}', &format!(r#","parent":{secret:?}}}"#));
    assert!(facts(GENERIC, header.as_bytes(), LIMITS).is_ok());
    let redacted = redact(header.as_bytes(), &Custom::none());
    let error = facts(GENERIC, &redacted, LIMITS).expect_err("refused");
    assert_eq!(error, AdapterError::BadValue("parent"));
}

/// Known limit: a marker can turn a line that was not JSON into one that is (FORMATS section 5), so the stored
/// transcript can have an entry that the source did not. Facts of the stored bytes agree with what readers show.
#[test]
fn known_limit_redaction_can_make_an_entry_out_of_text() {
    let custom = Custom::new(&[r"x\qy".to_string()], &[]).expect("a literal");
    let source = [HEADER, r#"{"kind":"prompt","text":"x\qy"}"#].join("\n");
    let before = facts_of(source.as_bytes());
    let after = facts_of(&redact(source.as_bytes(), &custom));
    assert_eq!((before.prompts, before.other_lines), (0, 1));
    assert_eq!((after.prompts, after.other_lines), (1, 0));
}
