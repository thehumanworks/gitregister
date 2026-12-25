//! What a transcript gives before anything is decided.

use register_core::capture::{
    Decision, Facts, Given, Limits, Neutral, Refusal, Settings, Source, Unread, prepare,
};
use register_core::ids::SessionKey;
use register_core::json;
use register_core::record::{Body, Manifest, Record, Scope};
use register_core::redaction::RedactionError;
use register_kernel::redact::Redacted;
use register_kernel::sha256::hex_digest;

use crate::world::{
    LIMITS, PATH, TOKEN, World, header, prepared, prompt, read, rules, source, time,
};

fn manifest(text: &str, modified: u64) -> Manifest {
    match World::default().capture(source(text.as_bytes(), modified), &rules(&[])) {
        Decision::Write(writing) => writing.manifest,
        other => panic!("{other:?}"),
    }
}

// REQ-CAPTURE-005, REQ-PRIV-005: every value of the manifest, and its entry is the manifest without the title and the prompt.
#[test]
fn the_manifest_says_what_the_facts_say() {
    let text = [
        header(",\"agent\":\"My Agent\",\"cwd\":\"/work/project/sub\""),
        prompt("  Fix\tthe\nbug ", Some(100)),
        prompt("again", Some(160)),
    ]
    .concat();
    let one = manifest(&text, 500);
    let body = one.body();
    assert_eq!(body.session().as_str(), "tester:one");
    assert_eq!(body.provider().agent(), Some("My-Agent"));
    assert_eq!((body.started(), body.ended()), (Some(time(100)), time(160)));
    let stats = body.stats();
    let counts = [stats.prompts(), stats.responses(), stats.tools()];
    assert_eq!((counts, stats.tokens()), ([2, 2, 3], Some(4)));
    assert_eq!(stats.redactions(), 0);
    assert_eq!(body.transcript().bytes(), text.len() as u64);
    assert_eq!(body.transcript().sha256(), hex_digest(text.as_bytes()));
    assert_eq!(body.transcript().format(), "test-jsonl");
    assert_eq!(body.scope(), Scope::Repo);
    assert!(body.replaces().is_empty());
    assert_eq!(one.title(), Some("Fix the bug"));
    let began = one.prompt().map(|prompt| (prompt.start(), prompt.bytes()));
    assert_eq!(began, Some(("Fix the\nbug", 11)));
    let record = Record::new(Body::Session(one.entry().clone())).unwrap();
    let text = std::str::from_utf8(record.encode()).unwrap();
    assert!(!text.contains("title") && !text.contains("prompt\""));
    assert!(!text.contains("Fix"), "{text}");
}

// REQ-CAPTURE-010, REQ-STORE-006: a file that names no parent has the snapshot ID that it had before there was a `parent`,
// but for the prompt, which came later. The first ID was taken from the program as it was then.
#[test]
fn a_file_without_a_parent_keeps_its_snapshot_id() {
    let text = [
        header(",\"agent\":\"My Agent\",\"cwd\":\"/work/project/sub\""),
        prompt("  Fix\tthe\nbug ", Some(100)),
        prompt("again", Some(160)),
    ]
    .concat();
    let one = manifest(&text, 500);
    let title = one.title().map(str::to_string);
    let without_prompt = Manifest::new(one.body().clone(), title).unwrap();
    assert_eq!(
        without_prompt.snapshot_id().as_str(),
        "f6c68639ce5ca557b8d479f20f4e11cfdaf9a341f35b6e5e6b5340891fcb866d"
    );
    let bytes = String::from_utf8(without_prompt.encode().to_vec()).unwrap();
    let prompt = "\"prompt\":{\"bytes\":11,\"start\":\"Fix the\\u000abug\"},\"provider\":";
    let bytes = bytes.replace("\"provider\":", prompt);
    assert_eq!(std::str::from_utf8(one.encode()), Ok(bytes.as_str()));
    assert_eq!(one.snapshot_id().as_str(), hex_digest(bytes.as_bytes()));
}

