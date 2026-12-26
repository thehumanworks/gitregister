//! What is kept of a transcript for the link decision.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use register_core::capture::Given;
use register_core::detect::Custom;
use register_core::drain::{Parsed, SessionFacts, StateError, Stated, StatedCall, StatedEdit};
use register_core::ids::{CommitId, SnapshotId};
use register_core::json;
use register_core::link::{Call, Commit, Edit, HexWords, Observer, Session, decide};
use register_core::redaction::{Options, redact_transcript};
use register_kernel::redact::Redacted;

use crate::events::{HERE, key, time};
use crate::format::{call, edit, given, header, read_facts};
use crate::support::{Rng, check};

fn snapshot() -> SnapshotId {
    SnapshotId::new(&"9a".repeat(32)).unwrap()
}

fn redacted(text: &str) -> Redacted {
    let custom = Custom::new(&[], &[]).unwrap();
    let options = Options {
        custom: &custom,
        max_bytes: 1 << 20,
        line: json::Limits::TRANSCRIPT_LINE,
    };
    let outcome = redact_transcript(text.as_bytes(), &options);
    outcome.unwrap().transcript
}

thread_local! {
    /// What the next `facts` call reads. A reader is a plain function, so a test hands it its values here.
    static STATED: RefCell<Option<Stated>> = const { RefCell::new(None) };
}

/// The facts of a transcript that says this.
fn facts(stated: Stated) -> SessionFacts {
    STATED.with(|place| *place.borrow_mut() = Some(stated));
    SessionFacts::read(
        snapshot(),
        "any",
        given(&key("tester:one")),
        &redacted("{}"),
        |_, _, _| STATED.take(),
    )
    .unwrap()
}

fn round_trip(facts: &SessionFacts) {
    let bytes = facts.encode().unwrap();
    assert_eq!(
        SessionFacts::parse(&bytes).as_ref(),
        Ok(&Parsed::Known(facts.clone()))
    );
}

fn an_edit(path: &str) -> StatedEdit {
    StatedEdit {
        at: Some(time(5)),
        path: path.to_string(),
    }
}

fn words(count: usize) -> Option<HexWords> {
    let words: String = (0..count).map(|n| format!("{n:07x} ")).collect();
    Some(HexWords::of(&words))
}

// REQ-LINK-008, REQ-NFR-004: what `link` needs, and nothing else of a call.
#[test]
fn the_facts_are_those_that_the_link_decision_takes() {
    let text = [
        header("claude-code:one.1", Some("claude-code:one")),
        edit(10, "src/a.rs"),
        call(
            20,
            Some((21, "[main 3f78685] ABCDEF0 x")),
            "git commit -m sentinel",
        ),
        call(30, None, "make sentinel"),
    ]
    .concat();
    let facts = SessionFacts::read(
        snapshot(),
        "any",
        given(&key("claude-code:one")),
        &redacted(&text),
        read_facts,
    )
    .unwrap();
    let kept = HexWords::of("[main 3f78685] abcdef0");
    let none = HexWords::default();
    let expected = Session {
        parent: Some(key("claude-code:one")),
        edits: vec![Edit {
            at: Some(time(10)),
            path: "/work/project/src/a.rs",
        }],
        calls: vec![
            Call {
                start: Some(time(20)),
                end: Some(time(21)),
                cwd: Some(HERE),
                commits: true,
                output: Some(&kept),
            },
            Call {
                start: Some(time(30)),
                end: None,
                cwd: Some(HERE),
                commits: false,
                output: Some(&none),
            },
        ],
        last: Some(time(30)),
    };
    assert_eq!(facts.session(), expected);
    assert_eq!(
        (facts.last(), facts.snapshot()),
        (Some(time(30)), &snapshot())
    );
    assert!(!facts.is_partial());
    assert!(facts.edited().eq(["/work/project/src/a.rs"]));
    // REQ-NFR-006: no word of a command or an output but the hex ones, in the file and in the debug text.
    let file = String::from_utf8(facts.encode().unwrap()).unwrap();
    for word in ["sentinel", "main", "make", "git"] {
        assert!(!file.contains(word), "{word}");
    }
    let debug = format!("{facts:?}");
    assert!(
        !debug.contains("work") && !debug.contains("3f78685"),
        "{debug}"
    );
    assert!(debug.contains("edits: 1, calls: 2"), "{debug}");
    round_trip(&facts);
}

