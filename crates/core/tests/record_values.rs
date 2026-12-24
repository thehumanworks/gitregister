//! The envelope, the session values, titles and errors of `register_core::record`, by example.

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE, TreeProblem};
use register_core::record::{
    Body, EnvelopeKey, Evidence, Forge, Link, LinkKind, Manifest, Parsed, Prompt, Provider, Record,
    RecordError, Scope, SessionBody, SessionEntry, SessionParts, Stats, StatsParts, Tombstone,
    TranscriptInfo, Void, derive_prompt, derive_title, parse,
};
use register_kernel::canonical;
use register_kernel::names::LEDGER_FORMAT;
use register_kernel::sha256::hex_digest;

const COMMIT: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
const MAX_INT: u64 = 9_007_199_254_740_991;

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

fn snapshot(digit: char) -> SnapshotId {
    SnapshotId::new(&digit.to_string().repeat(64)).unwrap()
}

fn counts() -> StatsParts {
    StatsParts {
        prompts: 1,
        responses: 2,
        tools: 3,
        redactions: 4,
        tokens: None,
    }
}

/// A session body with only what is required.
fn parts() -> SessionParts {
    SessionParts {
        session: key("codex:s1"),
        parent: None,
        provider: Provider::new("codex", None, None, None, None).unwrap(),
        started: None,
        ended: time(20),
        stats: Stats::new(counts()).unwrap(),
        transcript: TranscriptInfo::new(5, "codex-jsonl", HASH).unwrap(),
        replaces: vec![],
        scope: Scope::Mixed,
    }
}

fn body() -> SessionBody {
    SessionBody::new(parts()).unwrap()
}

// REQ-NFR-007, REQ-NFR-008
#[test]
fn the_envelope_is_checked_in_the_order_of_the_format() {
    let commit_key = Some(EnvelopeKey::Commit(CommitId::new(COMMIT).unwrap()));
    let session_key = Some(EnvelopeKey::Session(key("codex:s1")));
    let unknown = |t: &str, v, key: &Option<EnvelopeKey>| {
        Ok(Parsed::Unknown {
            t: t.to_string(),
            v,
            key: key.clone(),
        })
    };
    let cases = [
        ("[]", Err(RecordError::NotAnObject)),
        ("\"link\"", Err(RecordError::NotAnObject)),
        ("{}", Err(RecordError::MissingKey("t"))),
        ("{\"t\":1,\"v\":1}", Err(RecordError::WrongType("t"))),
        ("{\"t\":\"\",\"v\":1}", Err(RecordError::BadValue("t"))),
        ("{\"t\":\"a-b\"}", Err(RecordError::BadValue("t"))),
        ("{\"t\":\"note\"}", Err(RecordError::MissingKey("v"))),
        (
            "{\"t\":\"note\",\"v\":true}",
            Err(RecordError::WrongType("v")),
        ),
        ("{\"t\":\"note\",\"v\":0}", Err(RecordError::BadVersion)),
        ("{\"t\":\"link\",\"v\":0}", Err(RecordError::BadVersion)),
        // Nothing but the envelope of an unknown type is looked at.
        (
            "{\"commit\":7,\"t\":\"abcdefghijklmnop\",\"v\":1}",
            unknown("abcdefghijklmnop", 1, &None),
        ),
        (
            "{\"commit\":\"3f786850e387550fdab836ed7e6dc881de23001b\",\"session\":1,\"t\":\"link\",\"v\":2}",
            unknown("link", 2, &commit_key),
        ),
        (
            "{\"commit\":\"3f786850e387550fdab836ed7e6dc881de23001b\",\"t\":\"void\",\"v\":9007199254740991}",
            unknown("void", MAX_INT, &commit_key),
        ),
        (
            "{\"commit\":1,\"session\":\"codex:s1\",\"t\":\"session\",\"v\":2}",
            unknown("session", 2, &session_key),
        ),
        (
            "{\"session\":\"codex:s1\",\"t\":\"tombstone\",\"v\":2}",
            unknown("tombstone", 2, &session_key),
        ),
        (
            "{\"session\":\"codex:s1\",\"t\":\"void\",\"v\":2}",
            Err(RecordError::MissingKey("commit")),
        ),
        (
            "{\"commit\":1,\"t\":\"link\",\"v\":2}",
            Err(RecordError::WrongType("commit")),
        ),
        (
            "{\"session\":\"codex\",\"t\":\"session\",\"v\":2}",
            Err(RecordError::BadValue("session")),
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(parse(text.as_bytes()), expected, "{text}");
    }
    for text in ["", "{\"v\":1,\"t\":\"note\"}", "{\"t\":\"note\", \"v\":1}"] {
        let error = parse(text.as_bytes()).unwrap_err();
        assert!(matches!(error, RecordError::NotCanonical(_)), "{text}");
    }
}

fn leaf<'a>(path: &'a str, bytes: &'a [u8]) -> Leaf<'a> {
    Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    }
}

