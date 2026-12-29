//! What happened in a thread: the events `item_completed`.

use std::sync::Arc;

use register_core::json::Json;

use super::{Record, shell, text};
use crate::line::Members;
use crate::{Entry, Kind, Moment, Status, Tool};

/// The entry for the item of an event, without the directory when the item states none.
pub(super) fn entry(event: &mut Record) -> Option<Entry> {
    let mut item = event.payload.object("item")?;
    let mut entry = event.blank(Kind::Tool);
    entry.id = item.text("id");
    match item.text("type")?.as_str() {
        "UserMessage" => {
            entry.kind = Kind::Prompt;
            entry.text = Some(text(item.take("content"))?);
            return Some(entry);
        }
        "AgentMessage" => {
            entry.kind = Kind::Response;
            entry.text = Some(text(item.take("content"))?);
            return Some(entry);
        }
        "CommandExecution" => {
            entry.shell = true;
            entry.cwd = item.text("cwd").map(|cwd| Arc::from(shell::path(cwd)));
            entry.tool = Some(command(&mut item));
        }
        "FileChange" => {
            let tool = patch(&mut item);
            // A patch that failed wrote nothing. The paths were absolute in every file that was looked at. A relative one
            // stays as it is and matches no file of a commit.
            if tool.status == Status::Success {
                entry.files = files(&tool);
            }
            entry.tool = Some(tool);
        }
        "McpToolCall" => entry.tool = Some(server_call(&mut item)),
        _ => return None,
    }
    (entry.at, entry.end) = times(event, &mut item);
    Some(entry)
}

/// The start and the end of a call. Older versions do not state the start, but how long the call took.
fn times(event: &mut Record, item: &mut Members) -> (Option<Moment>, Option<Moment>) {
    let mut stated = |key| Moment::from_millis(event.payload.take(key)?.as_u64()?);
    let (start, end) = (stated("started_at_ms"), stated("completed_at_ms"));
    let end = end.or(event.at);
    let start = start.or_else(|| {
        let start = end?.total_millis().checked_sub(duration(item))?;
        Moment::from_millis(start)
    });
    (start.or(end), end)
}

/// How long a call took, in milliseconds.
fn duration(item: &mut Members) -> u64 {
    let mut duration = item.object("duration").unwrap_or_default();
    let mut part = |key| {
        duration
            .take(key)
            .and_then(|part| part.as_u64())
            .unwrap_or(0)
    };
    let (seconds, nanos) = (part("secs"), part("nanos"));
    seconds
        .saturating_mul(1000)
        .saturating_add(nanos / 1_000_000)
}

fn command(item: &mut Members) -> Tool {
    let words: Vec<String> = item.texts("command").collect();
    let args = (!words.is_empty()).then(|| {
        let command = Json::String(shell::command(&words));
        Json::Object(vec![("command".to_string(), command)])
    });
    let is_done = item.take("exit_code").and_then(|code| match code {
        Json::Number(code) => Some(code == "0"),
        _ => None,
    });
    let status = match (status(item), is_done) {
        (Status::Failure, _) | (_, Some(false)) => Status::Failure,
        (_, Some(true)) => Status::Success,
        (status, None) => status,
    };
    Tool {
        name: Some("shell".to_string()),
        args,
        summary: None,
        result: item.text("aggregated_output"),
        status,
    }
}

fn patch(item: &mut Members) -> Tool {
    let changes = item.take("changes");
    let output = ["stdout", "stderr"].into_iter();
    let output: Vec<String> = output
        .filter_map(|key| item.text(key).filter(|text| !text.is_empty()))
        .collect();
    Tool {
        name: Some("apply_patch".to_string()),
        args: changes.map(|changes| Json::Object(vec![("changes".to_string(), changes)])),
        summary: None,
        result: (!output.is_empty()).then(|| output.join("\n")),
        status: status(item),
    }
}

/// The files that a patch added, changed, deleted or moved, each move under both names.
pub(super) fn files(patch: &Tool) -> Vec<String> {
    let changes = patch.args.as_ref().and_then(|args| args.get("changes"));
    let changes = changes.and_then(Json::as_object).unwrap_or_default();
    let of_change = |(path, change): &(String, Json)| {
        let target = change.get("move_path").and_then(Json::as_str);
        [Some(path.clone()), target.map(str::to_string)]
    };
    changes.iter().flat_map(of_change).flatten().collect()
}

fn server_call(item: &mut Members) -> Tool {
    let name = [item.text("server"), item.text("tool")];
    let name: Vec<String> = name.into_iter().flatten().collect();
    let mut result = item.object("result").unwrap_or_default();
    let status = match result.is_true("isError") {
        true => Status::Failure,
        false => status(item),
    };
    Tool {
        name: (!name.is_empty()).then(|| name.join(".")),
        args: item.take("arguments"),
        summary: None,
        result: text(result.take("content")).or_else(|| item.object("error")?.text("message")),
        status,
    }
}

fn status(item: &mut Members) -> Status {
    match item.text("status").as_deref() {
        Some("completed") => Status::Success,
        Some("failed") => Status::Failure,
        _ => Status::Unknown,
    }
}
