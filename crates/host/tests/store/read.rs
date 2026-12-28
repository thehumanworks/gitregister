//! Reading the ledger.

use std::collections::BTreeMap;
use std::path::Path;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE, TreeProblem};
use register_core::record::Record;
use register_host::{HostError, LedgerPart, Limits, Object, ObjectKind, Output, Store, StoreError};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::make::{self, link, manifest, session, tombstone, void};
use crate::plant::{self, File, file, ledger_format, record_path};
use crate::support::collect;
use crate::watched::{Fault, Watched};
use crate::{FORMATS, Fixture, host};

// REQ-NFR-007, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): a newer format is told from damage, and costs one command.
#[test]
fn a_ledger_of_a_newer_format_is_known_by_its_first_file() {
    for object_format in FORMATS {
        let mut fixture = Fixture::new(object_format);
        for (format, is_newer) in [
            ("gitregister-ledger 1\n", false),
            ("gitregister-ledger 2\n", true),
            ("gitregister-ledger 10\n", true),
            ("gitregister-ledger 100000000000000000000000000\n", true),
            ("gitregister-ledger 0\n", false),
            ("gitregister-ledger 02\n", false),
            ("gitregister-ledger \n", false),
            ("gitregister", false),
            ("gitregister-ledger 2", false),
            ("gitregister-ledger two\n", false),
            ("gitregister-session 2\n", false),
            ("", false),
        ] {
            let commit = plant::commit(&fixture.layout.store(), &[file("format", format)]);
            let mut watched = Watched::new(host(&fixture.code));
            let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
            let found = store.is_ledger_newer(&commit);
            assert_eq!(found, Ok(is_newer), "{format:?}");
            assert_eq!(watched.git.len(), 1);
        }
        let files = [file("x", "gitregister-ledger 2\n")];
        let other = plant::commit(&fixture.layout.store(), &files);
        assert!(fixture.store().is_ledger_newer(&other).is_err());
    }
}

/// Numbers that look random and are the same in every run.
pub struct Numbers(u64);

impl Numbers {
    pub fn new(seed: u64) -> Numbers {
        Numbers(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) % bound
    }
}

/// How many commits and sessions the generated records are about. They are few, so that records meet.
const COMMITS: u64 = 6;
const SESSIONS: u64 = 3;

/// A valid record about one of the commits or sessions.
pub fn any_record(numbers: &mut Numbers) -> Record {
    let (commit, of, at) = (
        numbers.below(COMMITS),
        numbers.below(SESSIONS),
        numbers.below(4),
    );
    let snapshot = manifest(&session(of), at, b"text");
    match numbers.below(8) {
        0..4 => link(commit, of, at),
        4 => void(commit, of, at),
        5 | 6 => make::entry(&snapshot),
        _ => tombstone(of, (at > 0).then(|| snapshot.snapshot_id().clone())),
    }
}

/// Records of newer versions: of a known type, and of an unknown one in a class of its own.
fn newer_files() -> Vec<File> {
    let commit = make::commit(1);
    let link = format!(r#"{{"commit":"{}","t":"link","v":2}}"#, commit.as_str());
    let note = r#"{"t":"note","v":1}"#;
    vec![
        file(record_path("links", commit.as_str(), link.as_bytes()), link),
        file(record_path("notes", commit.as_str(), note.as_bytes()), note),
    ]
}

fn files_of(records: &[Record]) -> Vec<File> {
    let records = records.iter();
    let files = records.map(|record| file(record.path(), record.encode()));
    files.chain([ledger_format()]).collect()
}

/// The same files as a value, without the store.
fn ledger_of(files: &[File]) -> Ledger {
    let by_path: BTreeMap<&[u8], &File> = files.iter().map(|file| (&*file.path, file)).collect();
    let leaves = by_path.values().map(|file| Leaf {
        path: std::str::from_utf8(&file.path).unwrap(),
        mode: MODE_FILE,
        content: Content::Bytes(&file.content),
    });
    Ledger::read(leaves).unwrap()
}

// REQ-STORE-002
#[test]
fn a_new_store_has_no_ledger_and_no_session() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        assert_eq!(fixture.head(), None);
        let none = fixture.store().read_session(&session(1)).unwrap();
        assert!(none.is_none());
        let none = fixture.store().read_session_content(&session(1), None);
        assert!(none.unwrap().is_none());
    }
}

