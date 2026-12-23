//! This prints counts, and no value: transcripts are private, so there are numbers and names of the format in what it
//! prints, and no path, ID or text.
//!
//! It reads the rollout files of Codex below a directory. Those that Codex has compressed (`.jsonl.zst`) are unpacked by
//! the `python3` of the dev shell and are never written anywhere.
//!
//! ```text
//! cargo run --release -p register-adapters --example codex_counts -- <directory>
//! cargo run --release -p register-adapters --example codex_counts -- <directory> read|entries|facts
//! cargo run --release -p register-adapters --example codex_counts -- 30 read|entries|facts
//! ```
//!
//! With a second word it takes only the largest file that is not compressed, or an invented one of so many MiB, and does
//! only that with it, so that the memory of the process says what the step needs. It is no part of the gate.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use register_adapters::{
    Call, CodexPart, Entry, Format, Kind, Limits, Moment, Name, Status, codex_join, codex_order,
    codex_transcripts, detect, entries, facts,
};
use register_core::detect::Custom;
use register_core::json::{self, Json};
use register_core::link::HexWords;
use register_core::redaction::{Options, redact_transcript};
use register_kernel::sha256::digest;

const CODEX: Format = Format::CodexJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
const MIB: usize = 1024 * 1024;

/// The types of lines, events, items and sent things that were seen when the reader was written. Another one is a finding.
const KNOWN: &[&str] = &[
    "compacted",
    "event_msg",
    "inter_agent_communication_metadata",
    "realtime_item",
    "response_item",
    "retained_context",
    "session_meta",
    "token_usage_record",
    "turn_context",
    "world_state",
    // Events.
    "agent_message",
    "agent_reasoning",
    "context_compacted",
    "item_completed",
    "mcp_tool_call_end",
    "patch_apply_end",
    "raw_response_completed",
    "task_complete",
    "task_started",
    "thread_goal_updated",
    "thread_settings_applied",
    "token_count",
    "turn_aborted",
    "user_message",
    "web_search_end",
    // Items.
    "AgentMessage",
    "CollabAgentToolCall",
    "CommandExecution",
    "ContextCompaction",
    "DynamicToolCall",
    "EnteredReviewMode",
    "Extension",
    "FileChange",
    "FunctionCallOutput",
    "HookPrompt",
    "ImageView",
    "McpToolCall",
    "Reasoning",
    "SubAgentActivity",
    "UserMessage",
    "WebSearch",
];

/// Reads a list of paths and writes the unpacked size and bytes of each.
const UNPACK: &str = "
import sys, compression.zstd as zstd
for path in sys.stdin.buffer:
    data = zstd.decompress(open(path[:-1], 'rb').read())
    sys.stdout.buffer.write(len(data).to_bytes(8, 'little') + data)
    sys.stdout.buffer.flush()
";

/// The program that unpacks files.
struct Unpacker(Child);

impl Unpacker {
    fn new() -> Result<Unpacker, Box<dyn Error>> {
        let mut python = Command::new("python3");
        python.args(["-I", "-c", UNPACK]);
        python.stdin(Stdio::piped()).stdout(Stdio::piped());
        Ok(Unpacker(python.spawn()?))
    }

