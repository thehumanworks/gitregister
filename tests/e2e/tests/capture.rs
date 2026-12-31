//! What `import` stores, what it refuses, and that no secret gets through.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use e2e::fake::{self, Fake};
use e2e::json::quote;
use e2e::{Json, Repo, Sandbox, Store, Transcript, sha256};

/// Checks that a secret is in no object, no state file, no log and no file name of the register.
#[track_caller]
fn assert_not_stored(store: &Store, fakes: &[Fake]) {
    for fake in fakes {
        let places = store.find(&fake.secret);
        assert!(
            places.is_empty(),
            "a secret of kind {} is in {places:?}",
            fake.kind
        );
    }
}

/// How many bytes git-config says a transcript may have.
fn set_limit(repo: &Repo, bytes: usize) {
    repo.git(&["config", "register.maxTranscriptBytes", &bytes.to_string()]);
}

// ---------------------------------------------------------------------------------------------- what is recorded

// REQ-CAPTURE-004, REQ-CAPTURE-006 (M6-4). Antigravity keeps the conversation ID in the path
// only. After import, a second invocation must be able to reconstruct the view without that path.
#[test]
fn an_antigravity_import_keeps_the_conversation_after_the_source_is_gone() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let id = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
    let session = format!("antigravity:{id}");
    let input = concat!(
        r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-12-01T10:00:00Z","content":"Add a test."}"#,
        "\n",
        r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-01T10:00:01Z","content":"Test added."}"#,
        "\n"
    );
    let copy = sandbox.file("copy.jsonl", input);
    repo.register(&["import", &copy, "--provider", "antigravity"])
        .refused(2)
        .says("<id>/.system_generated/logs/transcript.jsonl");
    let file = sandbox.file(
        &format!("brain/{id}/.system_generated/logs/transcript.jsonl"),
        input,
    );
    repo.register(&["import", &file, "--provider", "antigravity"])
        .ok()
        .says(&session);
    std::fs::remove_file(file).unwrap();
    let view = repo
        .register(&["transcript", &session, "--format", "json"])
        .ok()
        .json();
    assert_eq!(view.at("provider.kind").text(), "antigravity");
    assert_eq!(view.at("origin.nativeId").text(), id);
    assert_eq!(view.at("transcript.0.text").text(), "Add a test.");
    assert_eq!(view.at("transcript.1.text").text(), "Test added.");
    repo.store().assert_sound();
}

