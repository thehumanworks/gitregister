//! The result `content`.

use register_core::ids::SessionKey;
use register_core::ledger::{Content, MODE_FILE};
use register_core::record::{Manifest, Record};
use register_core::session_tree::SessionTreeProblem;
use register_core::verify::{
    Contents, Fault, Lost, Outcome, Problem, Reason, Structure, Transcript, is_verified,
};
use register_kernel::names::{LEDGER_FORMAT, LEDGER_REF, session_ref};
use register_kernel::sha256::hex_digest;

use crate::{commit, entry, false_entry, manifest, session, tombstone};

fn ledger(records: &[&Record]) -> Structure {
    let mut report = Structure::new();
    report.file(b"format", MODE_FILE, Some(Content::Bytes(LEDGER_FORMAT)));
    for record in records {
        let bytes = Content::Bytes(record.encode());
        report.file(record.path().as_bytes(), MODE_FILE, Some(bytes));
    }
    report.finish();
    report
}

/// What was read of a transcript.
fn read(transcript: &[u8]) -> Transcript {
    Transcript::Read {
        bytes: transcript.len() as u64,
        sha256: hex_digest(transcript),
    }
}

fn see(report: &mut Contents<'_>, manifest: &Manifest, transcript: &Transcript) {
    let id = manifest.body().session().id();
    report.snapshot(id, &commit('a'), manifest, transcript);
}

fn faults<'r>(report: &'r Contents<'_>) -> Vec<&'r Fault> {
    let problems = report.problems().first().iter();
    problems.map(|problem| &problem.fault).collect()
}

fn name(session: &SessionKey) -> String {
    session_ref(session.id().as_str()).unwrap()
}

// REQ-LEDGER-003
#[test]
fn a_snapshot_with_its_transcript_and_its_entry_passes() {
    let one = manifest(&session(1), 1, b"hello");
    let ledger = ledger(&[&entry(&one)]);
    let mut report = Contents::new(&ledger);
    see(&mut report, &one, &read(b"hello"));
    assert_eq!(report.outcome(), Outcome::Pass);
    assert_eq!(report.transcripts(), 1);
    assert_eq!(report.without_transcript(), 0);
}

// REQ-LEDGER-003: "the transcript's size or hash differs from its manifest". The problem names the ref, the commit and the
// path of the transcript.
#[test]
fn a_transcript_that_is_not_the_one_of_its_manifest_fails() {
    let one = manifest(&session(1), 1, b"hello");
    let ledger = ledger(&[&entry(&one)]);
    let cases = [
        (read(b"hallo"), Fault::Session(SessionTreeProblem::Hash)),
        (read(b"hello!"), Fault::Session(SessionTreeProblem::Size)),
        (
            Transcript::OtherSize,
            Fault::Session(SessionTreeProblem::Size),
        ),
        (Transcript::Lost(Lost::Missing), Fault::Lost(Lost::Missing)),
    ];
    for (found, fault) in cases {
        let mut report = Contents::new(&ledger);
        see(&mut report, &one, &found);
        let expected = Problem {
            name: name(&session(1)),
            commit: Some(commit('a')),
            file: Some(format!(
                "snapshots/{}/transcript",
                one.snapshot_id().as_str()
            )),
            fault,
        };
        assert_eq!(report.problems().first(), [expected]);
        assert_eq!(report.outcome(), Outcome::Fail);
    }
}

// REQ-LEDGER-003, FORMATS section 3.3: "no SessionEntry names it, or its SessionEntry is not the manifest's projection",
// the latter also when it is the only entry, and when the right one stands beside it.
#[test]
fn a_snapshot_needs_the_entry_that_its_manifest_gives() {
    let one = manifest(&session(1), 1, b"hello");
    let another = manifest(&session(1), 2, b"hello");
    let (own, wrong, more) = (entry(&one), false_entry(&one, 2), false_entry(&one, 3));
    let other = |record: &Record| Fault::OtherEntry(record.id().clone());
    let cases = [
        (vec![], vec![Fault::NoEntry]),
        (vec![entry(&another)], vec![Fault::NoEntry]),
        (vec![wrong.clone()], vec![other(&wrong)]),
        (vec![own.clone(), wrong.clone()], vec![other(&wrong)]),
        (
            vec![wrong.clone(), own, more.clone()],
            vec![other(&wrong), other(&more)],
        ),
    ];
    for (records, expected) in cases {
        let ledger = ledger(&records.iter().collect::<Vec<_>>());
        let mut report = Contents::new(&ledger);
        see(&mut report, &one, &read(b"hello"));
        assert_eq!(faults(&report), expected.iter().collect::<Vec<_>>());
        for problem in report.problems().first() {
            let file = problem.file.as_deref().unwrap();
            assert!(file.ends_with("/manifest"), "{file}");
        }
    }
}

