//! Counting what the ledger holds: exactly when its records are opened, and by their names when there are too many.

use std::cell::Cell;
use std::rc::Rc;

use register_cli::status::recorded::{self, MAX_OPENED, Recorded};
use register_core::json::Json;
use register_core::record::{Body, Record, SessionBody, SessionEntry, SessionParts};
use register_host::{Applied, HostError, Locked, RealHost, Store, StoreError};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::machines::{Meanwhile, watched};
use crate::make::{
    adding, at, commit, entry, link, manifest, redacted, session, snapshot, tombstone, void,
};
use crate::plant::{self, File, file, ledger_format, record_path};
use crate::{Fixture, real, run_on, write};

fn files_of(records: &[Record]) -> Vec<File> {
    let records = records.iter();
    let files = records.map(|record| file(record.path(), record.encode()));
    files.chain([ledger_format()]).collect()
}

/// Makes a commit of these files the ledger, without the code under test.
fn plant_ledger(fixture: &Fixture, files: &[File]) {
    let store = fixture.store();
    let id = plant::commit(&store, files);
    plant::point(&store, LEDGER_REF, id.as_str());
}

/// The records of links from 100 up, one for each commit, to fill a ledger up.
fn filling(number: usize) -> Vec<Record> {
    let numbers = 100..100 + number as u64;
    numbers.map(|number| link(number, 7, 0)).collect()
}

fn read(fixture: &Fixture, limit: usize) -> Result<Recorded, StoreError> {
    recorded::read(&mut real(&fixture.code), &fixture.layout(), limit)
}

/// The sessions, and those without a transcript here, of a ledger that is opened.
fn opened(fixture: &Fixture, limit: usize) -> (usize, usize) {
    match read(fixture, limit).unwrap() {
        Recorded::Opened {
            tally,
            without_transcript,
            is_settled: true,
            ..
        } => (tally.sessions.len(), without_transcript),
        other => panic!("{other:?}"),
    }
}

/// The sessions that are named, and those with content here, of a ledger that is counted by name.
fn named(fixture: &Fixture, limit: usize) -> (usize, usize) {
    match read(fixture, limit).unwrap() {
        Recorded::Named {
            tally,
            with_content,
            is_settled: true,
        } => (tally.sessions.len(), with_content),
        other => panic!("{other:?}"),
    }
}

fn apply(fixture: &Fixture, plan: &register_core::plan::StorePlan<'_>) {
    let layout = fixture.layout();
    let mut host: RealHost = real(&fixture.code);
    let mut store = Store::new(&mut host, &layout, Default::default());
    let applied = store.apply(plan, Locked::Held).unwrap();
    assert!(matches!(applied, Applied::Done(_)));
}