// REQ-CAPTURE-010: the parent of the transcript is in the manifest and in its entry, and two captures of one file make
// one snapshot.
#[test]
fn the_parent_of_the_transcript_is_in_the_record() {
    let text = header(",\"parent\":\"zero\"") + &prompt("p", Some(100));
    let one = manifest(&text, 500);
    assert_eq!(one, manifest(&text, 900));
    let parent = SessionKey::new("tester:zero").unwrap();
    assert_eq!(one.body().parent(), Some(&parent));
    let stated = "\"parent\":\"zero\"";
    let record = Record::new(Body::Session(one.entry().clone())).unwrap();
    for bytes in [one.encode(), record.encode()] {
        let text = std::str::from_utf8(bytes).unwrap();
        assert_eq!(text.matches(stated).count(), 1, "{text}");
    }
    let mut world = World::default();
    let first = world.capture(source(text.as_bytes(), 500), &rules(&[]));
    assert!(matches!(first, Decision::Write(_)));
    let again = world.capture(source(text.as_bytes(), 500), &rules(&[]));
    assert!(matches!(again, Decision::Unchanged { captured: None, .. }));

    let without = manifest(&(header("") + &prompt("p", Some(100))), 500);
    assert_eq!(without.body().parent(), None);
    assert!(!String::from_utf8_lossy(without.encode()).contains("parent"));
}

// REQ-CAPTURE-010, REQ-REDACT-001: a parent whose ID holds a secret is not left out in silence, and not stored.
#[test]
fn a_parent_that_is_a_secret_is_refused() {
    let text = header(&format!(",\"parent\":\"{TOKEN}\""));
    let error = prepared(source(text.as_bytes(), 1), &rules(&[])).unwrap_err();
    assert_eq!(error, Refusal::NameRedacted);
    let shown = error.to_string();
    assert!(shown.contains("the parent, the session ID") && !shown.contains("ghp_"));
}

// REQ-CAPTURE-005: the time of the file counts only when the transcript has none, so that a clock or a copy that moved
// does not give the same transcript another ID.
#[test]
fn the_time_of_the_file_ends_a_session_without_times() {
    let with = header("") + &prompt("p", Some(100));
    let without = header("") + &prompt("p", None);
    assert_eq!(manifest(&with, 500), manifest(&with, 900));
    let one = manifest(&without, 500);
    assert_eq!(
        (one.body().started(), one.body().ended()),
        (None, time(500))
    );
    assert_ne!(one, manifest(&without, 900));
}

// REQ-REDACT-001: a secret in the first prompt, and in a field that becomes an identifier in the ledger.
#[test]
fn everything_in_the_manifest_comes_from_the_redacted_transcript() {
    let text = [
        header(&format!(",\"agent\":\"a {TOKEN}\"")),
        prompt(&format!("use {TOKEN} now"), Some(1)),
    ]
    .concat();
    let one = manifest(&text, 500);
    assert_eq!(one.title(), Some("use [REDACTED:github-token] now"));
    let start = one.prompt().map(|prompt| prompt.start());
    assert_eq!(start, Some("use [REDACTED:github-token] now"));
    assert_eq!(
        one.body().provider().agent(),
        Some("a--REDACTED:github-token-")
    );
    assert_eq!(one.body().stats().redactions(), 2);
    let text = String::from_utf8(one.encode().to_vec()).unwrap();
    assert!(!text.contains("0123456789abcdefghij"), "{text}");
}

// REQ-REDACT-001: markers that turn a text line into a JSON line are counted too.
#[test]
fn every_marker_is_counted() {
    let line = "{\"prompt\":\"a\nb\"}";
    assert!(json::parse(line.as_bytes(), LIMITS.line).is_err());
    // The secret is what keeps the line from being JSON: a tab, which no JSON string may hold.
    let secret = "x\tyz";
    let text = format!("{}{{\"prompt\":\"{secret} {TOKEN}\"}}\n", header(""));
    let rules = rules(&[secret]);
    let prepared = prepared(source(text.as_bytes(), 1), &rules).unwrap();
    assert_eq!(prepared.found().len(), 2);
    let decision = World::default().decide(&prepared);
    let Decision::Write(writing) = decision else {
        panic!("{decision:?}");
    };
    assert_eq!(writing.manifest.body().stats().redactions(), 2);
    let title = "[REDACTED:literal] [REDACTED:github-token]";
    assert_eq!(writing.manifest.title(), Some(title));
}

// REQ-REDACT-001: a session that is named by a secret cannot be named after redaction.
#[test]
fn a_session_id_that_is_a_secret_is_refused() {
    let secret = SessionKey::new(&format!("tester:{TOKEN}")).unwrap();
    let text = format!("{{\"session\":\"tester:{TOKEN}\"}}\n");
    let refused = |text: &str, session: &SessionKey, literals: &[&str]| {
        let source = Source {
            session,
            ..source(text.as_bytes(), 1)
        };
        let error = prepared(source, &rules(literals)).unwrap_err();
        assert_eq!(error, Refusal::NameRedacted);
        assert!(!error.to_string().contains("ghp_"));
    };
    refused(&text, &secret, &[]);
    refused(&header(""), &crate::world::key(), &["tester"]);
    // Also when what is left is a session, but another one.
    refused(&header(""), &secret, &[]);
}

