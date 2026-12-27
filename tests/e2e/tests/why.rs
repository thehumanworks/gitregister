//! `why`: REQ-QUERY-004 (ARCHITECTURE §5.7 and §7.5, FORMATS §8, DECISIONS D53, D74 and D79).

use std::path::Path;

use e2e::json::quote;
use e2e::transport::with_each_git;
use e2e::{
    Files, Format, Json, Repo, Run, Sandbox, Transcript, fake, link_record, session_id, text,
};

const EVIDENCE: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;
const AT: u64 = 1_766_440_000;
const FILE: &str = "src/app.txt";

/// The transcripts of these tests have a prompt at the first of these times and a call at the second, on the day of the first
/// commit and before it.
const PROMPT_AT: u64 = 1_766_361_600;
const CALL_AT: u64 = 1_766_361_610;
/// What the first line about such a session says of it.
const ABOUT: &str = "my-agent  2025-12-22 00:00 UTC  2 steps in 10 s";

/// A line of a transcript with a tool call that wrote a file.
fn call(at: u64, name: &str, file: &str, args: &str) -> String {
    format!(
        r#"{{"kind":"tool","at":{at},"tool":{{"name":{},"args":{args},"status":"success"}},"files":[{}]}}"#,
        quote(name),
        quote(file)
    )
}