// REQ-CAPTURE-003, REQ-STORE-006: a session would be recorded with wrong facts, or under a name that another machine
// does not compute for the same file. Every value here is worked out by hand from FORMATS §3.3, §4 and §5.
#[test]
fn an_import_records_the_facts_of_the_transcript() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let dir = e2e::text(&repo.dir);
    let text = [
        &format!(r#"{{"gitregister":"transcript","v":1,"provider":"my-agent","session":"run_42.b","agent":"My Agent","model":"m-1","client":"cli","version":"0.3","parent":"run_1","cwd":"{dir}"}}"#),
        r#"{"kind":"prompt","at":"2026-09-29T17:38:18Z","text":"  Pick up\n\tissue 1. "}"#,
        &format!(r#"{{"kind":"tool","at":"2026-09-29T17:38:23Z","end":"2026-09-29T17:38:24Z","tool":{{"name":"Bash","args":{{"command":"git commit -m x"}},"result":"[main 3f78685] x","status":"success"}},"shell":true,"cwd":"{dir}"}}"#),
        &format!(r#"{{"kind":"tool","at":"2026-09-29T17:38:30Z","tool":{{"name":"Edit","args":{{"path":"src/a.rs"}},"status":"success"}},"files":["{dir}/src/a.rs"]}}"#),
        r#"{"kind":"note","text":"a line of another kind is stored and not counted"}"#,
        r#"{"kind":"response","at":"2026-09-29T17:39:12Z","text":"Half.","tokens":1200}"#,
        r#"{"kind":"response","at":1790703553,"text":"Done.","tokens":34}"#,
        "",
    ]
    .join("\n");
    let file = sandbox.file("t.jsonl", &text);
    repo.register_watched(&["import", &file, "--provider", "my-agent"])
        .ok();

    let store = repo.store();
    store.assert_sound();
    // 2026-09-29T17:38:18Z is 1790703498; the last entry gives its time as a number.
    let manifest = format!(
        concat!(
            r#"{{"ended":1790703553,"parent":"run_1","#,
            r#""prompt":{{"bytes":17,"start":"Pick up\u000a issue 1."}},"#,
            r#""provider":{{"agent":"My-Agent","client":"cli","kind":"my-agent","model":"m-1","version":"0.3"}},"#,
            r#""replaces":[],"scope":"repo","session":"my-agent:run_42.b","started":1790703498,"#,
            r#""stats":{{"prompts":1,"redactions":0,"responses":2,"tokens":1234,"tools":2}},"t":"snapshot","#,
            r#""title":"Pick up issue 1.","#,
            r#""transcript":{{"bytes":{},"format":"generic-jsonl","sha256":"{}"}},"v":1}}"#
        ),
        text.len(),
        sha256::hex(text.as_bytes())
    );
    let snapshot = store.snapshot("my-agent:run_42.b");
    assert_eq!(snapshot.manifest.canonical(), manifest);
    assert_eq!(snapshot.id, sha256::hex(manifest.as_bytes()));
    assert_eq!(snapshot.text(), text);
    assert_eq!(store.entries("my-agent:run_42.b").len(), 1);
}

// REQ-CAPTURE-003: a session without times would be refused, or get the time of the import.
#[test]
fn a_transcript_without_times_ends_when_the_file_was_changed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = Transcript::new("my-agent", "run_1")
        .line(r#"{"kind":"prompt","text":"Hello"}"#)
        .save(&sandbox.path("t.jsonl"));
    let changed = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(changed)
        .unwrap();
    repo.register(&["import", &file]).ok();
    let manifest = repo.store().snapshot("my-agent:run_1").manifest;
    assert_eq!(manifest.at("ended").number(), 1_760_000_000);
    assert_eq!(manifest.get("started"), None);
    repo.store().assert_sound();
}

// REQ-CAPTURE-003: a session that also worked elsewhere would later be shared as if it belonged to this repository.
#[test]
fn a_session_that_worked_elsewhere_or_says_nothing_is_mixed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let other = sandbox.repo("other");
    let neighbour = sandbox.repo("code2");
    let cases = [
        (
            "inside",
            Transcript::new("my-agent", "inside")
                .cwd(&repo.dir)
                .prompt("x"),
            "repo",
        ),
        (
            "no_directory",
            Transcript::new("my-agent", "no_directory").prompt("x"),
            "mixed",
        ),
        (
            "elsewhere",
            Transcript::new("my-agent", "elsewhere")
                .cwd(&other.dir)
                .prompt("x"),
            "mixed",
        ),
        // The other directory's name begins with this one's.
        (
            "a_neighbour",
            Transcript::new("my-agent", "a_neighbour")
                .cwd(&neighbour.dir)
                .prompt("x"),
            "mixed",
        ),
    ];
    for (name, transcript, scope) in cases {
        let file = transcript.save(&sandbox.path("t.jsonl"));
        repo.register(&["import", &file]).ok();
        assert_eq!(
            repo.store()
                .snapshot(&transcript.key())
                .manifest
                .at("scope")
                .text(),
            scope,
            "{name}"
        );
    }
    repo.store().assert_sound();
}

// REQ-CAPTURE-003: a session that wrote a file of another project would be marked as one that worked here only, and
// later be shared without a question (ARCHITECTURE §5.3 step 3: "whether any entry worked outside this repository's
// worktrees").
#[test]
fn an_edit_outside_the_repository_makes_a_session_mixed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let other = sandbox.repo("other");
    let file = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .edit(&repo.dir.join("readme.txt"))
        .edit(&other.dir.join("readme.txt"))
        .save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file]).ok();
    assert_eq!(
        repo.store()
            .snapshot("my-agent:run_1")
            .manifest
            .at("scope")
            .text(),
        "mixed"
    );
}