    fn read(&mut self, path: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
        if !is_packed(path) {
            return Ok(fs::read(path)?);
        }
        let input = self.0.stdin.as_mut().ok_or("no input")?;
        input.write_all(path.as_os_str().as_encoded_bytes())?;
        input.write_all(b"\n")?;
        input.flush()?;
        let output = self.0.stdout.as_mut().ok_or("no output")?;
        let mut size = [0; 8];
        output.read_exact(&mut size)?;
        let mut bytes = vec![0; usize::try_from(u64::from_le_bytes(size))?];
        output.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

fn is_packed(path: &Path) -> bool {
    path.extension().is_some_and(|end| end == "zst")
}

#[derive(Default)]
struct Counts(BTreeMap<String, u64>);

impl Counts {
    fn add(&mut self, name: impl Into<String>, count: usize) {
        *self.0.entry(name.into()).or_default() += count as u64;
    }

    fn most(&mut self, name: &str, count: usize) {
        let most = self.0.entry(name.to_string()).or_default();
        *most = (*most).max(count as u64);
    }
}

fn find(directory: &Path, found: &mut Vec<(u64, PathBuf)>) -> Result<(), Box<dyn Error>> {
    for item in fs::read_dir(directory)? {
        let item = item?;
        let (kind, path) = (item.file_type()?, item.path());
        let name = item.file_name();
        let name = name.to_string_lossy();
        if kind.is_dir() {
            find(&path, found)?;
        } else if kind.is_file() && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")) {
            found.push((item.metadata()?.len(), path));
        }
    }
    Ok(())
}

fn value(line: &[u8]) -> Option<Json> {
    json::parse(line.strip_suffix(b"\n").unwrap_or(line), LIMITS.line).ok()
}

/// The member at the end of these keys.
fn at<'a>(value: &'a Json, keys: &[&str]) -> Option<&'a Json> {
    keys.iter().try_fold(value, |value, key| value.get(key))
}

fn word<'a>(value: &'a Json, keys: &[&str]) -> Option<&'a str> {
    at(value, keys)?.as_str()
}

/// A word that is a name of the format, or that it is none.
fn known(word: Option<&str>) -> &str {
    match word {
        None => "(none)",
        Some(word) if KNOWN.contains(&word) => word,
        Some(_) => "(NOT KNOWN)",
    }
}

/// What a line is that is no entry.
fn name(value: Option<&Json>) -> String {
    let Some(value) = value else {
        return "(not JSON, or over a limit)".to_string();
    };
    let kind = known(word(value, &["type"]));
    if kind != "event_msg" {
        return kind.to_string();
    }
    let event = known(word(value, &["payload", "type"]));
    let item = known(word(value, &["payload", "item", "type"]));
    match event {
        "item_completed" => format!("{kind}: {event}: {item}"),
        _ => format!("{kind}: {event}"),
    }
}

/// True when the item is of a type that is read.
fn is_read(value: &Json) -> bool {
    let kind = word(value, &["payload", "item", "type"]);
    let read = [
        "UserMessage",
        "AgentMessage",
        "CommandExecution",
        "FileChange",
        "McpToolCall",
    ];
    kind.is_some_and(|kind| read.contains(&kind))
}

/// The milliseconds in a UUID of version 7.
fn time_of(id: &str) -> Option<u64> {
    let is_uuid = id.len() == 36 && id.as_bytes()[14] == b'7';
    let digits = id.replace('-', "");
    u64::from_str_radix(digits.get(..12).filter(|_| is_uuid)?, 16).ok()
}

/// The first own line, by the rule of the specification and not by the reader: a second look at the same question.
fn own_from(lines: &[&[u8]]) -> u64 {
    let first = lines.first().and_then(|line| value(line));
    let Some(first) = first else {
        return 0;
    };
    let start = at(&first, &["payload", "subagent_history_start_ordinal"]).and_then(Json::as_u64);
    let Some(start) = start else {
        return 0;
    };
    let began = word(&first, &["payload", "id"]).and_then(time_of);
    let is_own = |line: &&[u8]| {
        let Some(value) = value(line) else {
            return false;
        };
        let ordinal = at(&value, &["ordinal"]).and_then(Json::as_u64);
        let turn = word(&value, &["payload", "turn_id"]).and_then(time_of);
        let is_event = word(&value, &["type"]) == Some("event_msg");
        ordinal.is_some_and(|ordinal| ordinal >= start)
            || (is_event && turn.zip(began).is_some_and(|(turn, began)| turn >= began))
    };
    let place = lines.iter().skip(1).position(is_own);
    place.map_or(u64::MAX, |place| place as u64 + 2)
}

