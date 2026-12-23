//! What `register_core::ledger` does at the edges that `trees.json` does not state.

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE, Stored, TreeError, TreeProblem};
use register_core::record::{
    Body, EnvelopeKey, Evidence, Link, LinkKind, Provider, Record, RecordError, Scope, SessionBody,
    SessionEntry, SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::limits::{MAX_CANONICAL_BYTES, MAX_TIME};
use register_kernel::names::LEDGER_FORMAT;
use register_kernel::sha256::hex_digest;

const COMMIT: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const SESSION: &str = "codex:s1";

fn commit() -> CommitId {
    CommitId::new(COMMIT).unwrap()
}

fn session() -> SessionKey {
    SessionKey::new(SESSION).unwrap()
}

fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

fn void(at: u64) -> Record {
    Record::new(Body::Void(Void::new(commit(), session(), time(at)))).unwrap()
}

fn link(kind: LinkKind, evidence: &[Evidence], after: &[&Record], at: u64) -> Record {
    let after: Vec<RecordId> = after.iter().map(|record| record.id().clone()).collect();
    let evidence = evidence.to_vec();
    let link = Link::new(commit(), session(), kind, evidence, None, after, time(at));
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn manual(after: &[&Record], at: u64) -> Record {
    link(LinkKind::Manual, &[], after, at)
}

fn snapshot(name: &str) -> SnapshotId {
    SnapshotId::new(&hex_digest(name.as_bytes())).unwrap()
}

fn entry(name: &str, bytes: u64) -> SessionEntry {
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        session: session(),
        parent: None,
        provider: Provider::new("codex", None, None, None, None).unwrap(),
        started: None,
        ended: time(1),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "codex-jsonl", &hex_digest(b"")).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    SessionEntry::new(snapshot(name), body.unwrap()).unwrap()
}

fn ledger(records: &[Record]) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        assert!(ledger.insert(record.clone()));
    }
    ledger
}

fn file<'a>(path: &'a str, bytes: &'a [u8]) -> Leaf<'a> {
    Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    }
}

const FORMAT: Leaf<'static> = Leaf {
    path: "format",
    mode: MODE_FILE,
    content: Content::Bytes(LEDGER_FORMAT),
};