// REQ-NFR-007: an entry of a newer format can be the one of the snapshot, and nobody can tell.
#[test]
fn a_newer_entry_can_be_the_one_that_is_missing() {
    let bytes = br#"{"session":"codex:1","t":"session","v":2}"#;
    let id = session(1).id().as_str().to_string();
    let path = format!("sessions/{}/{id}/{}", &id[..2], hex_digest(bytes));
    let mut ledger = Structure::new();
    ledger.file(b"format", MODE_FILE, Some(Content::Bytes(LEDGER_FORMAT)));
    ledger.file(path.as_bytes(), MODE_FILE, Some(Content::Bytes(bytes)));
    ledger.finish();
    let mut report = Contents::new(&ledger);
    see(&mut report, &manifest(&session(1), 1, b"x"), &read(b"x"));
    assert_eq!(faults(&report), [] as [&Fault; 0]);
}

// REQ-LEDGER-003: a session tree that is not valid, a ref that cannot be read, and what a newer version wrote.
#[test]
fn a_session_that_cannot_be_checked_is_said_to_be_so() {
    let one = manifest(&session(1), 1, b"x");
    let ledger = ledger(&[&entry(&one)]);
    let id = session(1).id().clone();
    let shape = Fault::Session(SessionTreeProblem::Shape);
    let mut report = Contents::new(&ledger);
    report.invalid(&id, &commit('a'), Some("readme"), shape.clone());
    let expected = Problem {
        name: name(&session(1)),
        commit: Some(commit('a')),
        file: Some("readme".to_string()),
        fault: shape,
    };
    assert_eq!(report.problems().first(), [expected]);
    assert_eq!(report.outcome(), Outcome::Fail);
    // It has something here, whatever that is.
    assert_eq!(report.without_transcript(), 0);

    let mut report = Contents::new(&ledger);
    report.broken_ref(&id);
    assert_eq!(faults(&report), [&Fault::Lost(Lost::Ref)]);
    assert_eq!(report.problems().first()[0].commit, None);
    assert_eq!(report.without_transcript(), 0);

    let mut report = Contents::new(&ledger);
    let newer = Fault::Session(SessionTreeProblem::Newer);
    report.invalid(&id, &commit('a'), Some("format"), newer);
    assert_eq!(report.outcome(), Outcome::NotChecked(Reason::Newer));
    assert_eq!((report.newer(), report.without_transcript()), (1, 0));
    // What this version understands is checked all the same.
    see(&mut report, &manifest(&session(2), 1, b"x"), &read(b"y"));
    assert_eq!(report.outcome(), Outcome::Fail);
}

// REQ-LEDGER-003: "Not checked for sessions with no local transcript, listed by count".
#[test]
fn sessions_without_a_transcript_are_counted_and_never_pass() {
    let of = |number| manifest(&session(number), 1, b"x");
    let entries = [1, 2, 3, 4].map(|number| entry(&of(number)));
    let mut records: Vec<&Record> = entries.iter().collect();
    // A purged session has no transcript anywhere, and one that was only scrubbed can have others.
    let purged = tombstone(&session(4), None);
    let scrubbed = tombstone(&session(3), Some(of(3).snapshot_id().clone()));
    let nowhere = tombstone(&session(5), None);
    records.extend([&purged, &scrubbed, &nowhere]);
    let ledger = ledger(&records);
    let mut report = Contents::new(&ledger);
    assert_eq!(report.without_transcript(), 3);
    assert_eq!(report.outcome(), Outcome::NotChecked(Reason::NoTranscript));
    see(&mut report, &of(1), &read(b"x"));
    assert_eq!(report.without_transcript(), 2);
    assert_eq!(report.outcome(), Outcome::Pass);
}

// REQ-LEDGER-003: without a ledger there is nothing to check, but content that is here has no entry then. When the ledger
// cannot be opened, nobody knows, and a good transcript alone is not a pass.
#[test]
fn the_ledger_decides_what_can_be_said() {
    let one = manifest(&session(1), 1, b"x");
    let none = Structure::without_ledger();
    let mut report = Contents::new(&none);
    let nothing = Outcome::NotChecked(Reason::NothingRecorded);
    assert_eq!(report.outcome(), nothing);
    see(&mut report, &one, &read(b"x"));
    assert_eq!(faults(&report), [&Fault::NoEntry]);

    let broken = Structure::unreadable(LEDGER_REF, Lost::Missing);
    let mut report = Contents::new(&broken);
    see(&mut report, &one, &read(b"x"));
    assert_eq!(report.outcome(), Outcome::NotChecked(Reason::NoLedger));
    see(&mut report, &one, &read(b"y"));
    assert_eq!(report.outcome(), Outcome::Fail);
}

