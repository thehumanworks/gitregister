//! Real register and transcript reads through stdio, with changes at the boundary of a Git read.

#[path = "cli/machines.rs"]
pub mod machines;
#[path = "../../host/tests/store/make.rs"]
pub mod make;
#[path = "../../host/tests/store/plant.rs"]
pub mod plant;
#[path = "../../host/tests/support/mod.rs"]
pub mod support;

use std::fs;
use std::io::Cursor;
use std::path::Path;

use register_cli::{Start, run};
use register_core::json::{Json, Limits, parse};
use register_core::record::{
    Body, Manifest, Record, Scope, SessionBody, SessionEntry, SessionParts, TranscriptInfo,
};
use register_core::sync::{State, StateFile};
use register_host::{Mode, RealHost};
use register_kernel::names::LEDGER_REF;

use machines::{With, watched};
use make::{at, entry, link, session, tombstone};
use plant::{file, ledger_format, point, session_commit};
use support::{TempDir, git, plain_env};

impl Default for TempDir {
    fn default() -> Self {
        Self::new()
    }
}

const TEXT: &[u8] = br#"{"gitregister":"transcript","v":1,"provider":"codex","session":"1"}
{"kind":"prompt","text":"visible"}
{"kind":"tool","text":"SECRET","tool":{"name":"read","args":"SECRET","result":"SECRET","status":"success"}}
{"kind":"tool","text":"SECRET"}
"#;

fn manifest(scope: Scope, seconds: u64) -> Manifest {
    let template = make::manifest(&session(1), seconds, TEXT);
    let body = template.body();
    let transcript = body.transcript();
    let parts = SessionParts {
        session: session(1),
        parent: Some(session(2)),
        provider: body.provider().clone(),
        started: None,
        ended: body.ended(),
        stats: body.stats().clone(),
        transcript: TranscriptInfo::new(transcript.bytes(), "generic-jsonl", transcript.sha256())
            .unwrap(),
        replaces: vec![],
        scope,
    };
    Manifest::new(SessionBody::new(parts).unwrap(), Some("SECRET".into())).unwrap()
}

fn register(directory: &TempDir) -> With<RealHost> {
    let code = directory.at("code");
    git("/", &["init", "-q", "--object-format=sha256", &code]);
    let mut host = RealHost::new(
        code.into(),
        plain_env(Path::new("/dev/null")),
        "/bin/sh".into(),
        Mode::Foreground,
    );
    assert!(host.ensure_store().unwrap());
    watched(host)
}

fn call(machine: &mut With<RealHost>, name: &str, fields: &str) -> Json {
    let request = format!(
        r#"{{"jsonrpc":"2.0","method":"tools/call","id":1,"params":{{"name":"{name}","arguments":{{{fields}}},"_meta":{{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{{}}}}}}}}"#
    );
    machine.input = Box::new(Cursor::new(request + "\n"));
    machine.calls.clear();
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &["mcp".into(), "--transcripts".into()],
        is_terminal: false,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(
        run(&start, |_| Ok(&mut *machine), &mut out, &mut err),
        0,
        "{err:?}"
    );
    assert!(err.is_empty());
    assert!(!String::from_utf8_lossy(&out).contains("SECRET"));
    let reply = parse(&out, Limits::TRANSCRIPT_LINE).unwrap();
    reply.get("result").unwrap().clone()
}

fn mark_parent(sharing: &str, state: State) {
    let bytes = StateFile { state, at: at(1) }.encode().unwrap();
    fs::write(format!("{sharing}/{}", session(2).id().as_str()), bytes).unwrap();
}

