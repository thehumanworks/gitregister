//! A client of git register mcp (ARCHITECTURE §5.13). Send each RPC to two live processes.
#[path = "mcp/client.rs"]
mod client;

use client::{Pair, VERSION, call, check_static, request};
use e2e::{Format, Json, Repo, Sandbox, Started, Transcript, fake, session_id};

fn check_error(reply: &Json, code: i32) {
    assert_eq!(reply.at("jsonrpc").text(), "2.0");
    assert!(reply.get("result").is_none());
    assert_eq!(reply.at("error.code"), &Json::Number(code.to_string()));
}

// REQ-MCP-001, REQ-MCP-003
#[test]
fn stdio_resumes_after_a_long_line_and_drains_only_complete_frames() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let mut command = repo.env.command("git", &repo.dir);
    command.args(["register", "mcp"]);
    let list = request("tools/list", "");
    let padding = " ".repeat(65537);
    let input = format!("{list}{padding}\n{{\n{list}\r\n{list}");
    let run = Started::new(command, input.as_bytes()).wait();
    let out = run.ok().out();
    assert!(out.ends_with('\n'));
    let replies: Vec<_> = out.lines().map(|line| Json::parse(line).unwrap()).collect();
    assert_eq!(replies.len(), 3);
    check_error(&replies[0], -32600);
    check_error(&replies[1], -32700);
    assert!(replies[..2].iter().all(|reply| reply.get("id").is_none()));
    assert_eq!(check_static(&replies[2]).at("tools").items().len(), 2);
}

// REQ-MCP-001, REQ-MCP-002
#[test]
fn discover_without_a_register_or_handshake() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let mut clients = Pair::start(&repo, false);
    let discover = request("server/discover", "");
    let reply = clients.send(&discover, 200);
    let result = check_static(&reply);
    assert_eq!(result.at("supportedVersions").strings(), [VERSION]);
    assert_eq!(result.at("capabilities").keys(), ["tools"]);
    check_error(&clients.send(&request("ping", ""), 404), -32601);
    let older = discover.replace(VERSION, "2025-11-25");
    let reply = clients.send(&older, 400);
    check_error(&reply, -32022);
    assert_eq!(reply.at("error.data.requested").text(), "2025-11-25");
    assert_eq!(reply.at("error.data.supported").strings(), [VERSION]);
    clients.failure("list_sessions", "{}");
    clients.finish();
    assert!(!repo.register_dir().exists());
}

fn import(sandbox: &Sandbox, repo: &Repo, transcript: &Transcript) {
    let file = transcript.save(&sandbox.path("agent.jsonl"));
    repo.register(&["import", &file]).ok();
}

const READ: &str = "read_transcript";

