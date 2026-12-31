//! The parts of a session line that the index and the entry reader use.

use register_core::json::Json;
use register_core::record::Provider;

use crate::line::{Members, value};
use crate::{Limits, Moment, Status};

pub(super) enum Row {
    Message(Message),
    Result(Outcome),
    Model(String),
    Name(Option<String>),
    Usage(u64),
}

pub(super) struct Message {
    pub id: Option<String>,
    pub at: Option<Moment>,
    pub user: bool,
    pub text: Option<String>,
    pub calls: Vec<Call>,
    pub model: Option<String>,
    pub tokens: Option<u64>,
}

#[derive(Clone)]
pub(super) struct Call {
    pub id: Option<String>,
    pub name: String,
    pub args: Option<Json>,
}

pub(super) struct Outcome {
    pub id: Option<String>,
    pub name: Option<String>,
    pub at: Option<Moment>,
    pub status: Status,
    pub text: Option<String>,
    pub tokens: Option<u64>,
    pub nested: Nested,
}

#[derive(Default)]
pub(super) struct Nested {
    pub calls: Vec<NestedCall>,
    pub incomplete: bool,
}

#[derive(Clone)]
pub(super) struct NestedCall {
    pub call: Call,
    pub status: Status,
    pub error: Option<String>,
}

impl Row {
    pub fn read(bytes: &[u8], limits: Limits, since: Option<Moment>) -> Option<Row> {
        let mut row = Members::of(value(bytes, limits).ok()?)?;
        let kind = row.text("type")?;
        let mut message = row.object("message").unwrap_or_default();
        let at = row
            .text("timestamp")
            .and_then(|time| Moment::parse(&time))
            .or_else(|| Moment::from_millis(message.take("timestamp")?.as_u64()?));
        // A fork copies the original entries, dates and all. They can come from another checkout.
        if at.map(Moment::total_millis) < since.map(Moment::total_millis) {
            return None;
        }
        match kind.as_str() {
            "session_info" => Some(Row::Name(row.text("name"))),
            "model_change" => Some(Row::Model(Provider::clean(&row.text("modelId")?)?)),
            "usage" | "compaction" | "branch_summary" => Some(Row::Usage(tokens(&mut row)?)),
            "message" => {
                let role = message.text("role")?;
                let (text, calls) = content(message.take("content"), role == "assistant");
                match role.as_str() {
                    "toolResult" => Some(Row::Result(Outcome {
                        id: message.text("toolCallId"),
                        name: message.text("toolName"),
                        at,
                        status: match message.take("isError") {
                            Some(Json::Bool(false)) => Status::Success,
                            Some(Json::Bool(true)) => Status::Failure,
                            _ => Status::Unknown,
                        },
                        text,
                        tokens: tokens(&mut message),
                        nested: nested(message.take("nestedCalls")),
                    })),
                    "user" | "assistant" => {
                        let user = role == "user";
                        Some(Row::Message(Message {
                            id: row.text("id"),
                            at,
                            user,
                            text,
                            calls,
                            model: if user {
                                None
                            } else {
                                ["responseModel", "model"]
                                    .into_iter()
                                    .find_map(|key| Provider::clean(&message.text(key)?))
                            },
                            tokens: if user { None } else { tokens(&mut message) },
                        }))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Pi bounds the number and size of nested arguments. It keeps the call's name, status and
/// argumentsBytes when dropping the arguments. A parent can fail after several successful calls.
fn nested(value: Option<Json>) -> Nested {
    let Some(value) = value else {
        return Nested::default();
    };
    let mut record = Members::of(value).unwrap_or_default();
    let mut nested = Nested {
        calls: Vec::new(),
        incomplete: !record.is_true("complete"),
    };
    let Some(Json::Array(calls)) = record.take("calls") else {
        nested.incomplete = true;
        return nested;
    };
    for value in calls {
        let mut item = Members::of(value).unwrap_or_default();
        let Some(name) = item.text("name") else {
            nested.incomplete = true;
            continue;
        };
        let args = item.take("arguments");
        let status = match item.text("status").as_deref() {
            Some("ok") => Status::Success,
            Some("error") => Status::Failure,
            Some("unfinished") => Status::Pending,
            _ => Status::Unknown,
        };
        let call = Call {
            id: item.text("id"),
            name,
            args,
        };
        nested.incomplete |= !matches!(call.args, Some(Json::Object(_)))
            || matches!(status, Status::Pending | Status::Unknown)
            || (matches!(call.name.as_str(), "edit" | "write") && super::edited(&call).is_none());
        nested.calls.push(NestedCall {
            call,
            status,
            error: item.text("error"),
        });
    }
    nested
}

/// Pi includes both cache counters in its total. Prefer the reported total to a reconstruction.
fn tokens(row: &mut Members) -> Option<u64> {
    let mut usage = row.object("usage")?;
    usage
        .take("totalTokens")
        .and_then(|n| n.as_u64())
        .or_else(|| {
            ["input", "output", "cacheRead", "cacheWrite"]
                .into_iter()
                .filter_map(|key| usage.take(key)?.as_u64())
                .reduce(u64::saturating_add)
        })
}

/// Only the assistant can make calls. Text can be one string or interleaved with other content.
fn content(value: Option<Json>, assistant: bool) -> (Option<String>, Vec<Call>) {
    let mut parts = Vec::new();
    let mut calls = Vec::new();
    match value {
        Some(Json::String(text)) => return (Some(text), calls),
        Some(Json::Array(items)) => {
            for mut item in items.into_iter().filter_map(Members::of) {
                match item.text("type").as_deref() {
                    Some("text") => parts.extend(item.text("text")),
                    Some("toolCall") if assistant => {
                        let Some(name) = item.text("name") else {
                            continue;
                        };
                        calls.push(Call {
                            id: item.text("id"),
                            name,
                            args: item.take("arguments"),
                        });
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    ((!parts.is_empty()).then(|| parts.join("\n")), calls)
}