fn transcript() -> String {
    format!(r#""sessionId":"{}""#, session(1).id().as_str())
}

fn opened(machine: &With<RealHost>) -> bool {
    machine
        .calls
        .iter()
        .any(|call| call.contains("refs/register/sessions/"))
}

// model: McpRead.OnlyEligibleData
// REQ-MCP-002: selection precedes both pagination and opening content, including a direct request by ID.
#[test]
fn only_eligible_data() {
    let directory = TempDir::default();
    let mut machine = register(&directory);
    let layout = machine.layout.clone().unwrap();
    let store = layout.store();
    let sharing = format!("{}/state/sharing", layout.register());
    fs::create_dir_all(&sharing).unwrap();
    let missing = call(&mut machine, "read_transcript", &transcript());
    assert_eq!(missing.get("isError"), Some(&Json::Bool(true)));
    let first = manifest(Scope::Repo, 0);
    let continuation = format!(
        r#"{},"snapshot":"{}""#,
        transcript(),
        first.snapshot_id().as_str()
    );
    for head in [
        "a",
        "b",
        "unusable",
        "purged",
        "scrubbed",
        "after_scrub",
        "unknown",
        "mixed",
    ] {
        let scope = if head == "mixed" {
            Scope::Mixed
        } else {
            Scope::Repo
        };
        let shown = manifest(scope, u64::from(matches!(head, "b" | "after_scrub")));
        session_commit(&store, &shown, TEXT);
        // A withdrawn pair before the target in commit order, a link-only session after it.
        let mut records = vec![
            link(1, 0, 0),
            make::void(1, 0, 1),
            link(1, 1, 0),
            link(1, 3, 0),
        ];
        if head == "unusable" {
            // The right local snapshot ID, but the ledger describes a different manifest.
            let other = manifest(scope, 2);
            let wrong =
                SessionEntry::new(shown.snapshot_id().clone(), other.body().clone()).unwrap();
            records.push(Record::new(Body::Session(wrong)).unwrap());
        } else {
            records.push(entry(&shown));
        }
        match head {
            "purged" => records.push(tombstone(1, None)),
            "scrubbed" => records.push(tombstone(1, Some(shown.snapshot_id().clone()))),
            "after_scrub" => {
                records.push(entry(&first));
                records.push(tombstone(1, Some(first.snapshot_id().clone())));
            }
            "mixed" => {
                // Allow needs a recorded ancestor. A purge keeps that ancestry but hides the
                // parent's own row. Other cases exercise Never even without a parent entry.
                records.push(entry(&make::manifest(&session(2), 0, TEXT)));
                records.push(tombstone(2, None));
            }
            _ => {}
        }
        let mut files = vec![ledger_format()];
        files.extend(
            records
                .iter()
                .map(|record| file(record.path(), record.encode())),
        );
        if head == "unknown" {
            let bytes = br#"{"t":"note","v":1}"#;
            let path = plant::record_path("notes", make::commit(1).as_str(), bytes);
            files.push(file(path, bytes));
        }
        point(&store, LEDGER_REF, plant::commit(&store, &files).as_str());
        let parent = format!("{sharing}/{}", session(2).id().as_str());
        for mark in ["open", "private", "broken", "allow"] {
            match mark {
                "open" => {}
                "private" => mark_parent(&sharing, State::Never),
                "broken" => fs::write(&parent, "SECRET").unwrap(),
                _ => mark_parent(&sharing, State::Allow),
            }
            let eligible = !matches!(head, "purged" | "scrubbed" | "unknown")
                && matches!(mark, "open" | "allow")
                && (head != "mixed" || mark == "allow");
            let commit = format!(r#""commit":"{}","limit":1"#, make::commit(1).as_str());
            for (name, args) in [
                ("list_sessions", r#""limit":1"#),
                ("commit_sessions", &commit),
            ] {
                let answer = call(&mut machine, name, args);
                assert!(!opened(&machine));
                assert!(
                    !machine
                        .calls
                        .iter()
                        .any(|call| call.contains(make::commit(1).as_str()))
                );
                if head == "unknown" {
                    assert_eq!(answer.get("isError"), Some(&Json::Bool(true)));
                    continue;
                }
                let data = answer.get("structuredContent").unwrap();
                let rows = data.get("sessions").unwrap().as_array().unwrap();
                assert_eq!(rows.len(), 1);
                let expected = if eligible { session(1) } else { session(3) };
                assert_eq!(
                    rows[0].get("sessionId").unwrap().as_str(),
                    Some(expected.id().as_str()),
                    "{head} {mark}"
                );
                assert_eq!(data.get("nextOffset").is_some(), eligible);
                assert_eq!(
                    rows[0].get("snapshot").and_then(Json::as_str),
                    eligible.then_some(shown.snapshot_id().as_str())
                );
                assert_eq!(
                    rows[0].as_object().unwrap().len(),
                    if eligible { 6 } else { 3 }
                );
            }
            for (args, matches) in [(transcript(), true), (continuation.clone(), shown == first)] {
                let result = call(&mut machine, "read_transcript", &args);
                assert_eq!(opened(&machine), eligible && matches, "{head} {mark}");
                if eligible && matches && head != "unusable" {
                    let data = result.get("structuredContent").unwrap();
                    assert_eq!(
                        data.get("snapshot").and_then(Json::as_str),
                        Some(shown.snapshot_id().as_str())
                    );
                    let entries = data.get("entries").unwrap().as_array().unwrap();
                    assert_eq!(entries[0].get("text").unwrap().as_str(), Some("visible"));
                    assert_eq!(entries[1].get("tool").unwrap().as_str(), Some("read"));
                    assert_eq!(entries[1].get("status").unwrap().as_str(), Some("success"));
                    assert_eq!(entries[2].as_object().unwrap().len(), 1);
                } else if !eligible && head != "unknown" {
                    assert_eq!(result, missing);
                } else {
                    assert_eq!(result.get("isError"), Some(&Json::Bool(true)));
                }
            }
        }
        fs::remove_file(parent).unwrap();
    }
}

// model: McpRead.RecheckBeforeRelease
// REQ-MCP-002: change any subset of the observations after sampling the head and marks.
// A symbolic HEAD is valid for Git. enter_store requires a regular file.
#[test]
fn recheck_before_release() {
    use std::os::unix::fs::symlink;
    let transcripts = (0..10).map(|failures| ("read_transcript", transcript(), failures));
    // A mark that changes during a metadata read must also suppress the entire page.
    let commit = format!(r#""commit":"{}""#, make::commit(1).as_str());
    for (tool, args, failures) in transcripts.chain([
        ("list_sessions", String::new(), 4),
        ("commit_sessions", commit, 4),
    ]) {
        let directory = TempDir::default();
        let mut machine = register(&directory);
        let layout = machine.layout.clone().unwrap();
        let store = layout.store();
        let sharing = format!("{}/state/sharing", layout.register());
        fs::create_dir_all(&sharing).unwrap();
        let shown = manifest(Scope::Repo, 0);
        session_commit(&store, &shown, TEXT);
        let record = entry(&shown);
        let linked = link(1, 1, 0);
        let files = [
            ledger_format(),
            file(record.path(), record.encode()),
            file(linked.path(), linked.encode()),
        ];
        point(&store, LEDGER_REF, plant::commit(&store, &files).as_str());
        let other = plant::commit(&store, &[ledger_format()]);
        let head_check = format!("metadata {store}/HEAD");
        let mut changed = false;
        machine.meanwhile = Some(Box::new(move |args| {
            if changed || !args.contains(&"cat-file") {
                return;
            }
            changed = true;
            match failures {
                8 => fs::write(format!("{store}/{LEDGER_REF}"), "broken").unwrap(),
                9 => {
                    fs::remove_dir(&sharing).unwrap();
                    fs::write(&sharing, "broken").unwrap();
                }
                bits => {
                    if bits & 1 != 0 {
                        let head = format!("{store}/HEAD");
                        fs::remove_file(&head).unwrap();
                        symlink(LEDGER_REF, head).unwrap();
                    }
                    if bits & 2 != 0 {
                        point(&store, LEDGER_REF, other.as_str());
                    }
                    if bits & 4 != 0 {
                        mark_parent(&sharing, State::Never);
                    }
                }
            }
        }));
        let result = call(&mut machine, tool, &args);
        assert_eq!(
            machine
                .calls
                .iter()
                .filter(|call| **call == head_check)
                .count(),
            2,
            "{tool} {failures}"
        );
        assert_eq!(
            opened(&machine),
            tool == "read_transcript",
            "{tool} {failures}"
        );
        assert_eq!(
            result.get("structuredContent").is_some(),
            failures == 0,
            "{tool} {failures}"
        );
        assert_eq!(
            result.get("isError") == Some(&Json::Bool(true)),
            failures != 0,
            "{tool} {failures}"
        );
    }
}
