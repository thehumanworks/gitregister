//! The result `structure`.

use register_core::json::{self, Json, Limits};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE, TreeProblem};
use register_core::record::Record;
use register_core::verify::{Fault, Lost, MAX_PROBLEMS, Outcome, Reason, Structure};
use register_kernel::names::{LEDGER_FORMAT, LEDGER_REF};
use register_kernel::sha256::hex_digest;

use crate::support::{Rng, check};
use crate::{entry, false_entry, faults, manifest, session, tombstone};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/trees.json"
));

/// A file of a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
struct File {
    path: String,
    mode: u32,
    bytes: Vec<u8>,
}

fn file(path: &str, bytes: &[u8]) -> File {
    File {
        path: path.to_string(),
        mode: MODE_FILE,
        bytes: bytes.to_vec(),
    }
}

fn of(record: &Record) -> File {
    file(record.path(), record.encode())
}

fn format() -> File {
    file("format", LEDGER_FORMAT)
}

fn leaf(file: &File) -> Leaf<'_> {
    Leaf {
        path: &file.path,
        mode: file.mode,
        content: Content::Bytes(&file.bytes),
    }
}

fn structure(files: &[File]) -> Structure {
    let mut report = Structure::new();
    for one in files {
        report.file(
            one.path.as_bytes(),
            one.mode,
            Some(Content::Bytes(&one.bytes)),
        );
    }
    report.finish();
    report
}

/// The trees of a section of the vector file with their names.
fn trees(section: &str) -> Vec<(String, Vec<File>)> {
    let limits = Limits {
        max_bytes: VECTORS.len(),
        ..Limits::TRANSCRIPT_LINE
    };
    let vectors = json::parse(VECTORS.as_bytes(), limits).unwrap();
    let text = |value: &Json, key: &str| value.get(key).unwrap().as_str().unwrap().to_string();
    let cases = vectors.get(section).unwrap().as_array().unwrap();
    let files = |case: &Json| -> Vec<File> {
        let entries = case.get("entries").unwrap().as_array().unwrap();
        let one = |entry: &Json| File {
            path: text(entry, "path"),
            mode: entry.get("mode").map_or(MODE_FILE, |mode| {
                u32::from_str_radix(mode.as_str().unwrap(), 8).unwrap()
            }),
            bytes: text(entry, "text").into_bytes(),
        };
        entries.iter().map(one).collect()
    };
    let trees: Vec<_> = cases
        .iter()
        .map(|case| (text(case, "name"), files(case)))
        .collect();
    assert!(!trees.is_empty());
    trees
}

/// Whether the report and the reader of the ledger say the same about a tree.
fn agree(files: &[File]) -> bool {
    let report = structure(files);
    // Two entries for one snapshot are for `verify` to report. A reader lives with them (FORMATS section 3.3).
    let broken: Vec<_> = report
        .problems()
        .first()
        .iter()
        .filter(|problem| !matches!(problem.fault, Fault::Conflict(_)))
        .collect();
    match Ledger::read(files.iter().map(leaf)) {
        Ok(ledger) => {
            broken.is_empty()
                && report.records() == ledger.len() as u64
                && report.newer() == ledger.unknown_format() as u64
        }
        Err(error) => broken.iter().any(|problem| {
            problem.name == error.path && problem.fault == Fault::Ledger(error.problem.clone())
        }),
    }
}

// REQ-LEDGER-003, REQ-STORE-006, REQ-NFR-007
#[test]
fn the_vectors_are_judged_as_the_reader_judges_them() {
    for (name, files) in trees("ledgers") {
        assert!(agree(&files), "{name}");
        let is_in_conflict = Ledger::read(files.iter().map(leaf))
            .unwrap()
            .sessions()
            .iter()
            .any(|state| !state.conflicts().is_empty());
        let has_conflict = structure(&files).outcome() == Outcome::Fail;
        // Every conflict of a current snapshot is one of all of them.
        assert!(!is_in_conflict || has_conflict, "{name}");
        assert_eq!(
            has_conflict,
            name.contains("conflict") || name.contains("two entries"),
            "{name}"
        );
    }
    for (name, files) in trees("invalid_trees") {
        assert!(agree(&files), "{name}");
        assert_eq!(structure(&files).outcome(), Outcome::Fail, "{name}");
    }
}