// REQ-NFR-007, REQ-LEDGER-003: FORMATS section 3.0 keeps the word `format` from the classes, and not from the types.
#[test]
fn a_record_of_a_type_named_format_is_kept_but_not_in_a_class_of_that_name() {
    let record = b"{\"t\":\"format\",\"v\":1}";
    let unknown = Parsed::Unknown {
        t: "format".to_string(),
        v: 1,
        key: None,
    };
    assert_eq!(parse(record), Ok(unknown));

    let id = hex_digest(record);
    for key in [COMMIT, HASH] {
        let path = |class: &str| format!("{class}/{}/{key}/{id}", &key[..2]);
        let own = path("formats");
        let ledger = Ledger::read([leaf("format", LEDGER_FORMAT), leaf(&own, record)]).unwrap();
        assert_eq!(ledger.unknown_format(), 1);
        let kept = ledger.files().any(|file| file == (&*own, &record[..]));
        assert!(kept, "{own}");

        let other = path("format");
        let error = Ledger::read([leaf("format", LEDGER_FORMAT), leaf(&other, record)]);
        let error = error.unwrap_err();
        assert_eq!((error.path, error.problem), (other, TreeProblem::Shape));
    }
}

// REQ-NFR-006: the title and the prompt are text of the transcript, and the canonical bytes hold them. The store gets it,
// and no message.
#[test]
fn the_debug_text_of_a_manifest_shows_no_title_and_no_prompt() {
    let prompt = Prompt::new("sentinel words".to_string(), 14);
    let title = Some("sentinel".to_string());
    let manifest = Manifest::with_prompt(body(), title, prompt.ok()).unwrap();
    let shown = format!("{manifest:?}");
    assert!(!shown.contains("sentinel"), "{shown}");
    let bytes = format!("{:?}", manifest.encode());
    assert!(!shown.contains(&bytes), "{shown}");
    let (length, entry) = (manifest.encode().len(), manifest.entry());
    assert_eq!(
        shown,
        format!(
            "Manifest {{ title: Some(8), prompt: Some(Prompt {{ start: 14, bytes: 14 }}), bytes: {length}, entry: {entry:?} }}"
        )
    );
}

// REQ-NFR-007, REQ-NFR-008
#[test]
fn a_manifest_of_another_type_or_version_is_refused() {
    let good = Manifest::new(body(), None).unwrap();
    let text = str::from_utf8(good.encode()).unwrap();
    let parse_with = |from: &str, to: &str| {
        assert!(text.contains(from), "{from}");
        Manifest::parse(text.replace(from, to).as_bytes())
    };
    assert_eq!(parse_with("\"v\":1", "\"v\":1"), Ok(good.clone()));
    assert_eq!(
        parse_with("\"v\":1", "\"v\":0"),
        Err(RecordError::BadVersion)
    );
    assert_eq!(
        parse_with("\"v\":1", "\"v\":2"),
        Err(RecordError::NewerVersion)
    );
    // A newer version may have other keys, and still is a newer version.
    assert_eq!(
        parse_with("\"v\":1", "\"v\":2,\"w\":1"),
        Err(RecordError::NewerVersion)
    );
    assert_eq!(
        parse_with("\"t\":\"snapshot\"", "\"t\":\"note\""),
        Err(RecordError::UnknownType)
    );
    assert_eq!(
        parse_with("\"t\":\"snapshot\",", ""),
        Err(RecordError::MissingKey("t"))
    );
    assert_eq!(Manifest::parse(b"1"), Err(RecordError::NotAnObject));
    assert!(matches!(
        Manifest::parse(b" "),
        Err(RecordError::NotCanonical(_))
    ));
}