// REQ-STORE-002, REQ-STORE-006, REQ-NFR-007
#[test]
fn a_part_of_a_ledger_answers_like_the_whole() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        for seed in 1..9 {
            let mut numbers = Numbers::new(seed);
            let count = numbers.below(40);
            let records: Vec<Record> = (0..count).map(|_| any_record(&mut numbers)).collect();
            let mut files = files_of(&records);
            let has_newer = seed % 2 == 0;
            if has_newer {
                files.extend(newer_files());
            }
            let commit = plant::commit(&store, &files);
            plant::point(&store, LEDGER_REF, commit.as_str());
            assert_eq!(fixture.head().as_ref(), Some(&commit));
            let whole = fixture.store().read_ledger(&commit).unwrap();
            assert_eq!(whole, ledger_of(&files), "seed {seed}");
            assert_eq!(whole.unknown_format(), if has_newer { 2 } else { 0 });

            // One commit or session that the ledger does not know, too.
            let commits: Vec<CommitId> = (0..=COMMITS)
                .filter(|_| numbers.below(3) == 0)
                .map(make::commit)
                .collect();
            let sessions: Vec<u64> = (0..=SESSIONS).filter(|_| numbers.below(2) == 0).collect();
            let ids: Vec<SessionId> = sessions.iter().map(|n| session(*n).id().clone()).collect();
            let LedgerPart {
                ledger: part,
                has_unknown_classes,
            } = fixture
                .store()
                .read_ledger_part(&commit, &commits, &ids)
                .unwrap();
            assert_eq!(has_unknown_classes, has_newer);
            for commit in &commits {
                assert_eq!(part.pairs_of_commit(commit), whole.pairs_of_commit(commit));
                for of in 0..SESSIONS {
                    let of = session(of);
                    assert_eq!(part.pair(commit, &of), whole.pair(commit, &of));
                }
            }
            for of in &sessions {
                assert_eq!(part.session(&session(*of)), whole.session(&session(*of)));
            }
            // It holds exactly the records of these directories, those of unknown format among them.
            let is_wanted = |path: &str| {
                let of_commit = path.starts_with("links/") || path.starts_with("voids/");
                let of_session = path.starts_with("sessions/") || path.starts_with("tombstones/");
                path == "format"
                    || of_commit && commits.iter().any(|id| path.contains(id.as_str()))
                    || of_session && ids.iter().any(|id| path.contains(id.as_str()))
            };
            let expected = whole.files().filter(|(path, _)| is_wanted(path));
            assert!(part.files().eq(expected), "seed {seed}");
        }
    }
}

// REQ-NFR-005: what is read for one commit is the same in a ledger 100 times as large.
#[test]
fn the_cost_of_a_part_does_not_follow_the_size_of_the_ledger() {
    let mut asked = Vec::new();
    for others in [20, 2000] {
        let mut fixture = Fixture::new("sha1");
        let mut records = vec![link(1, 1, 0), void(1, 2, 0), tombstone(1, None)];
        records.extend((0..others).map(|number| link(100 + number, number, 0)));
        let commit = plant::commit(&fixture.layout.store(), &files_of(&records));
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let part = store
            .read_ledger_part(&commit, &[make::commit(1)], &[session(1).id().clone()])
            .unwrap();
        assert_eq!(part.ledger.len(), 3);
        let content = watched.asked("--batch").len();
        // The three records, `format`, and the directories on the way: the top, and three levels for the link, the void
        // and the tombstone.
        assert!(content <= 3 + 1 + 1 + 9, "{content}");
        asked.push((content, watched.asked("--batch-check").len(), watched.calls));
        drop(watched);
        assert_eq!(fixture.head(), None);
    }
    // The directory `links/<cc>` may be there or not in the small one for a commit without a link.
    assert_eq!(asked[0], asked[1]);
}

