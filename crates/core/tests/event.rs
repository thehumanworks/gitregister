//! The event files of FORMATS section 6, by example: their bytes, what a reader refuses, and their names.

use std::collections::BTreeMap;

use register_core::event::{
    AbsolutePath, Body, Commit, Event, EventError, EventName, Pairs, Parsed, Phase, Pushed,
    RemoteName, Rewrite, Session, is_local_type, parse, rewrites,
};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::marker::Markers;
use register_core::record;

const OLD: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const NEW: &str = "89e6c98d92887913cadf06b2adb97f26cde4849b";

const COMMIT: &str = r#"{"at":1766430000,"commit":"3f786850e387550fdab836ed7e6dc881de23001b","markers":[{"provider":"claude-code","session":"5f0c2a9e-7b1d"},{"provider":"codex"}],"t":"commit","v":1,"worktree":"/home/ana/w \"1\""}"#;
const REWRITE: &str = r#"{"at":1766430000,"how":"rebase","pairs":[["3f786850e387550fdab836ed7e6dc881de23001b","89e6c98d92887913cadf06b2adb97f26cde4849b"]],"t":"rewrite","v":1,"worktree":"/w"}"#;
const SESSION: &str = r#"{"at":1766430000,"cwd":"/w/sub","native":"5f0c2a9e-7b1d","phase":"stop","provider":"claude-code","t":"session","transcript":"/home/ana/t.jsonl","v":1}"#;
const PUSHED: &str = r#"{"at":1766430000,"remote":"origin","t":"pushed","v":1}"#;

fn at() -> Time {
    Time::new(1_766_430_000).unwrap()
}

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

fn path(text: &str) -> AbsolutePath {
    AbsolutePath::new(text).unwrap()
}

