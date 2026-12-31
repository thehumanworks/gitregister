//! Error cases at the boundary between the binding and the RPC method.

use super::*;

// REQ-MCP-001
#[test]
fn initialize_errors_name_the_supported_version() {
    let modern = request("initialize", "");
    let legacy = modern.replace(META, r#""protocolVersion":"2025-11-25""#);
    let old = modern.replace(VERSION, "2025-11-25");
    let headers = mirrors("initialize", None);
    for (body, http, code) in [
        (&legacy, None, -32602),
        (&legacy, Some(Mirrors::default()), -32020),
        (&legacy, Some(headers), -32602),
        (&old, None, -32022),
        (&modern, Some(headers), -32601),
    ] {
        let e = error(decode(body.as_bytes(), http, false), code, Some("7"));
        assert!(
            e.get("message")
                .unwrap()
                .as_str()
                .unwrap()
                .contains(VERSION)
        );
    }
}

// REQ-MCP-001
#[test]
fn tools_list_issues_no_cursor_so_none_can_resume_it() {
    for cursor in [r#""""#, r#""unknown""#, "null", "7", "[]"] {
        let body = request("tools/list", &format!(r#""cursor":{cursor},"#));
        for http in [None, Some(mirrors("tools/list", None))] {
            error(decode(body.as_bytes(), http, false), -32602, Some("7"));
        }
    }
}

// REQ-MCP-001, REQ-MCP-003
#[test]
fn matching_the_body_does_not_make_a_malformed_mirror_valid() {
    for bad in ["", "a\tb", "é"] {
        let escaped = bad.replace('\t', r#"\t"#);
        let mut headers = mirrors("tools/list", None);
        headers.version = Some(bad);
        let body = request("tools/list", "").replace(VERSION, &escaped);
        error(
            decode(body.as_bytes(), Some(headers), false),
            -32020,
            Some("7"),
        );
        let body = request(&escaped, "");
        error(
            decode(body.as_bytes(), Some(mirrors(bad, None)), false),
            -32020,
            Some("7"),
        );
    }
    let body = call(r#"a\tb"#, "{}");
    for (name, code) in [("a\tb", -32020), ("=?base64?YQli?=", -32602)] {
        let headers = mirrors("tools/call", Some(name));
        error(
            decode(body.as_bytes(), Some(headers), false),
            code,
            Some("7"),
        );
    }
}