// REQ-CAPTURE-003, REQ-REDACT-004: what an agent wrote would come back changed. The stored form of a line is the one of
// FORMATS §5: compact, the same values, numbers as they were written; a line that is not JSON stays as it is.
#[test]
fn a_stored_line_keeps_its_values() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let header = Transcript::new("my-agent", "run_1").text();
    let lines: [(&[u8], &str); 6] = [
        (
            br#"{ "kind" : "prompt", "text" : "caf\u00e9 \/ \ud83d\ude00 \u001b[31m \u000a tab\t" }"#,
            r#"{"kind":"prompt","text":"café / 😀 \u001b[31m \n tab\t"}"#,
        ),
        (
            br#"{"kind":"note","z":1.50,"a":[1E5,-0,null,true,12345678901234567890],"z2":{ }}"#,
            r#"{"kind":"note","z":1.50,"a":[1E5,-0,null,true,12345678901234567890],"z2":{}}"#,
        ),
        (b"this line is  not JSON {", "this line is  not JSON {"),
        (b"bytes \xff\xfe that are not UTF-8", "bytes \u{fffd}\u{fffd} that are not UTF-8"),
        (b"", ""),
        ("Zeile mit Ümläuten und 東京".as_bytes(), "Zeile mit Ümläuten und 東京"),
    ];
    let mut source = header.clone().into_bytes();
    let mut expected = header;
    for (line, stored) in lines {
        source.extend_from_slice(line);
        source.push(b'\n');
        expected.push_str(stored);
        expected.push('\n');
    }
    let file = sandbox.file("t.jsonl", source);
    repo.register(&["import", &file]).ok();
    assert_eq!(repo.store().snapshot("my-agent:run_1").text(), expected);
    repo.store().assert_sound();
}

// REQ-CAPTURE-003: a long session would be cut, slow or refused.
#[test]
fn a_transcript_of_ten_megabytes() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Much to say")
        .grow_to(10_000_000);
    let file = transcript.save(&sandbox.path("t.jsonl"));
    repo.register_watched(&["import", &file]).ok();
    let snapshot = repo.store().snapshot("my-agent:run_1");
    assert!(
        snapshot.text() == transcript.text(),
        "the stored transcript differs from the file"
    );
    repo.store().assert_sound();
    assert_eq!(repo.recorded_sessions(), 1);
}

// REQ-CAPTURE-003: a user whose file has an unusual name could not name it.
#[test]
fn a_file_with_an_unusual_name() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let names = [
        "mit leer zeichen.jsonl",
        "größe 東京.jsonl",
        "it's \"quoted\".jsonl",
        "-minus.jsonl",
        "a=b;$HOME.jsonl",
    ];
    for (n, name) in names.iter().enumerate() {
        let transcript = Transcript::new("my-agent", &format!("run_{n}")).prompt("Hello");
        transcript.save(&repo.dir.join(name));
        // By a relative path, and after `--` because one of the names begins like an option.
        repo.register_watched(&["import", "--", name]).ok();
        assert_eq!(repo.store().snapshots(&transcript.key()).len(), 1, "{name}");
    }
}