// REQ-STORE-005: over a limit nothing is given at all, and at the limit everything is.
#[test]
fn a_transcript_over_a_limit_is_refused_whole() {
    let marker = "[REDACTED:literal]";
    let text = header("") + &prompt("abcd", None);
    let redacted = text.len() - 4 + marker.len();
    let lines = |lines| (usize::MAX, lines, usize::MAX);
    let too_large = |error| Some(Refusal::Redaction(error));
    let cases = [
        ((redacted, 2, usize::MAX), None),
        (
            (redacted - 1, 2, usize::MAX),
            too_large(RedactionError::OutputTooLarge),
        ),
        (
            (text.len() - 1, 2, usize::MAX),
            too_large(RedactionError::InputTooLarge),
        ),
        (lines(2), None),
        (lines(1), Some(Refusal::TooManyLines { limit: 1 })),
        // The last line fits before redaction and not after it.
        (
            (usize::MAX, 2, text.lines().last().unwrap().len()),
            too_large(RedactionError::LineTooLong { line: 2 }),
        ),
    ];
    for ((bytes, lines, line), expected) in cases {
        let mut limits = LIMITS;
        limits.bytes = bytes;
        limits.lines = lines;
        limits.line.max_bytes = line;
        let settings = Settings {
            rules: &rules(&["abcd"]),
            limits,
            worktrees: &[],
        };
        let given = prepare(source(text.as_bytes(), 1), &settings, read);
        assert_eq!(given.err(), expected, "{limits:?}");
    }
}

// REQ-NFR-006: messages and `Debug` hold nothing of the transcript.
#[test]
fn nothing_of_a_transcript_is_in_its_debug_output() {
    let text = header("") + &prompt("private words", None);
    let shown = format!("{:?}", prepared(source(text.as_bytes(), 1), &rules(&[])));
    assert!(
        shown.contains(&format!("source: {}", text.len())),
        "{shown}"
    );
    assert!(!shown.contains("private"), "{shown}");
    for (error, words) in [
        (Refusal::TooManyLines { limit: 7 }, "more than 7 lines"),
        (Refusal::NameRedacted, "session ID or the provider"),
        (Refusal::NameRedacted, "the name of the folder"),
        (
            Refusal::Redaction(RedactionError::InputTooLarge),
            "register.maxTranscriptBytes",
        ),
        (
            Refusal::Record(register_core::record::RecordError::Rule("x")),
            "cannot be recorded, so it is not stored",
        ),
    ] {
        assert!(error.to_string().contains(words), "{error}");
    }
}

// REQ-CAPTURE-005: the scope, from the directories and from whether there are more of them.
#[test]
fn the_scope_follows_from_the_directories() {
    for (more, scope) in [
        ("", Scope::Mixed),
        (",\"cwd\":\"/work/project\"", Scope::Repo),
        (",\"cwd\":\"/work/project2\"", Scope::Mixed),
        (",\"cwd\":\"/work/project\",\"more\":1", Scope::Mixed),
    ] {
        let text = header(more);
        let prepared = prepared(source(text.as_bytes(), 1), &rules(&[])).unwrap();
        assert_eq!(prepared.scope(), scope, "{more}");
        assert_eq!(prepared.bytes(), text.len() as u64);
    }
}

// REQ-PRIV-004, REQ-CAPTURE-004 (ARCHITECTURE section 5.3, step 3): what the hook said counts whatever the transcript shows,
// also when the shell decides again.
#[test]
fn a_conversation_that_was_outside_is_mixed() {
    let text = header(",\"cwd\":\"/work/project\"");
    for (is_outside, scope) in [(false, Scope::Repo), (true, Scope::Mixed)] {
        let source = Source {
            is_outside,
            ..source(text.as_bytes(), 1)
        };
        let mut prepared = prepared(source, &rules(&[])).unwrap();
        assert_eq!(prepared.scope(), scope);
        let directories = ["/real/project".to_string()];
        prepared.decide_scope(&directories, &[], &directories, &Neutral::default());
        assert_eq!(prepared.scope(), scope);
    }
}

