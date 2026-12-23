//! Counting a ledger by the paths of its records, compared with opening all of them.

use register_cli::status::recorded;
use register_cli::tally::{Opening, Paths, Tally};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::{Body, Link, LinkKind, Record};
use register_host::{Applied, HostError, Locked, RealHost, Store, StoreError};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::machines::watched;
use crate::make::{
    adding, at, commit, entry, link, manifest, redacted, session, snapshot, tombstone, void,
};
use crate::plant::{self, File, file, ledger_format, record_path};
use crate::{Fixture, real, write};

/// Files of a tree by path, as Git lists them.
fn listed(files: &[File]) -> Vec<u8> {
    let mut paths: Vec<&[u8]> = files.iter().map(|file| &*file.path).collect();
    paths.sort();
    let ended = paths.into_iter().map(|path| [path, b"\0"].concat());
    ended.collect::<Vec<_>>().concat()
}

fn ledger_of(files: &[File]) -> Ledger {
    let leaves = files.iter().map(|file| Leaf {
        path: std::str::from_utf8(&file.path).unwrap(),
        mode: MODE_FILE,
        content: Content::Bytes(&file.content),
    });
    Ledger::read(leaves).unwrap()
}

/// The files that opening some commits and sessions reads.
fn part(files: &[File], opening: &Opening) -> Vec<File> {
    let Opening::Some(groups) = opening else {
        return files.to_vec();
    };
    let (commits, sessions) = Paths::read(&listed(files)).unwrap().members(*groups);
    let is_in = |file: &&File| {
        let path = std::str::from_utf8(&file.path).unwrap();
        let mut parts = path.split('/');
        let (class, key) = (parts.next().unwrap(), parts.nth(1).unwrap_or_default());
        match class {
            "links" | "voids" => commits.iter().any(|commit| commit.as_str() == key),
            "sessions" | "tombstones" => sessions.iter().any(|session| session.as_str() == key),
            class => class == "format",
        }
    };
    files.iter().filter(is_in).cloned().collect()
}

/// What is counted when at most `limit` records are opened, and how many were.
fn count(files: &[File], limit: usize) -> (Tally, usize) {
    let paths = Paths::read(&listed(files)).unwrap();
    let opening = paths.opening(limit);
    let opened = part(files, &opening);
    (paths.tally(&opening, &ledger_of(&opened)), opened.len() - 1)
}

fn files_of(records: &[Record]) -> Vec<File> {
    let mut files: Vec<File> = records
        .iter()
        .map(|record| file(record.path(), record.encode()))
        .collect();
    files.push(ledger_format());
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    files
}