// REQ-CAPTURE-003: a user would get a session made of something that is no transcript, or no word about why not.
#[test]
fn a_file_that_is_no_transcript_is_refused_with_the_reason() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let header = |rest: &str| {
        format!(
            "{{\"gitregister\":\"transcript\",{rest}}}\n{{\"kind\":\"prompt\",\"text\":\"x\"}}\n"
        )
    };
    let cases = [
        ("an empty file", String::new()),
        (
            "prose",
            "Dear diary,\ntoday I wrote a program.\n".to_string(),
        ),
        ("JSON that is no transcript", "{\"a\":1}\n".to_string()),
        ("no session", header(r#""v":1,"provider":"my-agent""#)),
        ("no provider", header(r#""v":1,"session":"run_1""#)),
        (
            "no version",
            header(r#""provider":"my-agent","session":"run_1""#),
        ),
        (
            "a newer version",
            header(r#""v":2,"provider":"my-agent","session":"run_1""#),
        ),
        (
            "a provider that is no name",
            header(r#""v":1,"provider":"My Agent","session":"run_1""#),
        ),
        (
            "a session that is no name",
            header(r#""v":1,"provider":"my-agent","session":"../../x""#),
        ),
        (
            "a session name that is too long",
            header(&format!(
                r#""v":1,"provider":"my-agent","session":"{}""#,
                "a".repeat(129)
            )),
        ),
    ];
    let before = repo.store().picture();
    for (what, text) in cases {
        let file = sandbox.file("t.jsonl", text);
        let run = repo.register_watched(&["import", &file]);
        run.refused(2);
        let json = repo.register(&["import", &file, "--json"]);
        assert!(
            !json.status(2).json().at("error").text().is_empty(),
            "{what}"
        );
        before.assert_same(&repo.store().picture());
    }
    // Things that are no file, and a provider that is not the file's.
    let file = Transcript::new("my-agent", "run_1")
        .prompt("x")
        .save(&sandbox.path("t.jsonl"));
    for args in [
        &["import", "missing.jsonl"][..],
        &["import", "."],
        &["import", &file, "--provider", "other-agent"],
        &["import"],
    ] {
        repo.register_watched(args).refused(2);
    }
    before.assert_same(&repo.store().picture());
}

// ------------------------------------------------------------------------------------------- again, grown, rewritten

// REQ-CAPTURE-005: the register would grow with every import of the same file.
#[test]
fn the_same_file_again_stores_nothing() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello")
        .response("Hi");
    let file = transcript.save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file]).ok();
    let store = repo.store();
    let before = store.picture();
    repo.register(&["import", &file]).ok();
    before.assert_same(&store.picture());
    // The same bytes under another name, and with the local state lost: the ledger alone knows.
    let copy = transcript.save(&sandbox.path("copy.jsonl"));
    repo.register(&["import", &copy]).ok();
    before.assert_same(&store.picture());
    std::fs::remove_dir_all(store.register.join("state")).unwrap();
    repo.register(&["import", &file]).ok();
    before.assert_same(&store.picture());
}

// REQ-CAPTURE-005: a session that went on would be stored twice, or its new part would be missing.
#[test]
fn a_file_that_grew_replaces_its_earlier_snapshot() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let store = repo.store();
    let path = sandbox.path("t.jsonl");
    let mut transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello");
    let mut ids: Vec<String> = Vec::new();
    for n in 0..4 {
        transcript = transcript.response(&format!("Answer {n}"));
        repo.register(&["import", &transcript.save(&path)]).ok();
        // One snapshot is current and here, with everything in it.
        let snapshot = store.snapshot("my-agent:run_1");
        assert_eq!(snapshot.text(), transcript.text());
        let replaces: Vec<&str> = snapshot
            .manifest
            .at("replaces")
            .items()
            .iter()
            .map(Json::text)
            .collect();
        assert_eq!(
            replaces,
            ids.last()
                .map(String::as_str)
                .into_iter()
                .collect::<Vec<_>>()
        );
        ids.push(snapshot.id);
        // Every earlier one is still described in the ledger.
        let mut named: Vec<String> = store
            .entries("my-agent:run_1")
            .iter()
            .map(|entry| entry.at("snapshot").text().to_string())
            .collect();
        named.sort();
        let mut all = ids.clone();
        all.sort();
        assert_eq!(named, all);
        store.assert_sound();
    }
    assert_eq!(repo.recorded_sessions(), 1);
}

// REQ-CAPTURE-005: an older copy of a transcript would hide what the register already holds.
#[test]
fn an_earlier_state_of_the_file_stores_nothing() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let early = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello");
    let late = early.clone().response("Hi");
    repo.register(&["import", &late.save(&sandbox.path("t.jsonl"))])
        .ok();
    let before = repo.store().picture();
    repo.register(&["import", &early.save(&sandbox.path("t.jsonl"))])
        .ok();
    before.assert_same(&repo.store().picture());
    assert_eq!(repo.store().snapshot("my-agent:run_1").text(), late.text());
}

// REQ-CAPTURE-005: a transcript that was rewritten would push the earlier one out of the register.
#[test]
fn a_file_that_was_rewritten_stands_beside_the_earlier_one() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let path = sandbox.path("t.jsonl");
    let first = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("One way");
    let second = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Another way");
    repo.register(&["import", &first.save(&path)]).ok();
    repo.register(&["import", &second.save(&path)]).ok();
    let store = repo.store();
    let mut texts: Vec<String> = store
        .snapshots("my-agent:run_1")
        .iter()
        .map(e2e::Snapshot::text)
        .collect();
    texts.sort();
    let mut expected = [first.text(), second.text()];
    expected.sort();
    assert_eq!(texts, expected);
    store.assert_sound();
    assert_eq!(repo.recorded_sessions(), 1, "one session in two states");
}

// REQ-LEDGER-001: a record that was there would be gone or changed after another command.
#[test]
fn the_ledger_only_grows() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let store = repo.store();
    let one = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello");
    let grown = one.clone().response("Hi");
    let rewritten = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Something else");
    let two = Transcript::new("other-agent", "run_1").prompt("Hello");
    let broken = sandbox.file("broken.jsonl", "nothing\n");
    let mut commands: Vec<Vec<String>> = Vec::new();
    for (n, transcript) in [&one, &one, &two, &grown, &one, &rewritten, &grown]
        .iter()
        .enumerate()
    {
        let file = transcript.save(&sandbox.path(&format!("{n}.jsonl")));
        commands.push(vec!["import".to_string(), file]);
        commands.push(vec!["import".to_string(), broken.clone()]);
        commands.push(vec!["status".to_string()]);
        commands.push(vec!["doctor".to_string()]);
        commands.push(vec!["init".to_string()]);
    }
    let mut earlier = store.ledger();
    for args in &commands {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        repo.register(&args).assert_no_panic();
        let now = store.ledger();
        for (path, bytes) in &earlier {
            assert_eq!(now.get(path), Some(bytes), "{args:?} changed {path}");
        }
        earlier = now;
    }
    // format, three states of run_1 and one of the other session.
    assert_eq!(earlier.len(), 5, "{:?}", earlier.keys());
    store.assert_sound();
}