// REQ-STORE-007: a reader sees one state, and changes nothing.
#[test]
fn a_reader_stays_with_the_commit_that_it_started_from() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let first = plant::commit(&store, &files_of(&[link(1, 1, 0)]));
        plant::point(&store, LEDGER_REF, first.as_str());
        let head = fixture.head().unwrap();
        let second = plant::commit(&store, &files_of(&[link(1, 1, 0), link(1, 2, 0)]));
        plant::point(&store, LEDGER_REF, second.as_str());

        let files = |directory: &str| {
            let mut files = BTreeMap::new();
            collect(Path::new(directory), Path::new("/none"), &mut files);
            files
        };
        let before = files(&store);
        let whole = fixture.store().read_ledger(&head).unwrap();
        let commits = [make::commit(1)];
        let part = fixture.store().read_ledger_part(&head, &commits, &[]);
        assert_eq!((whole.len(), part.unwrap().ledger.len()), (1, 1));
        let now = fixture.head().unwrap();
        assert_eq!(fixture.store().read_ledger(&now).unwrap().len(), 2);
        assert_eq!(files(&store), before);
    }
}

// REQ-NFR-005, REQ-NFR-008: more records than are asked for at once give the same ledger and the same errors as few.
#[test]
fn many_records_are_read_like_few() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let records: Vec<Record> = (0..2_100).map(|n| link(n, n % 7, 0)).collect();
    let mut files = files_of(&records);
    files.extend(newer_files());
    let good = plant::commit(&store, &files);
    let read = |commit: &CommitId, arrange: &dyn Fn(&mut Watched)| {
        let mut watched = Watched::new(host(&fixture.code));
        arrange(&mut watched);
        let read = Store::new(&mut watched, &fixture.layout, Limits::default()).read_ledger(commit);
        (read, watched)
    };

    let (whole, watched) = read(&good, &|_| {});
    assert_eq!(whole.unwrap(), ledger_of(&files));
    let is_content = |(args, _): &&(Vec<String>, Vec<u8>)| args[1] == "--batch";
    assert!(watched.git.iter().filter(is_content).count() > 1);
    assert_eq!(watched.asked("--batch").len(), files.len());

    // Whichever call fails, the first and the last question for records among them, and also when an answer is not
    // whole, which is noticed beside the next question.
    for at in 1..=watched.calls {
        let (failed, _) = read(&good, &|watched| watched.fault = Some((at, Fault::Fails)));
        let error = failed.unwrap_err();
        assert!(matches!(error, StoreError::Host(_)), "call {at}: {error:?}");
    }
    let empty = || Output {
        status: 0,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let (failed, _) = read(&good, &|watched| {
        watched.answer = Some(("--batch", empty()))
    });
    let expected = StoreError::Unexpected {
        operation: "cat-file",
    };
    assert_eq!(failed.unwrap_err(), expected);
    // Also when the next question fails meanwhile: what was wrong first is told.
    let next = watched.calls - 2;
    let (failed, watched) = read(&good, &|watched| {
        watched.answer = Some(("--batch", empty()));
        watched.fault = Some((next, Fault::Fails));
    });
    assert!(watched.calls >= next);
    assert_eq!(failed.unwrap_err(), expected);

    // The first problem in path order, whichever question it came with.
    files.sort_by(|one, other| one.path.cmp(&other.path));
    for bad in [[1_000, 2_000], [2_050, 1_500]] {
        let mut files = files.clone();
        for at in bad {
            files[at].content = b"{}".to_vec();
        }
        let commit = plant::commit(&store, &files);
        let (refused, _) = read(&commit, &|_| {});
        let Err(StoreError::Ledger { commit: of, error }) = refused else {
            panic!("a bad record was taken");
        };
        assert_eq!(of, commit);
        assert_eq!(error.path.as_bytes(), files[bad[0].min(bad[1])].path);
        assert!(matches!(error.problem, TreeProblem::Record(_)), "{error:?}");
    }
}