/// A call that writes a text to a file as its new content.
fn write(at: u64, file: &str, content: &str) -> String {
    call(
        at,
        "Write",
        file,
        &format!(r#"{{"content":{}}}"#, quote(content)),
    )
}

/// Records a session with one prompt and these lines behind it.
fn record(
    sandbox: &Sandbox,
    repo: &Repo,
    name: &str,
    parent: Option<&str>,
    lines: &[String],
) -> String {
    let mut transcript = Transcript::new("my-agent", name).cwd(&repo.dir);
    if let Some(parent) = parent {
        transcript = transcript.header("parent", parent);
    }
    transcript = transcript.line(&format!(
        r#"{{"kind":"prompt","at":{PROMPT_AT},"text":"Do what {name} does"}}"#
    ));
    for line in lines {
        transcript = transcript.line(line);
    }
    let path = transcript.save(&sandbox.path(&format!("{name}.jsonl")));
    repo.register(&["import", &path]).ok();
    transcript.key()
}

fn link(repo: &Repo, commit: &str, session: &str) {
    let evidence = match session.starts_with("my-agent:") {
        true => EVIDENCE,
        false => r#""kind":"assisted","evidence":["files:1"]"#,
    };
    repo.store()
        .add_records(&[link_record(commit, session, AT, evidence)]);
}

/// The path and the bytes of a Tombstone record (FORMATS §3.4).
fn tombstone(session: &str, snapshot: Option<&str>) -> (String, Vec<u8>) {
    let snapshot = snapshot.map(|id| format!(r#","snapshot":"{id}""#));
    let snapshot = snapshot.unwrap_or_default();
    let json = format!(r#"{{"t":"tombstone","v":1,"session":"{session}","at":{AT}{snapshot}}}"#);
    let bytes = Json::parse(&json).unwrap().canonical();
    let id = session_id(session);
    // The name of a record is the SHA-256 of its bytes, as the ID of a session is of its key.
    let path = format!("tombstones/{}/{id}/{}", &id[..2], session_id(&bytes));
    (path, bytes.into_bytes())
}

fn append(repo: &Repo, line: &str) {
    let path = repo.dir.join(FILE);
    let before = std::fs::read_to_string(path).unwrap_or_default();
    repo.write(FILE, &format!("{before}{line}\n"));
}

/// The commit as `show` has it in its document.
fn commit_document(repo: &Repo, commit: &str) -> String {
    let out = repo.register(&["show", "--json", commit]).ok().out();
    let commits = out.strip_prefix(r#"{"commits":["#).unwrap();
    let (commit, _) = commits.rsplit_once(r#"],"rangeIsCut":"#).unwrap();
    commit.to_string()
}

fn who(key: &str) -> String {
    format!(r#""key":"{key}","id":"{}""#, session_id(key))
}

/// Runs the command in both forms, each of which must leave the code repository as it is.
#[track_caller]
fn both(repo: &Repo, args: &[&str]) -> (String, String) {
    let run = repo.register_watched(&[&["why"], args].concat());
    assert_eq!(run.ok().err(), "");
    run.is_safe_for_a_terminal();
    let json = repo.register_watched(&[&["why", "--json"], args].concat());
    assert_eq!(json.ok().err(), "");
    json.is_safe_for_a_terminal();
    (run.out(), json.out())
}

/// The members of a document that these tests have in common, around those of the answer.
fn document(line: usize, rest: &str) -> String {
    format!(
        "{{\"path\":\"{FILE}\",\"line\":{line},{rest},\"mayBeIncomplete\":false,\"queueNotRead\":false}}\n"
    )
}

// REQ-QUERY-004, REQ-QUERY-006, REQ-STORE-004: each answer with each of its reasons, whole. A user would take a guess for a fact,
// or not learn why there is none.
#[test]
fn every_answer_and_every_reason() {
    with_each_git(|git| {
        // The other tests have SHA-1 with the newer Git.
        let format = match git {
            Some(_) => Format::Sha1,
            None => Format::Sha256,
        };
        {
            let sandbox = Sandbox::plain(git);
            let repo = sandbox.repo_with(format.name(), format);
            repo.register(&["init"]).ok();
            let file = repo.dir.join(FILE);
            let one = |at: usize| format!("this is line {at} of the file");
            let wrote = |name: &str, at: usize| {
                let lines = [write(CALL_AT, text(&file), &one(at))];
                record(&sandbox, &repo, name, None, &lines)
            };
            let commit = |line: &str| {
                append(&repo, line);
                repo.commit("Add a line")
            };
            let store = repo.store();

            let first = commit(&one(1));
            let main = wrote("main", 1);
            link(&repo, &first, &main);
            let by_hand = commit(&one(2));
            link(&repo, &by_hand, &main);
            let short = commit("}");
            link(&repo, &short, &main);
            let nobody = commit(&one(4));
            let mut ids = Vec::new();
            for (name, at) in [
                ("gone", 5),
                ("never", 6),
                ("purged", 7),
                ("scrubbed", 8),
                ("damaged", 9),
                ("newer", 10),
            ] {
                let id = commit(&one(at));
                let key = match name {
                    "never" => "my-agent:never".to_string(),
                    name => wrote(name, at),
                };
                link(&repo, &id, &key);
                let reference = format!(
                    "refs/register/sessions/{}/{}",
                    &session_id(&key)[..2],
                    session_id(&key)
                );
                match name {
                    "gone" => drop(store.git(&["update-ref", "-d", &reference])),
                    "purged" => store.add_records(&[tombstone(&key, None)]),
                    "scrubbed" => {
                        let snapshot = store.snapshot(&key).id;
                        store.add_records(&[tombstone(&key, Some(&snapshot))]);
                    }
                    "damaged" => {
                        let mut files = store.files(&store.git(&["rev-parse", &reference]));
                        for (path, bytes) in &mut files {
                            if path.ends_with("/transcript") {
                                let text = String::from_utf8(bytes.clone()).unwrap();
                                *bytes = text.replace("line 9", "line 8").into_bytes();
                            }
                        }
                        store.write_session(&key, &files, CALL_AT);
                    }
                    "newer" => {
                        let files = Files::from([(
                            "format".to_string(),
                            b"gitregister-session 2\n".to_vec(),
                        )]);
                        store.write_session(&key, &files, CALL_AT);
                    }
                    _ => {}
                }
                ids.push(id);
            }
            append(&repo, &one(11));

            // Exact.
            let at = |line: usize| format!("{FILE}:{line}");
            let (out, json) = both(&repo, &[&at(1)]);
            let short_id = |id: &str| id[..12].to_string();
            assert_eq!(
                out,
                format!(
                    "exact\n\n{FILE}:1\n  commit      {}  Add a line\n  session     my-agent:main  {ABOUT}\n  tool        Write  2025-12-22 00:00 UTC  entry 2, line 3\n  prompt      Do what main does\n\n'gitregister transcript my-agent:main' prints the whole session.\n",
                    short_id(&first)
                )
            );
            let here = |key: &str| format!(r#"{{{},"state":"here"}}"#, who(key));
            let tool = r#""tool":{"name":"Write","at":"2025-12-22T00:00:10Z","entry":"3","bytesLeftOut":0},"prompt":{"text":"Do what main does","bytesLeftOut":0,"entry":"2"}"#;
            let exact = format!(
                r#""result":"exact","commit":{},"session":{{{}}},"sessions":[{}],{tool}"#,
                commit_document(&repo, &first),
                who(&main),
                here(&main)
            );
            assert_eq!(json, document(1, &exact));
            // With a commit named the document says which one it is.
            let (named, json) = both(&repo, &["HEAD", &at(1)]);
            assert_eq!(named, out);
            let head = repo.head();
            assert_eq!(json, document(1, &format!(r#""rev":"{head}",{exact}"#)));

            // Candidates.
            let (out, json) = both(&repo, &[&at(2)]);
            let candidate = |line: usize, id: &str, reason: &str| {
                format!(
                    "candidate\n\n{FILE}:{line}\n  reason      {reason}\n  commit      {}  Add a line\n  session     my-agent:main  {ABOUT}\n",
                    short_id(id)
                )
            };
            assert_eq!(
                out,
                candidate(
                    2,
                    &by_hand,
                    "no tool call matches\n              It may be a person's or a formatter's line, a shell command made it, or the call that wrote it could not be placed."
                )
            );
            let of = |result: &str, reason: &str, id: &str, session: &str| {
                format!(
                    r#""result":"{result}","reason":"{reason}","commit":{},"sessions":[{session}]"#,
                    commit_document(&repo, id)
                )
            };
            let expected = of("candidate", "no tool call matches", &by_hand, &here(&main));
            assert_eq!(json, document(2, &expected));
            let (out, json) = both(&repo, &[&at(3)]);
            assert_eq!(
                out,
                candidate(
                    3,
                    &short,
                    "line too short\n              With its neighbours of the same commit it has fewer than 12 bytes that are not blanks. No transcript was read."
                )
            );
            let expected = of("candidate", "line too short", &short, &here(&main));
            assert_eq!(json, document(3, &expected));

            // Unavailable.
            let (out, json) = both(&repo, &[&at(11)]);
            assert_eq!(
                out,
                format!("unavailable\n\n{FILE}:11\n  reason      not committed\n")
            );
            let nothing = r#""result":"unavailable","reason":"not committed","sessions":[]"#;
            assert_eq!(json, document(11, nothing));
            let (out, json) = both(&repo, &[&at(4)]);
            assert_eq!(
                out,
                format!(
                    "unavailable\n\n{FILE}:4\n  reason      no link\n              No session is recorded for the commit.\n  commit      {}  Add a line\n",
                    short_id(&nobody)
                )
            );
            assert_eq!(
                json,
                document(4, &of("unavailable", "no link", &nobody, ""))
            );
            for (line, reason, state, session, words) in [
                (
                    5,
                    "transcript not here",
                    "not here",
                    "gone",
                    format!(
                        "{ABOUT}\n              not here: this clone does not have it\n              'gitregister transcript my-agent:gone --fetch' gets it from a remote"
                    ),
                ),
                (
                    6,
                    "never captured",
                    "never captured",
                    "never",
                    "\n              never captured".to_string(),
                ),
                (
                    7,
                    "purged",
                    "purged",
                    "purged",
                    "\n              purged at 2025-12-22 21:46 UTC".to_string(),
                ),
                (
                    8,
                    "scrubbed",
                    "scrubbed",
                    "scrubbed",
                    "\n              scrubbed: no capture of it is left".to_string(),
                ),
                (
                    9,
                    "damaged",
                    "damaged",
                    "damaged",
                    format!("{ABOUT}\n              damaged: run 'gitregister doctor'"),
                ),
                (
                    10,
                    "newer format",
                    "newer format",
                    "newer",
                    format!("{ABOUT}\n              newer format: update gitregister to read it"),
                ),
            ] {
                let id = &ids[line - 5];
                let (out, json) = both(&repo, &[&at(line)]);
                let gap = if words.starts_with('\n') { "" } else { "  " };
                assert_eq!(
                    out,
                    format!(
                        "unavailable\n\n{FILE}:{line}\n  reason      {reason}\n  commit      {}  Add a line\n  session     my-agent:{session}{gap}{words}\n",
                        short_id(id)
                    )
                );
                let looked = format!(
                    r#"{{{},"state":"{state}"}}"#,
                    who(&format!("my-agent:{session}"))
                );
                assert_eq!(
                    json,
                    document(line, &of("unavailable", reason, id, &looked))
                );
            }
        }
    });
}

// REQ-QUERY-004, ARCHITECTURE §5.7: of the reasons of several linked sessions the first of the list is given, and one transcript
// that is here is enough for a candidate.
#[test]
fn several_sessions_have_one_reason() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    append(&repo, "a line that somebody wrote");
    let id = repo.commit("One");
    let reason = || {
        let json = repo
            .register(&["why", "--json", &format!("{FILE}:1")])
            .ok()
            .json();
        let sessions = json.at("sessions").items().iter();
        let states = sessions.map(|one| one.at("state").text().to_string());
        let said = [json.at("result"), json.at("reason")].map(|one| one.text().to_string());
        (said.join(": "), Vec::from_iter(states).join(", "))
    };
    let is = |said: &str, states: &str| (said.to_string(), states.to_string());
    link(&repo, &id, "my-agent:x");
    link(&repo, &id, "my-agent:y");
    repo.store().add_records(&[tombstone("my-agent:y", None)]);
    assert_eq!(
        reason(),
        is("unavailable: never captured", "never captured, purged")
    );
    let gone = record(&sandbox, &repo, "gone", None, &[]);
    link(&repo, &id, &gone);
    let key = session_id(&gone);
    let reference = format!("refs/register/sessions/{}/{key}", &key[..2]);
    repo.store().git(&["update-ref", "-d", &reference]);
    let states = "never captured, purged, not here";
    assert_eq!(reason(), is("unavailable: transcript not here", states));
    let here = record(&sandbox, &repo, "here", None, &[]);
    link(&repo, &id, &here);
    let states = format!("{states}, here");
    assert_eq!(reason(), is("candidate: no tool call matches", &states));
}

/// The first word of the answer, with the session or the reason.
fn answer(repo: &Repo, args: &[&str]) -> String {
    let json = repo
        .register(&[&["why", "--json"], args].concat())
        .ok()
        .json();
    let of = |name: &str| json.get(name).map(|one| one.text().to_string());
    let session = json
        .get("session")
        .map(|one| one.at("key").text().to_string());
    let text = repo.register(&[&["why"], args].concat()).ok().out();
    let result = of("result").unwrap();
    assert_eq!(text.lines().next(), Some(result.as_str()));
    format!("{result}: {}", session.or(of("reason")).unwrap())
}

// REQ-QUERY-004: a brace stands in a thousand files. Only with its neighbours of the same commit it says who wrote it.
#[test]
fn a_brace_is_known_by_its_neighbours() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let function = "fn first() {\n    let value = 1;\n}\n";
    repo.write(FILE, function);
    let first = repo.commit("One");
    // The neighbours of this one are of the commit before.
    repo.write(FILE, &format!("{function}}}\n"));
    let second = repo.commit("Two");
    // Here the call has the brace, and not the line before it.
    repo.write(FILE, &format!("{function}}}\n    a line of a person\n]\n"));
    let third = repo.commit("Three");
    let lines = [
        write(CALL_AT, text(&file), function),
        write(CALL_AT + 1, text(&file), "}\n"),
        write(CALL_AT + 2, text(&file), "]\n"),
    ];
    let key = record(&sandbox, &repo, "main", None, &lines);
    for id in [&first, &second, &third] {
        link(&repo, id, &key);
    }
    let of = |line: usize| answer(&repo, &[&format!("{FILE}:{line}")]);
    assert_eq!(of(1), "exact: my-agent:main");
    assert_eq!(of(3), "exact: my-agent:main");
    assert_eq!(of(4), "candidate: line too short");
    assert_eq!(of(5), "candidate: no tool call matches");
    assert_eq!(of(6), "candidate: no tool call matches");
}

// REQ-QUERY-004, REQ-CAPTURE-010: a user would take the work of a sub-agent for that of nobody, or not learn whose it was.
#[test]
fn a_line_of_a_sub_agent() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let lines = [
        "written by the first",
        "written by the second",
        "written by the third",
        "written by the fourth",
    ];
    repo.write(FILE, &(lines.join("\n") + "\n"));
    let id = repo.commit("One");
    let main = record(&sandbox, &repo, "main", None, &[]);
    link(&repo, &id, &main);
    let mut parent = "main".to_string();
    for (at, line) in lines.iter().enumerate() {
        let name = format!("sub{}", at + 1);
        let lines = [write(CALL_AT, text(&file), line)];
        record(&sandbox, &repo, &name, Some(&parent), &lines);
        parent = name;
    }
    let (out, json) = both(&repo, &[&format!("{FILE}:1")]);
    let session = format!("  session     my-agent:sub1  {ABOUT}  started by my-agent:main\n");
    assert!(
        out.starts_with("exact\n") && out.contains(&session),
        "{out}"
    );
    let json = Json::parse(&json).unwrap();
    assert_eq!(json.at("session.key").text(), "my-agent:sub1");
    // Who started it, for the session of the call and for each that was looked at.
    let parent = |one: &Json| {
        one.get("parent").map(|parent| {
            assert_eq!(parent.keys(), ["key", "id"]);
            let key = parent.at("key").text().to_string();
            assert_eq!(parent.at("id").text(), session_id(&key));
            key
        })
    };
    assert_eq!(parent(json.at("session")).as_deref(), Some("my-agent:main"));
    let looked = json.at("sessions").items().iter();
    let mut looked: Vec<(&str, Option<String>)> = looked
        .map(|one| (one.at("key").text(), parent(one)))
        .collect();
    looked.sort_unstable();
    let some = |key: &str| Some(key.to_string());
    assert_eq!(
        looked,
        [
            ("my-agent:main", None),
            ("my-agent:sub1", some("my-agent:main")),
            ("my-agent:sub2", some("my-agent:sub1")),
            ("my-agent:sub3", some("my-agent:sub2")),
        ]
    );
    // Three levels deep, and no more.
    let of = |line: usize| answer(&repo, &[&format!("{FILE}:{line}")]);
    assert_eq!(of(2), "exact: my-agent:sub2");
    assert_eq!(of(3), "exact: my-agent:sub3");
    assert_eq!(of(4), "candidate: no tool call matches");
    let out = repo.register(&["why", &format!("{FILE}:4")]).ok().out();
    assert!(
        out.contains(
            "  my-agent  2025-12-22 00:00 UTC  2 steps in 10 s  started by my-agent:sub2\n"
        ),
        "{out}"
    );

    // It is known also when the transcript of the session that started it is not here.
    let key = session_id(&main);
    let reference = format!("refs/register/sessions/{}/{key}", &key[..2]);
    repo.store().git(&["update-ref", "-d", &reference]);
    assert_eq!(of(1), "exact: my-agent:sub1");
    assert_eq!(of(4), "unavailable: transcript not here");
}

// REQ-QUERY-004, REQ-REDACT-001: what was replaced in the transcript cannot be compared, and is not taken for a match.
#[test]
fn a_line_with_a_secret_is_a_candidate_at_most() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let secret = fake::secrets(7)
        .into_iter()
        .find(|one| one.kind == "github-token");
    let secret = secret.unwrap();
    let content = format!("a line without one\n{}\n", secret.shown);
    repo.write(FILE, &content);
    let id = repo.commit("One");
    let key = record(
        &sandbox,
        &repo,
        "main",
        None,
        &[write(CALL_AT, text(&file), &content)],
    );
    link(&repo, &id, &key);
    assert_eq!(
        answer(&repo, &[&format!("{FILE}:1")]),
        "exact: my-agent:main"
    );
    let line = format!("{FILE}:2");
    assert_eq!(answer(&repo, &[&line]), "candidate: no tool call matches");
    let (out, json) = both(&repo, &[&line]);
    assert!(!out.contains(&secret.secret) && !json.contains(&secret.secret));
}

// REQ-QUERY-004: of several calls the last one counts, of the session that started last, with the last prompt before it.
#[test]
fn the_last_call_of_the_last_session() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that several calls wrote";
    repo.write(FILE, &format!("{line}\n"));
    let id = repo.commit("One");
    let prompt =
        |at: u64, text: &str| format!(r#"{{"kind":"prompt","at":{at},"text":{}}}"#, quote(text));
    let long = format!("Then\u{1b}[31m this\n{}", "x".repeat(300));
    let edit = format!(
        r#"{{"kind":"tool","id":"ignored","at":{},"tool":{{"name":"Edit\u202e","summary":"Put it\nback","args":{{"edits":[{{"new":{}}}]}}}},"files":[{}]}}"#,
        CALL_AT + 30,
        quote(&format!("before\r\n{line}\r\nafter")),
        quote(text(&file))
    );
    let lines = [
        write(CALL_AT, text(&file), line),
        prompt(CALL_AT + 10, &long),
        prompt(CALL_AT + 20, "  \n"),
        edit,
        prompt(CALL_AT + 40, "Afterwards"),
        write(CALL_AT + 50, "/elsewhere/app.txt", line),
    ];
    let last = record(&sandbox, &repo, "a-last", None, &lines);
    // It started earlier, although it ended later, and its key comes later.
    let early = Transcript::new("my-agent", "z-early")
        .line(&prompt(PROMPT_AT - 100, "Earlier"))
        .line(&write(CALL_AT + 1_000, text(&file), line));
    let path = early.save(&sandbox.path("early.jsonl"));
    repo.register(&["import", &path]).ok();
    link(&repo, &id, &last);
    link(&repo, &id, &early.key());
    let (out, json) = both(&repo, &[&format!("{FILE}:1")]);
    let shown = format!("Then [31m this\n{}", "x".repeat(240 - 15));
    let shown_lines: Vec<&str> = shown.lines().collect();
    assert_eq!(
        out,
        format!(
            "exact\n\n{FILE}:1\n  commit      {}  One\n  session     my-agent:a-last  my-agent  2025-12-22 00:01 UTC  7 steps in 1 min\n  tool        Edit\\u{{202e}}  2025-12-22 00:00 UTC  entry 5, line 6\n  summary     Put it\n              back\n  prompt      {}\n              {}\n              (75 bytes left out)\n\n'gitregister transcript my-agent:a-last' prints the whole session.\n",
            &id[..12],
            shown_lines[0],
            shown_lines[1]
        )
    );
    let json = Json::parse(&json).unwrap();
    assert_eq!(json.at("tool.name").text(), "Edit\u{202e}");
    assert_eq!(json.at("tool.summary").text(), "Put it\nback");
    assert_eq!(json.at("tool.entry").text(), "6");
    assert_eq!(json.at("prompt.entry").text(), "4");
    assert_eq!(json.at("prompt.text").text(), shown);
    assert_eq!(json.at("prompt.bytesLeftOut").number(), 75);
    let keys = json.at("sessions").items().iter();
    let keys: Vec<&str> = keys.map(|one| one.at("key").text()).collect();
    assert_eq!(keys, ["my-agent:z-early", "my-agent:a-last"]);
}

/// A call that puts a new text in the place of an old one.
fn edit(at: u64, file: &str, old: &str, new: &str) -> String {
    let args = format!(
        r#"{{"file_path":{},"old_string":{},"new_string":{}}}"#,
        quote(file),
        quote(old),
        quote(new)
    );
    call(at, "Edit", file, &args)
}

// REQ-QUERY-004, DECISIONS D74: a call replaced a line of a person, who put it back. The user would read that the agent wrote it.
#[test]
fn a_replaced_line_that_somebody_put_back() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "let kept = \"by a person\";";
    append(&repo, line);
    let id = repo.commit("Keep it");
    let lines = [edit(CALL_AT, text(&file), line, "let kept = 1;")];
    let key = record(&sandbox, &repo, "main", None, &lines);
    link(&repo, &id, &key);
    let (out, json) = both(&repo, &[&format!("{FILE}:1")]);
    assert_eq!(
        out,
        format!(
            "candidate\n\n{FILE}:1\n  reason      no tool call matches\n              It may be a person's or a formatter's line, a shell command made it, or the call that wrote it could not be placed.\n  commit      {}  Keep it\n  session     my-agent:main  {ABOUT}\n",
            &id[..12]
        )
    );
    let expected = format!(
        r#""result":"candidate","reason":"no tool call matches","commit":{},"sessions":[{{{},"state":"here"}}]"#,
        commit_document(&repo, &id),
        who(&key)
    );
    assert_eq!(json, document(1, &expected));
}

// REQ-QUERY-004, DECISIONS D74: an edit repeats the lines around its change. The user would be sent to the wrong call, and to
// the wrong session, for a line that an earlier one wrote.
#[test]
fn an_edit_that_repeats_the_lines_of_an_earlier_call() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let (first, second, third) = (
        "the first line of the file",
        "the second line of the file",
        "the third line of the file",
    );
    repo.write(FILE, &format!("{first}\n{second}\n{third}\n"));
    let id = repo.commit("One");
    let lines = [
        write(CALL_AT, text(&file), &format!("{first}\n")),
        edit(
            CALL_AT + 1,
            text(&file),
            first,
            &format!("{first}\n{second}"),
        ),
    ];
    let early = record(&sandbox, &repo, "early", None, &lines);
    let late = Transcript::new("my-agent", "late")
        .line(&format!(
            r#"{{"kind":"prompt","at":{},"text":"One more"}}"#,
            CALL_AT + 100
        ))
        .line(&edit(
            CALL_AT + 110,
            text(&file),
            &format!("{first}\n{second}\n"),
            &format!("{first}\n{second}\n{third}\n"),
        ));
    let path = late.save(&sandbox.path("late.jsonl"));
    repo.register(&["import", &path]).ok();
    link(&repo, &id, &early);
    link(&repo, &id, &late.key());
    let of = |line: usize| {
        let json = repo.register(&["why", "--json", &format!("{FILE}:{line}")]);
        let json = json.ok().json();
        let of = |name: &str| json.at(name).text().to_string();
        [of("session.key"), of("tool.name"), of("tool.entry")].join(" ")
    };
    assert_eq!(of(1), "my-agent:early Write 3");
    assert_eq!(of(2), "my-agent:early Edit 4");
    assert_eq!(of(3), "my-agent:late Edit 3");
}

/// Records a thread of Codex with these calls of `apply_patch`, each with its time, its ID and its changes.
fn record_patches(
    sandbox: &Sandbox,
    repo: &Repo,
    thread: &str,
    calls: &[(u64, &str, String)],
) -> String {
    let native = format!("01a1a06c-1400-7c2b-9d3e-{thread:0>12}");
    let mut lines = vec![format!(
        r#"{{"timestamp":"2025-12-22T00:00:00.000Z","ordinal":0,"type":"session_meta","payload":{{"id":"{native}","timestamp":"2025-12-22T00:00:00.000Z","cwd":{},"originator":"codex","cli_version":"0.179.0"}}}}"#,
        quote(text(&repo.dir))
    )];
    for ((at, id, changes), ordinal) in calls.iter().zip(1..) {
        lines.push(format!(
            r#"{{"timestamp":"2025-12-22T00:00:20.000Z","ordinal":{ordinal},"type":"event_msg","payload":{{"type":"item_completed","thread_id":"{native}","turn_id":"t1","started_at_ms":{at}000,"completed_at_ms":{at}000,"item":{{"type":"FileChange","id":"{id}","changes":{{{changes}}},"status":"completed","stdout":"","stderr":""}}}}}}"#
        ));
    }
    let path = sandbox.file(&format!("{thread}.jsonl"), &(lines.join("\n") + "\n"));
    repo.register(&["import", &path]).ok();
    format!("codex:{native}")
}

/// A change of `apply_patch` that adds or deletes a file with this content.
fn change(file: &Path, kind: &str, content: &str) -> String {
    format!(
        r#"{}:{{"type":"{kind}","content":{}}}"#,
        quote(text(file)),
        quote(content)
    )
}

/// The answer for a line with the entry of the call.
fn answer_and_entry(repo: &Repo, args: &[&str]) -> String {
    let json = repo
        .register(&[&["why", "--json"], args].concat())
        .ok()
        .json();
    let entry = json
        .get("tool")
        .map(|tool| tool.at("entry").text().to_string());
    format!("{} {}", answer(repo, args), entry.unwrap_or_default())
}

// REQ-QUERY-004, DECISIONS D79: a patch of Codex has the whole text of a file that it deletes. The user would read that the
// deletion wrote every line of it.
#[test]
fn a_deleted_file_was_not_written() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let content = "a line that the first call wrote\n";
    repo.write(FILE, content);
    let id = repo.commit("One");
    let line = format!("{FILE}:1");
    let add = |at| (at, "exec-add", change(&file, "add", content));
    let delete = |at| (at, "exec-del", change(&file, "delete", content));
    // Only the deletion: a person put the file back.
    let key = record_patches(&sandbox, &repo, "d1", &[delete(CALL_AT)]);
    link(&repo, &id, &key);
    assert_eq!(answer(&repo, &[&line]), "candidate: no tool call matches");
    // The file was added and deleted, before the commit and after it.
    for (thread, deleted_at) in [("d2", CALL_AT + 60), ("d3", CALL_AT + 86_400)] {
        let calls = [add(CALL_AT), delete(deleted_at)];
        let key = record_patches(&sandbox, &repo, thread, &calls);
        link(&repo, &id, &key);
        assert_eq!(
            answer_and_entry(&repo, &[&line]),
            format!("exact: {key} exec-add")
        );
    }
}

// REQ-QUERY-004, DECISIONS D79: two files of a repository have the same name. The user would read that the call that wrote the
// one wrote the line of a person in the other.
#[test]
fn a_file_with_the_same_name_in_another_directory() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        repo.register(&["init"]).ok();
        let licence = "Licensed under the MIT license.";
        repo.write("README.md", &format!("{licence}\n"));
        let alone = repo.commit("Only the one");
        repo.write("docs/README.md", &format!("{licence}\n"));
        repo.write("README.md", &format!("{licence}\n{licence}\n"));
        let both = repo.commit("Both");
        let call = |name: &str, place: &str| {
            let lines = [write(CALL_AT, text(&repo.dir.join(place)), licence)];
            record(&sandbox, &repo, name, None, &lines)
        };
        let docs = call("docs", "docs/README.md");
        link(&repo, &both, &docs);
        assert_eq!(
            answer(&repo, &["README.md:2"]),
            "candidate: no tool call matches"
        );
        assert_eq!(answer(&repo, &["docs/README.md:1"]), "exact: my-agent:docs");
        // The same for the copy of the repository in a worktree that is gone.
        let gone = call("gone", ".claude/worktrees/x/docs/README.md");
        link(&repo, &both, &gone);
        assert_eq!(
            answer(&repo, &["README.md:2"]),
            "candidate: no tool call matches"
        );
        // What wrote the file of the root is still found, here and there.
        for (name, place) in [
            ("root", "README.md"),
            ("worktree", ".claude/worktrees/x/README.md"),
            ("elsewhere", "../other/clone/README.md"),
        ] {
            let place = place.replace("../other", "/work");
            let key = call(name, &place);
            link(&repo, &both, &key);
            link(&repo, &alone, &key);
            for line in ["README.md:2", "README.md:1"] {
                assert_eq!(answer(&repo, &[line]), format!("exact: {key}"), "{line}");
            }
            repo.register(&["unlink", &both, &key]).ok();
            repo.register(&["unlink", &alone, &key]).ok();
        }
    });
}

// REQ-QUERY-004, DECISIONS D84: the call wrote a file of a submodule, or one behind a symbolic link. Git says nothing of what lies
// there, and the user would read that the call wrote the line of a person in the file at the top.
#[test]
fn a_file_behind_a_submodule_or_a_link() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        repo.register(&["init"]).ok();
        let licence = "Licensed under the MIT license.";
        repo.write("README.md", &format!("{licence}\n"));
        repo.write("docs/README.md", &format!("{licence}\nOf the documents.\n"));
        std::os::unix::fs::symlink("docs", repo.dir.join("link")).unwrap();
        repo.write("a/b/c", "c\n");
        std::os::unix::fs::symlink("../../docs", repo.dir.join("a/b/link")).unwrap();
        repo.git(&["add", "-A"]);
        let commit = repo.git(&["rev-parse", "HEAD"]);
        let module = |path: &str| {
            let info = format!("160000,{commit},{path}");
            repo.git(&["update-index", "--add", "--cacheinfo", &info]);
        };
        module("sub");
        module("a/b/sub");
        repo.git(&["commit", "-q", "-m", "One"]);
        let id = repo.git(&["rev-parse", "HEAD"]);
        let of = |number: usize, place: &str| {
            let file = repo.dir.join(place);
            let lines = [write(CALL_AT, text(&file), licence)];
            let key = record(&sandbox, &repo, &format!("s{number}"), None, &lines);
            link(&repo, &id, &key);
            let said = answer(&repo, &["README.md:1"]);
            repo.register(&["unlink", &id, &key]).ok();
            said.split(':').next().unwrap().to_string()
        };
        for (number, (place, expected)) in [
            ("sub/README.md", "candidate"),
            ("sub/deep/er/README.md", "candidate"),
            ("a/b/sub/README.md", "candidate"),
            ("link/README.md", "candidate"),
            ("a/b/link/README.md", "candidate"),
            // Directories of the commit that do not have the file, and one that it does not have.
            ("a/b/README.md", "exact"),
            ("other/README.md", "exact"),
            ("README.md", "exact"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(of(number, place), expected, "{place}");
        }
    });
}

