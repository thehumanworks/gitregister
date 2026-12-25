//! Which directories the reader of a part of the ledger asks Git for, and which it reads.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{TreeError, TreeProblem};
use register_core::record::Record;
use register_host::{Damage, LedgerPart, Limits, Store, StoreError};

use crate::make::{self, entry, link, manifest, session, tombstone, void};
use crate::plant::{self, File, file, ledger_format};
use crate::read::Numbers;
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host};

/// Reads a part, and gives the host that saw it too.
fn read(
    fixture: &Fixture,
    commit: &CommitId,
    limits: Limits,
    commits: &[CommitId],
    sessions: &[SessionId],
) -> (Result<LedgerPart, StoreError>, Watched) {
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, limits);
    let part = store.read_ledger_part(commit, commits, sessions);
    (part, watched)
}

/// The directories of the records about these commits and sessions, and the ones above them but the top (FORMATS
/// section 3).
fn on_the_way(commits: &[CommitId], sessions: &[SessionId]) -> BTreeSet<String> {
    let commits = commits.iter().map(|id| (id.as_str(), ["links", "voids"]));
    let sessions = sessions
        .iter()
        .map(|id| (id.as_str(), ["sessions", "tombstones"]));
    let all = commits.chain(sessions).flat_map(|(id, classes)| {
        let above = &id[..2];
        classes.into_iter().flat_map(move |class| {
            [
                class.to_string(),
                format!("{class}/{above}"),
                format!("{class}/{above}/{id}"),
            ]
        })
    });
    all.collect()
}

/// How far below the top a directory is.
fn level(path: &str) -> usize {
    match path {
        "" => 0,
        path => 1 + path.matches('/').count(),
    }
}

/// The paths of the directories that Git was asked for, in order.
fn paths_asked(watched: &Watched, commit: &CommitId) -> Vec<String> {
    let start = format!("{}:", commit.as_str());
    let asked = watched.asked("--batch-check");
    let paths = asked.iter().filter_map(|name| name.strip_prefix(&start));
    paths.map(str::to_string).collect()
}

/// What Git says about each name: its ID, and its size if it is a tree.
fn trees(fixture: &Fixture, names: &[String]) -> Vec<Option<(String, u64)>> {
    let input: String = names.iter().map(|name| format!("{name}\n")).collect();
    let args = ["cat-file", "--batch-check"];
    let printed = plant::git_with(&fixture.layout.store(), &args, input.as_bytes());
    let one = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        (words[1] == "tree").then(|| (words[0].to_string(), words[2].parse().unwrap()))
    };
    printed.lines().map(one).collect()
}

/// The top and the directories `paths` as one question for each path finds them, the way of the first version of this
/// reader: the path, the ID and the size.
fn found_by_path(
    fixture: &Fixture,
    commit: &CommitId,
    paths: &BTreeSet<String>,
) -> Vec<(String, String, u64)> {
    let paths: Vec<&str> = [""]
        .into_iter()
        .chain(paths.iter().map(String::as_str))
        .collect();
    let name = |path: &&str| match *path {
        "" => format!("{}^{{tree}}", commit.as_str()),
        path => format!("{}:{path}", commit.as_str()),
    };
    let found = trees(fixture, &paths.iter().map(name).collect::<Vec<_>>());
    let found = paths.iter().zip(found);
    found
        .filter_map(|(path, tree)| tree.map(|(id, size)| (path.to_string(), id, size)))
        .collect()
}

/// The IDs of the trees whose content was read, sorted, one that was read twice twice.
fn trees_read(fixture: &Fixture, watched: &Watched) -> Vec<String> {
    let read = trees(fixture, &watched.asked("--batch"));
    let mut read: Vec<String> = read.into_iter().flatten().map(|(id, _)| id).collect();
    read.sort();
    read
}

fn ids_of(found: &[(String, String, u64)]) -> Vec<String> {
    let mut ids: Vec<String> = found.iter().map(|(_, id, _)| id.clone()).collect();
    ids.sort();
    ids
}

fn plant_records(fixture: &Fixture, records: &[Record]) -> CommitId {
    let files = records.iter().map(|one| file(one.path(), one.encode()));
    let files: Vec<File> = files.chain([ledger_format()]).collect();
    plant::commit(&fixture.layout.store(), &files)
}

/// The first `count` numbers whose ID starts with the same two digits as that of number 1, from 1 on.
fn neighbours(count: usize, id: impl Fn(u64) -> String) -> Vec<u64> {
    let start = id(1)[..2].to_string();
    (1..)
        .filter(|number| id(*number).starts_with(&start))
        .take(count)
        .collect()
}