/// The event of each constant above, built from its parts.
fn examples() -> [(&'static str, Body); 4] {
    let named = Some("5f0c2a9e-7b1d".to_string());
    let markers = BTreeMap::from([("codex".into(), None), ("claude-code".into(), named)]);
    let commit_event = Commit {
        at: at(),
        commit: commit(OLD),
        worktree: path("/home/ana/w \"1\""),
        markers: Markers::new(markers).unwrap(),
    };
    let rewrite = Rewrite {
        at: at(),
        worktree: path("/w"),
        how: record::Rewrite::Rebase,
        pairs: Pairs::new(vec![(commit(OLD), commit(NEW))]).unwrap(),
    };
    let session = Session {
        at: at(),
        session: SessionKey::new("claude-code:5f0c2a9e-7b1d").unwrap(),
        phase: Phase::Stop,
        transcript: path("/home/ana/t.jsonl"),
        cwd: path("/w/sub"),
        also: Vec::new(),
        is_outside: false,
    };
    let pushed = Pushed {
        updates: None,
        pusher: None,
        at: at(),
        remote: RemoteName::new("origin").unwrap(),
    };
    [
        (COMMIT, Body::Commit(commit_event)),
        (REWRITE, Body::Rewrite(rewrite)),
        (SESSION, Body::Session(session)),
        (PUSHED, Body::Pushed(pushed)),
    ]
}

// REQ-CAPTURE-009
#[test]
fn each_event_has_the_bytes_of_the_format_and_is_read_back() {
    for (text, body) in examples() {
        let event = Event::new(body.clone()).unwrap();
        assert_eq!(std::str::from_utf8(event.encode()).unwrap(), text);
        assert_eq!(event.body(), &body);
        assert_eq!(parse(text.as_bytes()), Ok(Parsed::Known(event)));
    }
}

// REQ-CAPTURE-009
#[test]
fn every_word_of_the_closed_sets_is_read() {
    for (word, how) in [
        ("amend", record::Rewrite::Amend),
        ("rebase", record::Rewrite::Rebase),
    ] {
        let text = REWRITE.replace("rebase", word);
        let Ok(Parsed::Known(event)) = parse(text.as_bytes()) else {
            panic!("{word}");
        };
        assert!(matches!(event.body(), Body::Rewrite(rewrite) if rewrite.how == how));
        assert_eq!(event.encode(), text.as_bytes());
    }
    for (word, phase) in [
        ("start", Phase::Start),
        ("stop", Phase::Stop),
        ("end", Phase::End),
    ] {
        let text = SESSION.replace("stop", word);
        let Ok(Parsed::Known(event)) = parse(text.as_bytes()) else {
            panic!("{word}");
        };
        assert!(matches!(event.body(), Body::Session(session) if session.phase == phase));
        assert_eq!(event.encode(), text.as_bytes());
    }
}

/// `text` with its one `from` as `to`.
fn with(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
    text.replace(from, to)
}

// REQ-CAPTURE-009, REQ-NFR-008: each case is a good event with one thing changed.
#[test]
fn a_reader_refuses_what_the_format_does_not_allow() {
    use EventError::{BadField, NotExact};
    let sha = format!("\"{OLD}\"");
    let pair = format!("[\"{OLD}\",\"{NEW}\"]");
    let (one, three) = (format!("[{sha}]"), format!("[{sha},{sha},{sha}]"));
    let (bad_new, bad_old) = (format!("[{sha},\"x\"]"), format!("[\"x\",{sha}]"));
    let markers = r#"[{"provider":"claude-code","session":"5f0c2a9e-7b1d"},{"provider":"codex"}]"#;
    let at = "\"at\":1766430000";
    #[rustfmt::skip]
    let cases: Vec<(&str, &str, &str, EventError)> = vec![
        // The envelope.
        (PUSHED, r#""t":"pushed","#, "", BadField("t")),
        (PUSHED, r#""t":"pushed""#, r#""t":1"#, BadField("t")),
        (PUSHED, r#""t":"pushed""#, r#""t":"Pushed""#, BadField("t")),
        (PUSHED, r#""t":"pushed""#, r#""t":"""#, BadField("t")),
        (PUSHED, r#""t":"pushed""#, r#""t":"Pushed 2""#, BadField("t")),
        (PUSHED, ",\"v\":1", "", BadField("v")),
        (PUSHED, r#""v":1"#, r#""v":0"#, BadField("v")),
        (PUSHED, r#""v":1"#, r#""v":"1""#, BadField("v")),
        // The time, in every type.
        (COMMIT, at, r#""at":100000000000"#, BadField("at")),
        (REWRITE, at, r#""at":100000000000"#, BadField("at")),
        (SESSION, at, r#""at":100000000000"#, BadField("at")),
        (PUSHED, at, r#""at":100000000000"#, BadField("at")),
        (PUSHED, at, r#""at":"1766430000""#, BadField("at")),
        (PUSHED, r#""at":1766430000,"#, "", BadField("at")),
        // `commit`.
        (COMMIT, &sha, "\"3f78\"", BadField("commit")),
        (COMMIT, &sha, "1", BadField("commit")),
        (COMMIT, "\"/home/ana", "\"home/ana", BadField("worktree")),
        (COMMIT, markers, "{}", BadField("markers")),
        (COMMIT, markers, r#"["codex"]"#, BadField("markers")),
        (COMMIT, markers, "[{}]", BadField("markers")),
        (COMMIT, markers, r#"[{"provider":"Codex"}]"#, BadField("markers")),
        (COMMIT, markers, r#"[{"provider":"codex","session":"a b"}]"#, BadField("markers")),
        (COMMIT, markers, r#"[{"provider":"codex","session":1}]"#, BadField("markers")),
        (COMMIT, markers, r#"[{"provider":"codex","x":1}]"#, NotExact),
        (COMMIT, markers, r#"[{"provider":"codex"},{"provider":"claude-code"}]"#, NotExact),
        (COMMIT, markers, r#"[{"provider":"codex"},{"provider":"codex"}]"#, NotExact),
        (COMMIT, r#""t":"#, r#""note":"x","t":"#, NotExact),
        // `rewrite`.
        (REWRITE, "\"rebase\"", "\"squash\"", BadField("how")),
        (REWRITE, &pair, "", BadField("pairs")),
        (REWRITE, &pair, &sha, BadField("pairs")),
        (REWRITE, &pair, &one, BadField("pairs")),
        (REWRITE, &pair, &three, BadField("pairs")),
        (REWRITE, &pair, &bad_new, BadField("pairs")),
        (REWRITE, &pair, &bad_old, BadField("pairs")),
        (REWRITE, "\"/w\"", "\"w\"", BadField("worktree")),
        // `session`.
        (SESSION, "\"claude-code\"", "\"claude:code\"", BadField("provider")),
        (SESSION, "\"claude-code\"", "\"\"", BadField("provider")),
        (SESSION, "\"5f0c2a9e-7b1d\"", "\"a:b\"", BadField("native")),
        (SESSION, "\"5f0c2a9e-7b1d\"", "\"\"", BadField("native")),
        (SESSION, "\"stop\"", "\"pause\"", BadField("phase")),
        (SESSION, "\"/home/ana/t.jsonl\"", "\"t.jsonl\"", BadField("transcript")),
        (SESSION, "\"/w/sub\"", "\"sub\"", BadField("cwd")),
        (SESSION, r#""cwd":"/w/sub","#, "", BadField("cwd")),
        // `pushed`: a push to an address has no remote name, and the address can hold a password.
        (PUSHED, "\"origin\"", "\"https://ana:pw@host/r\"", BadField("remote")),
    ];
    for (text, from, to, expected) in cases {
        let text = with(text, from, to);
        assert_eq!(parse(text.as_bytes()), Err(expected), "{text}");
    }
    for text in ["[]", "1", "\"commit\""] {
        assert_eq!(parse(text.as_bytes()), Err(BadField("t")), "{text}");
    }
    let unsorted = br#"{"t":"pushed","at":1766430000,"remote":"origin","v":1}"#;
    for text in [&b""[..], b"{", b"\xff", &PUSHED.as_bytes()[1..], unsorted] {
        let error = parse(text);
        assert!(matches!(error, Err(EventError::NotCanonical(_))));
    }
}

// REQ-CAPTURE-004, REQ-NFR-007: FORMATS section 6, the key is there only when it is true, so an event without it is the one
// that older versions write.
#[test]
fn a_session_event_can_say_that_there_was_a_place_outside() {
    let text = with(SESSION, "\"phase\"", "\"outside\":true,\"phase\"");
    let Ok(Parsed::Known(event)) = parse(text.as_bytes()) else {
        panic!("{text}");
    };
    let Body::Session(session) = event.body() else {
        panic!("{event:?}");
    };
    assert!(session.is_outside);
    let inside = Session {
        is_outside: false,
        ..session.clone()
    };
    let inside = Event::new(Body::Session(inside)).unwrap();
    assert_eq!(inside.encode(), SESSION.as_bytes());
    for value in ["false", "1", "\"true\"", "[true]"] {
        let text = text.replace("\"outside\":true", &format!("\"outside\":{value}"));
        let expected = Err(EventError::BadField("outside"));
        assert_eq!(parse(text.as_bytes()), expected, "{text}");
    }
}

// REQ-NFR-007: whatever else is in it, such a file is from a newer program and not damaged.
#[test]
fn a_newer_version_and_an_unknown_type_are_told_from_damage() {
    let next = [COMMIT, REWRITE, SESSION, PUSHED].map(|text| {
        let v = if matches!(text, SESSION | PUSHED) {
            3
        } else {
            2
        };
        with(text, "\"v\":1", &format!("\"v\":{v}"))
    });
    let others = [
        r#"{"t":"pushed","v":3}"#,
        r#"{"extra":[true],"t":"commit","v":9007199254740991}"#,
        r#"{"t":"tag","v":1}"#,
        r#"{"t":"session-state","v":1}"#,
    ];
    for text in next.iter().map(String::as_str).chain(others) {
        assert_eq!(parse(text.as_bytes()), Ok(Parsed::Newer), "{text}");
    }
}

// REQ-CAPTURE-009, REQ-NFR-008
#[test]
fn a_path_is_absolute_and_a_remote_has_a_name() {
    for good in ["/", "/w", "/a/../b", "/a\nb", "/\u{e9}"] {
        assert_eq!(path(good).as_str(), good);
    }
    for bad in ["", "w", "./w", "~/w", " /w", "/a\0b"] {
        assert_eq!(AbsolutePath::new(bad), None, "{bad:?}");
    }
    assert_eq!(RemoteName::new("up.stream").unwrap().as_str(), "up.stream");
    for bad in ["", "../x", "git@host:r", "/srv/r.git", "--all", "a/b"] {
        assert_eq!(RemoteName::new(bad), None, "{bad:?}");
    }
}

// REQ-NFR-007
#[test]
fn the_type_of_a_local_file_has_a_shape() {
    let longest = "a".repeat(32);
    for good in ["a", "commit", "session-state", "a--b", &longest] {
        assert!(is_local_type(good), "{good:?}");
    }
    let too_long = "a".repeat(33);
    for bad in [
        "", "-", "-a", "a-", "A", "aBc", "a b", "a1", "a_b", "\u{e9}", "a\u{e9}b", &too_long,
    ] {
        assert!(!is_local_type(bad), "{bad:?}");
    }
}

/// `count` pairs that are all different.
fn pairs(count: usize) -> Vec<(CommitId, CommitId)> {
    let id = |n: usize| commit(&format!("{n:064x}"));
    (0..count).map(|n| (id(n), id(n + 1))).collect()
}

// REQ-CAPTURE-009
#[test]
fn a_rewrite_is_split_into_events_of_256_pairs_in_order() {
    let worktree = path("/w");
    for (count, sizes) in [
        (0, vec![]),
        (1, vec![1]),
        (256, vec![256]),
        (257, vec![256, 1]),
        (600, vec![256, 256, 88]),
    ] {
        let given = pairs(count);
        let events = rewrites(at(), &worktree, record::Rewrite::Amend, &given).unwrap();
        let mut seen = Vec::new();
        let mut found = Vec::new();
        for event in &events {
            assert_eq!(parse(event.encode()), Ok(Parsed::Known(event.clone())));
            let Body::Rewrite(rewrite) = event.body() else {
                panic!("not a rewrite");
            };
            assert_eq!(
                (rewrite.at, &rewrite.worktree, rewrite.how),
                (at(), &worktree, record::Rewrite::Amend)
            );
            found.push(rewrite.pairs.as_slice().len());
            seen.extend_from_slice(rewrite.pairs.as_slice());
        }
        assert_eq!(found, sizes);
        assert_eq!(seen, given);
    }
    assert_eq!(Pairs::new(Vec::new()), None);
    assert!(Pairs::new(pairs(256)).is_some());
    assert_eq!(Pairs::new(pairs(257)), None);
}

// REQ-STORE-003, REQ-CAPTURE-009: a repository has one object format, so no hook gets such a pair from Git.
#[test]
fn the_ids_of_a_pair_are_of_one_object_format() {
    let (short, long) = (commit(OLD), commit(&"ab".repeat(32)));
    for good in [(&short, &short), (&long, &long)] {
        let pair = (good.0.clone(), good.1.clone());
        assert!(Pairs::new(vec![pair]).is_some());
    }
    for bad in [(&short, &long), (&long, &short)] {
        let mut given = pairs(300);
        given[280] = (bad.0.clone(), bad.1.clone());
        assert_eq!(Pairs::new(given[256..].to_vec()), None);
        let events = rewrites(at(), &path("/w"), record::Rewrite::Amend, &given);
        assert_eq!(events, Err(EventError::BadField("pairs")));
    }
}

// REQ-CAPTURE-009: the file could not be read back, so there is no such event.
#[test]
fn an_event_that_no_file_can_hold_does_not_exist() {
    let pushed = |path: String| {
        let session = Session {
            at: at(),
            session: SessionKey::new("codex:x").unwrap(),
            phase: Phase::End,
            transcript: AbsolutePath::new(&path).unwrap(),
            cwd: AbsolutePath::new("/").unwrap(),
            also: Vec::new(),
            is_outside: false,
        };
        Event::new(Body::Session(session))
    };
    let around = pushed("/".to_string()).unwrap().encode().len() - 1;
    let longest = format!("/{}", "a".repeat(65_536 - around - 1));
    let event = pushed(longest.clone()).unwrap();
    assert_eq!(event.encode().len(), 65_536);
    assert_eq!(parse(event.encode()), Ok(Parsed::Known(event.clone())));
    assert_eq!(pushed(longest + "a"), Err(EventError::TooLarge));

    // The longest path of Linux, each byte of it one that takes six, fits beside 256 pairs of the longer IDs.
    let long = path(&format!("/{}", "\u{1}".repeat(4095)));
    let how = record::Rewrite::Rebase;
    assert_eq!(rewrites(at(), &long, how, &pairs(256)).unwrap().len(), 1);
    let longer = path(&format!("/{}", "a".repeat(40_000)));
    assert_eq!(
        rewrites(at(), &longer, how, &pairs(256)),
        Err(EventError::TooLarge)
    );
}

// REQ-NFR-006
#[test]
fn an_error_says_what_is_wrong_and_shows_nothing_of_the_file() {
    let text = with(PUSHED, "\"origin\"", "\"https://ana:pw@host/r\"");
    let error = parse(text.as_bytes()).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(
        shown.contains("`remote`") && !shown.contains("pw"),
        "{shown}"
    );
    let messages = [
        (EventError::NotExact, "sorted"),
        (EventError::TooLarge, "65536 bytes"),
        (parse(b"").unwrap_err(), "canonical"),
    ];
    for (error, part) in messages {
        assert!(error.to_string().contains(part), "{error}");
    }
}

// REQ-CAPTURE-009
#[test]
fn a_file_name_is_three_numbers_of_fixed_width() {
    let max = u64::MAX;
    for (time, pid, n, text) in [
        (0, 0, 0, "00000000000000000000-0000000000-000000"),
        (
            1_766_430_000_123_456_789,
            4242,
            7,
            "01766430000123456789-0000004242-000007",
        ),
        (
            max,
            u32::MAX,
            999_999,
            "18446744073709551615-4294967295-999999",
        ),
    ] {
        let name = EventName::new(time, pid, n).unwrap();
        assert_eq!(name.to_string(), text);
        assert_eq!(EventName::parse(text), Some(name));
    }
    assert_eq!(EventName::new(0, 0, 1_000_000), None);
    for bad in [
        "",
        "failed",
        "0-0-0",
        "00000000000000000000-0000000000",
        "00000000000000000000-0000000000-000000-",
        "00000000000000000000-0000000000-000000-000000",
        "00000000000000000000-0000000000-000000.tmp",
        "00000000000000000000-0000000000-0000000",
        "0000000000000000000-0000000000-000000",
        "+0000000000000000001-0000000000-000000",
        "00000000000000000000-+000000001-000000",
        "00000000000000000000-0000000000-+00001",
        "00000000000000000000-0000000000-00000a",
        "00000000000000000000_0000000000_000000",
        " 0000000000000000000-0000000000-000000",
        "18446744073709551616-0000000000-000000",
        "00000000000000000000-4294967296-000000",
        "00000000000000000000-0000000000-1000000",
    ] {
        assert_eq!(EventName::parse(bad), None, "{bad:?}");
    }
}

// REQ-CAPTURE-009
#[test]
fn names_sort_as_bytes_by_time_then_process_then_counter() {
    let times = [0, 9, 10, 999_999_999, 1_000_000_000, u64::MAX - 1, u64::MAX];
    let pids = [0, 9, 10, 99_999, 100_000, u32::MAX];
    let counts = [0, 9, 10, 99_999, 100_000, 999_999];
    let mut names = Vec::new();
    for time in times {
        for pid in pids {
            for n in counts {
                names.push(EventName::new(time, pid, n).unwrap());
            }
        }
    }
    // They were made in order, so each is before the next, as values and as bytes.
    for pair in names.windows(2) {
        assert!(pair[0] < pair[1]);
        assert!(pair[0].to_string().as_bytes() < pair[1].to_string().as_bytes());
    }
}

// REQ-SYNC-008. A marker written before the upgrade has no process, one written now may have it.
#[test]
fn a_pusher_is_a_positive_process_id() {
    for (id, valid) in [
        ("1", true),
        ("4294967295", true),
        ("0", false),
        ("4294967296", false),
        ("\"12\"", false),
        ("true", false),
        ("null", false),
    ] {
        let text = PUSHED.replace("\"remote\"", &format!("\"pusher\":{id},\"remote\""));
        if valid {
            let Ok(Parsed::Known(event)) = parse(text.as_bytes()) else {
                panic!("{text}")
            };
            assert_eq!(event.encode(), text.as_bytes());
        } else if id == "null" {
            // Null is not a canonical value. It is rejected before reading any field.
            let at = text.find("null").unwrap();
            let error = register_kernel::canonical::DecodeError::UnexpectedByte { at };
            assert_eq!(parse(text.as_bytes()), Err(EventError::NotCanonical(error)));
        } else {
            assert_eq!(parse(text.as_bytes()), Err(EventError::BadField("pusher")));
        }
    }
}

// REQ-CAPTURE-004, REQ-CAPTURE-009, REQ-PRIV-004 (FORMATS section 6, D107): only the complete list
// of other workspaces, strictly ordered after cwd, makes a known version-two session.
#[test]
fn only_a_whole_set_of_workspaces_is_an_event() {
    const GROUP: &str = r#"{"also":["/r/b"],"at":1766430000,"cwd":"/r/a","native":"5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5","outside":true,"phase":"stop","provider":"antigravity","t":"session","transcript":"/home/ana/t.jsonl","v":2}"#;
    let Ok(Parsed::Known(event)) = parse(GROUP.as_bytes()) else {
        panic!("version two");
    };
    let Body::Session(session) = event.body() else {
        panic!("session");
    };
    assert!(session.is_outside);
    assert_eq!(session.cwd.as_str(), "/r/a");
    assert_eq!(session.also, [path("/r/b")]);
    assert_eq!(event.encode(), GROUP.as_bytes());
    for (from, to) in [
        (r#""also":["/r/b"],"#, ""),
        (r#"["/r/b"]"#, "[]"),
        (r#"["/r/b"]"#, "null"),
        ("/r/b", "b"),
        ("/r/b", "/r/a"),
        ("/r/b", "/a"),
        ("/r/b", r#"/r/c","/r/b"#),
        ("/r/b", r#"/r/b","/r/b"#),
        ("/r/b", r#"/r/b","/s","/t","/u","/v","/w","/x","/y"#),
        ("antigravity", "codex"),
        ("stop", "end"),
        (r#""v":2"#, r#""v":1"#),
        (r#""cwd""#, r#""bogus""#),
    ] {
        let text = with(GROUP, from, to);
        assert!(parse(text.as_bytes()).is_err(), "{text}");
    }
    let mut group = session.clone();
    group.also.push(path(&format!("/z{}", "x".repeat(65_536))));
    assert_eq!(Event::new(Body::Session(group)), Err(EventError::TooLarge));
    let future = with(GROUP, "\"v\":2", "\"v\":3");
    assert_eq!(parse(future.as_bytes()), Ok(Parsed::Newer));
}

// REQ-SYNC-008, REQ-CAPTURE-009: no unchecked or partial evidence in a reminder.
#[test]
fn proposed_updates_are_nonempty_bounded_and_in_strict_order() {
    use register_core::event::Updates;
    let ids: Vec<_> = (0..=256).map(|n| format!("{n:064x}")).collect();
    assert!(Updates::new(ids.clone()).is_none());
    let updates = Updates::new(ids[..256].to_vec()).unwrap();
    let Body::Pushed(mut pushed) = examples()[3].1.clone() else {
        unreachable!()
    };
    pushed.updates = Some(updates);
    let event = Event::new(Body::Pushed(pushed)).unwrap();
    assert_eq!(parse(event.encode()), Ok(Parsed::Known(event)));
    for invalid in [
        vec![],
        vec![ids[1].clone(), ids[0].clone()],
        vec![ids[0].clone(); 2],
        vec!["a".repeat(63)],
        vec!["A".repeat(64)],
    ] {
        assert_eq!(Updates::new(invalid), None);
    }
}