// REQ-REDACT-001: the reader gets the transcript as it is stored.
#[test]
fn a_secret_is_not_in_the_facts() {
    let token = concat!("ghp", "_0123456789abcdefghijklmnopqrstuvwxyz");
    let text = header("claude-code:one", None) + &edit(10, token);
    let facts = SessionFacts::read(
        snapshot(),
        "any",
        given(&key("claude-code:one")),
        &redacted(&text),
        read_facts,
    )
    .unwrap();
    let paths: Vec<&str> = facts.edited().collect();
    assert_eq!(paths.len(), 1);
    assert!(!paths[0].contains("0123456789"), "{paths:?}");
    // What is no transcript has no facts.
    let session = key("claude-code:one");
    let given = Given {
        session: &session,
        path: Some("/file"),
        directory: Some("/w"),
    };
    let none = SessionFacts::read(
        snapshot(),
        "any",
        given,
        &redacted("{}"),
        |format, given, _| {
            assert_eq!((format, given.session.native()), ("any", "one"));
            assert_eq!((given.path, given.directory), (Some("/file"), Some("/w")));
            None
        },
    );
    assert_eq!(none, None);
}

// REQ-NFR-008 (FORMATS section 6): 4,096 bytes in a path, and what no file can hold.
#[test]
fn a_path_is_kept_when_it_has_a_place_in_the_file() {
    let long = |count: usize| format!("/{}", "a".repeat(count - 1));
    let cases = [
        (long(4096), true, false),
        (long(4097), false, true),
        ("/a/../b".to_string(), true, false),
        // A path that is relative is evidence for nothing, so nothing is missing without it.
        ("src/a.rs".to_string(), false, false),
        (String::new(), false, false),
        ("/a\0b".to_string(), false, false),
    ];
    for (path, is_kept, is_partial) in cases {
        let with_edit = facts(Stated {
            edits: vec![an_edit(&path)],
            ..Stated::default()
        });
        assert_eq!(with_edit.edited().count(), usize::from(is_kept));
        assert_eq!(with_edit.is_partial(), is_partial);
        round_trip(&with_edit);
        // A call without a directory is still a call.
        let with_call = facts(Stated {
            calls: vec![StatedCall {
                cwd: Some(Arc::from(path.as_str())),
                ..StatedCall::default()
            }],
            ..Stated::default()
        });
        let session = with_call.session();
        assert_eq!(session.calls.len(), 1);
        assert_eq!(session.calls[0].cwd, is_kept.then_some(path.as_str()));
        assert_eq!(with_call.is_partial(), is_partial);
        round_trip(&with_call);
    }
}

// REQ-NFR-008 (FORMATS section 6): 65,536 edits and calls. The last ones are kept.
#[test]
fn the_numbers_of_edits_and_calls_have_a_limit() {
    for (count, is_partial) in [(65_536, false), (65_537, true)] {
        let edits = (0..count).map(|n| an_edit(&format!("/{n}")));
        let some = facts(Stated {
            edits: edits.collect(),
            ..Stated::default()
        });
        assert_eq!(
            (some.edited().count(), some.is_partial()),
            (65_536, is_partial)
        );
        let last = format!("/{}", count - 1);
        assert_eq!(some.edited().last(), Some(last.as_str()));
        round_trip(&some);
        let calls = (0..count).map(|n| StatedCall {
            start: Some(time(n)),
            ..StatedCall::default()
        });
        let some = facts(Stated {
            calls: calls.collect(),
            ..Stated::default()
        });
        let session = some.session();
        assert_eq!(
            (session.calls.len(), some.is_partial()),
            (65_536, is_partial)
        );
        assert_eq!(session.calls.last().unwrap().start, Some(time(count - 1)));
        round_trip(&some);
    }
}

// REQ-NFR-008 (FORMATS section 6): 4,096 words in a call and 65,536 in the file. Those of the last calls are kept.
#[test]
fn the_number_of_words_has_a_limit() {
    let with = |counts: &[usize]| {
        let calls = counts.iter().map(|count| StatedCall {
            words: words(*count),
            ..StatedCall::default()
        });
        facts(Stated {
            calls: calls.collect(),
            ..Stated::default()
        })
    };
    let counts = |facts: &SessionFacts| -> Vec<usize> {
        let calls = facts.session().calls.into_iter();
        calls.map(|call| call.output.unwrap().count()).collect()
    };
    let cut = with(&[4097]);
    assert_eq!((counts(&cut), cut.is_partial()), (vec![4096], true));
    round_trip(&cut);
    let full = with(&[4096; 16]);
    assert_eq!((counts(&full), full.is_partial()), (vec![4096; 16], false));
    round_trip(&full);
    let mut more = vec![4096; 17];
    more[16] = 10;
    let more = with(&more);
    let mut expected = vec![4096; 17];
    (expected[0], expected[16]) = (4086, 10);
    assert_eq!((counts(&more), more.is_partial()), (expected, true));
    round_trip(&more);
    // A file with more words, each call within its limit.
    let one = with(&[1]).encode().unwrap();
    let many = String::from_utf8(full.encode().unwrap()).unwrap();
    let one = String::from_utf8(one).unwrap();
    let call = one
        .split_once("\"calls\":[")
        .and_then(|(_, rest)| rest.split_once("],\"edits\""))
        .unwrap()
        .0;
    let many = many.replacen("\"calls\":[", &format!("\"calls\":[{call},"), 1);
    assert_eq!(
        SessionFacts::parse(many.as_bytes()),
        Err(StateError::BadField("words"))
    );
}