fn commit_neighbours(count: usize) -> Vec<u64> {
    neighbours(count, |number| make::commit(number).as_str().to_string())
}

fn session_neighbours(count: usize) -> Vec<u64> {
    neighbours(count, |number| session(number).id().as_str().to_string())
}

// REQ-NFR-005, REQ-QUERY-002, REQ-QUERY-006: whoever writes messages decides how many sessions they name.
#[test]
fn a_session_or_commit_that_is_not_in_the_ledger_costs_no_question() {
    let fixture = Fixture::new("sha1");
    let sessions: Vec<SessionId> = (2..10_002).map(|n| session(n).id().clone()).collect();
    let commits: Vec<CommitId> = (2..10_002).map(make::commit).collect();
    let all = on_the_way(&commits, &sessions);
    let shared: Vec<String> = all.into_iter().filter(|path| level(path) < 3).collect();
    // The four classes, and 256 directories in each.
    assert_eq!(shared.len(), 4 + 4 * 256);
    let with_session = entry(&manifest(&session(1), 0, b"text"));
    // Some of the 10,000 would share the directory above with the one that is there.
    for records in [
        vec![],
        vec![link(1, 1, 0)],
        vec![with_session, link(1, 1, 0)],
    ] {
        let commit = plant_records(&fixture, &records);
        let (part, watched) = read(&fixture, &commit, Limits::default(), &commits, &sessions);
        assert_eq!(part.unwrap().ledger.len(), 0);
        let mut asked = paths_asked(&watched, &commit);
        asked.sort();
        let of_one = asked.iter().filter(|path| level(path) == 3).count();
        assert_eq!(of_one, 0);
        assert_eq!(asked, shared);
        // These, `format`, and nothing in between.
        assert_eq!(watched.git.len(), 4);
    }
}

// REQ-NFR-005: for commits and sessions that are all there, each name is asked for once, in two rounds: the facts, then the
// content.
#[test]
fn what_is_there_is_asked_for_once_and_in_few_rounds() {
    let fixture = Fixture::new("sha1");
    let mut records = Vec::new();
    for number in 1..=3 {
        let snapshot = manifest(&session(number), 0, b"text");
        records.extend([link(number, number, 0), void(number, 9, 0)]);
        records.extend([entry(&snapshot), tombstone(number, None)]);
    }
    let commit = plant_records(&fixture, &records);
    for count in 1..=3 {
        let commits: Vec<CommitId> = (1..=count).map(make::commit).collect();
        let sessions: Vec<SessionId> = (1..=count).map(|n| session(n).id().clone()).collect();
        let (part, watched) = read(&fixture, &commit, Limits::default(), &commits, &sessions);
        assert_eq!(part.unwrap().ledger.len() as u64, 4 * count);
        let mut asked = paths_asked(&watched, &commit);
        asked.sort();
        let wanted = on_the_way(&commits, &sessions);
        assert_eq!(asked, wanted.iter().cloned().collect::<Vec<_>>());
        // The commit and its tree, these, the records and `format`.
        let facts = watched.asked("--batch-check").len();
        assert_eq!(facts as u64, 2 + wanted.len() as u64 + 4 * count + 1);
        // The directories in two rounds, and the records.
        assert!(watched.git.len() <= 2 * 3, "{}", watched.git.len());
    }
}