// REQ-NFR-008
#[test]
fn the_parts_of_a_session_record_are_checked_too() {
    let entry = SessionEntry::new(snapshot('a'), body()).unwrap();
    let record = Record::new(Body::Session(entry)).unwrap();
    let text = str::from_utf8(record.encode()).unwrap();
    let cases = [
        ("\"kind\":\"codex\"", "", RecordError::MissingKey("kind")),
        (
            "{\"kind\":\"codex\"}",
            "\"codex\"",
            RecordError::WrongType("provider"),
        ),
        (
            "\"kind\":\"codex\"",
            "\"kind\":\"codex\",\"note\":1",
            RecordError::UnknownKey,
        ),
        (
            "\"kind\":\"codex\"",
            "\"kind\":\"Codex\"",
            RecordError::BadValue("kind"),
        ),
        (
            "\"tools\":3",
            "\"tools\":\"3\"",
            RecordError::WrongType("tools"),
        ),
        (",\"tools\":3", "", RecordError::MissingKey("tools")),
        ("\"bytes\":5,", "", RecordError::MissingKey("bytes")),
        (
            "\"bytes\":5",
            "\"bytes\":5,\"extra\":1",
            RecordError::UnknownKey,
        ),
        (
            "codex-jsonl",
            "codex_jsonl",
            RecordError::BadValue("format"),
        ),
        (
            "\"replaces\":[]",
            "\"replaces\":1",
            RecordError::WrongType("replaces"),
        ),
        (
            "\"replaces\":[]",
            "\"replaces\":[1]",
            RecordError::WrongType("replaces"),
        ),
        (
            "\"replaces\":[]",
            "\"replaces\":[\"a\"]",
            RecordError::BadValue("replaces"),
        ),
        (
            "\"ended\":20",
            "\"ended\":100000000000",
            RecordError::BadValue("ended"),
        ),
    ];
    for (from, to, expected) in cases {
        assert!(text.contains(from), "{from}");
        let changed = text.replace(from, to);
        assert_eq!(parse(changed.as_bytes()), Err(expected), "{changed}");
    }
}

// REQ-STORE-006, REQ-LEDGER-001
#[test]
fn records_give_back_what_they_were_made_of() {
    let commit = CommitId::new(COMMIT).unwrap();
    let void = Void::new(commit.clone(), key("codex:s1"), time(7));
    assert_eq!(void.commit(), &commit);
    assert_eq!(void.session(), &key("codex:s1"));
    assert_eq!(void.at(), time(7));

    for target in [None, Some(snapshot('a'))] {
        let tombstone = Tombstone::new(key("codex:s1"), target.clone(), time(8));
        assert_eq!(tombstone.session(), &key("codex:s1"));
        assert_eq!(tombstone.snapshot(), target.as_ref());
        assert_eq!(tombstone.at(), time(8));
    }

    let provider = Provider::new("codex", Some("a"), Some("c"), Some("m"), Some("1")).unwrap();
    assert_eq!(provider.kind(), "codex");
    assert_eq!(provider.agent(), Some("a"));
    assert_eq!(provider.client(), Some("c"));
    assert_eq!(provider.model(), Some("m"));
    assert_eq!(provider.version(), Some("1"));

    let session = SessionBody::new(SessionParts {
        parent: Some(key("codex:s0")),
        provider: provider.clone(),
        started: Some(time(10)),
        stats: Stats::new(StatsParts {
            prompts: 11,
            responses: 12,
            tools: 13,
            redactions: 14,
            tokens: Some(15),
        })
        .unwrap(),
        replaces: vec![snapshot('c'), snapshot('b'), snapshot('c')],
        ..parts()
    })
    .unwrap();
    assert_eq!(session.session(), &key("codex:s1"));
    assert_eq!(session.parent(), Some(&key("codex:s0")));
    assert_eq!(body().parent(), None);
    assert_eq!(session.provider(), &provider);
    assert_eq!(session.started(), Some(time(10)));
    assert_eq!(session.ended(), time(20));
    assert_eq!(session.stats().prompts(), 11);
    assert_eq!(session.stats().responses(), 12);
    assert_eq!(session.stats().tools(), 13);
    assert_eq!(session.stats().redactions(), 14);
    assert_eq!(session.stats().tokens(), Some(15));
    assert_eq!(session.transcript().bytes(), 5);
    assert_eq!(session.transcript().format(), "codex-jsonl");
    assert_eq!(session.transcript().sha256(), HASH);
    assert_eq!(session.replaces(), [snapshot('b'), snapshot('c')]);
    assert_eq!(session.scope(), Scope::Mixed);
    assert_eq!(session.scope().as_str(), "mixed");

    let manifest = Manifest::new(session.clone(), Some("Hello".to_string())).unwrap();
    assert_eq!(manifest.body(), &session);
    assert_eq!(manifest.title(), Some("Hello"));
    assert_eq!(manifest.entry().body(), &session);
    assert_eq!(manifest.entry().snapshot(), manifest.snapshot_id());
}