/// Trees of the vectors, changed at up to three places.
fn damaged(trees: &[(String, Vec<File>)], rng: &mut Rng, size: usize) -> Vec<File> {
    let mut files = rng.pick(trees).1.clone();
    if rng.below(3) == 0 {
        files.extend(rng.pick(trees).1.iter().skip(1).cloned());
    }
    files.truncate(2 + size);
    for _ in 0..rng.below(4) {
        if files.is_empty() {
            break;
        }
        let at = rng.below(files.len());
        let other = files[rng.below(files.len())].clone();
        match rng.below(8) {
            0 => drop(files.remove(at)),
            1 => files.push(other),
            2 => files[at].mode = *rng.pick(&[0o100755, 0o120000, 0o160000, 0o040000]),
            3 => files[at].path = other.path,
            4 => files[at].bytes = other.bytes,
            5 => files[at].bytes.insert(0, b' '),
            6 => files[at].path.push_str(rng.pick(&["/", "0", "/x"])),
            _ => {
                let end = rng.below(files[at].path.len() + 1);
                files[at].path.truncate(end);
            }
        }
    }
    // The order of the files makes no difference.
    for at in 1..files.len() {
        files.swap(at, rng.below(at + 1));
    }
    files
}

// REQ-LEDGER-003: the reader accepts a tree exactly when the report has no problem, and what stops the reader is in it.
#[test]
fn the_report_and_the_reader_never_disagree() {
    let trees = [trees("ledgers"), trees("invalid_trees")].concat();
    let accepted = std::cell::Cell::new(0);
    check(
        20_000,
        12,
        |rng, size| damaged(&trees, rng, size),
        |files| {
            let is_accepted = Ledger::read(files.iter().map(leaf)).is_ok();
            accepted.set(accepted.get() + usize::from(is_accepted));
            agree(files)
        },
    );
    assert!(
        (2_000..18_000).contains(&accepted.get()),
        "{}",
        accepted.get()
    );
}

// REQ-LEDGER-003: every problem is in the report and not only the first, each with its path, in the order of the files.
#[test]
fn every_problem_is_named() {
    let good = of(&entry(&manifest(&session(1), 1, b"x")));
    let mut executable = of(&entry(&manifest(&session(2), 1, b"x")));
    executable.mode = 0o100755;
    let mut spaced = of(&entry(&manifest(&session(3), 1, b"x")));
    spaced.bytes.insert(1, b' ');
    let files = [
        good.clone(),
        executable.clone(),
        spaced.clone(),
        file("links", b""),
        good.clone(),
    ];
    let report = structure(&files);
    let found = faults(report.problems());
    let names: Vec<&str> = found.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            &executable.path,
            &spaced.path,
            "links",
            &good.path,
            "format"
        ]
    );
    assert_eq!(found[0].1, &Fault::Ledger(TreeProblem::Mode));
    assert!(matches!(
        found[1].1,
        Fault::Ledger(TreeProblem::Record(_) | TreeProblem::NotAtItsPath)
    ));
    assert_eq!(found[2].1, &Fault::Ledger(TreeProblem::Shape));
    assert_eq!(found[3].1, &Fault::Ledger(TreeProblem::Repeated));
    assert_eq!(found[4].1, &Fault::Ledger(TreeProblem::NoFormat));
    assert_eq!((report.records(), report.newer()), (5, 0));
    assert!(
        report
            .problems()
            .first()
            .iter()
            .all(|one| one.commit.is_none() && one.file.is_none())
    );
}

// REQ-LEDGER-003: a blob that is not there, a path that is no text, and a directory that cannot be read.
#[test]
fn what_cannot_be_read_is_a_problem() {
    let record = of(&entry(&manifest(&session(1), 1, b"x")));
    let mut report = Structure::new();
    report.file(b"format", MODE_FILE, Some(Content::Bytes(LEDGER_FORMAT)));
    report.file(record.path.as_bytes(), MODE_FILE, None);
    report.file(b"links/\xff", MODE_FILE, Some(Content::Bytes(b"")));
    report.lost(b"voids", Lost::TooLarge);
    report.finish();
    assert_eq!(
        faults(report.problems()),
        [
            (record.path.as_str(), &Fault::Lost(Lost::Missing)),
            ("links/\u{fffd}", &Fault::Ledger(TreeProblem::Shape)),
            ("voids", &Fault::Lost(Lost::TooLarge)),
        ]
    );
    assert_eq!(report.records(), 2);

    // `format` itself is there, although it cannot be read.
    let mut report = Structure::new();
    report.file(b"format", MODE_FILE, None);
    report.finish();
    assert_eq!(
        faults(report.problems()),
        [("format", &Fault::Lost(Lost::Missing))]
    );
}