// REQ-CAPTURE-005: the caller says what the directories really are, and the scope and what is written follow that. That
// there are more directories than are listed stays true.
#[test]
fn the_scope_is_decided_again_by_resolved_directories() {
    let worktrees = ["/real/project".to_string()];
    for (more, resolved, scope) in [
        ("", vec![], Scope::Mixed),
        (
            ",\"cwd\":\"/link/project\"",
            vec!["/real/project/sub"],
            Scope::Repo,
        ),
        (
            ",\"cwd\":\"/work/project\"",
            vec!["/elsewhere"],
            Scope::Mixed,
        ),
        (
            ",\"cwd\":\"/work/project\",\"more\":1",
            vec!["/real/project"],
            Scope::Mixed,
        ),
    ] {
        let text = header(more);
        let mut prepared = prepared(source(text.as_bytes(), 1), &rules(&[])).unwrap();
        assert_eq!(prepared.directories().len(), resolved.len(), "{more}");
        let resolved: Vec<String> = resolved.into_iter().map(str::to_string).collect();
        prepared.decide_scope(&resolved, &[], &worktrees, &Neutral::default());
        assert_eq!(prepared.scope(), scope, "{more}");
    }
}

/// A line of a session that changed a file.
fn change(file: &str) -> String {
    format!("{{\"file\":\"{file}\"}}\n")
}

// REQ-CAPTURE-005, ARCHITECTURE section 5.3 step 3: a changed file counts like a directory that the session worked in.
#[test]
fn a_changed_file_outside_makes_the_scope_mixed() {
    let inside = ",\"cwd\":\"/work/project/sub\"";
    let more = format!("{inside},\"moreFiles\":1");
    for (header_has, files, expected) in [
        (inside, vec![], Scope::Repo),
        (
            inside,
            vec!["/work/project/a", "/work/project/b"],
            Scope::Repo,
        ),
        (
            inside,
            vec!["/work/project/a", "/work/other/b"],
            Scope::Mixed,
        ),
        (inside, vec!["a", "b/c"], Scope::Repo),
        (inside, vec!["../../a"], Scope::Mixed),
        // Not known to be inside, because a link can stand before `..`.
        (inside, vec!["b/../a"], Scope::Mixed),
        // A file does not stand for the directory that nobody named.
        ("", vec!["/work/project/a"], Scope::Mixed),
        ("", vec!["a"], Scope::Mixed),
        (&more, vec!["/work/project/a"], Scope::Mixed),
    ] {
        let files_of: String = files.iter().map(|file| change(file)).collect();
        let text = header(header_has) + &files_of;
        let prepared = prepared(source(text.as_bytes(), 1), &rules(&[])).unwrap();
        assert_eq!(prepared.scope(), expected, "{header_has} {files:?}");
    }
}

// REQ-CAPTURE-005: the places of the changed files are handed out, each once, and the answers decide.
#[test]
fn the_scope_is_decided_by_the_real_files() {
    let text = [
        header(",\"cwd\":\"/work/project\""),
        change("/b"),
        change("a/x"),
        change("/b"),
        change("/work/project/a/x"),
    ]
    .concat();
    let mut prepared = prepared(source(text.as_bytes(), 1), &rules(&[])).unwrap();
    assert_eq!(prepared.files(), ["/b", "/work/project/a/x"]);
    assert_eq!(prepared.scope(), Scope::Mixed);
    let real = |path: &str| vec![path.to_string()];
    let worktrees = real("/real");
    let neutral = Neutral::new(&real("/scratch"), &[], &[], &worktrees);
    for (directory, file, expected) in [
        ("/real/d", "/real/f", Scope::Repo),
        ("/real/d", "/scratch/f", Scope::Repo),
        ("/scratch/d", "/real/f", Scope::Mixed),
        ("/real/d", "/far/f", Scope::Mixed),
        ("/far/d", "/real/f", Scope::Mixed),
    ] {
        prepared.decide_scope(&real(directory), &real(file), &worktrees, &neutral);
        assert_eq!(prepared.scope(), expected, "{directory} {file}");
    }
}

