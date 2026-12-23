//! This prints counts, and no value: transcripts are private, so there are numbers and names of the format in what it
//! prints, and no path, ID or text.
//!
//! It reads the session files of Claude Code below a directory.
//!
//! ```text
//! cargo run --release -p register-adapters --example claude_counts -- <directory>
//! cargo run --release -p register-adapters --example claude_counts -- <directory> read|entries|facts
//! cargo run --release -p register-adapters --example claude_counts -- 30 read|entries|facts
//! ```
//!
//! With a second word it takes only the largest file, or an invented one of so many MiB, and does only that with it, so
//! that the memory of the process says what the step needs. It is no part of the gate.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use register_adapters::{Entry, Format, Kind, Limits, Status, detect, entries, facts};
use register_core::detect::Custom;
use register_core::json::{self, Json};
use register_core::redaction::{Options, redact_transcript};

const CLAUDE: Format = Format::ClaudeCodeJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
const MIB: usize = 1024 * 1024;

/// The types of lines that were seen when the reader was written. Another one is a finding.
const KNOWN: &[&str] = &[
    "agent-name",
    "ai-title",
    "api-request",
    "api-request-blob",
    "api-request-route",
    "api-request-shape",
    "artifact-autoreact-ledger",
    "artifact-comment-monitor",
    "assistant",
    "atis-latch",
    "attachment",
    "bridge-session",
    "call-started",
    "cost-state",
    "custom-title",
    "data-flow-incomplete",
    "data-flow-records",
    "derived-from",
    "file-history-delta",
    "file-history-snapshot",
    "fork-context-ref",
    "frame-link",
    "last-prompt",
    "launched",
    "mode",
    "permission-mode",
    "pr-link",
    "queue-operation",
    "relocated",
    "repl-mode",
    "result",
    "session-owner",
    "started",
    "system",
    "tools-used",
    "user",
    "worktree-state",
];

#[derive(Default)]
struct Counts(BTreeMap<String, u64>);

impl Counts {
    fn add(&mut self, name: impl Into<String>, count: usize) {
        *self.0.entry(name.into()).or_default() += count as u64;
    }
}

fn find(directory: &Path, found: &mut Vec<(u64, PathBuf)>) -> Result<(), Box<dyn Error>> {
    for item in fs::read_dir(directory)? {
        let item = item?;
        let (kind, path) = (item.file_type()?, item.path());
        if kind.is_dir() {
            find(&path, found)?;
        } else if kind.is_file() && path.extension().is_some_and(|end| end == "jsonl") {
            found.push((item.metadata()?.len(), path));
        }
    }
    Ok(())
}

/// The value of a line, and its `type` if that can only be a name of the format.
fn value(line: &[u8]) -> (Option<Json>, String) {
    let value = json::parse(line.strip_suffix(b"\n").unwrap_or(line), LIMITS.line).ok();
    let is_name =
        |text: &&str| text.len() <= 30 && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    let name = match &value {
        None => "(not JSON)".to_string(),
        Some(value) => match value.get("type").and_then(Json::as_str).filter(is_name) {
            None => "(no type)".to_string(),
            Some(name) if KNOWN.contains(&name) => name.to_string(),
            Some(name) => format!("{name} (NOT KNOWN)"),
        },
    };
    (value, name)
}

/// Why a line of the conversation is no entry.
fn reason(value: &Json) -> &'static str {
    let is_true = |key| value.get(key).and_then(Json::as_bool) == Some(true);
    let items = value
        .get("message")
        .and_then(|message| message.get("content"));
    let items = items.and_then(Json::as_array).unwrap_or_default();
    let has = |kind| {
        items
            .iter()
            .any(|item| item.get("type").and_then(Json::as_str) == Some(kind))
    };
    match () {
        () if has("tool_result") => ": result of a call",
        () if is_true("isMeta") => ": isMeta",
        () if is_true("isCompactSummary") => ": isCompactSummary",
        () if has("thinking") => ": thinking",
        () if has("image") => ": only an image",
        () if has("server_tool_use") || has("advisor_tool_result") => {
            ": call of a tool on the server, or its result"
        }
        () => ": SOMETHING ELSE",
    }
}

