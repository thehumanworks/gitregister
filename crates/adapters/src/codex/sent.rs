//! What went to the model and came from it: the lines `response_item`, for a file that does not say what happened.

use register_core::json::{self, Json};

use super::{Record, text};
use crate::line::Members;
use crate::{Entry, Kind, Limits, Status, Tool};

/// How much deeper the arguments of a call may stand in a view than in a line of a transcript (FORMATS section 5.2). The
/// arguments of a view are its fifth level.
const LEVELS_ABOVE_ARGUMENTS: usize = 2;

/// The entry on a line, a call without its output.
pub(super) fn entry(line: &mut Record, limits: Limits) -> Option<Entry> {
    let mut entry = line.blank(Kind::Tool);
    let payload = &mut line.payload;
    let args = match payload.text("type")?.as_str() {
        "message" => {
            entry.id = payload.text("id");
            (entry.kind, entry.text) = match payload.text("role")?.as_str() {
                "user" => (Kind::Prompt, Some(typed(payload)?)),
                "assistant" => (Kind::Response, Some(text(payload.take("content"))?)),
                _ => return None,
            };
            return Some(entry);
        }
        "function_call" => payload
            .text("arguments")
            .map(|text| arguments(text, limits)),
        "custom_tool_call" => payload.text("input").map(Json::String),
        _ => return None,
    };
    entry.id = payload.text("call_id");
    entry.tool = Some(Tool {
        name: payload.text("name"),
        args,
        summary: None,
        result: None,
        status: Status::Pending,
    });
    Some(entry)
}

/// The text of a message in the user's name without the parts that the program wrote, where it says which those are.
fn typed(payload: &mut Members) -> Option<String> {
    let metadata = payload.object("internal_chat_message_metadata_passthrough");
    let kinds = metadata.unwrap_or_default().take("content_item_kinds");
    let content = match (payload.take("content")?, kinds) {
        (Json::Array(items), Some(Json::Array(kinds))) if items.len() == kinds.len() => {
            let items = items.into_iter().zip(kinds);
            let typed = items.filter(|(_, kind)| kind.as_str() == Some("user.text"));
            Json::Array(typed.map(|(item, _)| item).collect())
        }
        (content, _) => content,
    };
    text(Some(content))
}

/// The arguments of a call, which are JSON in a string; the string itself when they are not.
fn arguments(text: String, limits: Limits) -> Json {
    let max_depth = limits.line.max_depth.saturating_sub(LEVELS_ABOVE_ARGUMENTS);
    let limits = json::Limits {
        max_depth,
        ..limits.line
    };
    json::parse(text.as_bytes(), limits).unwrap_or(Json::String(text))
}

/// The ID of the call that a line has the output of.
pub(super) fn answered(line: &mut Record) -> Option<String> {
    let is_output = ["function_call_output", "custom_tool_call_output"]
        .iter()
        .any(|kind| line.payload.has_text("type", Some(kind)));
    (line.is("response_item") && is_output).then(|| line.payload.text("call_id"))?
}