// ------------------------------------------------------------------------------------------------------ the limit

// REQ-STORE-005: a transcript that is too large would be cut, or half of it would be stored.
#[test]
fn a_transcript_over_the_limit_is_refused_whole() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello")
        .grow_to(5_000);
    let size = transcript.text().len();
    let file = transcript.save(&sandbox.path("t.jsonl"));
    let before = repo.store().picture();
    set_limit(&repo, size - 1);
    repo.register_watched(&["import", &file])
        .refused(2)
        .says(&(size - 1).to_string())
        .says("register.maxTranscriptBytes");
    before.assert_same(&repo.store().picture());
    // Exactly the limit is not over it.
    set_limit(&repo, size);
    repo.register_watched(&["import", &file]).ok();
    assert_eq!(
        repo.store().snapshot("my-agent:run_1").text(),
        transcript.text()
    );
    repo.store().assert_sound();
}

// REQ-STORE-005: a user would be told the limit but not how far over it the file is (packet M2-7: "refused with the size
// and the limit in the message").
#[test]
fn the_refusal_of_a_large_transcript_names_its_size() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let transcript = Transcript::new("my-agent", "run_1").grow_to(5_000);
    let file = transcript.save(&sandbox.path("t.jsonl"));
    set_limit(&repo, 1_000);
    repo.register(&["import", &file])
        .refused(2)
        .says(&transcript.text().len().to_string());
}