/// Whether the diff of a shell call names files, or why not.
fn diff(value: &Json) -> Option<&'static str> {
    let diff = value.get("toolUseResult")?.get("bashEditDiff")?;
    let is_true = |key| diff.get(key).and_then(Json::as_bool) == Some(true);
    let more = diff.get("moreFiles").and_then(Json::as_u64).unwrap_or(0);
    let listed = |key| {
        diff.get(key)
            .and_then(Json::as_array)
            .map_or(0, <[Json]>::len)
    };
    Some(match () {
        () if is_true("shared") => "diffs that name no file: shared",
        () if is_true("unavailable") => "diffs that name no file: unavailable",
        () if (listed("files") as u64).saturating_add(more) > listed("changedFiles") as u64 => {
            "diffs that name no file: changedFiles is cut"
        }
        () if listed("changedFiles") == 0 => "diffs that name no file: nothing changed",
        () => "diffs that name files",
    })
}

/// Where the title of a session is from.
fn title_source(lines: &[&[u8]], title: Option<&str>) -> &'static str {
    let last = |kind: &str, key: &str| {
        let texts = lines.iter().rev().filter_map(|line| {
            let value = value(line).0?;
            let is_kind = value.get("type").and_then(Json::as_str) == Some(kind);
            value
                .get(key)
                .and_then(Json::as_str)
                .filter(|_| is_kind)
                .map(str::to_string)
        });
        texts
            .map(|text| !text.trim().is_empty())
            .next()
            .unwrap_or(false)
    };
    match title {
        None => "titles: none",
        Some(_) if last("custom-title", "customTitle") => "titles: custom",
        Some(_) if last("ai-title", "aiTitle") => "titles: generated",
        Some(_) => "titles: prompt",
    }
}

fn results(value: &Json) -> usize {
    let items = value
        .get("message")
        .and_then(|message| message.get("content"));
    let items = items.and_then(Json::as_array).unwrap_or_default();
    let is_result = |item: &&Json| item.get("type").and_then(Json::as_str) == Some("tool_result");
    items.iter().filter(is_result).count()
}

fn count(bytes: &[u8], counts: &mut Counts) {
    counts.add("files", 1);
    let lines: Vec<&[u8]> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
    counts.add("lines", lines.len());
    let recognised = detect(bytes, LIMITS) == Some(CLAUDE);
    if !recognised {
        counts.add("files not recognised", 1);
        for line in lines {
            counts.add(
                format!("line of a file not recognised: {}", value(line).1),
                1,
            );
        }
        return;
    }
    counts.add("files recognised", 1);
    let Ok(read) = entries(CLAUDE, bytes, LIMITS) else {
        counts.add("files refused by their header", 1);
        return;
    };
    let is_sub = read.header().parent.is_some();
    counts.add(
        if is_sub {
            "files of a sub-agent"
        } else {
            "files of a main session"
        },
        1,
    );
    let entries: Vec<Entry> = read.collect();
    let mut calls = 0;
    for entry in &entries {
        counts.add(format!("entries: {}", entry.kind.as_str()), 1);
        if entry.kind == Kind::Tool {
            calls += 1;
            let status = entry
                .tool
                .as_ref()
                .map_or(Status::Unknown, |tool| tool.status);
            counts.add(format!("calls: {}", status.as_str()), 1);
            counts.add("calls with files", usize::from(!entry.files.is_empty()));
            counts.add("files of calls", entry.files.len());
            counts.add(
                "files of calls with a relative path",
                entry
                    .files
                    .iter()
                    .filter(|file| !file.starts_with('/'))
                    .count(),
            );
        }
        counts.add("entries without a time", usize::from(entry.at.is_none()));
    }
    let most = counts
        .0
        .entry("most calls in one file".to_string())
        .or_default();
    *most = (*most).max(calls);
    let mut shown = entries.iter().map(|entry| entry.line).peekable();
    for (number, line) in (1..).zip(lines.iter().copied()) {
        let (value, name) = value(line);
        if name == "user" {
            if let Some(diff) = value.as_ref().and_then(diff) {
                counts.add(diff, 1);
            }
            counts.add("results in user lines", value.as_ref().map_or(0, results));
        }
        if shown.next_if_eq(&number).is_some() {
            continue;
        }
        let more = match (&value, name.as_str()) {
            (Some(value), "user" | "assistant") => reason(value),
            _ => "",
        };
        counts.add(format!("other line: {name}{more}"), 1);
    }
    match facts(CLAUDE, bytes, LIMITS) {
        Ok(facts) => {
            counts.add(
                "files with incomplete facts",
                usize::from(facts.is_partial()),
            );
            let kind = if is_sub { "sub-agent" } else { "main session" };
            let source = title_source(&lines, facts.title.as_deref());
            counts.add(format!("{source} ({kind})"), 1);
        }
        Err(_) => counts.add("files without facts", 1),
    }
    // What capture stores is the redacted file, and its entries have to be the same but for the secrets.
    let custom = Custom::none();
    let options = Options {
        custom: &custom,
        max_bytes: usize::MAX,
        line: LIMITS.line,
    };
    let Ok(redacted) = redact_transcript(bytes, &options) else {
        counts.add("files that redaction refuses", 1);
        return;
    };
    let skeleton = |entry: &Entry| {
        let status = entry.tool.as_ref().map(|tool| tool.status);
        (
            entry.line,
            entry.kind,
            entry.at,
            entry.end,
            status,
            entry.files.len(),
            entry.tokens,
        )
    };
    let same = register_adapters::entries(CLAUDE, redacted.transcript.as_bytes(), LIMITS)
        .is_ok_and(|after| {
            after
                .map(|entry| skeleton(&entry))
                .eq(entries.iter().map(skeleton))
        });
    counts.add(
        "files whose entries differ after redaction",
        usize::from(!same),
    );
}

