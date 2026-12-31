//! Native Pi v3 JSONL, as written to a project directory under ~/.pi/agent/sessions.

use std::io::Write;

use e2e::{Repo, Sandbox, Started, fake, json::quote, now_ms, rfc3339, text};

const ID: &str = "e68bb924-7d57-4826-ba8a-d009a842c411";

fn session(sandbox: &Sandbox, repo: &Repo, folder: &str, extra: &str) -> String {
    let cwd = text(&repo.dir);
    let project = cwd.trim_start_matches('/').replace(['/', '\\', ':'], "-");
    let at = rfc3339(now_ms());
    let stamp = at.replace([':', '.'], "-");
    sandbox.file(
        &format!("home/.pi/agent/{folder}/--{project}--/{stamp}_{ID}.jsonl"),
        format!(
            r#"{{"type":"session","version":3,"id":"{ID}","timestamp":"{at}","cwd":{}{extra}}}
"#,
            quote(cwd)
        ),
    )
}

fn message(path: &str, n: u32, fields: &str) {
    let parent = if n == 1 {
        "null".to_string()
    } else {
        quote(&format!("{:08x}", n - 1))
    };
    let ms = now_ms();
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(
        file,
        r#"{{"type":"message","id":"{n:08x}","parentId":{parent},"timestamp":"{}","message":{{{fields},"timestamp":{ms}}}}}"#,
        rfc3339(ms)
    )
    .unwrap();
}

fn result(path: &str, n: u32, id: &str, tool: &str, text: &str, error: bool) {
    message(
        path,
        n,
        &format!(
            r#""role":"toolResult","toolName":"{tool}","toolCallId":"{id}","content":[{{"type":"text","text":{}}}],"isError":{error}"#,
            quote(text)
        ),
    );
}

fn event(repo: &Repo, path: &str, name: &str) {
    let command = repo
        .env
        .register_command(&repo.dir, &["hook", "agent", "pi"]);
    let input = format!(
        r#"{{"session_id":"{ID}","cwd":{},"transcript_path":{},"hook_event_name":"{name}"}}"#,
        quote(text(&repo.dir)),
        quote(path),
    );
    let run = Started::new(command, input.as_bytes()).wait();
    assert_eq!(run.ok().all(), "", "{}", run.describe());
}

