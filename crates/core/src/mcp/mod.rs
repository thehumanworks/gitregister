//! Stateless MCP classification and responses shared by stdio and HTTP (ARCHITECTURE §5.13).

mod mirrors;
mod tools;

use crate::http::Status;
use crate::ids::{CommitId, SessionId, SnapshotId};
use crate::json::{self, Json};

/// Maximum bytes in one JSON message, excluding the stdio delimiter.
pub const MAX_BYTES: usize = 64 * 1024;
const VERSION: &str = "2026-07-28";

/// HTTP headers that must agree with a message before it can be acted on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mirrors<'a> {
    pub version: Option<&'a str>,
    pub method: Option<&'a str>,
    pub name: Option<&'a str>,
    pub duplicate: bool,
}

/// The requested slice of eligible rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub offset: usize,
    pub limit: usize,
}

/// A validated read of this register. An absent commit means HEAD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tool {
    CommitSessions {
        commit: Option<CommitId>,
        page: Page,
    },
    ListSessions {
        page: Page,
    },
    ReadTranscript {
        session_id: SessionId,
        snapshot: Option<SnapshotId>,
        page: Page,
    },
}

/// A complete JSON-RPC response and the status to use on HTTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: Status,
    pub body: Json,
}

/// A notification, a ready response or a call that needs a register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Notice { cancel: Option<Json> },
    Reply(Reply),
    Call { id: Json, tool: Tool },
}

impl Message {
    /// The request ID, when unambiguous, for pending request tracking.
    pub fn id(&self) -> Option<&Json> {
        match self {
            Self::Notice { .. } => None,
            Self::Reply(reply) => reply.body.get("id"),
            Self::Call { id, .. } => Some(id),
        }
    }
}