// REQ-QUERY-004, DECISIONS D84: an agent wrote two files, and the user committed them one after the other. The user would read
// that the call wrote the line of the first one, which is a person's.
#[test]
fn a_file_that_was_committed_later() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let licence = "Licensed under the MIT license.";
    repo.write("README.md", &format!("{licence}\n"));
    let first = repo.commit("The one");
    let file = repo.dir.join("docs/README.md");
    let lines = [write(CALL_AT, text(&file), licence)];
    let key = record(&sandbox, &repo, "docs", None, &lines);
    link(&repo, &first, &key);
    let exact = format!("exact: {key}");
    // Nothing says that there is such a file until it is committed (a limit that section 5.7 has).
    repo.write("docs/README.md", &format!("{licence}\n"));
    assert_eq!(answer(&repo, &["README.md:1"]), exact);
    let second = repo.commit("The other");
    let none = "candidate: no tool call matches";
    assert_eq!(answer(&repo, &["README.md:1"]), none);
    assert_eq!(answer(&repo, &[&second, "README.md:1"]), none);
    assert_eq!(answer(&repo, &[&first, "README.md:1"]), exact);
    // Also where only the commit that the blame starts from has a submodule there.
    repo.git(&["rm", "-q", "-r", "docs"]);
    repo.commit("Without it");
    assert_eq!(answer(&repo, &["README.md:1"]), exact);
    let info = format!("160000,{first},docs");
    repo.git(&["update-index", "--add", "--cacheinfo", &info]);
    repo.git(&["commit", "-q", "-m", "A submodule"]);
    assert_eq!(answer(&repo, &["README.md:1"]), none);
}