// REQ-MCP-001, REQ-MCP-002, REQ-MCP-003
#[test]
fn follow_head_to_a_redacted_excerpt_then_restart_without_consent() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo_with("a répo", Format::Sha256);
    repo.init_without_hooks();
    let secret = &fake::secrets(673)[1];
    let prefix = "界".repeat(1365);
    let transcript = Transcript::new("codex", "native-id")
        .cwd(&repo.dir)
        .prompt(&format!("Canary: {}", secret.shown))
        .shell("echo private-argument", "private-result")
        .response(&format!("{prefix}界tail"));
    import(&sandbox, &repo, &transcript);
    let key = transcript.key();
    repo.register(&["link", "HEAD", &key]).ok();
    let id = session_id(&key);
    let snapshot = repo.store().snapshot(&key).id;
    // A real commit event must stay queued, even when a drain could consume it.
    e2e::reading::leave_the_queue_unread(&repo);
    repo.git(&["config", "--unset", "register.maxTranscriptBytes"]);
    let before = repo.picture();
    let register = repo.store().whole_picture();

    let mut clients = Pair::start(&repo, true);
    clients.tools(&["commit_sessions", "list_sessions", READ]);
    let page = clients.data("commit_sessions", "{}");
    assert_eq!(page.at("commit").text(), repo.head());
    assert_eq!(page.at("sessions.0.linkKinds").strings(), ["manual"]);
    assert_eq!(page.at("sessions.0.sessionId").text(), id);
    assert_eq!(page.at("sessions.0.snapshot").text(), snapshot);
    let all = clients.data("list_sessions", "{}");
    assert_eq!(all.at("sessions.0.commits").number(), 1);
    assert_eq!(all.at("sessions.0.provider").text(), "codex");
    for result in [&page, &all] {
        assert_eq!(result.at("sessions").items().len(), 1);
        assert!(!result.canonical().contains("native-id"));
        assert!(!result.canonical().contains("Canary"));
    }
    let first = format!(r#"{{"sessionId":"{id}","limit":1}}"#);
    let more = format!(r#"{{"sessionId":"{id}","offset":1,"snapshot":"{snapshot}"}}"#);
    let page = clients.data(READ, &first);
    assert_eq!(page.at("nextOffset").number(), 1);
    assert_eq!(page.at("entries").items().len(), 1);
    assert_eq!(page.at("entries.0.kind").text(), "prompt");
    let prompt = page.at("entries.0.text").text();
    assert!(prompt.contains("Canary") && prompt.contains("[REDACTED:github-token]"));
    assert!(!page.canonical().contains(&secret.secret));
    let rest = clients.data(READ, &more);
    assert_eq!(rest.at("entries").items().len(), 2);
    assert!(rest.get("nextOffset").is_none());
    assert_eq!(rest.at("entries.0.tool").text(), "Bash");
    assert_eq!(rest.at("entries.0.status").text(), "success");
    assert!(!rest.canonical().contains("private-"));
    assert_eq!(rest.at("entries.1.text").text(), prefix);
    assert_eq!(rest.at("entries.1.truncated"), &Json::Bool(true));
    clients.finish();

    let mut clients = Pair::start(&repo, false);
    clients.tools(&["commit_sessions", "list_sessions"]);
    assert_eq!(clients.data("list_sessions", "{}"), all);
    check_error(&clients.send(&call(READ, &first), 400), -32602);
    clients.finish();
    register.assert_same(&repo.store().whole_picture());
    before.assert_same(&repo.picture());
}

// REQ-MCP-002
#[test]
fn a_client_cannot_reuse_a_stale_snapshot_or_a_withdrawn_permission() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let parent = Transcript::new("codex", "parent").prompt("Mixed scope");
    let child = Transcript::new("codex", "child")
        .cwd(&repo.dir)
        .header("parent", "parent")
        .prompt("Child prompt");
    import(&sandbox, &repo, &parent);
    import(&sandbox, &repo, &child);
    repo.register(&["link", "HEAD", &child.key()]).ok();
    let direct = |key: &str| format!(r#"{{"sessionId":"{}"}}"#, session_id(key));
    let args = direct(&child.key());
    let mut clients = Pair::start(&repo, true);
    let absent = clients.failure(READ, &direct("codex:absent"));
    let hidden = |clients: &mut Pair| {
        assert_eq!(clients.failure(READ, &args), absent);
        assert_eq!(clients.failure(READ, &direct(&parent.key())), absent);
        for tool in ["commit_sessions", "list_sessions"] {
            let page = clients.data(tool, r#"{"limit":1}"#);
            assert!(page.at("sessions").items().is_empty());
            assert!(page.get("nextOffset").is_none());
        }
    };
    hidden(&mut clients);
    repo.register(&["allow", &parent.key()]).ok();
    let page = clients.data(READ, &args);
    let old = page.at("snapshot").text();
    assert_eq!(page.at("entries.0.text").text(), "Child prompt");
    let id = page.at("sessionId").text();
    assert_eq!(
        clients
            .data("commit_sessions", "{}")
            .at("sessions.0.sessionId")
            .text(),
        id
    );
    import(&sandbox, &repo, &child.response("New reply"));
    clients.failure(
        READ,
        &format!(r#"{{"sessionId":"{id}","snapshot":"{old}"}}"#),
    );
    assert_eq!(
        clients.data(READ, &args).at("entries.1.text").text(),
        "New reply"
    );
    repo.register(&["private", &parent.key()]).ok();
    hidden(&mut clients);
    let store = repo.store().path;
    std::fs::rename(&store, sandbox.path("away")).unwrap();
    clients.failure("list_sessions", "{}");
    clients.finish();
    assert!(!store.exists());
}

// REQ-MCP-001, REQ-MCP-003
#[test]
fn a_successful_post_gives_the_next_connection_no_authority() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let mut clients = Pair::start(&repo, false);
    let body = call("list_sessions", "{}");
    let expected = clients.send(&body, 200);
    let post = clients.post(&body);
    let send = |request| clients.exchange(&request);
    let encoded = post
        .clone()
        .with("mcp-name", "=?base64?bGlzdF9zZXNzaW9ucw==?=");
    assert_eq!(send(encoded).is(200).json(), expected);
    for request in [
        post.clone().with("Host", "example.invalid"),
        post.clone().header("Origin", "https://example.invalid"),
        post.clone().header("Sec-Fetch-Site", "cross-site"),
    ] {
        send(request).is(403);
    }
    send(post.clone().without("Authorization")).is(401);
    let mut other = post.clone();
    other.target = "/-/readiness".into();
    send(other).is(404);
    let mut get = post.clone().method("GET");
    get.body.clear();
    assert_eq!(send(get).is(405).header("Allow"), Some("POST"));
    let mut large = post.clone();
    large.body.resize(65537, b' ');
    send(large).is(413);
    for request in [
        post.clone().without("Mcp-Name"),
        post.clone().with("Mcp-Name", "read_transcript"),
        post.clone().with("Mcp-Method", "tools/list"),
        post.clone().header("mcp-protocol-version", VERSION),
    ] {
        check_error(&send(request).is(400).json(), -32020);
    }
    let notice = request("notifications/cancelled", r#","requestId":"lookup""#);
    let answer = send(clients.post(&notice));
    assert!(answer.is(202).body.is_empty());
    clients.finish();

    let next = Pair::start(&repo, false);
    next.exchange(&post.with("Host", &next.host())).is(401);
    next.finish();
}