// REQ-LEDGER-003, REQ-NFR-007: every number is a count, from none on.
#[test]
fn transcripts_and_newer_sessions_are_counted() {
    let ledger = ledger(&[]);
    let mut report = Contents::new(&ledger);
    assert_eq!((report.transcripts(), report.newer()), (0, 0));
    for number in 1..=3 {
        see(
            &mut report,
            &manifest(&session(number), 1, b"hello"),
            &read(b"hello"),
        );
        let newer = Fault::Session(SessionTreeProblem::Newer);
        let id = session(number + 10).id().clone();
        report.invalid(&id, &commit('a'), Some("format"), newer);
        assert_eq!((report.transcripts(), report.newer()), (number, number));
    }
}

// REQ-LEDGER-003, ARCHITECTURE section 5.8: without `--full` the sessions and the snapshots of the new entries are looked at.
#[test]
fn a_report_since_an_earlier_check_is_about_the_snapshots_of_new_entries() {
    let (old, new) = (
        manifest(&session(1), 1, b"a"),
        manifest(&session(1), 2, b"b"),
    );
    let other = manifest(&session(2), 1, b"c");
    let mut since = Structure::since();
    since.unchanged(b"format");
    let empty = since.clone();
    let give = |report: &mut Structure, manifest: &Manifest, is_new: bool| {
        let entry = entry(manifest);
        let (path, bytes) = (entry.path().as_bytes(), Content::Bytes(entry.encode()));
        if is_new {
            report.file(path, MODE_FILE, Some(bytes));
        } else {
            assert!(report.unchanged(path));
            report.earlier(path, MODE_FILE, Some(bytes));
        }
    };
    give(&mut since, &old, false);
    give(&mut since, &other, false);
    let report = Contents::new(&since);
    assert_eq!(
        report.outcome(),
        Outcome::NotChecked(Reason::NothingNew),
        "entries from before only"
    );
    assert_eq!(report.without_transcript(), 0);
    give(&mut since, &new, true);

    let mut report = Contents::new(&since);
    let (one, two) = (session(1), session(2));
    assert!(report.has_session(one.id()) && !report.has_session(two.id()));
    assert!(!report.has_session(session(3).id()));
    assert!(report.has_snapshot(one.id(), new.snapshot_id()));
    assert!(!report.has_snapshot(one.id(), old.snapshot_id()));
    assert!(!report.has_snapshot(two.id(), other.snapshot_id()));
    assert_eq!(report.without_transcript(), 1);
    assert_eq!(report.outcome(), Outcome::NotChecked(Reason::NoTranscript));
    see(&mut report, &new, &read(b"b"));
    assert_eq!(
        (report.without_transcript(), report.outcome()),
        (0, Outcome::Pass)
    );

    let report = Contents::new(&empty);
    assert_eq!(report.outcome(), Outcome::NotChecked(Reason::NothingNew));
    // A full report is about everything, also about what the ledger does not name.
    let full = ledger(&[&entry(&old)]);
    let report = Contents::new(&full);
    assert!(report.has_session(two.id()));
    assert!(report.has_snapshot(two.id(), other.snapshot_id()));
    let full = ledger(&[]);
    assert_eq!(
        Contents::new(&full).outcome(),
        Outcome::NotChecked(Reason::NoTranscript)
    );
}

// REQ-LEDGER-003, FORMATS section 6 `verified`: what can be noted as good, for every combination of the three results.
#[test]
fn a_commit_is_noted_only_when_nothing_is_wrong() {
    use Outcome::{Fail, NotChecked, Pass};
    let all = [
        Pass,
        Fail,
        NotChecked(Reason::NothingRecorded),
        NotChecked(Reason::NoLedger),
        NotChecked(Reason::NotRequired),
        NotChecked(Reason::NoTranscript),
        NotChecked(Reason::Newer),
        NotChecked(Reason::NothingNew),
    ];
    let mut good = Vec::new();
    for structure in all {
        for history in all {
            for content in all {
                if is_verified(structure, history, content) {
                    good.push((structure, history, content));
                }
            }
        }
    }
    let expected = [
        Pass,
        NotChecked(Reason::NoTranscript),
        NotChecked(Reason::NothingNew),
    ];
    assert_eq!(good, expected.map(|content| (Pass, Pass, content)));
}