// REQ-QUERY-004, DECISIONS D84: the call wrote a file that the commit of the line had and that somebody removed later. The user
// would read that it wrote the line of a person in the other file, because the newest commit has only that one.
#[test]
fn a_file_that_was_removed_later() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let licence = "Licensed under the MIT license.";
    repo.write("README.md", &format!("{licence}\n"));
    repo.write("docs/README.md", &format!("{licence}\n"));
    let both = repo.commit("Both");
    let file = repo.dir.join("docs/README.md");
    let lines = [write(CALL_AT, text(&file), licence)];
    let key = record(&sandbox, &repo, "docs", None, &lines);
    link(&repo, &both, &key);
    repo.git(&["rm", "-q", "docs/README.md"]);
    repo.git(&["commit", "-q", "-m", "Only the one"]);
    assert_eq!(
        answer(&repo, &["README.md:1"]),
        "candidate: no tool call matches"
    );
}

// REQ-QUERY-004, DECISIONS D84: a directory can have a name that Git takes for an option or for a pattern.
#[test]
fn a_directory_with_a_name_of_signs() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        repo.register(&["init"]).ok();
        let licence = "Licensed under the MIT license.";
        for (number, name) in ["--output=x", "-r", ":(top)x", ":!x", "*"]
            .iter()
            .enumerate()
        {
            let file = format!("f{number}.md");
            repo.write(&file, &format!("{licence}\n"));
            let alone = repo.commit("Alone");
            let lines = [write(CALL_AT, &format!("/work/{name}/{file}"), licence)];
            let key = record(&sandbox, &repo, &format!("s{number}"), None, &lines);
            link(&repo, &alone, &key);
            let line = format!("{file}:1");
            assert_eq!(answer(&repo, &[&line]), format!("exact: {key}"), "{name}");
            repo.write(&format!("{name}/{file}"), "Another text\n");
            repo.git(&["add", "-A"]);
            repo.git(&["commit", "-q", "-m", "Both"]);
            let none = "candidate: no tool call matches";
            assert_eq!(answer(&repo, &[&line]), none, "{name}");
        }
    });
}