// REQ-QUERY-002, REQ-QUERY-006, REQ-STORE-004
#[test]
fn a_part_is_what_one_question_for_each_path_finds() {
    // Some share the directory above theirs, so that a name is missing on every level.
    let numbers_of_commits = [commit_neighbours(3), vec![2, 3]].concat();
    let numbers_of_sessions = [session_neighbours(3), vec![2, 3]].concat();
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        for seed in 1..13 {
            let mut numbers = Numbers::new(seed);
            let mut some = |from: &[u64]| -> Vec<u64> {
                let from = from.iter().copied();
                from.filter(|_| numbers.below(2) == 0).collect()
            };
            let mut records = Vec::new();
            for number in some(&numbers_of_commits) {
                records.push(link(number, 1, 0));
            }
            for number in some(&numbers_of_commits) {
                records.push(void(number, 1, 0));
            }
            for number in some(&numbers_of_sessions) {
                records.push(entry(&manifest(&session(number), 0, b"text")));
            }
            for number in some(&numbers_of_sessions) {
                records.push(tombstone(number, None));
            }
            let commit = plant_records(&fixture, &records);
            let commits: Vec<CommitId> = some(&numbers_of_commits)
                .into_iter()
                .map(make::commit)
                .collect();
            let sessions = some(&numbers_of_sessions).into_iter();
            let sessions: Vec<SessionId> = sessions.map(|n| session(n).id().clone()).collect();

            let (part, watched) = read(&fixture, &commit, Limits::default(), &commits, &sessions);
            let part = part.unwrap();
            let paths = on_the_way(&commits, &sessions);
            let whole = fixture.store().read_ledger(&commit).unwrap();
            let is_wanted = |path: &str| match path.rsplit_once('/') {
                Some((directory, _)) => paths.contains(directory),
                None => true,
            };
            let expected = whole.files().filter(|(path, _)| is_wanted(path));
            assert!(part.ledger.files().eq(expected), "{format} {seed}");
            let found = found_by_path(&fixture, &commit, &paths);
            let read = trees_read(&fixture, &watched);
            assert_eq!(read, ids_of(&found), "{format} {seed}");
        }
    }
}

/// The parts of the path of a link, and a tree for the place of each: the one with the record, the one above it, and the
/// one of the class.
struct Good {
    above: String,
    key: String,
    records: String,
    above_records: String,
    class: String,
}

impl Good {
    fn new(store: &str, record: &Record) -> Good {
        let parts: Vec<&str> = record.path().split('/').collect();
        let [_, above, key, name] = parts[..] else {
            panic!("{}", record.path());
        };
        let blob = plant::object(store, "blob", record.encode());
        let records = plant::tree(store, [("100644", name.to_string(), blob.as_str())]);
        let above_records = plant::tree(store, [("40000", key.to_string(), records.as_str())]);
        let class = plant::tree(
            store,
            [("40000", above.to_string(), above_records.as_str())],
        );
        Good {
            above: above.to_string(),
            key: key.to_string(),
            records,
            above_records,
            class,
        }
    }
}

// REQ-STORE-004, REQ-NFR-008: trees that no Git writes. What Git finds under a path decides, on every level, and not what
// a directory lists.
#[test]
fn a_tree_that_git_would_not_write_is_read_as_git_reads_it() {
    for format in FORMATS {
        let fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let good = Good::new(&store, &link(1, 1, 0));
        let empty = plant::tree(&store, []);
        let format_file = plant::object(&store, "blob", b"gitregister-ledger 1\n");
        let (above, key) = (good.above.as_str(), good.key.as_str());
        // A name that is before every other.
        let late = |name: &str, id: &str| {
            let first = ("40000", "zz".to_string(), empty.as_str());
            plant::tree(&store, [first, ("40000", name.to_string(), id)])
        };
        let one = |mode, name: &str, id: &str| plant::tree(&store, [(mode, name.to_string(), id)]);
        let twice = |name: &str, id: &str| {
            let entry = ("40000", name.to_string(), id);
            plant::tree(&store, [entry.clone(), entry])
        };
        let class_with = |tree: &str| one("40000", above, tree);
        let missing = |path: String, id: &str| {
            Err(StoreError::Damaged {
                name: path,
                id: Some(id.to_string()),
                damage: Damage::Missing,
            })
        };
        let refused = |path: String, problem| Err((path, problem));
        let class_path = || "links".to_string();
        let above_path = || format!("links/{above}");
        let key_path = || format!("links/{above}/{key}");
        type Expected = Result<Result<usize, StoreError>, (String, TreeProblem)>;
        let cases: Vec<(&str, String, Expected)> = vec![
            ("as Git writes it", good.class.clone(), Ok(Ok(1))),
            ("an empty class", empty.clone(), Ok(Ok(0))),
            ("an empty directory above", class_with(&empty), Ok(Ok(0))),
            (
                "nothing in the directory of the commit",
                class_with(&one("40000", key, &empty)),
                Ok(Ok(0)),
            ),
            // Git takes a directory to be sorted and stops before it.
            (
                "not sorted in the class",
                late(above, &good.above_records),
                Ok(missing(above_path(), &good.above_records)),
            ),
            (
                "not sorted above",
                class_with(&late(key, &good.records)),
                Ok(missing(key_path(), &good.records)),
            ),
            // The name of an entry has a slash: Git finds what is below it.
            (
                "two levels in one name",
                one("40000", &format!("{above}/{key}"), &good.records),
                Ok(Ok(1)),
            ),
            (
                "both ways to one directory",
                plant::tree(
                    &store,
                    [
                        ("40000", above.to_string(), good.above_records.as_str()),
                        ("40000", format!("{above}/{key}"), good.records.as_str()),
                    ],
                ),
                Ok(Ok(1)),
            ),
            (
                "twice in the class",
                twice(above, &good.above_records),
                refused(above_path(), TreeProblem::Repeated),
            ),
            (
                "twice above",
                class_with(&twice(key, &good.records)),
                refused(key_path(), TreeProblem::Repeated),
            ),
            (
                "another mode of a directory",
                one("40755", above, &good.above_records),
                refused(above_path(), TreeProblem::Mode),
            ),
            (
                "a directory that says that it is a file",
                class_with(&one("100644", key, &good.records)),
                refused(key_path(), TreeProblem::Shape),
            ),
            (
                "a file that says that it is a directory",
                class_with(&one("40000", key, &format_file)),
                Ok(missing(key_path(), &format_file)),
            ),
            (
                "a file in the place of the class",
                format_file.clone(),
                Ok(missing(class_path(), &format_file)),
            ),
        ];
        let commits = [make::commit(1)];
        for (case, class, expected) in cases {
            let top = plant::tree(
                &store,
                [
                    ("100644", "format".to_string(), format_file.as_str()),
                    ("40000", class_path(), class.as_str()),
                ],
            );
            let author = "gitregister <gitregister@localhost> 1 +0000";
            let text = format!("tree {top}\nauthor {author}\ncommitter {author}\n\nrecords\n");
            let commit = plant::object(&store, "commit", text.as_bytes());
            let commit = CommitId::new(&commit).unwrap();
            let expected = expected.unwrap_or_else(|(path, problem)| {
                let error = TreeError { path, problem };
                let commit = commit.clone();
                Err(StoreError::Ledger { commit, error })
            });
            let (part, watched) = read(&fixture, &commit, Limits::default(), &commits, &[]);
            let part = part.map(|part| part.ledger.len());
            assert_eq!(part, expected, "{format}: {case}");
            let found = found_by_path(&fixture, &commit, &on_the_way(&commits, &[]));
            let read = trees_read(&fixture, &watched);
            assert_eq!(read, ids_of(&found), "{format}: {case}");
        }
    }
}

