//! Counting a ledger: by its records, and by their names alone.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, RecordId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_core::tally::{ByName, ByRecord};
use register_kernel::names::{LEDGER_FORMAT, LedgerPath, ledger_path};
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

/// The files of a ledger tree by path, `format` among them.
type Files = BTreeMap<String, Vec<u8>>;

fn commit(number: usize) -> CommitId {
    CommitId::new(&hex_digest(&[number as u8])[..40]).unwrap()
}

fn session(number: usize) -> SessionKey {
    SessionKey::new(&format!("codex:{number}")).unwrap()
}

fn at(number: usize) -> Time {
    Time::new(1_766_430_000 + number as u64).unwrap()
}

fn snapshot(number: usize) -> SnapshotId {
    SnapshotId::new(&hex_digest(&[b's', number as u8])).unwrap()
}

fn link(of: usize, by: usize, time: usize) -> Record {
    let evidence = vec![Evidence::ToolCommit, Evidence::Scan];
    let link = Link::new(
        commit(of),
        session(by),
        LinkKind::Agent,
        evidence,
        None,
        vec![],
        at(time),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn void(of: usize, by: usize, time: usize) -> Record {
    Record::new(Body::Void(Void::new(commit(of), session(by), at(time)))).unwrap()
}

/// A manual link that answers a void of its pair.
fn answer(of: usize, by: usize, void: &Record) -> Record {
    let after: Vec<RecordId> = vec![void.id().clone()];
    let link = Link::new(
        commit(of),
        session(by),
        LinkKind::Manual,
        vec![],
        None,
        after,
        at(9),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

/// The entry of a snapshot with this many bytes that replaces others.
fn entry(of: usize, id: usize, bytes: u64, replaces: &[usize]) -> Record {
    let key = session(of);
    let counts = StatsParts {
        prompts: 0,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(key.provider(), None, None, None, None).unwrap(),
        session: key,
        parent: None,
        started: None,
        ended: at(0),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "x", &hex_digest(b"")).unwrap(),
        replaces: replaces.iter().map(|old| snapshot(*old)).collect(),
        scope: Scope::Repo,
    });
    let entry = SessionEntry::new(snapshot(id), body.unwrap()).unwrap();
    Record::new(Body::Session(entry)).unwrap()
}

fn tombstone(of: usize, target: Option<usize>) -> Record {
    let tombstone = Tombstone::new(session(of), target.map(snapshot), at(8));
    Record::new(Body::Tombstone(tombstone)).unwrap()
}

/// A record of a newer version of a known type, or of a type and class that this version does not know.
fn newer(class: &str, of: usize, by: usize, n: usize) -> (String, Vec<u8>) {
    let (of, key) = (commit(of), session(by));
    let (of, id) = (of.as_str(), key.id().as_str());
    let key = key.as_str();
    let text = match class {
        "link" | "void" => format!(r#"{{"commit":"{of}","n":{n},"t":"{class}","v":2}}"#),
        "session" | "tombstone" => format!(r#"{{"n":{n},"session":"{key}","t":"{class}","v":2}}"#),
        _ => format!(r#"{{"n":{n},"t":"note","v":1}}"#),
    };
    let record = &hex_digest(text.as_bytes());
    let session = id;
    let path = match class {
        "link" => ledger_path(LedgerPath::Link { commit: of, record }),
        "void" => ledger_path(LedgerPath::Void { commit: of, record }),
        "session" => ledger_path(LedgerPath::Session { session, record }),
        "tombstone" => ledger_path(LedgerPath::Tombstone { session, record }),
        // The key of a class that is not known can have either length.
        _ if n.is_multiple_of(2) => Some(format!("{class}/{}/{id}/{record}", &id[..2])),
        _ => Some(format!("{class}/{}/{of}/{record}", &of[..2])),
    };
    (path.unwrap(), text.into_bytes())
}

fn files(records: &[Record], newer: &[(String, Vec<u8>)]) -> Files {
    let known = records
        .iter()
        .map(|record| (record.path().to_string(), record.encode().to_vec()));
    let format = [("format".to_string(), LEDGER_FORMAT.to_vec())];
    known.chain(newer.iter().cloned()).chain(format).collect()
}

fn read(files: &Files) -> Ledger {
    let leaves = files.iter().map(|(path, bytes)| Leaf {
        path,
        mode: MODE_FILE,
        content: Content::Bytes(bytes),
    });
    Ledger::read(leaves).unwrap()
}

fn by_name(files: &Files) -> ByName {
    ByName::read(files.keys().map(String::as_str)).unwrap()
}

/// The numbers of `ByName`: sessions with an entry, sessions with a tombstone and no entry, link records, commits with
/// one, void records, tombstones, records of an unknown class.
fn names(found: &ByName) -> [usize; 7] {
    [
        found.sessions.len(),
        found.sessions_with_tombstones_alone.len(),
        found.links,
        found.commits_with_links,
        found.voids,
        found.tombstones,
        found.unknown_class,
    ]
}

/// The numbers of `ByRecord`: sessions, linked pairs, withdrawn pairs, records of a newer format.
fn records(found: &ByRecord) -> [usize; 4] {
    [
        found.sessions.len(),
        found.links,
        found.withdrawn,
        found.newer_format,
    ]
}

/// What a ledger is, its records, the numbers by name, and the numbers when its records are opened.
type Case = (&'static str, Vec<Record>, [usize; 7], [usize; 4]);

// REQ-QUERY-009: one ledger for each sentence that a reader could get wrong.
#[test]
fn each_case_is_counted_both_ways() {
    let withdrawal = void(1, 1, 1);
    let again = answer(1, 1, &withdrawal);
    let cases: Vec<Case> = vec![
        ("nothing", vec![], [0; 7], [0; 4]),
        (
            "one link",
            vec![link(1, 1, 0)],
            [0, 0, 1, 1, 0, 0, 0],
            [0, 1, 0, 0],
        ),
        (
            "two sessions of a commit",
            vec![link(1, 1, 0), link(1, 2, 0)],
            [0, 0, 2, 1, 0, 0, 0],
            [0, 2, 0, 0],
        ),
        (
            "two observations of a pair",
            vec![link(1, 1, 0), link(1, 1, 1)],
            [0, 0, 2, 1, 0, 0, 0],
            [0, 1, 0, 0],
        ),
        (
            "links of two commits",
            vec![link(1, 1, 0), link(2, 1, 0)],
            [0, 0, 2, 2, 0, 0, 0],
            [0, 2, 0, 0],
        ),
        (
            "a withdrawn pair",
            vec![link(1, 1, 0), withdrawal.clone()],
            [0, 0, 1, 1, 1, 0, 0],
            [0, 0, 1, 0],
        ),
        (
            "a void alone",
            vec![withdrawal.clone()],
            [0, 0, 0, 0, 1, 0, 0],
            [0, 0, 1, 0],
        ),
        (
            "linked again",
            vec![withdrawal, again],
            [0, 0, 1, 1, 1, 0, 0],
            [0, 1, 0, 0],
        ),
        (
            "a session with two snapshots",
            vec![entry(1, 1, 5, &[]), entry(1, 2, 6, &[])],
            [1, 0, 0, 0, 0, 0, 0],
            [1, 0, 0, 0],
        ),
        (
            "two entries that replace each other",
            vec![entry(1, 1, 5, &[2]), entry(1, 2, 6, &[1])],
            [1, 0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0],
        ),
        (
            "a purged session",
            vec![entry(1, 1, 5, &[]), tombstone(1, None)],
            [1, 0, 0, 0, 0, 1, 0],
            [0, 0, 0, 0],
        ),
        (
            "a tombstone alone",
            vec![tombstone(1, None), tombstone(1, Some(1))],
            [0, 1, 0, 0, 0, 2, 0],
            [0, 0, 0, 0],
        ),
        (
            "a scrubbed snapshot beside another",
            vec![
                entry(1, 1, 5, &[]),
                entry(1, 2, 5, &[]),
                tombstone(1, Some(1)),
                entry(2, 1, 5, &[]),
            ],
            [2, 0, 0, 0, 0, 1, 0],
            [2, 0, 0, 0],
        ),
    ];
    for (what, of, expected_names, expected_records) in cases {
        let files = files(&of, &[]);
        assert_eq!(names(&by_name(&files)), expected_names, "{what}");
        let counted = ByRecord::of(&read(&files));
        assert_eq!(records(&counted), expected_records, "{what}");
    }
}

// REQ-QUERY-009, REQ-NFR-007: a link of a newer format is a link record by its name, and no link that this version knows
// of.
#[test]
fn a_newer_format_is_counted_where_it_shows() {
    let newer = ["link", "void", "session", "tombstone", "notes", "a"];
    let newer: Vec<_> = newer.iter().map(|class| newer_of(class)).collect();
    let files = files(&[link(1, 1, 0)], &newer);
    assert_eq!(names(&by_name(&files)), [1, 0, 2, 2, 1, 1, 2]);
    assert_eq!(records(&ByRecord::of(&read(&files))), [0, 1, 0, 6]);
}

fn newer_of(class: &str) -> (String, Vec<u8>) {
    newer(class, 7, 7, 0)
}

// REQ-QUERY-009: the snapshot that a reader shows is named, for the question whether its transcript is here.
#[test]
fn a_session_comes_with_the_snapshot_that_is_shown() {
    let files = files(&[entry(1, 1, 5, &[]), entry(1, 2, 6, &[])], &[]);
    let found = ByRecord::of(&read(&files)).sessions;
    let expected = BTreeMap::from([(session(1).id().clone(), snapshot(2))]);
    assert_eq!(found, expected);
}

/// Up to `size` records from few commits, sessions and snapshots, so that they meet often.
fn generate(rng: &mut Rng, size: usize) -> Files {
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for _ in 0..rng.below(size + 1) {
        let (of, by, time) = (rng.below(4), rng.below(4), rng.below(3));
        match rng.below(12) {
            0 | 1 => known.push(link(of, by, time)),
            2 => known.push(void(of, by, time)),
            3 => known.push(answer(of, by, &void(of, by, time))),
            4 | 5 => {
                let replaces: Vec<usize> = (0..4).filter(|_| rng.below(3) == 0).collect();
                let replaces: Vec<usize> = replaces.into_iter().filter(|old| *old != of).collect();
                known.push(entry(by, of, time as u64, &replaces));
            }
            6 => {
                // Each replaces the next, and the last one the first, so none is current.
                let length = 2 + rng.below(3);
                let next = |id| [(id + 1) % length];
                known.extend((0..length).map(|id| entry(by, id, 1, &next(id))));
            }
            7 => known.push(tombstone(by, (time > 0).then_some(of))),
            _ => {
                let class = *rng.pick(&["link", "void", "session", "tombstone", "notes", "b"]);
                unknown.push(newer(class, of, by, time));
            }
        }
    }
    files(&known, &unknown)
}

/// What the records of a class name, once for each record, found by its own content and not by its path.
fn keys(files: &Files, class: &str) -> Vec<String> {
    let of_class = files.values().filter_map(|bytes| {
        let text = std::str::from_utf8(bytes).unwrap();
        let after = |name: &str| {
            let start = text.find(&format!("\"{name}\":\""))? + name.len() + 4;
            Some(text[start..].split('"').next().unwrap().to_string())
        };
        // `t` is the last key of an envelope but `v`, so the last one is that of the record.
        let start = text.rfind("\"t\":\"")? + 5;
        let t = text[start..].split('"').next().unwrap();
        (t == class).then(|| match class {
            "link" | "void" => after("commit").unwrap(),
            "session" | "tombstone" => after("session").unwrap(),
            _ => String::new(),
        })
    });
    of_class.collect()
}

// REQ-QUERY-009: for any ledger the names give the number of records of each class that the reader of the whole ledger
// accepts, of whatever version they are, and the sessions and commits that those records name.
#[test]
fn the_names_say_how_many_records_of_each_class_there_are() {
    check(4_000, 14, generate, |files| {
        let found = by_name(files);
        let distinct = |keys: &[String]| keys.iter().cloned().collect::<BTreeSet<_>>();
        let id = |key: &String| SessionKey::new(key).unwrap().id().clone();
        let links = keys(files, "link");
        let entries: BTreeSet<_> = keys(files, "session").iter().map(id).collect();
        let tombstones = keys(files, "tombstone");
        let buried: BTreeSet<_> = tombstones.iter().map(id).collect();
        let classes = [
            found.links,
            found.voids,
            files
                .keys()
                .filter(|path| path.starts_with("sessions/"))
                .count(),
            found.tombstones,
            found.unknown_class,
        ];
        // Every record is of one class, and the whole reader takes them all.
        classes.iter().sum::<usize>() == read(files).len()
            && found.links == links.len()
            && found.commits_with_links == distinct(&links).len()
            && found.voids == keys(files, "void").len()
            && found.tombstones == tombstones.len()
            && found.unknown_class == keys(files, "note").len()
            && found.sessions == entries
            && found.sessions_with_tombstones_alone == &buried - &entries
            && found.records() == files.len() - 1
    });
}

// REQ-QUERY-009: the exact numbers are those of `Ledger`, asked for each commit and each session by itself.
#[test]
fn the_exact_numbers_are_what_the_ledger_says() {
    check(4_000, 14, generate, |files| {
        let ledger = read(files);
        let found = ByRecord::of(&ledger);
        let pairs = (0..4).flat_map(|of| (0..4).map(move |by| (commit(of), session(by))));
        let pairs = pairs.map(|(of, by)| ledger.pair(&of, &by));
        let (mut linked, mut withdrawn) = (0, 0);
        for pair in pairs {
            linked += usize::from(!pair.links().is_empty());
            withdrawn += usize::from(!pair.open_voids().is_empty());
        }
        let shown = (0..4).filter_map(|by| {
            let state = ledger.session(&session(by))?;
            Some((session(by).id().clone(), state.shown()?.clone()))
        });
        found.links == linked
            && found.withdrawn == withdrawn
            && found.newer_format == ledger.unknown_format()
            && found.sessions == shown.collect::<BTreeMap<_, _>>()
    });
}

// REQ-QUERY-009: the generator makes what the two counts can disagree about.
#[test]
fn the_generated_ledgers_reach_the_hard_cases() {
    let (mut cycles, mut newer, mut alone, mut withdrawn) = (0, 0, 0, 0);
    for seed in 0..1_000 {
        let files = generate(&mut Rng::new(seed), 14);
        let (names, records) = (by_name(&files), ByRecord::of(&read(&files)));
        cycles +=
            usize::from(names.tombstones == 0 && names.sessions.len() > records.sessions.len());
        newer += usize::from(records.newer_format > names.unknown_class);
        alone += usize::from(!names.sessions_with_tombstones_alone.is_empty());
        withdrawn += usize::from(records.withdrawn > 0);
    }
    for count in [cycles, newer, alone, withdrawn] {
        assert!(count > 50, "{cycles} {newer} {alone} {withdrawn}");
    }
}

// REQ-NFR-008: a tree can have any path.
#[test]
fn a_path_that_no_record_has_is_refused() {
    let id = "a".repeat(64);
    let good = format!("links/aa/{}/{id}", "a".repeat(40));
    assert!(ByName::read(["format", &good]).is_ok());
    for path in [
        "".to_string(),
        "x".to_string(),
        format!("{good}/x"),
        good.replace("/aa/", "/ab/"),
        format!("sessions/aa/{}/{id}", "a".repeat(40)),
        format!("tombstones/aa/{}/{id}", "a".repeat(40)),
        "Links/aa".to_string(),
        good.replace("links", "format"),
        "links/\u{fffd}".to_string(),
    ] {
        assert_eq!(ByName::read([&*good, &*path]), Err(path));
    }
}