/// A link that answers voids of its pair.
fn answer(commit_number: u64, session_number: u64, voids: &[&Record]) -> Record {
    let link = Link::new(
        commit(commit_number),
        session(session_number),
        LinkKind::Manual,
        vec![],
        None,
        voids.iter().map(|void| void.id().clone()).collect(),
        at(9),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// Which of the numbers of sessions, linked and withdrawn pairs may be too low, as the digits of a binary number.
fn numbers(tally: &Tally) -> [usize; 6] {
    let sessions = tally.sessions.len();
    let (linked, withdrawn) = (tally.linked, tally.withdrawn);
    let more = [tally.more_sessions, tally.more_linked, tally.more_withdrawn];
    let more = more
        .iter()
        .fold(0, |all, more| all * 2 + usize::from(*more));
    [
        sessions,
        linked,
        withdrawn,
        tally.newer,
        tally.not_opened,
        more,
    ]
}

/// What a ledger holds, its records, and the numbers when all of them are opened and when none is.
type Case = (&'static str, Vec<Record>, [usize; 6], [usize; 6]);

// REQ-QUERY-009: each kind of commit and session, opened or not. The numbers are sessions, linked pairs, withdrawn
// pairs, records of a newer format, records not opened, and which of the first three there may be more of (4, 2 and 1).
#[test]
fn each_case_is_counted() {
    let one = manifest(&session(1), 1, b"x");
    let gone = one.snapshot_id().clone();
    let withdrawal = void(1, 1, 1);
    let cases: Vec<Case> = vec![
        ("nothing", vec![], [0; 6], [0; 6]),
        (
            "one link",
            vec![link(1, 1, 0)],
            [0, 1, 0, 0, 0, 0],
            [0, 1, 0, 0, 1, 0],
        ),
        (
            "two sessions of a commit",
            vec![link(1, 1, 0), link(1, 2, 0)],
            [0, 2, 0, 0, 0, 0],
            [0, 1, 0, 0, 2, 2],
        ),
        (
            "two observations of a pair",
            vec![link(1, 1, 0), link(1, 1, 1)],
            [0, 1, 0, 0, 0, 0],
            [0, 1, 0, 0, 2, 2],
        ),
        (
            "a withdrawn pair",
            vec![link(1, 1, 0), withdrawal.clone()],
            [0, 0, 1, 0, 0, 0],
            [0, 0, 0, 0, 2, 3],
        ),
        (
            "a void alone",
            vec![withdrawal.clone()],
            [0, 0, 1, 0, 0, 0],
            [0, 0, 0, 0, 1, 3],
        ),
        (
            "linked again",
            vec![withdrawal.clone(), answer(1, 1, &[&withdrawal])],
            [0, 1, 0, 0, 0, 0],
            [0, 0, 0, 0, 2, 3],
        ),
        (
            "a session",
            vec![entry(&one)],
            [1, 0, 0, 0, 0, 0],
            [1, 0, 0, 0, 1, 0],
        ),
        (
            "a session with two snapshots",
            vec![entry(&one), entry(&manifest(&session(1), 2, b"y"))],
            [1, 0, 0, 0, 0, 0],
            [1, 0, 0, 0, 2, 0],
        ),
        (
            "a purged session",
            vec![entry(&one), tombstone(1, None)],
            [0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 2, 4],
        ),
        (
            "a scrubbed snapshot beside another",
            vec![
                entry(&one),
                entry(&manifest(&session(1), 2, b"y")),
                tombstone(1, Some(gone)),
            ],
            [1, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 3, 4],
        ),
    ];
    for (what, records, opened, by_name) in cases {
        let files = files_of(&records);
        assert_eq!(numbers(&count(&files, records.len()).0), opened, "{what}");
        assert_eq!(numbers(&count(&files, 0).0), by_name, "{what}");
    }
}

// REQ-QUERY-009: what does not fit is left out by groups, and the numbers that the others settle stay exact.
#[test]
fn a_group_that_is_too_large_leaves_the_others_exact() {
    let mut records = vec![
        entry(&manifest(&session(1), 1, b"x")),
        tombstone(1, None),
        link(1, 1, 0),
        void(1, 1, 1),
        void(1, 2, 1),
    ];
    records.extend((0..4).map(|number| link(2, number, 0)));
    records.push(link(3, 1, 0));
    let files = files_of(&records);
    for (limit, expected, opened) in [
        (0, [0, 2, 0, 0, 10, 7], 0),
        (1, [0, 2, 0, 0, 10, 7], 0),
        (2, [0, 2, 0, 0, 8, 3], 2),
        (4, [0, 2, 0, 0, 8, 3], 2),
        (5, [0, 2, 2, 0, 5, 2], 5),
        (8, [0, 2, 2, 0, 5, 2], 5),
        (9, [0, 5, 2, 0, 1, 0], 9),
        (10, [0, 5, 2, 0, 0, 0], 10),
    ] {
        let (tally, count) = count(&files, limit);
        assert_eq!((numbers(&tally), count), (expected, opened), "{limit}");
    }
}

// REQ-QUERY-009, REQ-NFR-007
#[test]
fn a_newer_format_is_counted_where_it_shows() {
    let of = commit(1);
    let newer = format!(r#"{{"commit":"{}","t":"link","v":2}}"#, of.as_str());
    let note = r#"{"t":"note","v":1}"#;
    let mut files = files_of(&[link(2, 1, 0)]);
    files.push(file(
        record_path("links", of.as_str(), newer.as_bytes()),
        newer,
    ));
    files.push(file(
        record_path("notes", of.as_str(), note.as_bytes()),
        note,
    ));
    assert_eq!(numbers(&count(&files, 3).0), [0, 1, 0, 2, 0, 0]);
    // By its name the first is a link like any other. That is what `not_opened` warns of.
    assert_eq!(numbers(&count(&files, 2).0), [0, 2, 0, 1, 2, 0]);
}

// REQ-QUERY-009, REQ-NFR-005: for generated ledgers, never more than the limit is opened, an answer that claims to be
// exact is, and any other is a lower bound.
#[test]
fn counting_by_name_agrees_with_opening_everything() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    let (mut exact, mut bounds) = (0, 0);
    for _ in 0..3_000 {
        let mut records = Vec::new();
        for _ in 0..next(14) {
            let (c, s, t) = (next(6), next(3), next(3));
            records.push(match next(9) {
                0..=3 => link(c, s, t),
                4 => void(c, s, t),
                5 => answer(c, s, &[&void(c, s, t)]),
                6 | 7 => entry(&manifest(&session(s), t, b"x")),
                _ => {
                    let scrubbed = manifest(&session(s), t, b"x").snapshot_id().clone();
                    tombstone(s, (t > 0).then_some(scrubbed))
                }
            });
        }
        let files = files_of(&records);
        let all = files.len() - 1;
        let (truth, opened) = count(&files, all);
        assert_eq!((opened, numbers(&truth)[4..].to_vec()), (all, vec![0, 0]));
        let limit = next(all as u64 + 1) as usize;
        let (tally, opened) = count(&files, limit);
        assert!(opened <= limit);
        assert_eq!(opened + tally.not_opened, all);
        let is_known = |session| truth.sessions.contains_key(session);
        assert!(tally.sessions.keys().all(is_known));
        for (has_more, counted, there_are) in [
            (
                tally.more_sessions,
                tally.sessions.len(),
                truth.sessions.len(),
            ),
            (tally.more_linked, tally.linked, truth.linked),
            (tally.more_withdrawn, tally.withdrawn, truth.withdrawn),
        ] {
            if has_more {
                bounds += 1;
                assert!(counted <= there_are);
            } else {
                exact += 1;
                assert_eq!(counted, there_are);
            }
        }
    }
    assert!(exact > 500 && bounds > 500, "{exact} {bounds}");
}

// REQ-NFR-008: a tree can have any path.
#[test]
fn a_path_that_no_record_has_is_refused() {
    let id = "a".repeat(64);
    let good = format!("links/aa/{}/{id}", "a".repeat(40));
    assert!(Paths::read(format!("format\0{good}\0").as_bytes()).is_ok());
    for path in [
        "x".to_string(),
        format!("{good}/x"),
        good.replace("/aa/", "/ab/"),
        format!("sessions/aa/{}/{id}", "a".repeat(40)),
        format!("tombstones/aa/{}/{id}", "a".repeat(40)),
        "Links/aa".to_string(),
    ] {
        let listing = format!("{good}\0{path}\0");
        assert_eq!(Paths::read(listing.as_bytes()), Err(path));
    }
    let bad = [good.as_bytes(), b"\0links/\xff\0"].concat();
    assert_eq!(Paths::read(&bad), Err("links/\u{fffd}".to_string()));
}

fn read(fixture: &Fixture, limit: usize) -> Result<recorded::Recorded, StoreError> {
    recorded::read(&mut real(&fixture.code), &fixture.layout(), limit)
}

fn apply(fixture: &Fixture, plan: &register_core::plan::StorePlan<'_>) {
    let layout = fixture.layout();
    let mut host: RealHost = real(&fixture.code);
    let mut store = Store::new(&mut host, &layout, Default::default());
    let applied = store.apply(plan, Locked::Held).unwrap();
    assert!(matches!(applied, Applied::Done(_)));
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
        let all = read(&fixture, 4).unwrap();
        assert_eq!((all.tally.sessions.len(), all.without_transcript), (3, 2));
        assert!(!all.more_without_transcript);
        assert_eq!(all.tally.not_opened, 0);
        // By name it is not known which snapshot is shown, so any content counts.
        let by_name = read(&fixture, 3).unwrap();
        assert_eq!(
            (by_name.tally.sessions.len(), by_name.without_transcript),
            (3, 1)
        );
        assert!(by_name.more_without_transcript);
        assert_eq!(by_name.tally.not_opened, 4);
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
        // What the ref names, and whether it counts when the snapshot is known and when it is not.
        for (what, id, by_snapshot, by_name) in [
            ("a transcript", good.to_string(), true, true),
            (
                "a directory",
                with(&[file(format!("{path}/x"), "")]),
                false,
                true,
            ),
            ("a submodule", with(&[link_to_it]), false, true),
            ("nothing there", with(&[file("format", "")]), false, true),
            ("a tree", tree.trim_end().to_string(), false, false),
            ("a blob", blob, false, false),
            ("a tag", tag, false, false),
            ("no object", nobody.clone(), false, false),
            ("no ID", "nonsense".to_string(), false, false),
        ] {
            write(&format!("{store}/{name}"), format!("{id}\n").as_bytes());
            for (limit, counts) in [(2, by_snapshot), (1, by_name)] {
                let read = read(&fixture, limit).unwrap();
                assert_eq!(read.tally.sessions.len(), 1);
                let without = usize::from(!counts);
                assert_eq!(read.without_transcript, without, "{format} {what} {limit}");
                // Without the snapshot only what is missing is certain.
                let is_open = limit == 1 && counts;
                assert_eq!(read.more_without_transcript, is_open, "{what} {limit}");
            }
        }
    }
}

// REQ-QUERY-009: the refs of the sessions are read once, before anything else but the ledger's own, and then only commits
// are asked for. So a session that moves meanwhile is counted as it was.
#[test]
fn a_session_that_moves_while_it_is_counted_is_seen_in_one_state() {
    let fixture = Fixture::with_store("sha1");
    let of = [session(1), session(2)];
    let text = redacted("text");
    let one = |number: usize| snapshot(&of[number], 1, &text);
    let entries = [0, 1].map(|number| entry(&one(number).manifest));
    let mut plan = adding(None, entries.to_vec());
    for (number, of) in of.iter().enumerate() {
        plan.replace_session(of, None, vec![one(number)]).unwrap();
    }
    apply(&fixture, &plan);
    let mut machine = watched(real(&fixture.code));
    let layout = fixture.layout();
    let read = recorded::read(&mut &mut machine, &layout, 5).unwrap();
    assert_eq!((read.without_transcript, read.tally.sessions.len()), (0, 2));
    let refs: Vec<usize> = machine
        .calls
        .iter()
        .enumerate()
        .filter(|(_, call)| call.contains("refs/register/"))
        .map(|(at, _)| at)
        .collect();
    assert_eq!(refs, [0, 1], "{:?}", machine.calls);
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

// REQ-NFR-005: the records that are settled by their names are not read, and the others are.
#[test]
fn only_what_the_names_do_not_settle_is_opened() {
    let fixture = Fixture::with_store("sha1");
    let mut records: Vec<Record> = (0..20).map(|number| link(number, number, 0)).collect();
    records.push(link(3, 99, 0));
    records.push(void(4, 4, 1));
    apply(&fixture, &adding(None, records));

    let mut machine = watched(real(&fixture.code));
    let layout = fixture.layout();
    let read = recorded::read(&mut &mut machine, &layout, 5).unwrap();
    assert_eq!(numbers(&read.tally), [0, 20, 1, 0, 18, 0]);
    let git: Vec<&str> = machine.calls.iter().map(|call| call.as_str()).collect();
    let head = "for-each-ref --format=%(objectname) %(objecttype) refs/register/ledger";
    assert_eq!(git.len(), 7, "{git:?}");
    assert_eq!(git[0], format!("Store: git {head}"));
    let sessions = "for-each-ref --format=%(refname) %(objectname) refs/register/sessions";
    assert_eq!(git[1], format!("Store: git {sessions}"));
    assert!(git[2].starts_with("Store: git ls-tree -r -z "));
    let rest = ["--batch-check", "--batch", "--batch-check", "--batch"];
    assert_eq!(
        git[3..],
        rest.map(|option| format!("Store: git cat-file {option}"))
    );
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
    // Singles, as in the fixture of the host, and then the case in which the names settle nothing.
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
        LEDGER_REF,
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
        "refs/register/sessions",
    ];
    let none = Output {
        status: 0,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    host.expect(Call::git(Repo::Store, &args, b""), Ok(none));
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