/// The rows of `status` that say what is recorded.
fn rows(fixture: &Fixture) -> Vec<String> {
    let ran = fixture.run(&["status"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let rows = ran.out.lines().skip(2);
    let rows = rows.take_while(|line| !line.starts_with("waiting"));
    rows.map(|line| line[14..].to_string()).collect()
}

/// The member `recorded` of the document.
fn document(fixture: &Fixture) -> Json {
    let ran = fixture.run(&["status", "--json"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    ran.json().get("recorded").unwrap().clone()
}

/// A JSON object with these numbers, after `countedByName` if it is that, and no lower bound.
fn expected(is_by_name: bool, numbers: &[(&str, u64)]) -> Json {
    let flag = is_by_name.then(|| ("countedByName".to_string(), Json::Bool(true)));
    let numbers = numbers
        .iter()
        .map(|(name, number)| (name.to_string(), Json::Number(number.to_string())));
    let bounds = ("lowerBounds".to_string(), Json::Array(vec![]));
    Json::Object(flag.into_iter().chain(numbers).chain([bounds]).collect())
}

/// An entry of session 1 for a transcript of its own, which says that it replaces the snapshot of another.
fn replacing(number: u64, replaced: &Record) -> Record {
    let Body::Session(replaced) = replaced.body() else {
        panic!("{replaced:?}");
    };
    let manifest = manifest(&session(1), number, &[b'x', number as u8]);
    let body = manifest.body().clone();
    let body = SessionBody::new(SessionParts {
        session: session(1),
        parent: None,
        provider: body.provider().clone(),
        started: None,
        ended: at(number),
        stats: body.stats().clone(),
        transcript: body.transcript().clone(),
        replaces: vec![replaced.snapshot().clone()],
        scope: body.scope(),
    });
    let entry = SessionEntry::new(manifest.snapshot_id().clone(), body.unwrap()).unwrap();
    Record::new(Body::Session(entry)).unwrap()
}

// REQ-QUERY-009, ARCHITECTURE section 7.5: one ledger with everything whose name does not say what it is worth, on both
// sides of the limit. Up to it `status` says what the ledger says. Above it, it only says what the names say: two links
// of one pair are two records, a link of a newer format is a record of a link, and a session whose snapshots replace each
// other is named.
#[test]
fn a_ledger_is_counted_exactly_or_by_name() {
    let first = entry(&manifest(&session(1), 1, b"x"));
    let newer = format!(r#"{{"commit":"{}","t":"link","v":2}}"#, commit(5).as_str());
    let note = r#"{"t":"note","v":1}"#;
    let mut files = files_of(&[
        first.clone(),
        replacing(2, &first),
        entry(&manifest(&session(2), 1, b"x")),
        tombstone(2, None),
        tombstone(3, None),
        // Two observations of a pair, and a pair that was withdrawn.
        link(1, 1, 0),
        link(1, 1, 1),
        link(2, 1, 0),
        void(2, 1, 1),
    ]);
    files.extend([
        file(
            record_path("links", commit(5).as_str(), newer.as_bytes()),
            newer.clone(),
        ),
        file(
            record_path("notes", commit(6).as_str(), note.as_bytes()),
            note,
        ),
    ]);
    let special = files.len() - 1;
    let fixture = Fixture::with_store("sha1");

    files.extend(
        files_of(&filling(MAX_OPENED - special))
            .into_iter()
            .rev()
            .skip(1),
    );
    assert_eq!(files.len(), MAX_OPENED + 1, "with the file `format`");
    plant_ledger(&fixture, &files);
    // One link pair of the special ones and the filling: 10,000 - 11 + 1.
    assert_eq!(
        rows(&fixture),
        [
            "1 session, 1 without a transcript here",
            "9,990 links of a commit and a session, 1 withdrawn",
            "2 records of a newer format: update gitregister",
        ]
    );
    let numbers = [
        ("sessions", 1),
        ("sessionsWithoutTranscript", 1),
        ("sessionsWithOlderTranscript", 0),
        ("links", 9_990),
        ("withdrawn", 1),
        ("newerFormat", 2),
        ("recordsNotOpened", 0),
    ];
    assert_eq!(document(&fixture), expected(false, &numbers));

    let last = link(9, 9, 9);
    files.push(file(last.path(), last.encode()));
    plant_ledger(&fixture, &files);
    assert_eq!(
        rows(&fixture),
        [
            "counted by name, because there are more than 10,000 records:",
            "2 sessions named, 0 with content here",
            "9,994 link records on 9,993 commits",
            "1 void record, 2 tombstones",
            "1 session named by tombstones alone",
            "1 record of a class that this version does not know: update gitregister",
        ]
    );
    let numbers = [
        ("sessionsNamed", 2),
        ("sessionsWithContentHere", 0),
        ("sessionsWithTombstonesOnly", 1),
        ("linkRecords", 9_994),
        ("commitsWithLinkRecords", 9_993),
        ("voidRecords", 1),
        ("tombstones", 2),
        ("unknownClassRecords", 1),
    ];
    assert_eq!(document(&fixture), expected(true, &numbers));
}

// REQ-QUERY-009: by name there is no word about what a name does not say, and no number is called a lower bound that is
// none.
#[test]
fn by_name_nothing_is_said_about_pairs_or_current_snapshots() {
    let fixture = Fixture::with_store("sha256");
    let mut records = filling(MAX_OPENED);
    records.extend([link(100, 8, 0), entry(&manifest(&session(1), 1, b"x"))]);
    plant_ledger(&fixture, &files_of(&records));
    let rows = rows(&fixture);
    assert_eq!(rows.len(), 4, "{rows:?}");
    let text = rows.join("\n");
    for word in ["pair", "current", "at least", "withdrawn", "without"] {
        assert!(!text.contains(word), "{text}");
    }
}

// REQ-QUERY-009, REQ-NFR-005: above the limit no record is opened, and the ledger is asked for once more after the refs of
// the sessions. That is all.
#[test]
fn a_large_ledger_is_not_opened() {
    let fixture = Fixture::with_store("sha1");
    plant_ledger(&fixture, &files_of(&filling(20)));
    let mut machine = watched(real(&fixture.code));
    let layout = fixture.layout();
    recorded::read(&mut &mut machine, &layout, 19).unwrap();
    let git: Vec<&str> = machine
        .calls
        .iter()
        .map(|call| call.strip_prefix("Store: git ").unwrap())
        .collect();
    let ledger = "for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]";
    let sessions = "for-each-ref --format=%(refname) %(objectname) refs/register/ledger refs/register/sessions refs/register/remotes refs/register/tmp";
    assert_eq!(git[..3], [ledger, sessions, ledger]);
    assert!(git[3].starts_with("ls-tree -r -z "));
    // The commit with its tree, and the one file `format`, which says how to read the rest.
    let (look, get) = (
        "cat-file --batch-check --buffer",
        "cat-file --batch --buffer",
    );
    assert_eq!(git[4..], [look, get, look, get]);
}

// REQ-QUERY-009: a session whose shown snapshot has no content in the store is without a transcript, also when the
// content of an older snapshot is there.
#[test]
fn the_transcripts_that_are_here_are_counted() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let texts = [redacted("short\n"), redacted("longer\n")];
        let of = [session(1), session(2), session(3)];
        let first = snapshot(&of[0], 1, &texts[0]);
        let second = snapshot(&of[1], 1, &texts[0]);
        let mut plan = adding(
            None,
            vec![
                entry(&first.manifest),
                entry(&second.manifest),
                // The one that a reader shows, because it is longer. Only the ledger of another clone came here.
                entry(&manifest(&of[1], 2, texts[1].as_bytes())),
                entry(&manifest(&of[2], 1, b"elsewhere")),
            ],
        );
        plan.replace_session(&of[0], None, vec![first]).unwrap();
        plan.replace_session(&of[1], None, vec![second]).unwrap();
        apply(&fixture, &plan);
        assert_eq!(opened(&fixture, 4), (3, 2));
        // A name does not say which snapshot is shown. Two of the sessions have a ref.
        assert_eq!(named(&fixture, 3), (3, 2));
    }
}

// REQ-QUERY-009, REQ-NFR-008: something else than a transcript in its place is no transcript, and something else than a
// commit under the ref of a session is no session.
#[test]
fn only_a_transcript_in_a_commit_counts() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let store = fixture.store();
        let of = session(1);
        let one = manifest(&of, 1, b"text");
        let records = [entry(&one), link(1, 1, 0)];
        let files = files_of(&records);
        let ledger = plant::commit(&store, &files);
        plant::point(&store, LEDGER_REF, ledger.as_str());
        let name = session_ref(of.id().as_str()).unwrap();
        let path = format!("snapshots/{}/transcript", one.snapshot_id().as_str());
        let good = plant::commit(&store, &[file(&path, "text")]);
        let good = good.as_str();
        let tree = crate::git(&store, &["rev-parse", &format!("{good}^{{tree}}")]);
        let blob = plant::object(&store, "blob", b"text");
        let tag = format!("object {good}\ntype commit\ntag x\ntagger a <a@b> 1 +0000\n\nx\n");
        let tag = plant::object(&store, "tag", tag.as_bytes());
        let nobody = "1".repeat(good.len());
        let with = |files: &[File]| plant::commit(&store, files).as_str().to_string();
        let link_to_it = plant::with_mode("160000", &path, &nobody);
        for (what, id, is_whole) in [
            ("a transcript", good.to_string(), true),
            ("a directory", with(&[file(format!("{path}/x"), "")]), false),
            ("a submodule", with(&[link_to_it]), false),
            ("nothing there", with(&[file("format", "")]), false),
            ("a tree", tree.trim_end().to_string(), false),
            ("a blob", blob, false),
            ("a tag", tag, false),
            ("no object", nobody.clone(), false),
            ("no ID", "nonsense".to_string(), false),
        ] {
            write(&format!("{store}/{name}"), format!("{id}\n").as_bytes());
            let without = usize::from(!is_whole);
            assert_eq!(opened(&fixture, 2), (1, without), "{format} {what}");
        }
    }
}

/// Another program that replaces the snapshot of session 1 by a longer one, in the ledger and in the ref of the session,
/// each time that `status` is about to read the refs of the sessions, up to `times`. It gives how often that was.
fn replacing_writer(fixture: &Fixture, times: usize) -> (Meanwhile, Rc<Cell<usize>>) {
    let done = Rc::new(Cell::new(0));
    let count = Rc::clone(&done);
    let (code, layout) = (fixture.code.clone(), fixture.layout());
    let writer = move |args: &[&str]| {
        if count.get() == times || !args.contains(&"refs/register/sessions") {
            return;
        }
        count.set(count.get() + 1);
        let mut host = real(&code);
        let mut store = Store::new(&mut host, &layout, Default::default());
        let head = store.ledger_head().unwrap();
        let old = store.read_session(&session(1)).unwrap().unwrap();
        let text = redacted(&"x".repeat(10 + count.get()));
        let next = snapshot(&session(1), count.get() as u64, &text);
        let mut plan = adding(head, vec![entry(&next.manifest)]);
        let old = Some(old.commit().clone());
        plan.replace_session(&session(1), old, vec![next]).unwrap();
        store.apply(&plan, Locked::Held).unwrap();
    };
    (Box::new(writer), done)
}

/// A store with two sessions whose transcripts are here, and one whose transcript is not.
fn with_two_of_three(records: Vec<Record>) -> Fixture {
    let fixture = Fixture::with_store("sha1");
    let text = redacted("text");
    let one = |number: u64| snapshot(&session(number), 1, &text);
    let elsewhere = entry(&manifest(&session(3), 1, b"elsewhere"));
    let entries = vec![entry(&one(1).manifest), entry(&one(2).manifest), elsewhere];
    let mut plan = adding(None, [entries, records].concat());
    for number in [1, 2] {
        let of = session(number);
        plan.replace_session(&of, None, vec![one(number)]).unwrap();
    }
    apply(&fixture, &plan);
    fixture
}

/// The first row about what is recorded and the JSON, each beside a writer that moves the store so many times.
fn beside_a_writer(
    fixture: impl Fn() -> Fixture,
    times: usize,
    row: usize,
) -> (String, Json, usize) {
    let run = |arguments: &[&str]| {
        let fixture = fixture();
        let (writer, done) = replacing_writer(&fixture, times);
        let mut machine = watched(real(&fixture.code));
        machine.meanwhile = Some(writer);
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        (ran, done.get())
    };
    let (ran, done) = run(&["status"]);
    let line = ran.out.lines().nth(2 + row).unwrap()[14..].to_string();
    let json = run(&["status", "--json"]).0.json();
    (line, json.get("recorded").unwrap().clone(), done)
}

fn bounds(json: &Json) -> Vec<&str> {
    let names = json.get("lowerBounds").unwrap().as_array().unwrap();
    names.iter().map(|name| name.as_str().unwrap()).collect()
}

// REQ-QUERY-009, REQ-STORE-007: a capture that replaces the snapshot of a session between the two looks of `status`, at
// the ledger and at the refs of the sessions, makes no transcript missing. `status` starts over, three times at most, and
// a number that it then could not establish is said to be a lower bound.
#[test]
fn a_store_that_moves_between_the_two_looks_is_read_again() {
    let fixture = || with_two_of_three(vec![]);
    for (times, writes) in [(0, 0), (1, 1), (3, 3)] {
        let (row, json, done) = beside_a_writer(fixture, times, 0);
        assert_eq!(row, "3 sessions, 1 without a transcript here", "{times}");
        let without = json.get("sessionsWithoutTranscript").unwrap();
        assert_eq!(without.as_u64(), Some(1), "{times}");
        assert_eq!((bounds(&json), done), (vec![], writes), "{times}");
    }
    let (row, json, done) = beside_a_writer(fixture, usize::MAX, 0);
    assert_eq!(done, 4, "one look and three more");
    // Session 3 has no ref at all. Of the others only this much is known.
    assert_eq!(row, "3 sessions, at least 1 without a transcript here");
    let without = json.get("sessionsWithoutTranscript").unwrap();
    assert_eq!(without.as_u64(), Some(1));
    assert_eq!(bounds(&json), ["sessionsWithoutTranscript"]);
}

// REQ-QUERY-009, REQ-STORE-007: the same for a ledger that is counted by name.
#[test]
fn a_large_store_that_moves_is_read_again_too() {
    let fixture = || with_two_of_three(filling(MAX_OPENED));
    let (row, json, _) = beside_a_writer(fixture, 1, 1);
    assert_eq!(row, "3 sessions named, 2 with content here");
    assert_eq!(bounds(&json), [""; 0]);
    let (row, json, done) = beside_a_writer(fixture, usize::MAX, 1);
    assert_eq!(done, 4);
    assert_eq!(row, "3 sessions named, at least 2 with content here");
    assert_eq!(bounds(&json), ["sessionsWithContentHere"]);
}

// REQ-NFR-008: the ceiling of the store and its look at the modes hold here too.
#[test]
fn a_ledger_with_another_mode_is_not_counted() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let record = link(1, 1, 0);
    let bad = plant::with_mode("120000", record.path(), "/etc/passwd");
    let id = plant::commit(&store, &[bad, ledger_format()]);
    plant::point(&store, LEDGER_REF, id.as_str());
    let error = read(&fixture, 0).unwrap_err().to_string();
    assert!(error.contains(record.path()) && error.contains("regular file"));
}