fn count_lines(lines: &[&[u8]], entries: &[Entry], counts: &mut Counts) {
    let mut shown = entries.iter().map(|entry| entry.line).peekable();
    let (mut start, mut metas, mut items) = (None, 0, 0);
    let own_from = own_from(lines);
    let mut own_items = 0;
    let mut others = Vec::new();
    for (number, line) in (1..).zip(lines.iter().copied()) {
        let value = value(line);
        if value.is_none() {
            counts.add("lines over 8 MiB", usize::from(line.len() > 8 * MIB));
        }
        if let Some(value) = &value {
            if word(value, &["type"]) == Some("session_meta") {
                metas += 1;
                if metas == 1 {
                    start = at(value, &["payload", "subagent_history_start_ordinal"])
                        .and_then(Json::as_u64);
                }
            }
            if word(value, &["payload", "type"]) == Some("item_completed") {
                items += 1;
                own_items += usize::from(number >= own_from);
            }
        }
        if shown.next_if_eq(&number).is_some() {
            counts.add(
                "entries that are history (AN ERROR)",
                usize::from(number < own_from),
            );
            continue;
        }
        if number == 1 {
            continue;
        }
        let is_carried = number < own_from;
        let more = match &value {
            _ if is_carried => " (history of another thread)",
            Some(value) if is_read(value) => " (NO ENTRY)",
            _ => "",
        };
        others.push(format!("other line: {}{more}", name(value.as_ref())));
    }
    for other in others {
        counts.add(other, 1);
    }
    counts.add(
        "files with history: where it ends is stated",
        usize::from(start.is_some()),
    );
    counts.add(
        "files with history: a later session_meta",
        usize::from(metas > 1),
    );
    counts.add(
        "files with history: a later session_meta alone",
        usize::from(metas > 1 && start.is_none()),
    );
    counts.add("own items", own_items);
    if start.is_some_and(|start| start >= lines.len() as u64) {
        let calls = entries
            .iter()
            .filter(|entry| entry.kind == Kind::Tool)
            .count();
        let patches = entries.iter().filter(|entry| !entry.files.is_empty());
        let title = "files whose history ends with the file";
        counts.add(title, 1);
        counts.add(
            format!("{title}: with entries"),
            usize::from(!entries.is_empty()),
        );
        counts.add(format!("{title}: own items"), own_items);
        counts.add(format!("{title}: entries"), entries.len());
        counts.add(format!("{title}: calls"), calls);
        counts.add(format!("{title}: patches"), patches.count());
    }
    let is_all = start.is_some() && entries.is_empty() && items > 0;
    counts.add(
        "files with history: all items are history",
        usize::from(is_all),
    );
    if items == 0 {
        counts.add("files without items", 1);
        counts.add(
            "files without items, and with entries",
            usize::from(!entries.is_empty()),
        );
    }
}

/// True when the output of the call had more words that look like commit IDs than are kept.
fn is_cut(call: &Call) -> bool {
    call.output.as_ref().is_some_and(HexWords::is_cut)
}