fn marker(path: &str) -> [(&'static str, String); 3] {
    [
        ("PI_CODING_AGENT", "true".to_string()),
        ("PI_SESSION_ID", ID.to_string()),
        ("PI_SESSION_FILE", path.to_string()),
    ]
}

// REQ-CAPTURE-003, REQ-CAPTURE-005, REQ-CAPTURE-006, REQ-REDACT-001
#[test]
fn importing_pi_again_extends_the_same_redacted_session() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let path = session(&sandbox, &repo, "sessions", "");
    let key = format!("pi:{ID}");
    let token = &fake::secrets(42)[1];
    message(
        &path,
        1,
        &format!(r#""role":"user","content":"Check {}""#, token.secret),
    );
    message(
        &path,
        2,
        r#""role":"assistant","model":"model-1","content":[{"type":"toolCall","id":"b","name":"bash","arguments":{"command":"pwd"}}],"stopReason":"toolUse""#,
    );
    result(&path, 3, "b", "bash", "working directory", false);
    repo.register(&["import", &path]).ok().hides(&token.secret);
    let store = repo.store();
    let first = store.snapshot(&key);
    assert_eq!(first.manifest.at("transcript.format").text(), "pi-jsonl");
    assert_eq!(first.manifest.at("scope").text(), "repo");

    let explicit = ["import", &path, "--provider", "pi"];
    let before = store.refs();
    repo.register(&explicit).ok();
    assert_eq!(store.refs(), before);
    message(
        &path,
        4,
        r#""role":"assistant","model":"model-1","content":[{"type":"text","text":"Done."}],"stopReason":"stop""#,
    );
    repo.register(&explicit).ok().hides(&token.secret);
    assert_eq!(
        store.snapshot(&key).manifest.at("replaces").strings(),
        [first.id]
    );
    assert!(store.find(&token.secret).is_empty());

    let run = repo.register(&["transcript", &key, "--json"]);
    let view = run.ok().hides(&token.secret).json();
    assert_eq!(view.at("provider.kind").text(), "pi");
    assert_eq!(view.at("provider.model").text(), "model-1");
    assert_eq!(view.at("origin.nativeId").text(), ID);
    assert_eq!(view.at("metrics.steps").number(), 3);
    assert_eq!(view.at("transcript.0.kind").text(), "prompt");
    assert_eq!(
        view.at("transcript.0.text").text(),
        "Check [REDACTED:github-token]"
    );
    let tool = view.at("transcript.1.tool");
    assert_eq!(tool.at("name").text(), "bash");
    assert_eq!(tool.at("args.command").text(), "pwd");
    assert_eq!(tool.at("result").text(), "working directory");
    assert_eq!(tool.at("status").text(), "success");
    assert_eq!(view.at("transcript.2.kind").text(), "response");
    assert_eq!(view.at("transcript.2.text").text(), "Done.");
    store.assert_sound();
}

// REQ-CAPTURE-009, REQ-LINK-006, REQ-LINK-007
#[test]
fn pi_hooks_capture_a_turn_and_only_successful_writes_count_for_the_commit() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code with spaces");
    let path = session(&sandbox, &repo, "sessions", "");
    let key = format!("pi:{ID}");
    repo.register(&["init", "--agent", "pi"]).ok();
    assert!(
        sandbox
            .path("home/.pi/agent/extensions/gitregister.js")
            .is_file()
    );
    event(&repo, &path, "SessionStart");
    message(&path, 1, r#""role":"user","content":"Update the notes.""#);
    message(
        &path,
        2,
        r#""role":"assistant","content":[{"type":"toolCall","id":"w","name":"write","arguments":{"path":"notes.txt","content":"Notes"}},{"type":"toolCall","id":"e","name":"edit","arguments":{"path":"readme.txt","edits":[{"oldText":"missing","newText":"here"}]}}],"stopReason":"toolUse""#,
    );
    repo.write("notes.txt", "Notes");
    result(&path, 3, "w", "write", "Wrote notes.txt", false);
    result(&path, 4, "e", "edit", "No match", true);
    event(&repo, &path, "Stop");
    // Check the agent hook before a Git hook or a process marker can discover this session.
    let view = repo.register(&["transcript", &key, "--json"]).ok().json();
    assert_eq!(view.at("transcript.1.tool.status").text(), "success");
    assert_eq!(view.at("transcript.2.tool.status").text(), "failure");

    repo.write("readme.txt", "Changed by hand");
    repo.git(&["add", "notes.txt", "readme.txt"]);
    message(
        &path,
        5,
        r#""role":"assistant","content":[{"type":"toolCall","id":"c","name":"bash","arguments":{"command":"git commit -m Notes"}}],"stopReason":"toolUse""#,
    );
    let commit = repo.git_as(&marker(&path), &["commit", "-m", "Notes"]);
    result(&path, 6, "c", "bash", &commit.ok().out(), false);
    event(&repo, &path, "Stop");
    event(&repo, &path, "SessionEnd");
    repo.assert_links(
        &repo.head(),
        &[format!("{key} agent env:pi files:1 tool-commit")],
    );
    repo.store().assert_sound();
}

// REQ-LINK-006, REQ-LINK-008: with no extension and no shell call in the transcript, only the marker names Pi.
#[test]
fn a_pi_marker_finds_the_transcript_without_the_extension() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.register(&["init", "--no-agents"]).ok();
    let path = session(&sandbox, &repo, "sessions", "");
    // Another project may use the same custom ID. Even a renamed file is identified unambiguously.
    let actual = path.replace(&format!("_{ID}.jsonl"), "_renamed.jsonl");
    std::fs::rename(&path, &actual).unwrap();
    let other = sandbox.repo("another");
    let decoy = session(&sandbox, &other, "sessions", "");
    message(&decoy, 1, r#""role":"user","content":"Unrelated prompt.""#);
    message(
        &actual,
        1,
        r#""role":"user","content":"Commit the readme.""#,
    );
    repo.write("readme.txt", "Updated");
    repo.git_as(&marker(&actual), &["commit", "-am", "Update"])
        .ok();
    let key = format!("pi:{ID}");
    repo.assert_links_appear(&repo.head(), &[format!("{key} agent env:pi")]);
    assert!(repo.store().find("Unrelated prompt.").is_empty());
    assert!(
        repo.store()
            .snapshot(&key)
            .text()
            .contains("Commit the readme.")
    );
}

// REQ-NFR-008, REQ-CAPTURE-008, REQ-PRIV-004
#[test]
fn a_hook_cannot_import_a_neighbouring_file_and_an_imported_fork_is_mixed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let outside = session(
        &sandbox,
        &repo,
        "sessions-copy",
        r#","parentSession":"/elsewhere/original.jsonl""#,
    );
    message(
        &outside,
        1,
        r#""role":"user","content":"Inherited private prompt""#,
    );
    event(&repo, &outside, "Stop");
    event(&repo, &outside, "SessionEnd");
    // The query drains both events. The refusal must be visible without recording the contents.
    assert!(repo.session_keys().is_empty());
    let status = repo.register(&["status", "--json"]).ok().json();
    assert_eq!(status.at("waiting.failed").number(), 2);
    assert_eq!(status.at("lastFailure.kind").text(), "outside");
    assert!(repo.store().find("Inherited private prompt").is_empty());

    repo.register(&["import", &outside]).ok();
    let fork = repo.store().snapshot(&format!("pi:{ID}"));
    assert_eq!(fork.manifest.at("scope").text(), "mixed");
}