// REQ-LINK-007, REQ-NFR-008 (FORMATS section 6): where the words of a call are cut an ID can be missing, so the call no longer
// says which commits it made.
#[test]
fn a_call_whose_words_were_cut_names_no_commits() {
    let output = |text: String| StatedCall {
        words: Some(HexWords::of(&text)),
        ..StatedCall::default()
    };
    let filled = |count: usize| -> String { (0..count).map(|n| format!("{n:07x} ")).collect() };
    let line = "[main fffffff] x\n".to_string();
    let with = |first: usize| {
        let mut calls = vec![output(line.clone() + &filled(first))];
        calls.extend((0..15).map(|_| output(line.clone() + &filled(4095))));
        calls.extend([output(filled(10)), output(line.clone())]);
        facts(Stated {
            calls,
            ..Stated::default()
        })
    };
    let names = |facts: &SessionFacts| -> Vec<bool> {
        let calls = facts.session().calls.into_iter();
        calls
            .map(|call| call.output.unwrap().names_commits())
            .collect()
    };
    // The later calls have 15 times 4,096 words, 10 and 1. That leaves 4,085 for the first, and its line has one.
    let whole = with(4084);
    let mut expected = [true; 18];
    expected[16] = false;
    assert_eq!(
        (names(&whole), whole.is_partial()),
        (expected.into(), false)
    );
    round_trip(&whole);
    let cut = with(4085);
    expected[0] = false;
    assert_eq!((names(&cut), cut.is_partial()), (expected.into(), true));
    round_trip(&cut);
}

// REQ-LINK-007, REQ-LINK-008 (FORMATS section 6): a file from before the key `made` does not say which commits a call made, so
// the words of its command count for every commit of its time. The next snapshot is read from the transcript, and then
// only the commit that the output names is left.
#[test]
fn a_file_without_the_key_counts_as_before() {
    let text = header("claude-code:one", None)
        + &call(20, Some((21, "[main 3f78685] x")), "git commit -m x");
    let session = key("claude-code:one");
    let read = |snapshot| {
        let (given, text) = (given(&session), redacted(&text));
        SessionFacts::read(snapshot, "any", given, &text, read_facts).unwrap()
    };
    let file = String::from_utf8(read(snapshot()).encode().unwrap()).unwrap();
    assert!(
        file.contains("\"end\":21,\"made\":true,\"start\":20"),
        "{file}"
    );
    let old = file.replace("\"made\":true,", "");
    let Ok(Parsed::Known(old)) = SessionFacts::parse(old.as_bytes()) else {
        panic!("a file of an earlier version is valid");
    };
    round_trip(&old);
    let linked = |facts: &SessionFacts| {
        ["3f786850", "9b2d4c61"].map(|start| {
            let commit = Commit {
                id: CommitId::new(&start.repeat(5)).unwrap(),
                time: time(20),
                worktree: HERE,
                others: Vec::new(),
                changed: BTreeMap::new(),
            };
            let sessions = BTreeMap::from([(session.clone(), facts.session())]);
            let decided = decide(&commit, &sessions, &Observer::Scan, time(30)).unwrap();
            decided[&session].is_ok()
        })
    };
    assert_eq!(linked(&old), [true, true]);
    let next = read(SnapshotId::new(&"9b".repeat(32)).unwrap());
    assert_eq!(linked(&next), [true, false]);
}

// REQ-NFR-008: facts that fit in no file are used and not kept.
#[test]
fn facts_that_are_too_large_have_no_file() {
    let edits = (0..10_000).map(|_| an_edit(&format!("/{}", "a".repeat(4000))));
    let large = facts(Stated {
        edits: edits.collect(),
        ..Stated::default()
    });
    assert_eq!(
        (large.edited().count(), large.is_partial()),
        (10_000, false)
    );
    assert_eq!(large.encode(), None);
}