fn problem(leaves: &[Leaf<'_>]) -> (String, TreeProblem) {
    let TreeError { path, problem } = Ledger::read(leaves.iter().copied()).unwrap_err();
    (path, problem)
}

/// The path of a blob in a class directory, whether it may be there or not.
fn path(class: &str, key: &str, bytes: &[u8]) -> String {
    format!("{class}/{}/{key}/{}", &key[..2], hex_digest(bytes))
}

// REQ-LEDGER-003, REQ-NFR-008
#[test]
fn a_tree_needs_its_format_file() {
    assert_eq!(problem(&[]), ("format".into(), TreeProblem::NoFormat));
    let empty = Ledger::read([FORMAT]).unwrap();
    assert_eq!(empty, Ledger::new());
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    let files: Vec<_> = empty.files().collect();
    assert_eq!(files, [("format", LEDGER_FORMAT)]);
}

// REQ-NFR-008
#[test]
fn the_first_problem_in_path_order_is_reported_whatever_the_order_of_the_leaves() {
    let bad = |path| file(path, b"");
    let cases: [(&[Leaf<'_>], &str, TreeProblem); 5] = [
        // The missing format counts at its own place.
        (&[bad("zz"), bad("README")], "README", TreeProblem::Shape),
        (&[bad("zz"), bad("links")], "format", TreeProblem::NoFormat),
        (&[bad("a/b"), FORMAT, bad("zz")], "a/b", TreeProblem::Shape),
        (
            &[bad("format"), bad("zz")],
            "format",
            TreeProblem::BadFormat,
        ),
        (&[bad("zz"), FORMAT, bad("m")], "m", TreeProblem::Shape),
    ];
    for (leaves, path, expected) in cases {
        assert_eq!(problem(leaves), (path.into(), expected.clone()));
        let reversed: Vec<_> = leaves.iter().rev().copied().collect();
        assert_eq!(problem(&reversed), (path.into(), expected));
    }
}

// REQ-NFR-008
#[test]
fn a_path_given_twice_is_refused_whatever_is_at_it() {
    let record = void(1);
    let good = file(record.path(), record.encode());
    let executable = Leaf {
        mode: 0o100755,
        ..good
    };
    let repeated = (record.path().to_string(), TreeProblem::Repeated);
    assert_eq!(problem(&[FORMAT, good, good]), repeated);
    assert_eq!(problem(&[FORMAT, good, executable]), repeated);
    assert_eq!(problem(&[executable, good, FORMAT]), repeated);
    let repeated = ("format".to_string(), TreeProblem::Repeated);
    assert_eq!(problem(&[FORMAT, good, FORMAT]), repeated);
}

// REQ-NFR-008
#[test]
fn the_checks_of_a_file_come_in_order() {
    let record = void(1);
    let measured = Content::Measured {
        bytes: record.encode().len() as u64,
        sha256: record.id().as_str(),
    };
    let long = vec![b'x'; MAX_CANONICAL_BYTES + 1];
    let cases = [
        (
            0o040000,
            "README",
            Content::Bytes(b"" as &[u8]),
            TreeProblem::Mode,
        ),
        (0o160000, record.path(), measured, TreeProblem::Mode),
        (MODE_FILE, "README", measured, TreeProblem::Shape),
        (MODE_FILE, "", Content::Bytes(&long), TreeProblem::Shape),
        (MODE_FILE, record.path(), measured, TreeProblem::TooLarge),
        (
            MODE_FILE,
            record.path(),
            Content::Bytes(&long),
            TreeProblem::TooLarge,
        ),
        (MODE_FILE, "format", measured, TreeProblem::TooLarge),
        (
            MODE_FILE,
            "format",
            Content::Bytes(&long),
            TreeProblem::TooLarge,
        ),
    ];
    for (mode, path, content, expected) in cases {
        let leaf = Leaf {
            path,
            mode,
            content,
        };
        let format = (path != "format").then_some(FORMAT);
        let leaves: Vec<_> = format.into_iter().chain([leaf]).collect();
        assert_eq!(problem(&leaves), (path.into(), expected));
    }
}

/// A record of an unknown type, of exactly `len` bytes.
fn note(len: usize) -> Vec<u8> {
    let empty = r#"{"t":"note","v":1,"x":""}"#;
    let filler = "x".repeat(len - empty.len());
    empty
        .replace(r#""x":"""#, &format!(r#""x":"{filler}""#))
        .into()
}

// REQ-NFR-007, REQ-NFR-008
#[test]
fn a_record_of_the_largest_size_is_read_and_one_byte_more_is_not() {
    let largest = note(MAX_CANONICAL_BYTES);
    let at = path("note", COMMIT, &largest);
    let ledger = Ledger::read([file(&at, &largest), FORMAT]).unwrap();
    assert_eq!(ledger.get(&at).unwrap().bytes(), largest);
    let larger = note(MAX_CANONICAL_BYTES + 1);
    let at = path("note", COMMIT, &larger);
    let found = problem(&[file(&at, &larger), FORMAT]);
    assert_eq!(found, (at, TreeProblem::TooLarge));
}

// REQ-NFR-007, REQ-LEDGER-003
#[test]
fn a_newer_record_of_a_known_type_belongs_in_the_class_of_its_type_under_its_key() {
    let session_id = session().id().as_str().to_string();
    let of_commit = |t: &str| format!(r#"{{"commit":"{COMMIT}","new":1,"t":"{t}","v":2}}"#);
    let of_session = |t: &str| format!(r#"{{"new":1,"session":"{SESSION}","t":"{t}","v":2}}"#);
    let commit_key = Some(EnvelopeKey::Commit(commit()));
    let session_key = Some(EnvelopeKey::Session(session()));
    let types = [
        (
            "link",
            "links",
            of_commit("link"),
            COMMIT,
            commit_key.clone(),
        ),
        ("void", "voids", of_commit("void"), COMMIT, commit_key),
        (
            "session",
            "sessions",
            of_session("session"),
            &session_id,
            session_key.clone(),
        ),
        (
            "tombstone",
            "tombstones",
            of_session("tombstone"),
            &session_id,
            session_key,
        ),
    ];
    let other_key = hex_digest(b"another");
    for (t, own_class, text, own_key, envelope) in types {
        let bytes = text.as_bytes();
        for class in ["links", "voids", "sessions", "tombstones", "note"] {
            for key in [own_key, &other_key, &other_key[..40]] {
                let at = path(class, key, bytes);
                let read = Ledger::read([FORMAT, file(&at, bytes)]);
                if class != own_class || key != own_key {
                    let problem = TreeProblem::NotAtItsPath;
                    assert_eq!(read, Err(TreeError { path: at, problem }));
                    continue;
                }
                let ledger = read.unwrap();
                let expected = Stored::Unknown {
                    t: t.to_string(),
                    v: 2,
                    key: envelope.clone(),
                    bytes: bytes.to_vec(),
                };
                assert_eq!(ledger.get(&at), Some(&expected));
                assert_eq!(expected.known(), None);
                assert_eq!((ledger.len(), ledger.unknown_format()), (1, 1));
                // It is never judged by today's schema.
                assert_eq!(ledger.pairs(), []);
                assert_eq!(ledger.sessions(), []);
                assert_eq!(ledger.session(&session()), None);
            }
        }
        let wrong_id = path(own_class, own_key, b"other bytes");
        let found = problem(&[FORMAT, file(&wrong_id, bytes)]);
        assert_eq!(found, (wrong_id, TreeProblem::NotAtItsPath));
    }
}

// REQ-NFR-007, REQ-LEDGER-003
#[test]
fn a_record_of_an_unknown_type_belongs_in_a_class_that_is_not_known() {
    let bytes = note(40);
    let long_key = hex_digest(b"any");
    for key in [COMMIT, &long_key] {
        // Also a commit ID under `sessions`, which no known path has.
        for class in ["links", "voids", "sessions", "tombstones"] {
            let at = path(class, key, &bytes);
            let found = problem(&[FORMAT, file(&at, &bytes)]);
            assert_eq!(found, (at, TreeProblem::NotAtItsPath));
        }
        // A class before `format` and one after it.
        let paths = [path("aaa", key, &bytes), path("note", key, &bytes)];
        let ledger =
            Ledger::read([file(&paths[1], &bytes), FORMAT, file(&paths[0], &bytes)]).unwrap();
        let files: Vec<&str> = ledger.files().map(|(path, _)| path).collect();
        assert_eq!(files, [&*paths[0], "format", &*paths[1]]);
        assert_eq!(ledger.unknown_format(), 2);
    }
    let wrong_id = path("note", COMMIT, b"other bytes");
    let found = problem(&[FORMAT, file(&wrong_id, &bytes)]);
    assert_eq!(found, (wrong_id, TreeProblem::NotAtItsPath));
}

// REQ-LEDGER-003, REQ-NFR-007: FORMATS section 3.0, a tree cannot hold a file and a directory of one name.
#[test]
fn the_name_of_the_format_file_is_not_a_class() {
    let bytes = note(40);
    for key in [COMMIT, &hex_digest(b"any")] {
        // Whatever the blob is: one that no record is, a record of an unknown type, one of a known type.
        for blob in [&b"x"[..], &bytes, void(1).encode()] {
            let at = path("format", key, blob);
            let found = problem(&[FORMAT, file(&at, blob)]);
            assert_eq!(found, (at, TreeProblem::Shape));
        }
        for class in ["forma", "formats", "xformat"] {
            let at = path(class, key, &bytes);
            let ledger = Ledger::read([FORMAT, file(&at, &bytes)]).unwrap();
            assert_eq!(ledger.unknown_format(), 1, "{class}");
        }
    }
}

// REQ-LEDGER-001
#[test]
fn a_record_is_added_once() {
    let record = void(1);
    let mut ledger = Ledger::new();
    assert_eq!(ledger.get(record.path()), None);
    assert!(ledger.insert(record.clone()));
    assert!(!ledger.insert(record.clone()));
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger.unknown_format(), 0);
    let stored = ledger.get(record.path()).unwrap();
    assert_eq!(stored.known(), Some(&record));
    assert_eq!(stored.bytes(), record.encode());
}

// REQ-LEDGER-001, REQ-NFR-007
#[test]
fn a_ledger_extends_only_what_it_has_whole() {
    let bytes = note(40);
    let at = path("note", COMMIT, &bytes);
    let records = [void(1), void(2), manual(&[], 3)];
    let mut files = vec![FORMAT, file(&at, &bytes)];
    files.extend(records.iter().map(|r| file(r.path(), r.encode())));
    let whole = Ledger::read(files.iter().copied()).unwrap();
    assert_eq!(whole.extends(&whole), Ok(()));
    assert_eq!(whole.extends(&Ledger::new()), Ok(()));
    for missing in &files[1..] {
        let rest = files.iter().filter(|leaf| leaf.path != missing.path);
        let rest = Ledger::read(rest.copied()).unwrap();
        assert_eq!(rest.extends(&whole), Err(missing.path.to_string()));
        assert_eq!(whole.extends(&rest), Ok(()));
    }
    let first = files[1..].iter().map(|leaf| leaf.path).min().unwrap();
    assert_eq!(Ledger::new().extends(&whole), Err(first.to_string()));
}

// REQ-LINK-004, REQ-LINK-009
#[test]
fn a_pair_counts_its_voids_and_the_observations_of_a_link() {
    let tool = [Evidence::ToolCommit];
    let agent = LinkKind::Agent;
    let both = [Evidence::ToolCommit, Evidence::Files(2)];
    let (first, second) = (void(1), void(2));
    let mut ledger = ledger(&[
        link(agent, &tool, &[], 7),
        link(agent, &tool, &[], 5),
        link(agent, &both, &[], 6),
    ]);
    let pair = ledger.pair(&commit(), &session());
    assert_eq!(
        (pair.voids(), pair.open_voids(), pair.withdrawn()),
        (0, &[][..], false)
    );
    let [shown] = pair.links() else {
        panic!("not one link: {pair:?}")
    };
    assert_eq!(shown.records(), 3);
    assert_eq!(shown.at(), time(5));
    assert_eq!(shown.evidence(), [Evidence::Files(2), Evidence::ToolCommit]);

    assert!(ledger.insert(first.clone()));
    assert!(ledger.insert(second.clone()));
    assert!(ledger.insert(manual(&[&first], 8)));
    let pair = ledger.pair(&commit(), &session());
    assert_eq!((pair.voids(), pair.withdrawn()), (2, true));
    assert_eq!(pair.open_voids(), [second.id().clone()]);
    assert_eq!(pair.links(), []);
}

// REQ-LINK-009
#[test]
fn a_pair_without_records_has_nothing_and_is_not_listed() {
    let ledger = ledger(&[void(1)]);
    let other = SessionKey::new("codex:s2").unwrap();
    let pair = ledger.pair(&commit(), &other);
    assert_eq!((pair.commit(), pair.session()), (&commit(), &other));
    assert_eq!((pair.voids(), pair.withdrawn()), (0, false));
    assert_eq!(pair.links(), []);
    assert_eq!(ledger.pairs_of_commit(&commit()).len(), 1);
    let elsewhere = CommitId::new(&"0".repeat(40)).unwrap();
    assert_eq!(ledger.pairs_of_commit(&elsewhere), []);
}

// REQ-CAPTURE-005
#[test]
fn a_session_gives_the_entries_of_each_snapshot() {
    let (a, b, false_b) = (entry("a", 5), entry("b", 0), entry("b", 9));
    let record = |entry: &SessionEntry| Record::new(Body::Session(entry.clone())).unwrap();
    let mut with_conflict = [record(&b), record(&false_b)];
    with_conflict.sort_by(|x, y| x.path().cmp(y.path()));
    let mut ledger = ledger(&[record(&a), record(&b)]);
    let state = ledger.session(&session()).unwrap();
    assert_eq!(state.entries(&snapshot("a")), [a]);
    assert_eq!(state.entries(&snapshot("b")), [b]);
    assert_eq!(state.entries(&snapshot("c")), []);
    assert!(state.diverged() && state.conflicts().is_empty());

    assert!(ledger.insert(record(&false_b)));
    let state = ledger.session(&session()).unwrap();
    let entries: Vec<_> = with_conflict
        .iter()
        .map(|record| match record.body() {
            Body::Session(entry) => entry.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(state.entries(&snapshot("b")), entries);
    assert_eq!(state.conflicts(), [snapshot("b")]);
}

// REQ-CAPTURE-005
#[test]
fn an_empty_transcript_is_shown_before_a_snapshot_in_conflict() {
    // Of the two IDs, the one in conflict is the smaller, so that only the conflict can decide.
    let mut names = ["a", "b"];
    names.sort_by_key(|name| snapshot(name));
    let [low, high] = names;
    let entries = [entry(low, 1), entry(low, 2), entry(high, 0)];
    let ledger = ledger(&entries.map(|entry| Record::new(Body::Session(entry)).unwrap()));
    let state = ledger.session(&session()).unwrap();
    assert_eq!(state.shown(), Some(&snapshot(high)));
}

// REQ-CAPTURE-005
#[test]
fn a_session_is_known_by_an_entry_or_a_tombstone_alone() {
    let unknown = SessionKey::new("codex:s2").unwrap();
    let scrub = Tombstone::new(session(), Some(snapshot("a")), time(1));
    let ledger = ledger(&[Record::new(Body::Tombstone(scrub)).unwrap(), void(1)]);
    assert_eq!(ledger.session(&unknown), None);
    let state = ledger.session(&session()).unwrap();
    assert_eq!(state.scrubbed(), [snapshot("a")]);
    assert_eq!((state.purged(), state.shown()), (false, None));
    assert_eq!(ledger.sessions(), [state]);
}

// REQ-CAPTURE-005
#[test]
fn a_purged_session_shows_nothing_and_still_lists_what_was_scrubbed_or_is_in_conflict() {
    let entries = [entry("a", 1), entry("a", 2), entry("b", 3)];
    let mut ledger = ledger(&entries.map(|entry| Record::new(Body::Session(entry)).unwrap()));
    for target in [Some(snapshot("b")), None] {
        let tombstone = Tombstone::new(session(), target, time(1));
        assert!(ledger.insert(Record::new(Body::Tombstone(tombstone)).unwrap()));
    }
    let state = ledger.session(&session()).unwrap();
    assert!(state.purged() && !state.diverged());
    assert_eq!((state.current(), state.shown()), (&[][..], None));
    assert_eq!(state.scrubbed(), [snapshot("b")]);
    assert_eq!(state.conflicts(), [snapshot("a")]);
}

// REQ-LINK-009
#[test]
fn a_link_answers_up_to_sixteen_voids_per_record() {
    for (voids, records) in [(1, 1), (16, 1), (17, 2), (32, 2), (33, 3)] {
        let all: Vec<Record> = (0..voids).map(void).collect();
        let mut ledger = ledger(&all);
        let planned = ledger.plan_link(&commit(), &session(), time(99)).unwrap();
        assert_eq!(planned.len(), records, "{voids}");
        for record in planned {
            assert!(ledger.pair(&commit(), &session()).withdrawn());
            assert!(ledger.insert(record));
        }
        assert!(!ledger.pair(&commit(), &session()).withdrawn());
    }
}

fn unlink(records: &[Record], now: u64) -> Result<Record, RecordError> {
    let planned = ledger(records).plan_unlink(&commit(), &session(), time(now));
    planned.map(|void| void.unwrap())
}

// REQ-LINK-009
#[test]
fn an_unlink_takes_the_first_time_from_now_on_that_no_manual_link_names() {
    let last = void(MAX_TIME);
    let answered = [last.clone(), manual(&[&last], 1)];
    // A void at the latest time does not stand in the way of a new one, which can be earlier.
    assert_eq!(unlink(&answered, 5), Ok(void(5)));
    assert_eq!(unlink(&answered, MAX_TIME - 1), Ok(void(MAX_TIME - 1)));
    // Names before `now` and after a gap do not count, and links can name between them what one does not.
    let named = [
        manual(&[&void(4), &void(6)], 1),
        manual(&[&void(5), &void(8)], 1),
    ];
    assert_eq!(unlink(&named, 4), Ok(void(7)));
    assert_eq!(unlink(&named, 7), Ok(void(7)));
    assert_eq!(unlink(&named, 8), Ok(void(9)));
    assert_eq!(unlink(&named, 3), Ok(void(3)));
}

// REQ-LINK-009, REQ-NFR-008
#[test]
fn an_unlink_fails_only_when_every_second_up_to_the_latest_is_named() {
    assert_eq!(unlink(&[], MAX_TIME), Ok(void(MAX_TIME)));
    let now = MAX_TIME - 40;
    let names: Vec<Record> = (now..=MAX_TIME)
        .map(|second| manual(&[&void(second)], 1))
        .collect();
    assert_eq!(unlink(&names, now), Err(RecordError::BadValue("at")));
    assert_eq!(unlink(&names, now - 1), Ok(void(now - 1)));
    for free in 0..names.len() {
        let mut others = names.clone();
        others.remove(free);
        assert_eq!(unlink(&others, now), Ok(void(now + free as u64)));
    }
}

// REQ-NFR-006, REQ-NFR-008
#[test]
fn a_message_names_the_path_without_control_characters_or_content() {
    let path = "links/\u{1b}[2J\u{202e}\nx";
    let problems = [
        TreeProblem::NoFormat,
        TreeProblem::BadFormat,
        TreeProblem::Mode,
        TreeProblem::Shape,
        TreeProblem::TooLarge,
        TreeProblem::Record(RecordError::MissingKey("at")),
        TreeProblem::NotAtItsPath,
        TreeProblem::Repeated,
    ];
    let mut messages = std::collections::BTreeSet::new();
    for problem in problems {
        let path = path.to_string();
        let message = TreeError { path, problem }.to_string();
        assert!(
            message.contains(r"links/\u{1b}[2J\u{202e}\nx: "),
            "{message}"
        );
        assert!(!message.contains(['\u{1b}', '\u{202e}', '\n']), "{message}");
        assert!(messages.insert(message));
    }
}