// REQ-NFR-008
#[test]
fn a_session_body_keeps_the_rules_that_join_its_parts() {
    let with = |change: fn(&mut SessionParts)| {
        let mut parts = parts();
        change(&mut parts);
        SessionBody::new(parts).err()
    };
    assert_eq!(with(|_| {}), None);
    assert_eq!(with(|parts| parts.started = Some(time(20))), None);
    assert_eq!(
        with(|parts| parts.started = Some(time(21))),
        Some(RecordError::Rule("started must not be after ended"))
    );
    assert_eq!(
        with(|parts| parts.session = key("claude-code:s1")),
        Some(RecordError::Rule(
            "the provider kind must be that of the session key"
        ))
    );
    assert_eq!(with(|parts| parts.parent = Some(key("codex:S1"))), None);
    assert_eq!(
        with(|parts| parts.parent = Some(key("codex:s1"))),
        Some(RecordError::Rule("a session must not be its own parent"))
    );
    // Also when it has the same native ID.
    for other in ["claude-code:s0", "claude-code:s1"] {
        let parent = Some(key(other));
        assert_eq!(
            SessionBody::new(SessionParts { parent, ..parts() }),
            Err(RecordError::Rule(
                "the parent must be a session of the same provider"
            ))
        );
    }

    let ids = |count: u32| {
        (0..count)
            .map(|n| SnapshotId::new(&format!("{n:064x}")).unwrap())
            .collect::<Vec<_>>()
    };
    let with_ids = |replaces| {
        SessionBody::new(SessionParts {
            replaces,
            ..parts()
        })
    };
    assert!(with_ids(ids(16)).is_ok());
    assert!(with_ids([ids(16), ids(16)].concat()).is_ok());
    assert_eq!(
        with_ids(ids(17)),
        Err(RecordError::Rule("replaces holds at most 16 IDs"))
    );

    let replacing = with_ids(ids(3)).unwrap();
    assert!(SessionEntry::new(ids(4)[3].clone(), replacing.clone()).is_ok());
    assert_eq!(
        SessionEntry::new(ids(3)[1].clone(), replacing),
        Err(RecordError::Rule("a snapshot must not replace itself"))
    );
}