// REQ-NFR-008, REQ-NFR-007: also in a ledger that is only counted, a wrong path and a newer format are noticed.
#[test]
fn a_ledger_that_is_not_one_is_refused_by_name_too() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let good = link(1, 1, 0);
    let record = file(good.path(), good.encode());
    for (files, what) in [
        (
            vec![record.clone(), ledger_format(), file("x\u{1b}", "")],
            "x\\u{1b}",
        ),
        (
            vec![record.clone(), file("format", "gitregister-ledger 2\n")],
            "format 1",
        ),
        (vec![record], "format: this file is missing"),
    ] {
        let id = plant::commit(&store, &files);
        plant::point(&store, LEDGER_REF, id.as_str());
        for limit in [0, 10] {
            let error = read(&fixture, limit).unwrap_err();
            assert!(matches!(error, StoreError::Ledger { .. }));
            assert!(error.to_string().contains(what), "{error}");
        }
    }
}

// REQ-NFR-005: the numbers for the report, on request:
//
// `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli measure -- --nocapture`
#[test]
fn measure() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    for (what, per_commit) in [("one link a commit", 1), ("two links a commit", 2)] {
        let fixture = Fixture::with_store("sha1");
        let store = fixture.store();
        let links = (0..100_000).map(|number| link(number / per_commit, number / 50, number));
        let entries = (0..2_000).map(|number| entry(&manifest(&session(number), 1, b"x")));
        let files = links.chain(entries);
        let files = files.map(|record| file(record.path(), record.encode()));
        let files: Vec<File> = files.chain([ledger_format()]).collect();
        let id = plant::commit(&store, &files);
        plant::point(&store, LEDGER_REF, id.as_str());
        let mut times: Vec<_> = (0..20)
            .map(|_| {
                let start = std::time::Instant::now();
                let ran = fixture.run(&["status"]);
                assert_eq!(ran.status, 0);
                start.elapsed()
            })
            .collect();
        times.sort();
        println!(
            "{what}: median {:?}, 95th percentile {:?}",
            times[10], times[18]
        );
        println!("{}", fixture.run(&["status"]).out);
        let mut machine = watched(real(&fixture.code));
        crate::run_on(&["status"], &mut machine);
        for call in &machine.calls {
            println!("  {call}");
        }
    }
}