// REQ-STORE-005: with no setting, a session of today's size would be refused, or one without end would be read. The
// default is 128 MiB.
#[test]
fn the_default_limit_is_128_mebibytes() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    // Files without content on the disk: only their size counts, and the first line that is no header comes after.
    let limit: u64 = 128 * 1024 * 1024;
    let file = sandbox.file("t.jsonl", "");
    let grow = |size: u64| {
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_len(size)
            .unwrap()
    };
    grow(limit + 1);
    repo.register(&["import", &file])
        .refused(2)
        .says(&limit.to_string());
    grow(40 * 1024 * 1024);
    // This one is under the limit, so it is refused for what it holds and not for its size.
    repo.register(&["import", &file])
        .refused(2)
        .hides("register.maxTranscriptBytes");
}

// REQ-STORE-005: markers that are longer than what they replace would carry a transcript over the limit unseen.
#[test]
fn the_limit_holds_for_the_redacted_form_too() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let transcript =
        Transcript::new("my-agent", "run_1").prompt(&"DB_PASSWORD=abcdefg ".repeat(100));
    let file = transcript.save(&sandbox.path("t.jsonl"));
    // Each of the 100 secrets of 7 bytes becomes a marker of 21.
    let size = transcript.text().len();
    let before = repo.store().picture();
    set_limit(&repo, size + 100 * 14 - 1);
    repo.register(&["import", &file]).refused(2);
    before.assert_same(&repo.store().picture());
    set_limit(&repo, size + 100 * 14);
    repo.register(&["import", &file]).ok();
    assert_eq!(
        repo.store().snapshot("my-agent:run_1").transcript.len(),
        size + 100 * 14
    );
}

// REQ-STORE-005, REQ-INST-005: a mistyped limit would be taken for another one.
#[test]
fn a_limit_that_is_no_number_in_the_range_is_refused() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    for value in ["0", "267386881", "-1", "many", ""] {
        repo.git(&["config", "register.maxTranscriptBytes", value]);
        let run = repo.register(&["import", &file]);
        run.refused(2).says("register.maxTranscriptBytes");
    }
    assert!(repo.store().ledger().is_empty());
    set_limit(&repo, 267_386_880);
    repo.register(&["import", &file]).ok();
}

// ----------------------------------------------------------------------------------------------------------- secrets

/// A transcript that holds each secret in a place of its own kind: a prompt, a tool's arguments, a key, the result of a
/// tool, the value under a secret name, a line that is not JSON.
fn with_secrets(repo: &Repo, fakes: &[Fake]) -> Transcript {
    let mut transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Look at these");
    for (n, fake) in fakes.iter().enumerate() {
        let shown = &fake.shown;
        transcript = match n % 5 {
            0 => transcript.prompt(shown),
            1 => transcript.shell(&format!("run it # {shown}"), "ok"),
            2 => transcript.shell("cat notes", &format!("first\n{shown}\nlast")),
            3 => transcript.line(&format!(
                r#"{{"kind":"tool","tool":{{"name":"X","args":{{{}:[1,{{"deep":{}}}]}}}}}}"#,
                quote(shown),
                quote(shown)
            )),
            _ => transcript.line(&format!("not JSON: {}", shown.replace('\n', " "))),
        };
    }
    transcript
}

// REQ-REDACT-001, REQ-REDACT-002: a token that an agent printed would lie in `.git`, readable for whoever reads it.
#[test]
fn a_secret_of_any_kind_reaches_no_object() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let store = repo.store();
    // In five rounds each kind of secret comes to stand in each place.
    for round in 0..5 {
        let mut fakes = fake::secrets(round + 1);
        let count = fakes.len();
        fakes.rotate_left(round as usize);
        let transcript = with_secrets(&repo, &fakes);
        let file = transcript.save(&sandbox.path("t.jsonl"));
        let run = repo.register_watched(&["import", &file]);
        run.ok();
        assert_not_stored(&store, &fakes);
        let stored = store.snapshots("my-agent:run_1");
        let newest = stored
            .iter()
            .max_by_key(|snapshot| snapshot.transcript.len())
            .unwrap();
        for fake in &fakes {
            run.hides(&fake.secret);
            let marker = format!("[REDACTED:{}]", fake.kind);
            assert!(
                stored
                    .iter()
                    .any(|snapshot| snapshot.text().contains(&marker)),
                "no {marker} in round {round}"
            );
        }
        assert!(newest.manifest.at("stats.redactions").number() >= count as u64);
        store.assert_sound();
    }
}