// REQ-NFR-008
#[test]
fn numbers_and_names_have_the_limits_of_the_format() {
    assert!(
        Stats::new(StatsParts {
            prompts: MAX_INT,
            responses: MAX_INT,
            tools: MAX_INT,
            redactions: MAX_INT,
            tokens: Some(MAX_INT)
        })
        .is_ok()
    );
    let over = MAX_INT + 1;
    let cases = [
        (
            StatsParts {
                prompts: over,
                ..counts()
            },
            "prompts",
        ),
        (
            StatsParts {
                responses: over,
                ..counts()
            },
            "responses",
        ),
        (
            StatsParts {
                tools: over,
                ..counts()
            },
            "tools",
        ),
        (
            StatsParts {
                redactions: over,
                ..counts()
            },
            "redactions",
        ),
        (
            StatsParts {
                tokens: Some(over),
                ..counts()
            },
            "tokens",
        ),
    ];
    for (parts, name) in cases {
        assert_eq!(Stats::new(parts), Err(RecordError::BadValue(name)));
    }

    assert!(TranscriptInfo::new(MAX_INT, "codex-jsonl", HASH).is_ok());
    assert_eq!(
        TranscriptInfo::new(over, "codex-jsonl", HASH),
        Err(RecordError::BadValue("bytes"))
    );
    assert_eq!(
        TranscriptInfo::new(0, "codex-jsonl", &HASH[1..]),
        Err(RecordError::BadValue("sha256"))
    );
    let long = "f".repeat(33);
    let formats = [
        ("a", true),
        ("-9z", true),
        (&long[..32], true),
        (long.as_str(), false),
        ("", false),
        ("A", false),
        ("a_b", false),
        ("a.b", false),
        ("\u{e9}", false),
    ];
    for (format, is_ok) in formats {
        let info = TranscriptInfo::new(0, format, HASH);
        assert_eq!(info.is_ok(), is_ok, "{format:?}");
    }
}

// REQ-PRIV-005
#[test]
fn provider_fields_are_identifiers() {
    let long = "x".repeat(65);
    let cases = [
        ("a", true),
        ("9", true),
        ("Az09._:@+-", true),
        (&long[..64], true),
        (long.as_str(), false),
        ("", false),
        (".a", false),
        ("-a", false),
        ("a b", false),
        ("a/b", false),
        ("a\nb", false),
        ("\u{e9}", false),
        ("a\u{e9}", false),
    ];
    for (text, is_ok) in cases {
        let some = Some(text);
        let fields = [
            ("agent", Provider::new("codex", some, None, None, None)),
            ("client", Provider::new("codex", None, some, None, None)),
            ("model", Provider::new("codex", None, None, some, None)),
            ("version", Provider::new("codex", None, None, None, some)),
        ];
        for (name, provider) in fields {
            let expected = (!is_ok).then_some(RecordError::BadValue(name));
            assert_eq!(provider.err(), expected, "{name} {text:?}");
        }
    }
    assert_eq!(
        Provider::new("Codex", None, None, None, None),
        Err(RecordError::BadValue("kind"))
    );
}

// REQ-PRIV-005
#[test]
fn clean_makes_an_identifier_or_nothing() {
    let long = "x".repeat(65);
    let cases = [
        ("Claude Code", Some("Claude-Code")),
        ("gpt-6.3", Some("gpt-6.3")),
        ("models/org/m-1", Some("models-org-m-1")),
        ("a\u{e9}\u{1f980}b\n", Some("a--b-")),
        ("Az09._:@+-", Some("Az09._:@+-")),
        (&long[..64], Some(&long[..64])),
        (long.as_str(), None),
        ("", None),
        (".hidden", None),
        ("/usr/bin/agent", None),
        (" agent", None),
    ];
    for (text, expected) in cases {
        assert_eq!(Provider::clean(text).as_deref(), expected, "{text:?}");
    }
}

// REQ-NFR-008
#[test]
fn a_title_is_one_line_of_1_to_200_bytes() {
    let max = "x".repeat(200);
    let over = "x".repeat(201);
    let cases = [
        ("x", true),
        ("a  b", true),
        ("\u{e9} \"quoted\" \\ \u{1f980}", true),
        (max.as_str(), true),
        (over.as_str(), false),
        ("", false),
        (" x", false),
        ("x ", false),
        ("a\nb", false),
        ("a\u{1f}b", false),
        ("a\u{7f}b", false),
        ("a\0b", false),
    ];
    for (title, is_ok) in cases {
        let manifest = Manifest::new(body(), Some(title.to_string()));
        let expected = (!is_ok).then_some(RecordError::BadValue("title"));
        assert_eq!(manifest.err(), expected, "{title:?}");
    }
    assert_eq!(Manifest::new(body(), None).unwrap().title(), None);
}