// REQ-QUERY-004, DECISIONS D79, ARCHITECTURE §7.1: in a partial clone the other file is known by its directory. The user would
// read that the call wrote the line, because the text of the other file is not here.
#[test]
fn a_file_with_the_same_name_that_a_partial_clone_lacks() {
    let sandbox = Sandbox::new();
    let source = sandbox.repo("source");
    source.git(&["config", "uploadpack.allowFilter", "true"]);
    let licence = "Licensed under the MIT license.";
    source.write("README.md", &format!("{licence}\n"));
    // Two texts: one text would be one object, and with the one file the other would be here too.
    source.write("docs/README.md", &format!("{licence}\nOf the documents.\n"));
    let id = source.commit("Both");
    source.write("docs/README.md", "Another text of this file.\n");
    source.write("README.md", &format!("{licence}\nand more\n"));
    source.commit("Change them");
    let repo = sandbox.clone_of(&source, "partial", &["--filter=blob:none"]);
    repo.register(&["init"]).ok();
    // The version of the root is here, as somebody would have fetched it, and that of the other directory is not.
    repo.git(&["cat-file", "blob", &format!("{id}:README.md")]);
    let missing = repo.git(&["rev-list", "--objects", "--missing=print", &id]);
    let is_missing = |name: &str| {
        let object = source.git(&["rev-parse", &format!("{id}:{name}")]);
        missing.lines().any(|line| line == format!("?{object}"))
    };
    assert!(
        !is_missing("README.md") && is_missing("docs/README.md"),
        "{missing}"
    );
    let lines = [write(CALL_AT, "/work/docs/README.md", licence)];
    let key = record(&sandbox, &repo, "docs", None, &lines);
    link(&repo, &id, &key);
    assert_eq!(
        answer(&repo, &[&id, "README.md:1"]),
        "candidate: no tool call matches"
    );
}