// REQ-NFR-008: the limit is for all the directories of one reading together, and what is above it is not read.
#[test]
fn many_small_directories_count_together_against_the_limit() {
    let fixture = Fixture::new("sha1");
    // Directories of other commits beside the wanted ones, so that the directories are larger than the records.
    let mut files = vec![ledger_format()];
    let commits: Vec<CommitId> = (1..=20).map(make::commit).collect();
    for number in 1..=20 {
        let record = link(number, 1, 0);
        files.push(file(record.path(), record.encode()));
        let above = &record.path()[.."links/00".len()];
        files.extend((0..30).map(|other| file(format!("{above}/other-{other}/x"), "x")));
    }
    let commit = plant::commit(&fixture.layout.store(), &files);
    let found = found_by_path(&fixture, &commit, &on_the_way(&commits, &[]));
    let mut levels = [0u64; 4];
    for (path, _, size) in &found {
        levels[level(path)] += size;
    }
    let sum: u64 = levels.iter().sum();
    let records: u64 = files.iter().map(|file| file.content.len() as u64).sum();
    let largest = levels.iter().max().unwrap();
    assert!(
        records < sum - 1 && *largest < sum - 1,
        "{levels:?} {records}"
    );

    let with_bytes = |ledger_bytes| Limits {
        ledger_bytes,
        ..Limits::default()
    };
    let (part, _) = read(&fixture, &commit, with_bytes(sum), &commits, &[]);
    assert_eq!(part.unwrap().ledger.len(), 20);
    // The limit is reached with the last byte of each level.
    for last in 0..levels.len() {
        let limit = levels[..=last].iter().sum::<u64>() - 1;
        let (part, watched) = read(&fixture, &commit, with_bytes(limit), &commits, &[]);
        let too_large = StoreError::TooLarge {
            commit: commit.clone(),
            limit,
        };
        assert_eq!(part, Err(too_large), "level {last}");
        let read = trees(&fixture, &watched.asked("--batch"));
        let read: u64 = read.into_iter().flatten().map(|(_, size)| size).sum();
        assert!(read <= limit, "level {last}: {read} of {limit}");
    }
}