// REQ-LEDGER-003: "a path of unknown shape; an object of the wrong type", for directories, which no file shows.
#[test]
fn a_directory_is_where_one_can_be() {
    let commit = "ab".repeat(20);
    let sha256 = "ab".repeat(32);
    let good = [
        "links".to_string(),
        "voids/ab".to_string(),
        format!("links/ab/{commit}"),
        format!("links/ab/{sha256}"),
        "note/00".to_string(),
    ];
    for path in good {
        let mut report = Structure::new();
        assert!(report.directory(path.as_bytes()), "{path}");
        assert_eq!(report.problems().count(), 0);
    }
    let (mode, shape) = (TreeProblem::Mode, TreeProblem::Shape);
    let bad = [
        ("format".to_string(), &mode),
        (format!("links/ab/{commit}/{sha256}"), &mode),
        ("Links".to_string(), &shape),
        (String::new(), &shape),
        ("links/AB".to_string(), &shape),
        ("links/abc".to_string(), &shape),
        ("links/".to_string(), &shape),
        (format!("links/{commit}"), &shape),
        (format!("links/ac/{commit}"), &shape),
        (format!("links/ab/{}", &commit[1..]), &shape),
        (format!("links/ab/{commit}/x"), &shape),
        (format!("links/ab/{commit}/{sha256}/x"), &shape),
        ("format/ab".to_string(), &shape),
        ("links/\u{e4}".to_string(), &shape),
    ];
    for (path, problem) in bad {
        let mut report = Structure::new();
        assert!(!report.directory(path.as_bytes()), "{path}");
        let expected = Fault::Ledger(problem.clone());
        assert_eq!(
            faults(report.problems()),
            [(path.as_str(), &expected)],
            "{path}"
        );
    }
    let mut report = Structure::new();
    assert!(!report.directory(b"links/\xff\xff"));
}

// REQ-LEDGER-003, FORMATS section 3.3: each entry beyond the first is a problem, also of a snapshot that is not current. The
// same snapshot ID in two sessions is no conflict.
#[test]
fn two_entries_for_one_snapshot_are_a_problem() {
    let (first, other) = (session(1), manifest(&session(2), 1, b"x"));
    let own = manifest(&first, 1, b"x");
    let entries = [entry(&own), false_entry(&own, 2), false_entry(&own, 3)];
    let mut files: Vec<File> = entries.iter().map(of).collect();
    files.extend([
        format(),
        of(&entry(&other)),
        of(&tombstone(&first, Some(own.snapshot_id().clone()))),
    ]);
    let report = structure(&files);
    let conflict = Fault::Conflict(own.snapshot_id().clone());
    assert_eq!(
        faults(report.problems()),
        [
            (entries[1].path(), &conflict),
            (entries[2].path(), &conflict)
        ]
    );
    assert_eq!(report.outcome(), Outcome::Fail);
    let known = &report.sessions()[first.id()];
    let ids: Vec<_> = entries.iter().map(|entry| entry.id().clone()).collect();
    assert_eq!(known.entries(own.snapshot_id()), ids);
    assert_eq!(known.entries(other.snapshot_id()), []);
}