fn count(path: &Path, bytes: &[u8], counts: &mut Counts, took: &mut Duration) {
    counts.add("files", 1);
    counts.add("files that Codex compressed", usize::from(is_packed(path)));
    counts.add("bytes", bytes.len());
    counts.add("files over 128 MiB", usize::from(bytes.len() > 128 * MIB));
    counts.most("bytes of the largest file", bytes.len());
    let lines: Vec<&[u8]> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
    counts.add("lines", lines.len());
    if detect(bytes, LIMITS) != Some(CODEX) {
        counts.add("files not recognised", 1);
        return;
    }
    counts.add("files recognised", 1);
    let start = Instant::now();
    let facts = facts(CODEX, bytes, LIMITS);
    *took += start.elapsed();
    let (Ok(read), Ok(facts)) = (entries(CODEX, bytes, LIMITS), facts) else {
        counts.add("files refused by their header", 1);
        return;
    };
    let kind = match &read.header().parent {
        Some(_) => "sub-agent",
        None => "main thread",
    };
    counts.add(format!("files of a {kind}"), 1);
    let native = read
        .header()
        .session
        .as_str()
        .trim_start_matches("codex:")
        .to_string();
    counts.add(place(path, &native), 1);
    let entries: Vec<Entry> = read.collect();
    for entry in &entries {
        counts.add(format!("entries: {}", entry.kind.as_str()), 1);
        counts.add("entries without a time", usize::from(entry.at.is_none()));
        if let Some(tool) = &entry.tool {
            let name = tool.name.as_deref();
            let own = name.filter(|name| ["shell", "apply_patch"].contains(name));
            let what = own.unwrap_or("of a server, or sent");
            counts.add(format!("calls: {what}: {}", tool.status.as_str()), 1);
            counts.add("calls with files", usize::from(!entry.files.is_empty()));
            counts.add("files of calls", entry.files.len());
            let relative = entry.files.iter().filter(|file| !file.starts_with('/'));
            counts.add("files of calls with a relative path", relative.count());
            let cwd = entry.cwd.as_deref().unwrap_or_default();
            let is_odd = entry.shell && !cwd.starts_with('/');
            counts.add(
                "shell calls whose directory is no path",
                usize::from(is_odd),
            );
            counts.add(
                "calls that were sent and have no output",
                usize::from(tool.status == Status::Pending),
            );
        }
    }
    let calls = entries.iter().filter(|entry| entry.kind == Kind::Tool);
    counts.most("most calls in one file", calls.count());
    count_lines(&lines, &entries, counts);
    counts.add(
        "files with incomplete facts",
        usize::from(facts.is_partial()),
    );
    for (what, left_out) in [
        ("edits", facts.edits.left_out > 0),
        ("calls", facts.calls.left_out > 0),
        ("directories", facts.directories.left_out > 0),
        ("words of an output", facts.calls.items.iter().any(is_cut)),
        ("outputs", facts.unpaired > 0),
    ] {
        counts.add(
            format!("files with incomplete facts: {what}"),
            usize::from(left_out),
        );
    }
    let first = lines.first().and_then(|line| value(line));
    let source = first
        .as_ref()
        .and_then(|first| word(first, &["payload", "thread_source"]));
    if facts.prompts > 0 && facts.title.is_none() {
        let is_review = source == Some("guardian_review");
        let why = if is_review {
            "a review by the program"
        } else {
            "other"
        };
        counts.add(format!("{kind}: with a prompt and no title: {why}"), 1);
    }
    counts.add("files with tokens", usize::from(facts.tokens.is_some()));
    counts.add(
        format!("{kind}: with a title"),
        usize::from(facts.title.is_some()),
    );
    counts.add(
        format!("{kind}: without a prompt"),
        usize::from(facts.prompts == 0),
    );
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
        let times = (entry.at, entry.end);
        (
            entry.line,
            entry.kind,
            times,
            status,
            entry.files.len(),
            entry.tokens,
        )
    };
    let same = register_adapters::entries(CODEX, redacted.transcript.as_bytes(), LIMITS).is_ok_and(
        |after| {
            after
                .map(|entry| skeleton(&entry))
                .eq(entries.iter().map(skeleton))
        },
    );
    counts.add(
        "files whose entries differ after redaction",
        usize::from(!same),
    );
}

