//! Reading the ledger.

use std::collections::BTreeMap;
use std::path::Path;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::Record;
use register_host::{LedgerPart, Limits, Store};
use register_kernel::names::LEDGER_REF;

use crate::make::{self, link, manifest, session, tombstone, void};
use crate::plant::{self, File, file, ledger_format, record_path};
use crate::support::collect;
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host};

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