// REQ-LINK-008: a transcript that is not whole gives facts that say so.
#[test]
fn incomplete_facts_say_so() {
    let partial = facts(Stated {
        is_partial: true,
        ..Stated::default()
    });
    assert!(partial.is_partial());
    assert_eq!(partial.last(), None);
    round_trip(&partial);
}

// REQ-NFR-008: what the vectors do not have.
#[test]
fn a_file_that_breaks_a_rule_is_refused() {
    let stated = Stated {
        times: Some((time(5), time(9))),
        edits: vec![an_edit("/e")],
        calls: vec![StatedCall {
            start: Some(time(6)),
            cwd: Some(Arc::from("/c")),
            words: Some(HexWords::of("[main abcdef0] x")),
            ..StatedCall::default()
        }],
        ..Stated::default()
    };
    let text = String::from_utf8(facts(stated).encode().unwrap()).unwrap();
    let cases = [
        ("\"first\":5,", "", "first"),
        ("\"last\":9,", "", "first"),
        ("\"first\":5", "\"first\":10", "first"),
        ("\"start\":6", "\"start\":\"6\"", "start"),
        ("\"at\":5", "\"at\":100000000000", "at"),
        ("\"/c\"", "\"c\"", "cwd"),
        ("[\"abcdef0\"]", "[1]", "words"),
        ("\"commits\":false,", "", "commits"),
        // The key is absent when it is not true, and there is no commit to name without a word.
        ("\"made\":true", "\"made\":false", "made"),
        ("\"made\":true", "\"made\":1", "made"),
        ("\"made\":true", "\"made\":\"true\"", "made"),
        ("[\"abcdef0\"]", "[]", "made"),
        ("\"partial\":false", "\"partial\":0", "partial"),
        ("\"edits\":[", "\"edits\":[1,", "path"),
        ("\"9a9a", "\"9A9a", "snapshot"),
    ];
    for (from, to, field) in cases {
        assert!(text.contains(from), "{from}");
        let bytes = text.replacen(from, to, 1).into_bytes();
        let refused = SessionFacts::parse(&bytes);
        assert_eq!(refused, Err(StateError::BadField(field)), "{from} {to}");
    }
    let equal = text.replace("\"first\":5", "\"first\":9").into_bytes();
    assert!(SessionFacts::parse(&equal).is_ok());
    // Lists that are longer than a file of this version has.
    let long = format!("\"/{}\"", "c".repeat(4096));
    let bytes = text.replace("\"/c\"", &long).into_bytes();
    assert_eq!(
        SessionFacts::parse(&bytes),
        Err(StateError::BadField("cwd"))
    );
    for (list, item) in [
        ("edits", "{\"path\":\"/e\"},"),
        ("calls", "{\"commits\":false,\"words\":[]},"),
    ] {
        let start = format!("\"{list}\":[");
        let filled = |count| text.replace(&start, &(start.clone() + &item.repeat(count)));
        assert!(SessionFacts::parse(filled(65_535).as_bytes()).is_ok());
        let refused = SessionFacts::parse(filled(65_536).as_bytes());
        assert_eq!(refused, Err(StateError::BadField(list)));
    }
}

// REQ-NFR-008: whatever a reader states, the file says the same.
#[test]
fn every_facts_value_reads_back() {
    let case = |rng: &mut Rng, size| {
        let mut stated = Stated::default();
        let a_time = |rng: &mut Rng| (rng.below(3) > 0).then(|| time(rng.below(50) as u64));
        let paths = ["/a", "/a/b \u{e9}\n\"", "b", "", "/\0"];
        for _ in 0..rng.below(size + 1) {
            stated.edits.push(StatedEdit {
                at: a_time(rng),
                path: rng.pick(&paths).to_string(),
            });
        }
        for _ in 0..rng.below(size + 1) {
            let count = rng.below(5);
            stated.calls.push(StatedCall {
                start: a_time(rng),
                end: a_time(rng),
                cwd: (rng.below(4) > 0).then(|| Arc::from(*rng.pick(&paths))),
                command: (rng.below(4) > 0).then(|| rng.pick(&["git commit", "ls"]).to_string()),
                words: match rng.below(4) {
                    0 => None,
                    1 => Some(HexWords::of("[main 3f78685] x")),
                    _ => words(count),
                },
            });
        }
        let first = rng.below(20) as u64;
        stated.times = (rng.below(3) > 0).then(|| (time(first), time(first + 7)));
        stated.parent = (rng.below(2) > 0).then(|| key("a:b"));
        stated.is_partial = rng.below(2) > 0;
        facts(stated)
    };
    check(3000, 12, case, |facts| {
        round_trip(facts);
        true
    });
}