// REQ-QUERY-004, DECISIONS D79: one patch changed two files. The user would read that it wrote a line of the one, which it wrote
// to the other.
#[test]
fn a_patch_of_two_files() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let line = "use std::collections::BTreeMap;";
    let [person, other] = ["person.rs", "other.rs"].map(|name| {
        repo.write(name, &format!("{line}\n// the hose of {name}\n"));
        repo.dir.join(name)
    });
    let id = repo.commit("One");
    let update = format!(
        r#"{}:{{"type":"update","unified_diff":"@@ -2 +2 @@\n-// the rain\n+// the hose of person.rs\n","move_path":null}}"#,
        quote(text(&person))
    );
    let changes = [change(&other, "add", &format!("{line}\n")), update].join(",");
    let key = record_patches(&sandbox, &repo, "e1", &[(CALL_AT, "exec-1", changes)]);
    link(&repo, &id, &key);
    let of = |line: &str| answer(&repo, &[line]);
    assert_eq!(of("person.rs:1"), "candidate: no tool call matches");
    assert_eq!(of("person.rs:2"), format!("exact: {key}"));
    assert_eq!(of("other.rs:1"), format!("exact: {key}"));
    assert_eq!(of("other.rs:2"), "candidate: no tool call matches");
}

// REQ-QUERY-004, DECISIONS D79: the commit had the line before the call was made. The user would be sent to a call that wrote
// the whole file again, and not to the one that wrote the line.
#[test]
fn a_call_after_the_commit() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that is in the commit";
    repo.write(FILE, &format!("{line}\n"));
    let id = repo.commit("One");
    let made: u64 = repo.git(&["log", "-1", "--format=%ct"]).parse().unwrap();
    let of = || answer_and_entry(&repo, &[&format!("{FILE}:1")]);
    let again = write(made + 1, text(&file), &format!("{line}\nand more\n"));
    let late = record(&sandbox, &repo, "late", None, std::slice::from_ref(&again));
    link(&repo, &id, &late);
    assert_eq!(of(), "candidate: no tool call matches ");
    // The one before it is named, also when it is of the same second as the commit.
    for (name, at) in [("before", CALL_AT), ("same", made)] {
        let lines = [write(at, text(&file), line), again.clone()];
        let key = record(&sandbox, &repo, name, None, &lines);
        link(&repo, &id, &key);
        assert_eq!(of(), format!("exact: {key} 3"));
    }
    // A call without a time could have been made before the commit.
    let untimed = again.replace(&format!(r#""at":{},"#, made + 1), "");
    assert_ne!(untimed, again);
    let key = record(&sandbox, &repo, "z-untimed", None, &[untimed]);
    link(&repo, &id, &key);
    assert_eq!(of(), "exact: my-agent:z-untimed 3");
}

// REQ-QUERY-004, DECISIONS D79: a call was made between a commit and its amend. The user would learn nothing of it.
#[test]
fn a_call_before_an_amended_commit() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that the call wrote";
    repo.write(FILE, "a line of the first commit\n");
    repo.commit("One");
    let made: u64 = repo.git(&["log", "-1", "--format=%ct"]).parse().unwrap();
    let lines = [write(made + 30, text(&file), line)];
    let key = record(&sandbox, &repo, "main", None, &lines);
    repo.write(FILE, &format!("a line of the first commit\n{line}\n"));
    repo.git(&["add", "-A"]);
    let args = ["commit", "-q", "--amend", "-m", "Again"];
    repo.env.git_at(&repo.dir, made + 60, &args, b"").ok();
    // The time of the author is that of the first try.
    let authored = repo.git(&["log", "-1", "--format=%at"]);
    assert_eq!(authored, made.to_string());
    link(&repo, &repo.head(), &key);
    assert_eq!(
        answer(&repo, &[&format!("{FILE}:2")]),
        "exact: my-agent:main"
    );
}