// REQ-REDACT-001: the title is a copy of the first prompt, and could keep what the transcript lost.
#[test]
fn a_secret_in_the_first_prompt_is_not_in_the_title() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    for (n, fake) in fake::secrets(7).into_iter().enumerate() {
        let file = Transcript::new("my-agent", &format!("run_{n}"))
            .prompt(&fake.shown)
            .save(&sandbox.path("t.jsonl"));
        repo.register(&["import", &file]).ok().hides(&fake.secret);
        repo.register(&["import", &file, "--json"])
            .ok()
            .hides(&fake.secret);
        assert_not_stored(&repo.store(), &[fake]);
    }
}

// REQ-REDACT-005: a user could not check a file before importing it, or the check would print the secret on the screen.
#[test]
fn redact_check_reports_a_secret_without_showing_it() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    for fake in fake::secrets(3) {
        // On the third line of the file: the header, one prompt, then this.
        let file = Transcript::new("my-agent", "run_1")
            .prompt("Hello")
            .prompt(&fake.shown)
            .save(&sandbox.path("t.jsonl"));
        let run = repo.register_watched(&["redact", "--check", &file]);
        run.status(1).says(fake.kind).hides(&fake.secret);
        // What is shown of a secret is its length, not a part of it.
        run.hides(&fake.secret[..12]);
        let json = repo.register(&["redact", "--check", &file, "--json"]);
        json.status(1).hides(&fake.secret[..12]);
        let document = json.json();
        assert_eq!(document.get("error"), None, "status 1 is an answer");
        assert!(document.strings().contains(&fake.kind), "{document:?}");
        assert!(!repo.register_dir().exists(), "the check stored something");
    }
    let clean = Transcript::new("my-agent", "run_1")
        .prompt("Nothing here")
        .save(&sandbox.path("clean.jsonl"));
    repo.register_watched(&["redact", "--check", &clean]).ok();
}

// REQ-REDACT-005: the line and the length that a user is told would lead to the wrong place in the file.
#[test]
fn redact_check_names_the_line_and_the_length() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let secret = fake::letters(5, 23);
    let file = sandbox.file(
        "notes.txt",
        format!("one\ntwo\nthree\nDB_PASSWORD={secret}\nfive\n"),
    );
    let run = repo.register(&["redact", "--check", &file]);
    run.status(1)
        .says("assignment")
        .says("4")
        .says("23")
        .hides(&secret);
}

// REQ-REDACT-003, REQ-REDACT-001: a word that the user named as secret would be stored.
#[test]
fn what_the_user_names_as_secret_is_redacted() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let (literal, value) = ("Projekt Zugvögel".to_string(), fake::letters(9, 16));
    repo.git(&["config", "--add", "register.redact.literal", "unrelated"]);
    repo.git(&["config", "--add", "register.redact.literal", &literal]);
    repo.git(&["config", "--add", "register.redact.env", "MY_VALUE"]);
    let transcript = Transcript::new("my-agent", "run_1")
        .prompt(&format!("About {literal}"))
        .shell("show", &format!("it is {value}."));
    let file = transcript.save(&sandbox.path("t.jsonl"));
    repo.env
        .register_with(&repo.dir, &["import", &file], &[("MY_VALUE", &value)])
        .ok()
        .hides(&literal)
        .hides(&value);
    let store = repo.store();
    assert_eq!(store.find("Zugvögel"), Vec::<String>::new());
    assert_eq!(store.find(&value), Vec::<String>::new());
    let stored = store.snapshot("my-agent:run_1");
    assert!(
        stored.text().contains("About [REDACTED:literal]"),
        "{}",
        stored.text()
    );
    assert!(
        stored.text().contains("it is [REDACTED:env]."),
        "{}",
        stored.text()
    );
    assert_eq!(
        stored.manifest.at("title").text(),
        "About [REDACTED:literal]"
    );
}