fn object(fields: impl IntoIterator<Item = (&'static str, Json)>) -> Json {
    Json::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn string(s: &str) -> Json {
    Json::String(s.into())
}

fn error(id: Option<Json>, code: i32, message: &str, data: Option<Json>) -> Reply {
    let fields = [
        ("code", Json::Number(code.to_string())),
        ("message", string(message)),
    ];
    let error = object(fields.into_iter().chain(data.map(|d| ("data", d))));
    Reply {
        status: if code == -32601 {
            Status::NotFound
        } else {
            Status::BadRequest
        },
        body: object(
            [("jsonrpc", string("2.0")), ("error", error)]
                .into_iter()
                .chain(id.map(|id| ("id", id))),
        ),
    }
}

/// A refused frame without a trustworthy ID, including an oversized line or pending duplicate.
pub fn invalid() -> Reply {
    error(None, -32600, "Invalid request", None)
}

fn success(id: Json, fields: impl IntoIterator<Item = (&'static str, Json)>) -> Reply {
    let info = object([
        ("name", string("gitregister")),
        ("version", string(env!("CARGO_PKG_VERSION"))),
    ]);
    let meta = object([("io.modelcontextprotocol/serverInfo", info)]);
    let result = object(
        [("resultType", string("complete")), ("_meta", meta)]
            .into_iter()
            .chain(fields),
    );
    Reply {
        status: Status::Ok,
        body: object([("jsonrpc", string("2.0")), ("id", id), ("result", result)]),
    }
}

/// A tool result as both structured data and JSON text, or a safe diagnostic.
pub fn complete(id: Json, result: Result<Json, &'static str>) -> Reply {
    let text = match &result {
        Ok(data) => Json::String(json::write(data)),
        Err(reason) => string(reason),
    };
    let content = Json::Array(vec![object([("type", string("text")), ("text", text)])]);
    success(
        id,
        [
            ("content", content),
            ("isError", Json::Bool(result.is_err())),
        ]
        .into_iter()
        .chain(result.map(|data| ("structuredContent", data))),
    )
}

fn request_id(value: &Json) -> Option<Json> {
    match value {
        Json::String(_) => Some(value.clone()),
        Json::Number(s) if s == "-0" => Some(Json::Number("0".into())),
        // The JSON reader already checked the number grammar. Keep arbitrarily large integers exact.
        Json::Number(s) if !s.contains(['.', 'e', 'E']) => Some(value.clone()),
        _ => None,
    }
}

fn distinct_keys(value: &Json) -> bool {
    let mut stack = vec![value];
    while let Some(item) = stack.pop() {
        match item {
            Json::Array(items) => stack.extend(items),
            Json::Object(fields) => {
                let mut names = std::collections::BTreeSet::new();
                for (key, child) in fields {
                    if !names.insert(key) {
                        return false;
                    }
                    stack.push(child);
                }
            }
            _ => {}
        }
    }
    true
}

fn supported() -> Json {
    Json::Array(vec![string(VERSION)])
}

fn request_method(value: &Json) -> Option<&str> {
    if value.get("jsonrpc").and_then(Json::as_str) != Some("2.0")
        || value.get("result").is_some()
        || value.get("error").is_some()
    {
        return None;
    }
    value.get("method")?.as_str()
}

fn notification(method: &str, params: &Json) -> Message {
    let cancel = if method == "notifications/cancelled"
        && params.get("reason").is_none_or(|v| v.as_str().is_some())
        && params.get("_meta").is_none_or(|v| v.as_object().is_some())
    {
        params.get("requestId").and_then(request_id)
    } else {
        None
    };
    Message::Notice { cancel }
}

/// Classify one bounded message independently of any previous call. Stdio has no mirrors.
pub fn decode(bytes: &[u8], mirrors: Option<Mirrors<'_>>, transcripts: bool) -> Message {
    let limits = json::Limits {
        max_bytes: MAX_BYTES,
        max_depth: 32,
    };
    let value = match json::parse(bytes, limits) {
        Ok(value) => value,
        Err(json::JsonError::TooLong(_)) => return Message::Reply(invalid()),
        Err(_) => return Message::Reply(error(None, -32700, "Parse error", None)),
    };
    let Some(fields) = value.as_object() else {
        return Message::Reply(invalid());
    };
    let mut ids = fields.iter().filter(|(key, _)| key == "id");
    let id = match ids.next() {
        None => None,
        Some((_, value)) => match request_id(value) {
            Some(id) if ids.next().is_none() => Some(id),
            _ => return Message::Reply(invalid()),
        },
    };
    let Some(method) = request_method(&value) else {
        return Message::Reply(error(id, -32600, "Invalid request", None));
    };
    let params = value.get("params").unwrap_or(&Json::Null);
    let meta = params.get("_meta").unwrap_or(&Json::Null);
    let version = meta
        .get("io.modelcontextprotocol/protocolVersion")
        .and_then(Json::as_str);
    if mirrors.is_some_and(|headers| !headers.matches(method, params, version)) {
        return Message::Reply(error(
            id,
            -32020,
            &format!("Check MCP headers against the request. This server supports {VERSION}."),
            None,
        ));
    }
    if !distinct_keys(&value) {
        // Ambiguous notifications must neither cancel a pending request nor receive an RPC reply.
        return match id {
            None => Message::Notice { cancel: None },
            Some(_) => Message::Reply(error(id, -32600, "Invalid request", None)),
        };
    }
    let Some(id) = id else {
        return notification(method, params);
    };
    let capabilities = meta
        .get("io.modelcontextprotocol/clientCapabilities")
        .and_then(Json::as_object);
    let (Some(version), Some(_)) = (version, capabilities) else {
        return Message::Reply(error(
            Some(id),
            -32602,
            &format!("Supply protocolVersion {VERSION} and clientCapabilities in params._meta."),
            None,
        ));
    };
    if version != VERSION {
        let data = object([("requested", string(version)), ("supported", supported())]);
        return Message::Reply(error(
            Some(id),
            -32022,
            &format!("Unsupported protocol version. Use MCP {VERSION}."),
            Some(data),
        ));
    }
    classify(id, method, params, transcripts)
}

fn classify(id: Json, method: &str, params: &Json, transcripts: bool) -> Message {
    let cache = [
        ("ttlMs", Json::Number("0".into())),
        ("cacheScope", string("private")),
    ];
    Message::Reply(match method {
        "server/discover" => success(
            id,
            cache.into_iter().chain([
                ("supportedVersions", supported()),
                ("capabilities", object([("tools", object([]))])),
            ]),
        ),
        // This server returns the whole catalogue and never issues a nextCursor.
        "tools/list" if params.get("cursor").is_some() => error(
            Some(id),
            -32602,
            "Request tools/list without a cursor.",
            None,
        ),
        "tools/list" => success(
            id,
            cache
                .into_iter()
                .chain([("tools", tools::list(transcripts))]),
        ),
        "tools/call" => {
            if let Some(call) = tools::call(&id, params, transcripts) {
                return call;
            }
            error(
                Some(id),
                -32602,
                "Supply a tool from tools/list and an arguments object.",
                None,
            )
        }
        _ => error(
            Some(id),
            -32601,
            &format!("Method not found. Use server/discover with MCP {VERSION}."),
            None,
        ),
    })
}