// REQ-NFR-005, REQ-NFR-008: Git ends at an object that is cut off, after it printed those before it. That is told whichever
// question the object belongs to, the first, one between or the last, and never a ledger without the rest.
#[test]
fn git_can_end_within_any_part_of_many_records() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let records: Vec<Record> = (0..2_100).map(|n| link(n, n % 7, 0)).collect();
    let commit = plant::commit(&store, &files_of(&records));
    // Each object in a file of its own, where it can be damaged.
    let packs = format!("{store}/objects/pack");
    for entry in std::fs::read_dir(&packs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|kind| kind == "pack") {
            let pack = std::fs::read(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            std::fs::remove_file(path.with_extension("idx")).unwrap();
            plant::git_with(&store, &["unpack-objects", "-q"], &pack);
        }
    }
    let read = || {
        let mut host = host(&fixture.code);
        Store::new(&mut host, &fixture.layout, Limits::default()).read_ledger(&commit)
    };
    assert_eq!(read().unwrap().len(), records.len());
    let listed = plant::git_with(&store, &["ls-tree", "-r", commit.as_str()], b"");
    let ids: Vec<&str> = listed.lines().map(|line| &line[12..52]).collect();
    for at in [0, 1_023, 1_024, 2_047, 2_048, ids.len() - 1] {
        let path = format!("{store}/objects/{}/{}", &ids[at][..2], &ids[at][2..]);
        let good = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, &good[..good.len() - 5]).unwrap();
        let error = read().unwrap_err();
        let operation = "cat-file";
        let expected = HostError::GitFailed {
            operation,
            status: 128,
        };
        assert_eq!(error, StoreError::Host(expected), "{at}");
        std::fs::write(&path, good).unwrap();
    }
    assert_eq!(read().unwrap().len(), records.len());
}

// REQ-NFR-005, REQ-NFR-008: the names are those of the ledger itself, and the file `format` counts against the limit.
#[test]
fn the_paths_of_a_ledger_are_those_of_its_files() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let mut numbers = Numbers::new(7);
        let records = (0..40).map(|_| any_record(&mut numbers));
        let mut files: BTreeMap<String, File> = records
            .map(|record| {
                let path = record.path().to_string();
                (path.clone(), file(path, record.encode()))
            })
            .collect();
        for newer in newer_files() {
            files.insert(String::from_utf8(newer.path.clone()).unwrap(), newer);
        }
        files.insert("format".to_string(), ledger_format());
        let all: Vec<File> = files.values().cloned().collect();
        let commit = plant::commit(&store, &all);
        let expected: Vec<String> = files.into_keys().collect();
        let mut paths_with = |ledger_files| {
            let limits = Limits {
                ledger_files,
                ..Limits::default()
            };
            fixture.store_with(limits).ledger_paths(&commit)
        };
        assert_eq!(paths_with(1_000_000), Ok(expected.clone()));
        assert_eq!(paths_with(expected.len()), Ok(expected.clone()));
        let limit = expected.len() - 1;
        let commit = commit.clone();
        let error = StoreError::TooLarge {
            commit,
            limit: limit as u64,
        };
        assert_eq!(paths_with(limit), Err(error));
    }
}

// REQ-NFR-008
#[test]
fn a_listing_that_git_would_not_give_is_an_error() {
    let fixture = Fixture::new("sha1");
    let good = format!("100644 blob {}\tformat\0", "1".repeat(40));
    for (listing, is_good) in [
        (good.clone(), true),
        (String::new(), true),
        ("x\0".to_string(), false),
        (good.clone() + "100644 blob 1 format\0", false),
    ] {
        let mut watched = Watched::new(host(&fixture.code));
        let printed = Output {
            status: 0,
            stdout: listing.clone().into_bytes(),
            stderr: Vec::new(),
        };
        watched.answer = Some(("ls-tree", printed));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let paths = store.ledger_paths(&make::commit(1));
        let operation = "ls-tree";
        match is_good {
            true => assert!(paths.is_ok()),
            false => assert_eq!(
                paths,
                Err(StoreError::Unexpected { operation }),
                "{listing}"
            ),
        }
    }
}

