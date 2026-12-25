//! `import` of a transcript of Antigravity, which does not name its session, and `transcript` of what was stored.

use std::os::unix::fs::symlink;

use register_core::json::{Json, write as written};

use crate::import::{EXAMPLE, word};
use crate::{Fixture, Ran, write};

pub const ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";

/// A conversation with an edit of `file`, and a text that the file that is cut has not whole.
pub fn conversation(file: &str, text: &str) -> String {
    let line = |index: u64, kind: &str, members: &str| {
        format!(
            r#"{{"step_index":{index},"source":"MODEL","type":"{kind}","status":"DONE","created_at":"2026-12-01T10:00:0{index}Z",{members}}}"#
        ) + "\n"
    };
    let edit = format!(r#"{{"name":"edit_file","args":{{"Path":"{file}"}}}}"#);
    let run = r#"{"name":"run_command","args":{"CommandLine":"git commit -m x"}}"#;
    [
        line(0, "USER_INPUT", r#""content":"Plant the beans.""#),
        line(
            1,
            "PLANNER_RESPONSE",
            &format!(r#""tool_calls":[{edit},{run}],"input_tokens":5"#),
        ),
        line(2, "GENERIC", r#""content":"Edited.""#),
        line(3, "GENERIC", r#""content":"no","error":"exit status 1""#),
        line(4, "PLANNER_RESPONSE", &format!(r#""content":"{text}""#)),
    ]
    .concat()
}

impl Fixture {
    /// The path of a file of the conversation below `folder`, as Antigravity lays it out.
    fn conversation_file(&self, folder: &str, name: &str) -> String {
        let path = format!("{folder}/{ID}/.system_generated/logs/{name}");
        self.dir.at(&path)
    }

    fn import_file(&self, path: &str) -> Ran {
        self.run(&["import", path, "--provider", "antigravity"])
    }

    /// The session as the store gives it back.
    fn read_back(&self) -> Json {
        let key = format!("antigravity:{ID}");
        let ran = self.run(&["transcript", &key, "--format", "json"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        ran.json()
    }
}

/// The member at the end of these keys, as compact JSON.
fn at(value: &Json, keys: &[&str]) -> String {
    let member = keys.iter().try_fold(value, |value, key| value.get(key));
    written(member.unwrap_or_else(|| panic!("no {keys:?}")))
}

// REQ-CAPTURE-004, REQ-CAPTURE-006: the folder names the session, and what is stored reads back without it.
#[test]
fn a_conversation_is_recorded_by_the_name_of_its_folder() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let path = fixture.conversation_file("brain", "transcript.jsonl");
        write(&path, conversation("/w/a", "Done.").as_bytes());
        let ran = fixture.import_file(&path);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let start = format!("captured  antigravity:{ID}  snapshot ");
        assert!(ran.out.starts_with(&start), "{}", ran.out);
        let again = fixture.import_file(&path);
        assert_eq!(again.out, ran.out.replacen("captured", "unchanged", 1));

        let view = fixture.read_back();
        for (keys, expected) in [
            (&["contractVersion"][..], "1"),
            (&["title"], r#""Plant the beans.""#),
            (&["startedAt"], r#""2026-12-01T10:00:00Z""#),
            (&["endedAt"], r#""2026-12-01T10:00:04Z""#),
            (
                &["provider"],
                r#"{"kind":"antigravity","label":"antigravity","agent":"antigravity","model":null,"client":null,"version":null}"#,
            ),
            (&["metrics", "steps"], "4"),
            (&["metrics", "tokens"], "5"),
            (&["origin", "nativeId"], &format!("\"{ID}\"")),
            (&["access", "level"], r#""full""#),
        ] {
            assert_eq!(at(&view, keys), expected, "{keys:?}");
        }
        let entries = view.get("transcript").and_then(Json::as_array).unwrap();
        let entries: Vec<String> = entries.iter().map(written).collect();
        assert_eq!(
            entries,
            [
                r#"{"id":"step-0","kind":"prompt","at":"2026-12-01T10:00:00Z","actor":null,"text":"Plant the beans.","tool":null,"subType":null}"#,
                r#"{"id":"step-1-0","kind":"tool","at":"2026-12-01T10:00:01Z","actor":null,"text":"","tool":{"name":"edit_file","args":{"Path":"/w/a"},"summary":null,"result":"Edited.","status":"success"},"subType":null}"#,
                r#"{"id":"step-1-1","kind":"tool","at":"2026-12-01T10:00:01Z","actor":null,"text":"","tool":{"name":"run_command","args":{"command":"git commit -m x"},"summary":null,"result":"no","status":"failure"},"subType":null}"#,
                r#"{"id":"step-4","kind":"response","at":"2026-12-01T10:00:04Z","actor":null,"text":"Done.","tool":null,"subType":null}"#,
            ]
        );
    }
}

// REQ-CAPTURE-003, REQ-CAPTURE-004: without the folders nothing says which conversation it is.
#[test]
fn a_file_in_another_folder_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let content = conversation("/w/a", "Done.");
    let before = fixture.everything();
    for place in [
        "copy.jsonl",
        "notes/.system_generated/logs/transcript.jsonl",
    ] {
        let path = fixture.dir.at(place);
        write(&path, content.as_bytes());
        for more in [&[][..], &["--format", "antigravity-jsonl"]] {
            let ran = fixture.run(&[&["import", &path][..], more].concat());
            assert_eq!((ran.status, ran.out.as_str()), (2, ""));
            let says = "the ID is the name of a folder in its path, `<id>/.system_generated/logs/transcript.jsonl`";
            assert!(ran.err.contains(says), "{}", ran.err);
        }
    }
    assert_eq!(fixture.everything(), before);
}

// REQ-CAPTURE-006: FORMATS section 5.5, the program is known by its folder, and the record keeps it.
#[test]
fn the_folder_of_the_program_is_the_client() {
    for (folder, client) in [
        ("antigravity-cli/brain", r#""cli""#),
        ("antigravity-ide/brain", r#""ide""#),
        ("antigravity/brain", r#""app""#),
        ("other/brain", "null"),
    ] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.conversation_file(folder, "transcript.jsonl");
        write(&path, conversation("/w/a", "Done.").as_bytes());
        assert_eq!(word(&fixture.import_file(&path).out), "captured");
        assert_eq!(at(&fixture.read_back(), &["provider", "client"]), client);
    }
}

// REQ-CAPTURE-004: FORMATS section 5.5, of the two files of a conversation the full one is read, whichever was named.
#[test]
fn the_full_file_is_read_when_it_is_there() {
    let fixture = Fixture::with_store("sha1");
    let [cut, full] = ["transcript.jsonl", "transcript_full.jsonl"]
        .map(|name| fixture.conversation_file("brain", name));
    let text = |fixture: &Fixture| {
        let view = fixture.read_back();
        let entries = view.get("transcript").and_then(Json::as_array).unwrap();
        at(entries.last().unwrap(), &["text"])
    };
    write(&cut, conversation("/w/a", "Do").as_bytes());
    // One that the program has only begun is no transcript.
    write(&full, b"");
    assert_eq!(word(&fixture.import_file(&cut).out), "captured");
    assert_eq!(text(&fixture), r#""Do""#);

    let fixture = Fixture::with_store("sha1");
    let [cut, full] = ["transcript.jsonl", "transcript_full.jsonl"]
        .map(|name| fixture.conversation_file("brain", name));
    write(&cut, conversation("/w/a", "Do").as_bytes());
    write(&full, conversation("/w/a", "Done and more.").as_bytes());
    assert_eq!(word(&fixture.import_file(&cut).out), "captured");
    assert_eq!(text(&fixture), r#""Done and more.""#);
    assert_eq!(word(&fixture.import_file(&full).out), "unchanged");
    assert_eq!(word(&fixture.import_file(&cut).out), "unchanged");

    // It is stored whole or not at all, and never cut in its place.
    let size = conversation("/w/a", "Do").len().to_string();
    fixture.configure("register.maxTranscriptBytes", &size);
    let ran = fixture.import_file(&cut);
    assert_eq!(ran.status, 2);
    assert!(ran.err.contains("transcript_full.jsonl"), "{}", ran.err);
}

// REQ-CAPTURE-004: FORMATS section 5.5, a link beside the named file is not followed: the user did not name where it leads.
#[test]
fn a_full_file_that_is_a_link_is_not_read() {
    for is_file in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let [cut, full] = ["transcript.jsonl", "transcript_full.jsonl"]
            .map(|name| fixture.conversation_file("brain", name));
        let elsewhere = fixture.dir.at("elsewhere/transcript_full.jsonl");
        write(&cut, conversation("/w/a", "Do").as_bytes());
        write(&elsewhere, conversation("/w/a", "Not this.").as_bytes());
        if is_file {
            symlink(&elsewhere, &full).unwrap();
        } else {
            std::fs::create_dir(&full).unwrap();
        }
        let ran = fixture.import_file(&cut);
        assert_eq!((word(&ran.out), ran.err.as_str()), ("captured", ""));
        let view = fixture.read_back();
        let entries = view.get("transcript").and_then(Json::as_array).unwrap();
        assert_eq!(at(entries.last().unwrap(), &["text"]), r#""Do""#);
    }
}

// REQ-REDACT-001, REQ-CAPTURE-004: FORMATS section 5.5, the ID of the folder passes the rules that the file passes.
#[test]
fn a_folder_whose_name_is_a_secret_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.conversation_file("brain", "transcript.jsonl");
    write(&path, conversation("/w/a", "Done.").as_bytes());
    fixture.configure("register.redact.literal", ID);
    let ran = fixture.import_file(&path);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("the name of the folder"), "{}", ran.err);
    assert!(!ran.err.contains(ID));
    assert_eq!(fixture.refs(), "");
}

// REQ-CAPTURE-004: one conversation has one key, however the name of its folder is written.
#[test]
fn the_id_is_in_lower_case() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.conversation_file("brain", "transcript.jsonl");
    let path = path.replace(ID, &ID.to_uppercase());
    write(&path, conversation("/w/a", "Done.").as_bytes());
    assert_eq!(word(&fixture.import_file(&path).out), "captured");
    fixture.read_back();
}

// REQ-STORE-005: FORMATS section 5.5, a call counts as a line.
#[test]
fn a_conversation_with_too_many_calls_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.conversation_file("brain", "transcript.jsonl");
    let calls = vec![r#"{"name":""}"#; 500_001].join(",");
    let line = |index: u64| {
        format!(
            r#"{{"step_index":{index},"source":"s","type":"PLANNER_RESPONSE","created_at":"t","tool_calls":[{calls}]}}"#
        ) + "\n"
    };
    write(&path, (line(0) + &line(1)).as_bytes());
    let ran = fixture.import_file(&path);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("more than 1000000 prompts"), "{}", ran.err);
    assert_eq!(fixture.refs(), "");
}

// REQ-CAPTURE-003: the names mean nothing in another format.
#[test]
fn a_file_of_another_format_is_read_as_it_was_named() {
    let fixture = Fixture::with_store("sha1");
    let [named, beside] = ["transcript.jsonl", "transcript_full.jsonl"]
        .map(|name| fixture.conversation_file("brain", name));
    write(&named, EXAMPLE.as_bytes());
    write(&beside, conversation("/w/a", "Done.").as_bytes());
    let ran = fixture.run(&["import", &named]);
    assert!(
        ran.out.starts_with("captured  my-agent:run_42  "),
        "{}",
        ran.err
    );
}

// REQ-PRIV-004: a file is excluded by an absolute path and by a relative one, which starts at the top of the worktree,
// because no line says where the conversation worked.
#[test]
fn a_conversation_that_changed_an_excluded_file_is_left_out() {
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.exclude", "private");
    write(&format!("{}/private/x", fixture.code), b"x");
    symlink("private", format!("{}/alias", fixture.code)).unwrap();
    let path = fixture.conversation_file("brain", "transcript.jsonl");
    let absolute = format!("{}/private/x", fixture.code);
    for file in [&absolute, "private/x", "./private/x", "alias/x"] {
        write(&path, conversation(file, "Done.").as_bytes());
        let ran = fixture.import_file(&path);
        let start = format!("excluded: not captured  antigravity:{ID}\n");
        assert!(ran.out.starts_with(&start), "{} {}", ran.out, ran.err);
        assert_eq!(fixture.refs(), "");
    }
    // Whatever became of the edit, and also when the end of its path was cut.
    let whole = conversation("private/x", "Done.");
    let is_result = |line: &&str| line.contains("GENERIC");
    let without = |count: usize| {
        let left_out: Vec<&str> = whole.lines().filter(is_result).take(count).collect();
        let lines = whole.lines().filter(|line| !left_out.contains(line));
        lines
            .map(|line| line.to_string() + "\n")
            .collect::<String>()
    };
    let failed = whole.replace(r#""Edited.""#, r#""","error":"e""#);
    assert!(without(1) != whole && without(2) != without(1) && failed != whole);
    let cut = conversation(r#"\"private/x"#, "Done.");
    for content in [without(1), without(2), failed, cut] {
        write(&path, content.as_bytes());
        let ran = fixture.import_file(&path);
        assert_eq!(word(&ran.out), "excluded: not captured");
        assert_eq!(fixture.refs(), "");
    }
    write(&path, conversation("src/x", "Done.").as_bytes());
    assert_eq!(word(&fixture.import_file(&path).out), "captured");
}