type Read = fn(&str, Given<'_>, &Redacted) -> Result<Facts, Unread>;

// REQ-CAPTURE-004, REQ-REDACT-001: a transcript that does not name its session gets it from outside, with the path. What
// the reader answers is compared all the same, so that no reader can put a transcript under another session.
#[test]
fn a_reader_is_told_the_session_and_cannot_answer_with_another() {
    let text = header("");
    let rules = rules(&[]);
    let settings = Settings {
        rules: &rules,
        limits: LIMITS,
        worktrees: &[],
    };
    let three = SessionKey::new("tester:three").unwrap();
    let as_told: Read = |format, given, transcript| {
        assert_eq!((given.path, given.directory), (Some(PATH), Some("/w")));
        let session = given.session.clone();
        Ok(Facts {
            session,
            ..read(format, given, transcript)?
        })
    };
    let as_stated: Read = read;
    let source = || Source {
        session: &three,
        directory: Some("/w"),
        ..source(text.as_bytes(), 1)
    };
    let told = prepare(source(), &settings, as_told).unwrap();
    assert_eq!(told.session(), &three);
    let stated = prepare(source(), &settings, as_stated).err();
    assert_eq!(stated, Some(Refusal::NameRedacted));
}

// REQ-REDACT-001: the ID of a transcript that does not name its session never went through redaction with the bytes. One
// that redaction would change is refused as it is when it stands in the file, by every rule that there is.
#[test]
fn a_session_that_is_given_passes_the_rules_too() {
    let text = header("");
    let as_given: Read = |format, given, transcript| {
        Ok(Facts {
            session: given.session.clone(),
            is_session_given: true,
            ..read(format, given, transcript)?
        })
    };
    const ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
    let read = |native: &str, literals: &[&str]| {
        let session = SessionKey::new(&format!("tester:{native}")).unwrap();
        let rules = rules(literals);
        let settings = Settings {
            rules: &rules,
            limits: Limits {
                bytes: text.len(),
                ..LIMITS
            },
            worktrees: &[],
        };
        let source = Source {
            session: &session,
            ..source(text.as_bytes(), 1)
        };
        prepare(source, &settings, as_given).map(|prepared| prepared.session().clone())
    };
    let kept = SessionKey::new(&format!("tester:{ID}")).unwrap();
    assert_eq!(read(ID, &[]), Ok(kept.clone()));
    assert_eq!(read(ID, &["another"]), Ok(kept));
    // The limit on bytes is that of the transcript, and an ID can be longer than a short one.
    let long = "a".repeat(120);
    assert!(long.len() > text.len());
    assert!(read(&long, &[]).is_ok());
    for (native, literals) in [(ID, &[ID][..]), (ID, &["3a4b-4c5d"]), (TOKEN, &[])] {
        assert_eq!(read(native, literals), Err(Refusal::NameRedacted));
    }
}

// REQ-STORE-005, REQ-CAPTURE-004: a format can count more than its lines. That it has too many is the reason then, and not that
// redaction changed a name.
#[test]
fn a_transcript_with_too_many_entries_has_too_many_lines() {
    let text = header("");
    let rules = rules(&[]);
    let settings = Settings {
        rules: &rules,
        limits: LIMITS,
        worktrees: &[],
    };
    let too_many: Read = |_, _, _| Err(Unread::TooManyLines { limit: 7 });
    let refusal = prepare(source(text.as_bytes(), 1), &settings, too_many).err();
    assert_eq!(refusal, Some(Refusal::TooManyLines { limit: 7 }));
    let none: Read = |_, _, _| Err(Unread::NoTranscript);
    let refusal = prepare(source(text.as_bytes(), 1), &settings, none).err();
    assert_eq!(refusal, Some(Refusal::NameRedacted));
}

/// `facts` with so many files and directories.
fn many(mut facts: Facts, start: &str, files: usize, directories: usize) -> Result<Facts, Unread> {
    facts.directories = (0..directories).map(|at| format!("/w/{at}")).collect();
    facts.files = (0..files).map(|at| format!("{start}{at}")).collect();
    Ok(facts)
}

// REQ-CAPTURE-005, REQ-NFR-008: more places than are looked at are not known to be inside.
#[test]
fn too_many_places_are_not_looked_at() {
    let text = header("");
    let rules = rules(&[]);
    let settings = Settings {
        rules: &rules,
        limits: LIMITS,
        worktrees: &["/w".to_string()],
    };
    let cases: [(Read, _); 4] = [
        (
            |a, b, c| many(read(a, b, c)?, "/w/", 100_000, 1),
            Some(100_000),
        ),
        (|a, b, c| many(read(a, b, c)?, "/w/", 100_001, 1), None),
        (
            |a, b, c| many(read(a, b, c)?, "", 100, 1_000),
            Some(100_000),
        ),
        (|a, b, c| many(read(a, b, c)?, "", 101, 1_000), None),
    ];
    for (read, places) in cases {
        let prepared = prepare(source(text.as_bytes(), 1), &settings, read).unwrap();
        let expected = if places.is_some() {
            Scope::Repo
        } else {
            Scope::Mixed
        };
        assert_eq!(prepared.scope(), expected, "{places:?}");
        assert_eq!(prepared.files().len(), places.unwrap_or(0));
    }
}