// REQ-NFR-008: an object is missing, or it is of a kind and a size. Nothing else counts as being there.
#[test]
fn objects_are_measured_by_name() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let blob = plant::object(&store, "blob", b"12345");
        let nobody = "1".repeat(blob.len());
        let files = [
            file("a/b c", b"12345"),
            plant::with_mode("160000", "module", &nobody),
        ];
        let commit = plant::commit(&store, &files);
        let id = commit.as_str();
        let names = [
            blob.clone(),
            id.to_string(),
            format!("{id}:a"),
            format!("{id}:a/b c"),
            format!("{id}:a/none"),
            format!("{id}:module"),
            nobody,
        ];
        let found = fixture.store().measure(&names).unwrap();
        let shape = |object: &Option<Object>| {
            let object = object.as_ref()?;
            Some((object.kind, object.size, object.id == blob))
        };
        let commit_size = fixture.git(&["cat-file", "-s", id]);
        let tree_size = fixture.git(&["cat-file", "-s", &names[2]]);
        let size = |text: &str| text.trim_end().parse::<u64>().unwrap();
        let expected = [
            Some((ObjectKind::Blob, 5, true)),
            Some((ObjectKind::Commit, size(&commit_size), false)),
            Some((ObjectKind::Tree, size(&tree_size), false)),
            Some((ObjectKind::Blob, 5, true)),
            None,
            None,
            None,
        ];
        assert_eq!(found.iter().map(shape).collect::<Vec<_>>(), expected);
        assert_eq!(fixture.store().measure(&[]), Ok(vec![]));
    }

    let fixture = Fixture::new("sha1");
    for odd in ["x\n", "x blob\n", "x thing 5\n", "", "x ambiguous\n"] {
        let mut watched = Watched::new(host(&fixture.code));
        let printed = Output {
            status: 0,
            stdout: odd.as_bytes().to_vec(),
            stderr: Vec::new(),
        };
        watched.answer = Some(("cat-file", printed));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let operation = "cat-file";
        let found = store.measure(&["x".to_string()]);
        assert_eq!(found, Err(StoreError::Unexpected { operation }), "{odd:?}");
    }
}

// REQ-QUERY-009, REQ-NFR-008: the refs of sessions, and only those that are.
#[test]
fn the_refs_of_all_sessions_are_read_at_once() {
    let mut fixture = Fixture::new("sha1");
    assert_eq!(fixture.store().session_refs(), Ok(BTreeMap::new()));
    let store = fixture.layout.store();
    let commit = plant::commit(&store, &[ledger_format()]);
    let ids = [1, 2, 3].map(|number| session(number).id().clone());
    let names = ids.clone().map(|id| session_ref(id.as_str()).unwrap());
    for name in [
        &*names[0],
        &names[1],
        "refs/register/sessions/ab/other",
        LEDGER_REF,
    ] {
        plant::point(&store, name, commit.as_str());
    }
    // One that is damaged, which Git leaves out.
    let broken = format!("{store}/{}", names[2]);
    std::fs::create_dir_all(broken.rsplit_once('/').unwrap().0).unwrap();
    std::fs::write(&broken, "nonsense").unwrap();
    let mut watched = Watched::new(host(&fixture.code));
    let mut reader = Store::new(&mut watched, &fixture.layout, Limits::default());
    let expected: BTreeMap<SessionId, CommitId> = ids[..2]
        .iter()
        .map(|id| (id.clone(), commit.clone()))
        .collect();
    assert_eq!(reader.session_refs(), Ok(expected));
    assert_eq!(watched.calls, 1);
}
