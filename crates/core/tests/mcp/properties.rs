//! Generated receive/admit/classify sequences, including changes of transport and consent.

use super::*;

// model: McpRead.OnlyAdmittedCallsRead
// REQ-MCP-001, REQ-MCP-002, REQ-MCP-003, REQ-VER-007
#[test]
fn only_admitted_calls_read() {
    support::check(
        2000,
        12,
        |rng, size| {
            (0..size)
                .map(|_| {
                    (
                        *rng.pick(&["commit_sessions", "list_sessions", "read_transcript"]),
                        rng.below(2) == 1,
                        rng.below(10),
                    )
                })
                .collect::<Vec<_>>()
        },
        |cases| {
            cases.iter().all(|&(name, enabled, fault)| {
                let args = if name == "read_transcript" {
                    format!(r#"{{"sessionId":"{HASH}"}}"#)
                } else {
                    "{}".into()
                };
                let mut input = call(name, &args);
                let mut h = mirrors("tools/call", Some(name));
                match fault {
                    0 => h.method = None,
                    1 => h.version = None,
                    2 => h.duplicate = true,
                    3 => h.method = Some("tools/list"),
                    4 => h.version = Some("old"),
                    5 => input = input.replace("clientCapabilities", "client"),
                    6 => input = input.replace(&args, r#"{"limit":21}"#),
                    7 => input = input.replace(r#""id":7,"#, ""),
                    _ => {}
                }
                let got = decode(input.as_bytes(), (fault != 9).then_some(h), enabled);
                matches!(got, Message::Call { .. })
                    == (fault >= 8 && (enabled || name != "read_transcript"))
            })
        },
    );
}

// model: McpRead.NoReplyForNotifications
// REQ-MCP-001, REQ-MCP-003, REQ-VER-007
#[test]
fn no_reply_for_notifications() {
    support::check(
        2000,
        10,
        |rng, size| {
            (0..size)
                .map(|_| {
                    (
                        *rng.pick(&["tools/call", "notifications/cancelled", "unknown"]),
                        *rng.pick(&["-0", "7", r#""7""#, "false", "null"]),
                        rng.below(2) == 1,
                    )
                })
                .collect::<Vec<_>>()
        },
        |cases| {
            cases.iter().all(|&(method, id, http)| {
                let input = format!(
                    r#"{{"jsonrpc":"2.0","method":"{method}","params":{{"name":"list_sessions","requestId":{id}}}}}"#
                );
                let header = mirrors(method, (method == "tools/call").then_some("list_sessions"));
                let got = decode(input.as_bytes(), http.then_some(header), true);
                let expected = match (method, id) {
                    ("notifications/cancelled", "-0") => Some("0"),
                    ("notifications/cancelled", "7" | r#""7""#) => Some(id),
                    _ => None,
                };
                matches!(got, Message::Notice { cancel } if cancel.as_ref().map(json::write).as_deref() == expected)
            })
        },
    );
}