// REQ-NFR-006
#[test]
fn a_git_that_fails_is_an_error_and_not_a_count() {
    use register_host::fake::{Call, FakeHost};
    use register_host::{Output, Repo};
    let mut host = FakeHost::new();
    let head = "a".repeat(40);
    let args = [
        "for-each-ref",
        "--format=%(objectname) %(objecttype)",
        "refs/register/ledge[r]",
    ];
    let answer = |status: i32, text: String| {
        Ok(Output {
            status,
            stdout: text.into_bytes(),
            stderr: b"secret".to_vec(),
        })
    };
    host.expect(
        Call::git(Repo::Store, &args, b""),
        answer(0, format!("{head} commit\n")),
    );
    let args = [
        "for-each-ref",
        "--format=%(refname) %(objectname)",
        "refs/register/ledger",
        "refs/register/sessions",
        "refs/register/remotes",
        "refs/register/tmp",
    ];
    let none = Output {
        status: 0,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    host.expect(Call::git(Repo::Store, &args, b""), Ok(none));
    // The ledger again: it did not move.
    let args = [
        "for-each-ref",
        "--format=%(objectname) %(objecttype)",
        "refs/register/ledge[r]",
    ];
    host.expect(
        Call::git(Repo::Store, &args, b""),
        answer(0, format!("{head} commit\n")),
    );
    let args = ["ls-tree", "-r", "-z", &head];
    host.expect(
        Call::git(Repo::Store, &args, b""),
        answer(128, String::new()),
    );
    let error = recorded::read(&mut host, &crate::machines::layout(), 5).unwrap_err();
    let failed = HostError::GitFailed {
        operation: "ls-tree",
        status: 128,
    };
    assert_eq!(error, StoreError::Host(failed));
}