/// Which candidate of `codex_transcripts` says that the file lies where it does.
fn place(path: &Path, native: &str) -> &'static str {
    let steps: Vec<String> = path
        .components()
        .map(|step| step.as_os_str().to_string_lossy().into_owned())
        .collect();
    let steps = &steps[steps.len().saturating_sub(4)..];
    let today = SystemTime::now().duration_since(UNIX_EPOCH);
    let today = today.map_or(0, |time| time.as_secs());
    let Some(today) = Moment::from_seconds(today) else {
        return "places: no day";
    };
    let candidates = codex_transcripts(native, "", today);
    let found = candidates.iter().find(|candidate| {
        let names = candidate.names.iter().zip(steps);
        candidate.names.len() == steps.len()
            && names.into_iter().all(|(name, step)| name.matches(step))
    });
    match found.and_then(|candidate| candidate.names.last()) {
        Some(Name::Around { .. }) => "places: found as a file that goes on with a thread",
        Some(_) => "places: found as the first file of a thread",
        None => "places: NOT FOUND",
    }
}

/// What a call did, or a message says, without its ID.
fn content_of(entry: &Entry) -> [u8; 32] {
    let tool = entry.tool.as_ref();
    let args = tool.and_then(|tool| tool.args.as_ref());
    let args = args.map(json::write).unwrap_or_default();
    let result = tool.and_then(|tool| tool.result.as_deref());
    let text = entry.text.as_deref().or(result).unwrap_or_default();
    digest([&args, text].join("\0").as_bytes())
}

/// What an entry says, but for where it stands.
fn digest_of(entry: &Entry) -> [u8; 32] {
    let id = entry.id.as_deref().unwrap_or_default();
    let text = entry.text.as_deref().unwrap_or_default();
    let args = entry.tool.as_ref().and_then(|tool| tool.args.as_ref());
    let args = args.map(json::write).unwrap_or_default();
    digest([id, text, &args].join("\0").as_bytes())
}

/// The numbers of a transcript that those of its files add up to.
fn sums(bytes: &[u8]) -> Option<[u64; 5]> {
    let facts = facts(CODEX, bytes, LIMITS).ok()?;
    let edits = facts.edits.items.len() as u64;
    let calls = facts.calls.items.len() as u64;
    Some([facts.prompts, facts.responses, facts.tools, edits, calls])
}

/// The files of a thread by their names.
type Parts = BTreeMap<String, Vec<u8>>;

/// Whether the files of each thread that has several, joined in order, read as one.
fn count_joined(parts: &BTreeMap<String, Parts>, counts: &mut Counts) {
    for (thread, parts) in parts.iter().filter(|(_, parts)| parts.len() > 1) {
        counts.add("threads with several files", 1);
        let each = parts.values().filter_map(|part| sums(part));
        let sum = each.fold([0; 5], |a, b| std::array::from_fn(|i| a[i] + b[i]));
        // Handed in backwards: the names begin with the time.
        let files = parts.iter().rev();
        let files: Vec<CodexPart> = files
            .map(|(name, bytes)| CodexPart { name, bytes })
            .collect();
        let Ok(order) = codex_order(thread, &files, LIMITS) else {
            counts.add("threads with several files: REFUSED", 1);
            continue;
        };
        let is_by_name = order.iter().map(|part| part.name).eq(parts.keys());
        counts.add(
            "threads with several files: in the order of their names",
            usize::from(is_by_name),
        );
        let joined = codex_join(&order);
        let is_sum = sums(&joined) == Some(sum);
        counts.add(
            "threads with several files: joined they read as their sum",
            usize::from(is_sum),
        );
    }
}