// REQ-QUERY-001
#[test]
fn a_title_is_derived_from_the_first_prompt() {
    let x = |count| "x".repeat(count);
    let cases = [
        ("Add a button".to_string(), Some("Add a button".to_string())),
        ("a\tb\r\nc\n".to_string(), Some("a b c".to_string())),
        ("  a   b  ".to_string(), Some("a b".to_string())),
        (
            "a\0b\u{7f}c\u{1b}[1m".to_string(),
            Some("a b c [1m".to_string()),
        ),
        (
            "a \u{a0}\u{2003}\u{2028} b".to_string(),
            Some("a b".to_string()),
        ),
        (String::new(), None),
        (" \t\n\u{0}\u{3000}".to_string(), None),
        (x(200), Some(x(200))),
        (x(201), Some(x(200))),
        // The cut would split the two bytes of U+00E9, or the four of U+1F980.
        (x(199) + "\u{e9}", Some(x(199))),
        (x(198) + "\u{e9}z", Some(x(198) + "\u{e9}")),
        (x(197) + "\u{1f980}", Some(x(197))),
        // The cut leaves a space at the end.
        (x(199) + " yz", Some(x(199))),
        // White space is joined before the cut, not after it.
        (
            "a".to_string() + &" ".repeat(300) + "b",
            Some("a b".to_string()),
        ),
    ];
    for (prompt, expected) in cases {
        assert_eq!(derive_title(&prompt), expected, "{prompt:?}");
    }
}

// REQ-QUERY-001
#[test]
fn exactly_the_listed_characters_separate_the_words_of_a_title() {
    // The two lists of FORMATS section 4, as it writes them. Not from `char`: its answers can change with
    // the Unicode version of the standard library, and the format does not.
    let control = [(0x00, 0x1f), (0x7f, 0x9f)];
    let whitespace = [
        (0x09, 0x0d),
        (0x20, 0x20),
        (0x85, 0x85),
        (0xa0, 0xa0),
        (0x1680, 0x1680),
        (0x2000, 0x200a),
        (0x2028, 0x2028),
        (0x2029, 0x2029),
        (0x202f, 0x202f),
        (0x205f, 0x205f),
        (0x3000, 0x3000),
    ];
    let mut separators = 0;
    for c in '\0'..=char::MAX {
        let is_listed = control
            .iter()
            .chain(&whitespace)
            .any(|&(first, last)| (first..=last).contains(&u32::from(c)));
        let title = |text: String| derive_title(&text);
        let code = u32::from(c);
        if is_listed {
            separators += 1;
            assert_eq!(
                title(format!("a{c}b")).as_deref(),
                Some("a b"),
                "U+{code:04X}"
            );
            assert_eq!(
                title(format!("{c}a{c}")).as_deref(),
                Some("a"),
                "U+{code:04X}"
            );
            assert_eq!(title(c.to_string()), None, "U+{code:04X}");
        } else {
            for text in [format!("a{c}b"), format!("{c}a{c}"), c.to_string()] {
                assert_eq!(title(text.clone()), Some(text), "U+{code:04X}");
            }
        }
    }
    // 65 control characters, and 19 of whitespace that are not control characters too.
    assert_eq!(separators, 65 + 19);
}

// REQ-NFR-008: FORMATS section 4, what makes the prompt of a manifest valid.
#[test]
fn a_prompt_is_a_start_and_the_length_of_the_whole() {
    let x = |count| "x".repeat(count);
    let start = Some(RecordError::BadValue("start"));
    let bytes = Some(RecordError::BadValue("bytes"));
    let cases = [
        (x(1), 1, None),
        ("a  b\n\n  c \u{200b}\u{1f980}".to_string(), 17, None),
        (x(1024), 1024, None),
        (x(1024), 1025, None),
        (x(1023), 1023, None),
        // The cut can fall behind any amount of whitespace.
        (x(1), 1025, None),
        (x(1), MAX_INT, None),
        (x(1), MAX_INT + 1, bytes.clone()),
        (x(1025), 1025, start.clone()),
        (x(1025), 1026, start.clone()),
        (String::new(), 0, start.clone()),
        (String::new(), 1025, start.clone()),
        (x(2), 1, bytes.clone()),
        (x(2), 0, bytes.clone()),
        (x(2), 3, bytes.clone()),
        (x(2), 1024, bytes.clone()),
        (x(1024), 1023, bytes),
        ("\nx".to_string(), 2, start.clone()),
        ("x\n".to_string(), 2, start.clone()),
        ("x\n".to_string(), 1025, start),
    ];
    for (text, length, expected) in cases {
        let error = Prompt::new(text.clone(), length).err();
        assert_eq!(error, expected, "{text:?} {length}");
    }
}