/// A session of so many bytes: calls with results of a few kilobytes, and thinking.
fn invented(bytes: usize) -> Vec<u8> {
    let line = |number: usize, kind: &str, message: &str, more: &str| {
        let second = number / 1000 % 60;
        format!(
            r#"{{"type":"{kind}","sessionId":"s","uuid":"u{number}","timestamp":"2026-11-03T08:00:{second:02}.000Z","cwd":"/work/garden","version":"2.1.356","message":{message}{more}}}"#
        ) + "\n"
    };
    let reply = |number: usize, item: &str| {
        let message = format!(
            r#"{{"id":"m{number}","model":"m-1","usage":{{"input_tokens":1,"output_tokens":2}},"content":[{item}]}}"#
        );
        line(number, "assistant", &message, "")
    };
    let mut text = line(0, "user", r#"{"content":"Write the plan."}"#, "");
    let mut number = 1;
    while text.len() < bytes {
        let output = format!("line {number} of the output: ok, 0 failed;\\n").repeat(40);
        let call = format!(
            r#"{{"type":"tool_use","id":"t{number}","name":"Bash","input":{{"command":"cargo test"}}}}"#
        );
        let result = format!(
            r#"{{"content":[{{"type":"tool_result","tool_use_id":"t{number}","content":"{output}"}}]}}"#
        );
        let more = format!(r#","toolUseResult":{{"stdout":"{output}","interrupted":false}}"#);
        text += &reply(number, r#"{"type":"thinking","thinking":"One more step."}"#);
        text += &reply(number, &call);
        text += &line(number, "user", &result, &more);
        number += 1;
    }
    text.into_bytes()
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let source = arguments
        .first()
        .ok_or("name a directory, or a number of MiB")?;
    let mut found = Vec::new();
    let size = source.parse::<usize>().ok();
    if size.is_none() {
        find(Path::new(source), &mut found)?;
        found.sort();
    }
    if let Some(step) = arguments.get(1) {
        let bytes = match (size, found.last()) {
            (Some(size), _) => invented(size * MIB),
            (None, Some((_, path))) => fs::read(path)?,
            (None, None) => return Err("no file".into()),
        };
        let start = Instant::now();
        let read = match step.as_str() {
            "read" => 0,
            "entries" => entries(CLAUDE, &bytes, LIMITS)?.count(),
            "facts" => facts(CLAUDE, &bytes, LIMITS)?.tools as usize,
            _ => return Err("the step is read, entries or facts".into()),
        };
        let millis = start.elapsed().as_millis();
        println!(
            "{step}: {} bytes, {millis} ms, {read} entries or calls",
            bytes.len()
        );
        return Ok(());
    }
    let mut counts = Counts::default();
    for (size, path) in &found {
        for limit in [32, 128] {
            counts.add(
                format!("files over {limit} MiB"),
                usize::from(*size > (limit * MIB) as u64),
            );
        }
        count(&fs::read(path)?, &mut counts);
    }
    for (name, count) in counts.0 {
        println!("{count:9}  {name}");
    }
    Ok(())
}