/// A thread of so many bytes: commands with outputs of a few kilobytes, stated twice, and reasoning.
fn invented(bytes: usize) -> Vec<u8> {
    let line = |number: usize, kind: &str, payload: &str| {
        let second = number / 1000 % 60;
        format!(
            r#"{{"timestamp":"2026-11-03T08:00:{second:02}.000Z","type":"{kind}","payload":{payload}}}"#
        ) + "\n"
    };
    let item = |number: usize, item: &str| {
        let payload =
            format!(r#"{{"type":"item_completed","item":{item},"completed_at_ms":1793692800000}}"#);
        line(number, "event_msg", &payload)
    };
    let mut text = line(0, "session_meta", r#"{"id":"t","cwd":"/work/garden"}"#);
    let mut number = 1;
    while text.len() < bytes {
        let output = format!("line {number} of the output: ok, 0 failed;\\n").repeat(40);
        let sent = format!(
            r#"{{"type":"custom_tool_call_output","call_id":"c{number}","output":[{{"type":"input_text","text":"{output}"}}]}}"#
        );
        let done = format!(
            r#"{{"type":"CommandExecution","id":"c{number}","command":["/bin/zsh","-lc","cargo test"],"cwd":"file:///work/garden","aggregated_output":"{output}","exit_code":0,"status":"completed"}}"#
        );
        text += &item(
            number,
            r#"{"type":"Reasoning","summary_text":["One more step."]}"#,
        );
        text += &item(number, &done);
        text += &line(number, "response_item", &sent);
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
        let largest = found.iter().rfind(|(_, path)| !is_packed(path));
        let bytes = match (size, largest) {
            (Some(size), _) => invented(size * MIB),
            (None, Some((_, path))) => fs::read(path)?,
            (None, None) => return Err("no file".into()),
        };
        let start = Instant::now();
        let read = match step.as_str() {
            "read" => 0,
            "entries" => entries(CODEX, &bytes, LIMITS)?.count(),
            "facts" => facts(CODEX, &bytes, LIMITS)?.tools as usize,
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
    let mut took = Duration::ZERO;
    let mut threads = BTreeSet::new();
    let mut turns: HashMap<[u8; 32], String> = HashMap::new();
    let mut said: HashMap<[u8; 32], String> = HashMap::new();
    let mut parts: BTreeMap<String, Parts> = BTreeMap::new();
    let has_parts = |native: &str| {
        let middle = format!("-{native}_");
        found
            .iter()
            .any(|(_, path)| path.to_string_lossy().contains(&middle))
    };
    let mut unpacker = Unpacker::new()?;
    for (_, path) in &found {
        let Ok(bytes) = unpacker.read(path) else {
            return Err("a file cannot be read".into());
        };
        count(path, &bytes, &mut counts, &mut took);
        let Ok(read) = entries(CODEX, &bytes, LIMITS) else {
            continue;
        };
        let session = read.header().session.as_str().to_string();
        let lines: Vec<&[u8]> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
        for entry in read {
            // A copied item has another ID, and the turn that it had. A turn without a time has a number for a name, so
            // there the content is compared.
            let line = usize::try_from(entry.line)? - 1;
            let turn = value(lines[line]).and_then(|value| {
                let turn = word(&value, &["payload", "turn_id"])?;
                time_of(turn).map(|_| digest(turn.as_bytes()))
            });
            let is_call = entry.kind == Kind::Tool;
            let (same, by) = match turn {
                Some(turn) => (turn, "turn"),
                None => (
                    content_of(&entry),
                    "content, without a turn that has a time",
                ),
            };
            let of_two = turns.entry(same).or_insert_with(|| session.clone()) != &session;
            let kind = if is_call { "calls" } else { "messages" };
            counts.add(
                format!("own {kind} that another thread has, by {by}"),
                usize::from(of_two),
            );
            counts.add(format!("own {kind}, compared by {by}"), 1);
            let what = entry.kind.as_str();
            let other = said.insert(digest_of(&entry), session.clone());
            if entry.id.is_some() && other.is_some_and(|other| other != session) {
                counts.add(format!("entries that two threads have: {what}"), 1);
            }
        }
        if !threads.insert(session.clone()) {
            counts.add("files of a thread that another file has too", 1);
        }
        let native = session.trim_start_matches("codex:").to_string();
        if has_parts(&native) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let of_thread = parts.entry(native).or_default();
            of_thread.insert(name.into_owned(), bytes);
        }
    }
    count_joined(&parts, &mut counts);
    counts.add(
        "milliseconds for the facts of all files",
        took.as_millis() as usize,
    );
    for (name, count) in counts.0 {
        println!("{count:12}  {name}");
    }
    Ok(())
}