// REQ-QUERY-001: a carriage return goes only when it stands directly before a line feed, and the length is that of the
// text after that.
#[test]
fn a_carriage_return_before_a_line_feed_is_left_out() {
    let whole = format!("{}\r\n\r\n{}", "x".repeat(1020), "y".repeat(10));
    let start = format!("{}\n\nyy", "x".repeat(1020));
    for (text, start, bytes) in [
        ("a\r\nb", "a\nb", 3),
        ("a\r\r\nb", "a \nb", 4),
        ("a\n\rb", "a\n b", 4),
        ("a\r\tb\r", "a  b", 4),
        (whole.as_str(), start.as_str(), 1032),
    ] {
        let prompt = derive_prompt(text).unwrap();
        assert_eq!((prompt.start(), prompt.bytes()), (start, bytes), "{text:?}");
    }
}

// REQ-QUERY-001, REQ-NFR-008: the lists of FORMATS section 4 as it writes them, for each character there is. Not from
// `char`, whose answers can change with the Unicode version of the standard library.
#[test]
fn exactly_the_listed_characters_are_changed_and_trimmed_in_a_prompt() {
    let derived = |text: &str| {
        let prompt = derive_prompt(text)?;
        assert_eq!(prompt.bytes(), prompt.start().len() as u64, "{text:?}");
        Some(prompt.start().to_string())
    };
    let (mut controls, mut spaces) = (0, 0);
    for c in '\0'..=char::MAX {
        let code = u32::from(c);
        let is_control = matches!(code, 0x00..=0x1f | 0x7f..=0x9f) && c != '\n';
        let is_space = matches!(
            code,
            0x09..=0x0d | 0x20 | 0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a
                | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000
        );
        controls += u32::from(is_control);
        spaces += u32::from(is_space && !is_control);
        let within = if is_control { ' ' } else { c };
        let (inside, around) = (format!("a{c}b"), format!("{c}a{c}"));
        assert_eq!(
            derived(&inside),
            Some(format!("a{within}b")),
            "U+{code:04X}"
        );
        let is_valid = Prompt::new(inside.clone(), inside.len() as u64).is_ok();
        assert_eq!(is_valid, !is_control, "U+{code:04X}");
        let is_trimmed = is_control || is_space;
        let expected = if is_trimmed { "a" } else { &around };
        assert_eq!(derived(&around).as_deref(), Some(expected), "U+{code:04X}");
        let expected = (!is_trimmed).then(|| c.to_string());
        assert_eq!(derived(&c.to_string()), expected, "U+{code:04X}");
        for at_an_end in [format!("a{c}"), format!("{c}a")] {
            let is_valid = Prompt::new(at_an_end.clone(), at_an_end.len() as u64).is_ok();
            assert_eq!(is_valid, !is_trimmed, "U+{code:04X}");
        }
    }
    // 64 control characters without the line feed, and 19 of whitespace beside it.
    assert_eq!((controls, spaces), (64, 20));
}