// REQ-NFR-006, REQ-REDACT-001: an error message or the log would show what the refused transcript holds.
#[test]
fn a_refused_import_tells_no_secret() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let fakes = fake::secrets(11);
    let all: String = fakes
        .iter()
        .map(|fake| format!("{} ", fake.shown.replace('\n', " ")))
        .collect();
    let good = Transcript::new("my-agent", "run_1").prompt(&all);
    let cases = [
        ("no header", all.clone()),
        (
            "a header that is cut off",
            format!(
                "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":{}",
                quote(&all)
            ),
        ),
        (
            "a provider that is a secret",
            Transcript::new(&all, "run_1").text(),
        ),
        (
            "a session that is a secret",
            Transcript::new("my-agent", &all).text(),
        ),
        ("a key that is a secret", format!("{{{}:1}}\n", quote(&all))),
    ];
    for (what, text) in cases {
        let file = sandbox.file("t.jsonl", text);
        for args in [&["import", &file][..], &["import", &file, "--json"]] {
            let run = repo.register(args);
            run.status(2);
            for fake in &fakes {
                assert!(
                    !run.all().contains(&fake.secret),
                    "{what}: a {} is printed\n{}",
                    fake.kind,
                    run.describe()
                );
            }
        }
    }
    set_limit(&repo, 100);
    let file = good.save(&sandbox.path("t.jsonl"));
    let run = repo.register(&["import", &file]);
    run.refused(2);
    for fake in &fakes {
        run.hides(&fake.secret);
    }
    assert_not_stored(&repo.store(), &fakes);
}

// ----------------------------------------------------------------------------------------------- symbolic links

// REQ-NFR-008, REQ-STORE-001: a repository that came in an archive would make gitregister write or remove files outside
// of it (ARCHITECTURE §7.2, "The register's own directories and files").
#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_symbolic_link_in_the_register() {
    let sandbox = Sandbox::new();
    let mut problems = Vec::new();
    for name in [
        "register",
        "register/store.git",
        "register/state",
        "register/state/captured",
        "register/lock",
        "register/log",
    ] {
        let repo = sandbox.registered(&format!("code {}", name.replace('/', " ")));
        let transcript = Transcript::new("my-agent", "run_1").prompt("Hello");
        let file = transcript.save(&sandbox.path("t.jsonl"));
        repo.register(&["import", &file]).ok();
        // What was there is moved outside, and a link leads to it.
        let inside = repo.git_dir().join(name);
        let outside = sandbox.path(&format!("outside {}", name.replace('/', " ")));
        if inside.exists() {
            std::fs::rename(&inside, &outside).unwrap();
        } else {
            std::fs::write(&outside, "").unwrap();
        }
        std::os::unix::fs::symlink(&outside, &inside).unwrap();
        let before = listing(&outside);
        let file = transcript.response("More").save(&sandbox.path("t.jsonl"));
        let run = repo.register(&["import", &file]);
        run.assert_no_panic();
        if listing(&outside) != before {
            problems.push(format!("{name}: something was written through the link"));
        }
        if run.status != Some(2) || !run.err().contains(e2e::text(&inside)) {
            problems.push(format!(
                "{name}: the refusal must have status 2 and name the path\n{}",
                run.describe()
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Every file below a path with the hash of its bytes.
fn listing(path: &Path) -> Vec<String> {
    if path.is_file() {
        return vec![sha256::hex(&std::fs::read(path).unwrap())];
    }
    let mut lines = Vec::new();
    for entry in std::fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        lines.push(path.display().to_string());
        lines.extend(listing(&path));
    }
    lines.sort();
    lines
}