// REQ-NFR-007
#[test]
fn a_record_of_a_newer_format_is_counted_and_no_problem() {
    let commit = "ab".repeat(20);
    let link = format!(r#"{{"commit":"{commit}","t":"link","v":2}}"#);
    let entry = r#"{"session":"codex:1","t":"session","v":2}"#;
    let id = session(1).id().as_str().to_string();
    let at = |dir: String, bytes: &str| {
        file(
            &format!("{dir}/{}", hex_digest(bytes.as_bytes())),
            bytes.as_bytes(),
        )
    };
    let files = [
        format(),
        at(format!("links/ab/{commit}"), &link),
        at(format!("sessions/{}/{id}", &id[..2]), entry),
        of(&tombstone(&session(2), None)),
    ];
    let report = structure(&files);
    assert_eq!((report.records(), report.newer()), (3, 2));
    assert_eq!(report.outcome(), Outcome::Pass);
    assert!(report.sessions()[session(1).id()].has_newer());
    assert!(!report.sessions()[session(2).id()].has_newer());

    // One that breaks the rules of the envelope is a problem.
    let report = structure(&[
        format(),
        file(&format!("links/ab/{commit}/{id}"), &files[1].bytes),
    ]);
    assert_eq!(report.newer(), 0);
    assert_eq!(
        faults(report.problems())[0].1,
        &Fault::Ledger(TreeProblem::NotAtItsPath)
    );
}

// REQ-LEDGER-003: nothing that was not checked passes.
#[test]
fn without_a_ledger_nothing_was_checked() {
    let mut report = Structure::without_ledger();
    report.finish();
    let nothing = Reason::NothingRecorded;
    assert_eq!(report.outcome(), Outcome::NotChecked(nothing));
    assert_eq!(report.without(), Some(nothing));

    let mut report = Structure::unreadable(LEDGER_REF, Lost::Ref);
    report.finish();
    assert_eq!(report.outcome(), Outcome::Fail);
    assert_eq!(
        faults(report.problems()),
        [(LEDGER_REF, &Fault::Lost(Lost::Ref))]
    );
    assert_eq!(report.without(), Some(Reason::NoLedger));

    assert_eq!(structure(&[format()]).outcome(), Outcome::Pass);
    assert_eq!(structure(&[]).outcome(), Outcome::Fail);
}

// REQ-NFR-008: a tree can have any number of problems, and paths of any length.
#[test]
fn problems_are_counted_beyond_those_that_are_kept() {
    let mut report = Structure::new();
    for number in 0..MAX_PROBLEMS + 2 {
        report.lost(format!("{number}").as_bytes(), Lost::Missing);
    }
    assert_eq!(report.problems().first().len(), MAX_PROBLEMS);
    assert_eq!(report.problems().count(), MAX_PROBLEMS as u64 + 2);
    assert_eq!(report.problems().first()[1].name, "1");
    assert!(!report.problems().is_hopeless());
    for _ in report.problems().count()..999_999 {
        report.lost(b"x", Lost::Missing);
    }
    assert!(!report.problems().is_hopeless());
    report.lost(b"x", Lost::Missing);
    assert!(report.problems().is_hopeless());
    // The file `format` may be among what was not looked at.
    report.finish();
    assert_eq!(report.problems().count(), 1_000_000);

    for (length, kept) in [(1_000, 1_000), (1_001, 1_000), (500_000, 1_000)] {
        let report = structure(&[format(), file(&"x".repeat(length), b"")]);
        let name = &report.problems().first()[0].name;
        assert_eq!(name.trim_end_matches('…').len(), kept);
        assert_eq!(name.ends_with('…'), length > kept);
    }
    // It is cut between characters.
    let report = structure(&[format(), file(&"€".repeat(400), b"")]);
    assert_eq!(
        report.problems().first()[0].name,
        "€".repeat(333).to_string() + "…"
    );
}

/// The report about what `now` has beyond `before`.
fn since(before: &[File], now: &[File]) -> Structure {
    let mut report = Structure::since();
    for one in now {
        let (path, content) = (one.path.as_bytes(), Some(Content::Bytes(&one.bytes)));
        if !before.contains(one) {
            report.file(path, one.mode, content);
        } else if report.unchanged(path) {
            report.earlier(path, one.mode, content);
        }
    }
    report.finish();
    report
}

// REQ-LEDGER-003, ARCHITECTURE section 5.8 "What a check without `--full` covers": only what is new is judged and counted.
#[test]
fn a_report_since_an_earlier_check_is_about_what_is_new() {
    let (one, two) = (
        manifest(&session(1), 1, b"x"),
        manifest(&session(2), 1, b"x"),
    );
    let before = [
        format(),
        of(&entry(&one)),
        file("links/readme", b"damaged since then"),
    ];
    let report = since(&before, &before);
    assert!(report.is_since() && !report.has_entries());
    assert_eq!((report.records(), report.outcome()), (0, Outcome::Pass));

    let newer = br#"{"t":"note","v":1}"#;
    let path = format!("note/{}/{}/{}", "ab", "ab".repeat(20), hex_digest(newer));
    let mut now = before.to_vec();
    now.extend([
        of(&entry(&two)),
        file(&path, newer),
        file("voids/readme", b""),
    ]);
    let report = since(&before, &now);
    assert_eq!((report.records(), report.newer()), (3, 1));
    assert!(report.has_entries());
    let shape = Fault::Ledger(TreeProblem::Shape);
    assert_eq!(faults(report.problems()), [("voids/readme", &shape)]);

    // Without the file `format`, which was there before.
    let report = since(&before, &before[1..]);
    let missing = Fault::Ledger(TreeProblem::NoFormat);
    assert_eq!(faults(report.problems()), [("format", &missing)]);
    let full = structure(&before);
    assert!(!full.is_since() && full.has_entries());
}

// REQ-LEDGER-003, FORMATS section 3.3: a new entry for a snapshot that had one is a problem, and it is the only record that
// counts. One from before that is damaged is a problem too, when it had to be read.
#[test]
fn a_new_entry_is_judged_with_those_from_before() {
    let own = manifest(&session(1), 1, b"x");
    let (first, second) = (entry(&own), false_entry(&own, 2));
    let before = [format(), of(&first)];
    let now = [&before[..], &[of(&second)]].concat();
    let report = since(&before, &now);
    let conflict = Fault::Conflict(own.snapshot_id().clone());
    assert_eq!(faults(report.problems()), [(second.path(), &conflict)]);
    assert_eq!(report.records(), 1);

    let mut report = Structure::since();
    let path = first.path().as_bytes();
    assert!(report.unchanged(path));
    report.earlier(path, MODE_FILE, None);
    let lost = Fault::Lost(Lost::Missing);
    assert_eq!(faults(report.problems()), [(first.path(), &lost)]);
    assert_eq!((report.records(), report.newer()), (0, 0));

    // One of a newer version is not counted, and is known to be there.
    let newer = br#"{"session":"codex:1","t":"session","v":2}"#;
    let id = session(1);
    let id = id.id().as_str();
    let path = format!("sessions/{}/{id}/{}", &id[..2], hex_digest(newer));
    let mut report = Structure::since();
    assert!(report.unchanged(path.as_bytes()));
    report.earlier(
        path.as_bytes(),
        MODE_FILE,
        Some(Content::Bytes(newer.as_slice())),
    );
    assert_eq!(report.newer(), 0);
    assert!(report.sessions()[session(1).id()].has_newer());
}

// REQ-LEDGER-003, REQ-NFR-008: a tree with a name twice, as files or as directories, and whether one of them was there
// before or not. Other records from before have nothing to do with a new one.
#[test]
fn a_name_that_is_there_twice_is_a_problem() {
    let own = manifest(&session(1), 1, b"x");
    let record = entry(&own);
    let path = record.path().as_bytes();
    let directory = b"links/ab".as_slice();
    let repeated = Fault::Ledger(TreeProblem::Repeated);
    let bytes = || Some(Content::Bytes(record.encode()));

    let mut report = Structure::since();
    assert!(report.unchanged(path) && !report.unchanged(path));
    report.file(path, MODE_FILE, bytes());
    assert_eq!(
        faults(report.problems()),
        [(record.path(), &repeated), (record.path(), &repeated)]
    );

    let mut report = Structure::since();
    assert!(!report.unchanged(directory) && !report.directory(directory));
    assert!(report.directory(b"links/cd") && !report.directory(b"links/cd"));
    assert_eq!(
        faults(report.problems()),
        [("links/ab", &repeated), ("links/cd", &repeated)]
    );

    let mut report = Structure::since();
    for other in [
        tombstone(&session(1), None).path(),
        "format",
        "links/readme",
    ] {
        assert!(!report.unchanged(other.as_bytes()), "{other}");
    }
    assert!(!report.unchanged(b"links/\xff"));
}