// REQ-STORE-006, REQ-NFR-008: values that the types accept always have canonical bytes, an ID and a path, so there is no
// error for a record that cannot be encoded.
#[test]
fn the_largest_values_of_every_kind_have_a_canonical_form() {
    // The longest provider kind and session key, the longest names, and the characters that take the most bytes.
    let kind = "p".repeat(32);
    let session = key(&format!("{kind}:{}", "s".repeat(128)));
    let field = "f".repeat(64);
    let field = Some(field.as_str());
    let ids = |prefix: char| (0..16).map(move |n| format!("{prefix}{n:063x}"));
    let commit = |digit: &str| CommitId::new(&digit.repeat(64)).unwrap();
    let last = time(99_999_999_999);
    let body = SessionBody::new(SessionParts {
        session: session.clone(),
        parent: Some(key(&format!("{kind}:{}", "t".repeat(128)))),
        provider: Provider::new(&kind, field, field, field, field).unwrap(),
        started: Some(last),
        ended: last,
        stats: Stats::new(StatsParts {
            prompts: MAX_INT,
            responses: MAX_INT,
            tools: MAX_INT,
            redactions: MAX_INT,
            tokens: Some(MAX_INT),
        })
        .unwrap(),
        transcript: TranscriptInfo::new(MAX_INT, &"f".repeat(32), HASH).unwrap(),
        replaces: ids('a').map(|id| SnapshotId::new(&id).unwrap()).collect(),
        scope: Scope::Mixed,
    })
    .unwrap();
    for title in ["\\".repeat(200), "\"".repeat(200), "\u{1f980}".repeat(50)] {
        let manifest = Manifest::new(body.clone(), Some(title)).unwrap();
        assert_eq!(Manifest::parse(manifest.encode()), Ok(manifest));
    }
    for start in ["\\", "\"", "\u{1f980}"] {
        let start = start.repeat(1024 / start.len());
        let prompt = Prompt::new(start.clone(), MAX_INT).unwrap();
        let title = Some("\\".repeat(200));
        let manifest = Manifest::with_prompt(body.clone(), title, Some(prompt)).unwrap();
        assert_eq!(Manifest::parse(manifest.encode()), Ok(manifest));
    }

    let after: Vec<RecordId> = ids('b').map(|id| RecordId::new(&id).unwrap()).collect();
    let evidence = vec![
        Evidence::Env(kind.clone()),
        Evidence::Files(99_999),
        Evidence::ToolCommit,
    ];
    let forge = vec![Evidence::Forge(Forge::GitLab, MAX_INT)];
    let link = |kind, origin, evidence, after| {
        let (commit, session) = (commit("a"), session.clone());
        Body::Link(Link::new(commit, session, kind, evidence, origin, after, last).unwrap())
    };
    let bodies = [
        link(LinkKind::Agent, None, evidence, vec![]),
        link(LinkKind::Derived, Some(commit("b")), forge, vec![]),
        link(LinkKind::Manual, None, vec![], after),
        Body::Void(Void::new(commit("a"), session.clone(), last)),
        Body::Session(SessionEntry::new(snapshot('f'), body).unwrap()),
        Body::Tombstone(Tombstone::new(session.clone(), Some(snapshot('f')), last)),
    ];
    for body in bodies {
        let record = Record::new(body).unwrap();
        assert!(record.path().ends_with(record.id().as_str()));
        assert_eq!(parse(record.encode()), Ok(Parsed::Known(record)));
    }
}

// REQ-NFR-008
#[test]
fn errors_say_what_is_wrong_and_hold_no_content() {
    let not_canonical = canonical::decode(b"{").unwrap_err();
    let cases = [
        (
            RecordError::NotCanonical(not_canonical.clone()),
            not_canonical.to_string(),
        ),
        (RecordError::NotAnObject, "not an object".to_string()),
        (RecordError::MissingKey("at"), "`at` is missing".to_string()),
        (RecordError::UnknownKey, "unknown key".to_string()),
        (
            RecordError::WrongType("at"),
            "`at` has the wrong type".to_string(),
        ),
        (RecordError::BadValue("at"), "`at` has a value".to_string()),
        (RecordError::UnknownType, "unknown type".to_string()),
        (RecordError::BadVersion, "version 0".to_string()),
        (RecordError::NewerVersion, "update gitregister".to_string()),
        (RecordError::Rule("the rule"), "the rule".to_string()),
    ];
    for (error, part) in cases {
        let message = error.to_string();
        assert!(message.contains(&part), "{error:?}: {message}");
    }
    let secret = "{\"hunter2\":\"hunter2\",\"t\":\"void\",\"v\":1}";
    let error = parse(secret.as_bytes()).unwrap_err();
    assert!(!format!("{error} {error:?}").contains("hunter2"));
}
