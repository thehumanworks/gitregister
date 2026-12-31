//! Stateless MCP messages at the boundary between both transports and the register.

#[path = "mcp/properties.rs"]
mod properties;
mod support;
#[path = "mcp/wire.rs"]
mod wire;

use register_core::http::Status;
use register_core::ids::{CommitId, SessionId, SnapshotId};
use register_core::json::{self, Json, Limits};
use register_core::mcp::{
    MAX_BYTES, Message, Mirrors, Page, Reply, Tool, complete, decode, invalid,
};

const VERSION: &str = "2026-07-28";
const META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{},"example.org/context":[{}]}"#;
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn request(method: &str, fields: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":7,"method":"{method}","params":{{{fields}{META}}}}}"#)
}

fn call(name: &str, args: &str) -> String {
    request(
        "tools/call",
        &format!(r#""name":"{name}","arguments":{args},"#),
    )
}

fn mirrors<'a>(method: &'a str, name: Option<&'a str>) -> Mirrors<'a> {
    Mirrors {
        version: Some(VERSION),
        method: Some(method),
        name,
        duplicate: false,
    }
}

fn message(input: &str) -> Message {
    decode(input.as_bytes(), None, true)
}

fn reply(message: Message) -> Reply {
    let Message::Reply(response) = message else {
        panic!("{message:?}")
    };
    response
}

fn result(response: Reply) -> Json {
    assert_eq!(response.status, Status::Ok);
    assert_eq!(response.body.get("jsonrpc").unwrap().as_str(), Some("2.0"));
    assert!(response.body.get("error").is_none());
    let result = response.body.get("result").unwrap();
    assert_eq!(result.get("resultType").unwrap().as_str(), Some("complete"));
    let info = result
        .get("_meta")
        .unwrap()
        .get("io.modelcontextprotocol/serverInfo")
        .unwrap();
    assert_eq!(info.get("name").unwrap().as_str(), Some("gitregister"));
    assert_eq!(
        info.get("version").unwrap().as_str(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    result.clone()
}

fn error(message: Message, code: i64, id: Option<&str>) -> Json {
    assert_eq!(message.id().map(json::write).as_deref(), id);
    let response = reply(message);
    assert_eq!(
        response.status,
        if code == -32601 {
            Status::NotFound
        } else {
            Status::BadRequest
        }
    );
    assert!(response.body.get("result").is_none());
    let e = response.body.get("error").unwrap();
    assert_eq!(e.get("code").unwrap().as_i64(), Some(code));
    e.clone()
}

// REQ-MCP-001, REQ-MCP-003, REQ-NFR-008
#[test]
fn invalid_frames_keep_only_unambiguous_ids() {
    assert_eq!(MAX_BYTES, 65_536);
    for input in ["", "{", "[]{}", "null garbage"] {
        error(message(input), -32700, None);
    }
    error(decode(&[0xff], None, false), -32700, None);
    for input in ["[]", "true", "{}", r#"{"id":1,"id":2}"#] {
        error(message(input), -32600, None);
    }
    let req = request("tools/list", "");
    for bad in ["null", "1.2", "2e0", "true", "{}", "[]"] {
        error(
            message(&req.replace(":7", &format!(":{bad}"))),
            -32600,
            None,
        );
    }
    for valid in [r#""a\nb""#, "-8", "12345678901234567890123456789"] {
        let got = message(&req.replace(":7", &format!(":{valid}")));
        assert_eq!(json::write(got.id().unwrap()), valid);
        result(reply(got));
    }
    for bad in [
        req.replace("2.0", "2.1"),
        req.replace("7,", r#"7,"result":{},"#),
        req.replace("[{}]", r#"[{"x":0,"\u0078":1}]"#),
        req.replace("7,", r#"7,"method":"tools/call","#),
    ] {
        error(message(&bad), -32600, Some("7"));
    }
    let mut exact = req.clone();
    exact.push_str(&" ".repeat(MAX_BYTES - exact.len()));
    assert_eq!(exact.len(), MAX_BYTES);
    result(reply(message(&exact)));
    let over = exact + " ";
    assert_eq!(over.len(), MAX_BYTES + 1);
    assert_eq!(reply(message(&over)), invalid());
    let deep = |n| req.replace("[{}]", &format!("{}{}", "[".repeat(n), "]".repeat(n)));
    result(reply(message(&deep(29))));
    error(message(&deep(30)), -32700, None);
    result(reply(message(&req)));
}

// REQ-MCP-001
#[test]
fn metadata_is_required_on_each_request() {
    let req = request("tools/list", "");
    result(reply(message(&req)));
    for bad in [
        req.replace(META, ""),
        req.replace("protocolVersion", "version"),
        req.replace("clientCapabilities", "client"),
        req.replace(":{}", ":null"),
        req.replace(&format!(r#""{VERSION}""#), "2"),
    ] {
        error(message(&bad), -32602, Some("7"));
    }
    for method in ["initialize", "ping", "tools/run"] {
        error(message(&request(method, "")), -32601, Some("7"));
    }
    let old = request("initialize", "").replace(META, "");
    let e = error(message(&old), -32602, Some("7"));
    assert!(json::write(&e).contains(VERSION));
}

// REQ-MCP-001, REQ-MCP-002
#[test]
fn arguments_are_typed_and_default_to_the_first_page() {
    let page = Page {
        offset: 0,
        limit: 20,
    };
    let tool = |input: String| {
        let Message::Call { id, tool } = message(&input) else {
            panic!("{input}")
        };
        assert_eq!(id.as_u64(), Some(7));
        tool
    };
    assert_eq!(
        tool(request("tools/call", r#""name":"list_sessions","#)),
        Tool::ListSessions { page }
    );
    for args in ["{}", r#"{"commit":"HEAD"}"#] {
        assert_eq!(
            tool(call("commit_sessions", args)),
            Tool::CommitSessions { commit: None, page }
        );
    }
    for id in [HASH, &HASH[..40]] {
        assert_eq!(
            tool(call(
                "commit_sessions",
                &format!(r#"{{"commit":"{id}","limit":1,"offset":9007199254740991}}"#)
            )),
            Tool::CommitSessions {
                commit: CommitId::new(id),
                page: Page {
                    offset: 9007199254740991,
                    limit: 1
                }
            }
        );
    }
    for offset in [0, 2] {
        let args = format!(r#"{{"sessionId":"{HASH}","offset":{offset},"snapshot":"{HASH}"}}"#);
        assert_eq!(
            tool(call("read_transcript", &args)),
            Tool::ReadTranscript {
                session_id: SessionId::new(HASH).unwrap(),
                snapshot: SnapshotId::new(HASH),
                page: Page { offset, limit: 20 }
            }
        );
    }
}

// REQ-MCP-001, REQ-MCP-002, REQ-NFR-006
#[test]
fn protocol_errors_are_distinct_from_tool_errors() {
    for req in [
        request("tools/call", ""),
        request("tools/call", r#""name":0,"#),
        call("unknown", "{}"),
        call("list_sessions", "[]"),
    ] {
        error(message(&req), -32602, Some("7"));
    }
    let read = call("read_transcript", &format!(r#"{{"sessionId":"{HASH}"}}"#));
    error(decode(read.as_bytes(), None, false), -32602, Some("7"));
    for (name, args) in [
        ("list_sessions", r#"{"limit":21}"#),
        ("list_sessions", r#"{"limit":0}"#),
        ("list_sessions", r#"{"limit":"2"}"#),
        ("list_sessions", r#"{"limit":2.0}"#),
        ("list_sessions", r#"{"offset":9007199254740992}"#),
        ("list_sessions", r#"{"offset":-1}"#),
        ("list_sessions", r#"{"offset":0e0}"#),
        ("list_sessions", r#"{"commit":"sensitive"}"#),
        ("commit_sessions", r#"{"commit":"--sensitive"}"#),
        ("commit_sessions", r#"{"commit":null}"#),
        ("read_transcript", "{}"),
        ("read_transcript", r#"{"sessionId":"sensitive"}"#),
        (
            "read_transcript",
            &format!(r#"{{"sessionId":"{HASH}","snapshot":"bad"}}"#),
        ),
        (
            "read_transcript",
            &format!(r#"{{"sessionId":"{HASH}","offset":1}}"#),
        ),
    ] {
        let got = result(reply(message(&call(name, args))));
        assert_eq!(got.get("isError"), Some(&Json::Bool(true)));
        assert!(!json::write(&got).contains("sensitive"));
        assert!(got.get("structuredContent").is_none());
    }
    let data = json::parse(br#"{"answer":"a\nb"}"#, Limits::TRANSCRIPT_LINE).unwrap();
    let ok = result(complete(Json::Number("7".into()), Ok(data.clone())));
    assert_eq!(ok.get("structuredContent"), Some(&data));
    let text = &ok.get("content").unwrap().as_array().unwrap()[0];
    assert_eq!(text.get("type").unwrap().as_str(), Some("text"));
    assert_eq!(
        text.get("text").unwrap().as_str(),
        Some(json::write(&data).as_str())
    );
}

// REQ-MCP-001, REQ-MCP-002
#[test]
fn discover_and_list_report_a_private_uncached_tools_server() {
    let discover = result(reply(message(&request("server/discover", ""))));
    assert_eq!(
        discover
            .get("supportedVersions")
            .unwrap()
            .as_array()
            .unwrap(),
        &[Json::String(VERSION.into())]
    );
    assert_eq!(
        json::write(discover.get("capabilities").unwrap()),
        r#"{"tools":{}}"#
    );
    for enabled in [false, true] {
        let list = result(reply(decode(
            request("tools/list", "").as_bytes(),
            None,
            enabled,
        )));
        for page in [&discover, &list] {
            assert_eq!(page.get("ttlMs").unwrap().as_u64(), Some(0));
            assert_eq!(page.get("cacheScope").unwrap().as_str(), Some("private"));
        }
        let entries = list.get("tools").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), if enabled { 3 } else { 2 });
        for (entry, name) in
            entries
                .iter()
                .zip(["commit_sessions", "list_sessions", "read_transcript"])
        {
            assert_eq!(entry.get("name").unwrap().as_str(), Some(name));
            assert_eq!(
                entry.get("annotations").unwrap().get("readOnlyHint"),
                Some(&Json::Bool(true))
            );
            let schema = entry.get("inputSchema").unwrap();
            assert_eq!(schema.get("additionalProperties"), Some(&Json::Bool(false)));
            let properties = schema.get("properties").unwrap();
            assert_eq!(
                properties
                    .get("limit")
                    .unwrap()
                    .get("maximum")
                    .unwrap()
                    .as_u64(),
                Some(20)
            );
            assert_eq!(
                properties
                    .get("offset")
                    .unwrap()
                    .get("default")
                    .unwrap()
                    .as_u64(),
                Some(0)
            );
            assert_eq!(
                properties.get("commit").is_some(),
                name == "commit_sessions"
            );
            assert_eq!(
                properties.get("sessionId").is_some(),
                name == "read_transcript"
            );
            assert_eq!(
                properties.get("snapshot").is_some(),
                name == "read_transcript"
            );
            if name == "read_transcript" {
                assert_eq!(
                    json::write(schema.get("required").unwrap()),
                    r#"["sessionId"]"#
                );
            }
        }
    }
    let old = request("server/discover", "").replace(VERSION, "old");
    let e = error(message(&old), -32022, Some("7"));
    let data = e.get("data").unwrap();
    assert_eq!(data.get("requested").unwrap().as_str(), Some("old"));
    assert_eq!(data.get("supported"), discover.get("supportedVersions"));
}

// REQ-MCP-001, REQ-MCP-003
#[test]
fn name_is_an_exact_mirror_in_plain_text_or_canonical_base64() {
    let req = call("list_sessions", "{}");
    let mut m = mirrors("tools/call", Some("list_sessions"));
    for name in ["list_sessions", "=?base64?bGlzdF9zZXNzaW9ucw==?="] {
        m.name = Some(name);
        assert_eq!(decode(req.as_bytes(), Some(m), true), message(&req));
    }
    for name in [
        None,
        Some("LIST_SESSIONS"),
        Some("=?base64?bGlzdF9zZXNzaW9ucw?="),
        Some("=?base64?bGlzdF9zZXNzaW9ucx==?="),
        Some("=?Base64?bGlzdF9zZXNzaW9ucw==?="),
        Some("=?base64?bGlzdF9zZXNzaW9ucw==AAAA?="),
    ] {
        m.name = name;
        error(decode(req.as_bytes(), Some(m), true), -32020, Some("7"));
    }
    // One padding character and no padding, with names known only to the client.
    for (method, field, value, base64) in [
        ("prompts/get", "name", "é", "w6k="),
        ("resources/read", "uri", "one", "b25l"),
    ] {
        let input = request(method, &format!(r#""{field}":"{value}","#));
        let header = format!("=?base64?{base64}?=");
        let matching = mirrors(method, Some(&header));
        error(
            decode(input.as_bytes(), Some(matching), true),
            -32601,
            Some("7"),
        );
        error(
            decode(input.as_bytes(), Some(mirrors(method, None)), true),
            -32020,
            Some("7"),
        );
    }
    let list = request("tools/list", "");
    error(
        decode(
            list.as_bytes(),
            Some(mirrors("tools/list", Some("extra"))),
            true,
        ),
        -32020,
        Some("7"),
    );
}

// REQ-MCP-001, REQ-MCP-003
#[test]
fn malformed_cancellation_cannot_target_a_live_request() {
    let cancel = |fields: &str| {
        message(&format!(
            r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{{fields}}}}}"#
        ))
    };
    assert_eq!(
        cancel(r#""requestId":7,"reason":"stop""#),
        Message::Notice {
            cancel: Some(Json::Number("7".into()))
        }
    );
    for fields in [
        "",
        r#""requestId":null"#,
        r#""requestId":7.0"#,
        r#""requestId":7,"reason":1"#,
        r#""requestId":7,"requestId":8"#,
        r#""requestId":7,"_meta":[] "#,
    ] {
        assert_eq!(cancel(fields), Message::Notice { cancel: None });
    }
}