// REQ-QUERY-004, DECISIONS D79: a call that failed or was stopped wrote nothing that is known.
#[test]
fn a_call_that_failed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that somebody wrote";
    repo.write(FILE, &format!("{line}\n"));
    let id = repo.commit("One");
    let of = || answer(&repo, &[&format!("{FILE}:1")]);
    let call = write(CALL_AT, text(&file), line);
    for status in ["failure", "cancelled"] {
        let lines = [call.replace(r#""status":"success""#, &format!(r#""status":"{status}""#))];
        assert_ne!(lines[0], call);
        link(&repo, &id, &record(&sandbox, &repo, status, None, &lines));
        assert_eq!(of(), "candidate: no tool call matches", "{status}");
    }
    // What is not known to have failed counts.
    for (name, status) in [
        ("z1", r#","status":"pending""#),
        ("z2", ""),
        ("z3", r#","status":"success""#),
    ] {
        let lines = [call.replace(r#","status":"success""#, status)];
        let key = record(&sandbox, &repo, name, None, &lines);
        link(&repo, &id, &key);
        assert_eq!(of(), format!("exact: {key}"));
    }
}

// REQ-QUERY-004, REQ-LINK-009, DECISIONS D79: a person said that the sub-agent did not work on the commit. The user would get
// it back through the session that started it.
#[test]
fn a_sub_agent_that_somebody_unlinked() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that a call wrote";
    repo.write(FILE, &format!("{line}\n"));
    let id = repo.commit("One");
    let main = record(&sandbox, &repo, "main", None, &[]);
    let lines = [write(CALL_AT, text(&file), line)];
    let sub = record(&sandbox, &repo, "sub", Some("main"), &lines);
    link(&repo, &id, &main);
    link(&repo, &id, &sub);
    let of = || answer(&repo, &[&format!("{FILE}:1")]);
    assert_eq!(of(), "exact: my-agent:sub");
    repo.register(&["unlink", &id, &sub]).ok();
    assert_eq!(of(), "candidate: no tool call matches");
    let out = repo.register(&["why", &format!("{FILE}:1")]).ok().out();
    assert!(!out.contains(&sub), "{out}");
    let json = repo
        .register(&["why", "--json", &format!("{FILE}:1")])
        .ok()
        .json();
    assert_eq!(json.at("sessions").items().len(), 1);
    // Another commit of the same sessions is not touched by that, and neither is the pair when it is linked again.
    append(&repo, "another line of the file");
    repo.register(&["link", &id, &sub]).ok();
    assert_eq!(of(), "exact: my-agent:sub");
}

// REQ-QUERY-004, REQ-NFR-009, DECISIONS D79: a session that could not be read may have written the line later. The user would
// take the answer for the last word.
#[test]
fn an_exact_answer_says_what_could_not_be_read() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that a call wrote";
    repo.write(FILE, &format!("{line}\nand one that no call wrote\n"));
    let id = repo.commit("One");
    let lines = [write(CALL_AT, text(&file), line)];
    link(&repo, &id, &record(&sandbox, &repo, "main", None, &lines));
    let of = |line: usize| {
        let (out, json) = both(&repo, &[&format!("{FILE}:{line}")]);
        let json = Json::parse(&json).unwrap();
        (out, json.at("mayBeIncomplete") == &Json::Bool(true))
    };
    let prints = "\n'gitregister transcript my-agent:main' prints the whole session.\n";
    let (out, may_be) = of(1);
    assert!(out.ends_with(prints) && !may_be, "{out}");
    link(&repo, &id, "my-agent:lost");
    let (out, may_be) = of(1);
    let said = "1 session could not be read. It may have written the line later.\n";
    assert!(out.ends_with(&format!("{prints}{said}")) && may_be, "{out}");
    // One whose transcript this clone does not have.
    let gone = record(&sandbox, &repo, "gone", None, &[]);
    link(&repo, &id, &gone);
    let key = session_id(&gone);
    let reference = format!("refs/register/sessions/{}/{key}", &key[..2]);
    repo.store().git(&["update-ref", "-d", &reference]);
    let (out, may_be) = of(1);
    let said = "2 sessions could not be read. One of them may have written the line later.\n";
    assert!(out.ends_with(&format!("{prints}{said}")) && may_be, "{out}");
    // An answer that is not certain says nothing more than before: each session has its state there.
    let (out, may_be) = of(2);
    assert!(!out.contains("could not be read") && !may_be, "{out}");
}

// REQ-QUERY-004, REQ-NFR-008, DECISIONS D79: a transcript put 6 MB on the terminal.
#[test]
fn a_name_and_a_summary_of_any_size() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = repo.dir.join(FILE);
    let line = "a line that a call wrote";
    repo.write(FILE, &format!("{line}\n"));
    let id = repo.commit("One");
    let size = 3_000_000;
    let name = format!("N\u{1b}[2J{}", "é".repeat(size / 2));
    let summary = format!("S\u{1b}[2J\none\ntwo\nthree{}", "x".repeat(size));
    let call = format!(
        r#"{{"kind":"tool","at":"2025-12-22T00:00:10.999Z","tool":{{"name":{},"summary":{},"args":{{"c":{}}}}},"files":[{}]}}"#,
        quote(&name),
        quote(&summary),
        quote(line),
        quote(text(&file))
    );
    link(&repo, &id, &record(&sandbox, &repo, "main", None, &[call]));
    let (out, json) = both(&repo, &[&format!("{FILE}:1")]);
    // The name is cut before the character that would be over 64 bytes, the summary behind its third line.
    let shown = format!("N\u{1b}[2J{}", "é".repeat(29));
    assert_eq!(shown.len(), 63);
    let summary_shown = "S [2J\none\ntwo";
    let left_out = name.len() - shown.len() + summary.len() - summary_shown.len();
    let digits = left_out.to_string();
    let digits = [&digits[..1], &digits[1..4], &digits[4..]].join(",");
    let expected = format!(
        "  tool        N\\u{{1b}}[2J{}  2025-12-22 00:00 UTC  entry 2, line 3\n  summary     S [2J\n              one\n              two\n              ({digits} bytes left out)\n  prompt      Do what main does\n",
        "é".repeat(29)
    );
    assert!(out.contains(&expected), "{}", &out[..out.len().min(2_000)]);
    let json = Json::parse(&json).unwrap();
    let tool = json.at("tool");
    assert_eq!(
        tool.keys(),
        ["name", "summary", "at", "entry", "bytesLeftOut"]
    );
    assert_eq!(tool.at("name").text(), shown);
    assert_eq!(tool.at("summary").text(), summary_shown);
    assert_eq!(tool.at("at").text(), "2025-12-22T00:00:10Z");
    assert_eq!(tool.at("bytesLeftOut").number(), left_out as u64);
}

// REQ-QUERY-004: a file that got another name is known by the one that it had when the line was written.
#[test]
fn a_line_that_came_from_another_name() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let content = "a line of the file\nand one more of it\nand the last of all\n";
    repo.write("old.txt", content);
    let old = repo.dir.join("old.txt");
    let id = repo.commit("One");
    let key = record(
        &sandbox,
        &repo,
        "main",
        None,
        &[write(CALL_AT, text(&old), content)],
    );
    link(&repo, &id, &key);
    std::fs::remove_file(&old).unwrap();
    repo.write(FILE, &format!("a new first line of it\n{content}"));
    let moved = repo.commit("Move it");
    link(&repo, &moved, &key);
    assert_eq!(
        answer(&repo, &[&format!("{FILE}:3")]),
        "exact: my-agent:main"
    );
    assert_eq!(
        answer(&repo, &[&format!("{FILE}:1")]),
        "candidate: no tool call matches"
    );
    // From below, by the name that the file has there, and where it had the old one.
    let below = repo.from_dir("src");
    assert_eq!(answer(&below, &["app.txt:3"]), "exact: my-agent:main");
    assert_eq!(
        answer(&repo, &["HEAD~1", "old.txt:2"]),
        "exact: my-agent:main"
    );
}

#[track_caller]
fn refused(run: Run) -> String {
    run.refused(2);
    let err = run.err();
    err.strip_prefix("gitregister: ")
        .unwrap()
        .trim_end()
        .to_string()
}

// REQ-QUERY-004, REQ-INST-005, REQ-QUERY-006: what cannot be answered is refused with what to do, and with status 2.
#[test]
fn what_is_no_line_is_refused() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.write(FILE, "one\ntwo\nthree\n");
    repo.write("empty.txt", "");
    repo.write("a:7", "a line of this file\n");
    let id = repo.commit("One");
    let why = |args: &[&str]| refused(repo.register_watched(&[&["why"], args].concat()));
    assert_eq!(
        why(&[&format!("{FILE}:4")]),
        format!("'{FILE}' has 3 lines, so there is no line 4.")
    );
    let has_only =
        format!("Git cannot blame '{FILE}'. Git says: fatal: file {FILE} has only 3 lines");
    for line in ["6", "99", "18446744073709551615"] {
        assert_eq!(why(&[&format!("{FILE}:{line}")]), has_only, "{line}");
    }
    assert!(why(&["empty.txt:1"]).contains("has only 0 lines"));
    assert!(
        why(&["nothing.txt:1"]).starts_with("Git cannot blame 'nothing.txt'. Git says: fatal: ")
    );
    assert!(why(&["../nothing.txt:1"]).starts_with("'../nothing.txt' is not in this repository."));
    assert!(why(&["src:1"]).starts_with("Git cannot blame 'src'."));
    assert!(why(&[".:1"]).starts_with("'.' is a directory"));
    assert!(why(&["nope", &format!("{FILE}:1")]).starts_with("'nope' names no commit"));
    for wrong in [
        FILE,
        "src/app.txt:",
        ":3",
        "src/app.txt:0",
        "src/app.txt:+1",
        "src/app.txt:1,2",
        "src/app.txt:x",
        "src/app.txt:-1",
        "src/app.txt:18446744073709551616",
        "3",
    ] {
        assert_eq!(
            why(&["--", wrong]),
            format!(
                "'{wrong}' names no line: give the file, a colon and the number of the line, counted from 1, such as src/main.c:12. Run 'gitregister help why'."
            )
        );
    }
    assert!(why(&[]).starts_with("the argument <file>:<line> is missing."));
    // Only the last colon counts.
    let json = repo.register(&["why", "--json", "a:7:1"]).ok().json();
    assert_eq!(
        (json.at("path").text(), json.at("line").number()),
        ("a:7", 1)
    );
    assert_eq!(json.at("commit.id").text(), id);
    let run = repo.register(&["why", "--json", &format!("{FILE}:4")]);
    run.status(2);
    assert_eq!(run.json().keys(), ["error"]);

    // A repository without a working tree has no file until a commit is named, and one without a register nothing to say.
    let bare = sandbox.clone_of(&repo, "bare.git", &["--bare"]);
    let line = format!("{FILE}:1");
    assert!(refused(bare.register(&["why", &line])).contains("has no register yet"));
    bare.register(&["init"]).ok();
    let words = "there is no working tree here, so name the commit that has the file, such as 'gitregister why HEAD <file>:<line>'.";
    assert_eq!(refused(bare.register_watched(&["why", &line])), words);
    assert_eq!(answer(&bare, &["HEAD", &line]), "unavailable: no link");
}

// REQ-QUERY-004, REQ-NFR-009: a shallow clone blames an old line on the oldest commit that it has. That is said.
#[test]
fn a_shallow_clone_says_that_the_line_can_be_older() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    append(&repo, "a line of the first commit");
    repo.commit("One");
    append(&repo, "a line of the second commit");
    repo.commit("Two");
    append(&repo, "a line of the third commit");
    let third = repo.commit("Three");
    let clone = sandbox.clone_of(&repo, "shallow", &["--depth=2", "--no-local"]);
    clone.register(&["init"]).ok();
    for (line, is_cut) in [(1, true), (3, false)] {
        let line = format!("{FILE}:{line}");
        let json = clone
            .register_watched(&["why", "--json", &line])
            .ok()
            .json();
        assert_eq!(json.at("mayBeIncomplete"), &Json::Bool(is_cut));
        let out = clone.register_watched(&["why", &line]).ok().out();
        assert_eq!(out.contains("\nThis clone is shallow: "), is_cut, "{out}");
        assert_eq!(json.at("commit.id").text() == third, !is_cut);
    }
}
