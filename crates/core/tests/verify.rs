//! `register_core::verify`: what each result says about what it is given, and that it agrees with the readers.

#[path = "verify/content.rs"]
mod content;
#[path = "verify/history.rs"]
mod history;
#[path = "verify/signatures.rs"]
mod signatures;
#[path = "verify/signed_from.rs"]
mod signed_from;
#[path = "verify/state.rs"]
mod state;
#[path = "verify/structure.rs"]
mod structure;
#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::ledger::TreeProblem;
use register_core::record::{
    Body, Manifest, Provider, Record, Scope, SessionBody, SessionEntry, SessionParts, Stats,
    StatsParts, Tombstone, TranscriptInfo,
};
use register_core::session_tree::SessionTreeProblem;
use register_core::verify::{Fault, Problems};
use register_kernel::sha256::hex_digest;

fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

fn session(number: u64) -> SessionKey {
    SessionKey::new(&format!("codex:{number}")).unwrap()
}

/// A manifest of a session that ended at a time, about this transcript.
fn manifest(of: &SessionKey, seconds: u64, transcript: &[u8]) -> Manifest {
    Manifest::new(body(of, seconds, transcript), None).unwrap()
}

fn body(of: &SessionKey, seconds: u64, transcript: &[u8]) -> SessionBody {
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let sha256 = hex_digest(transcript);
    SessionBody::new(SessionParts {
        session: of.clone(),
        parent: None,
        provider: Provider::new(of.provider(), None, None, None, None).unwrap(),
        started: None,
        ended: Time::new(seconds).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(transcript.len() as u64, "x", &sha256).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    })
    .unwrap()
}

/// The entry that a capture writes for a manifest.
fn entry(manifest: &Manifest) -> Record {
    Record::new(Body::Session(manifest.entry().clone())).unwrap()
}

/// An entry for the snapshot of `manifest` that says something else.
fn false_entry(manifest: &Manifest, seconds: u64) -> Record {
    let body = body(manifest.body().session(), seconds, b"another");
    let entry = SessionEntry::new(manifest.snapshot_id().clone(), body).unwrap();
    Record::new(Body::Session(entry)).unwrap()
}

fn tombstone(of: &SessionKey, snapshot: Option<SnapshotId>) -> Record {
    let at = Time::new(9).unwrap();
    Record::new(Body::Tombstone(Tombstone::new(of.clone(), snapshot, at))).unwrap()
}

/// The names and the faults of problems.
fn faults(problems: &Problems) -> Vec<(&str, &Fault)> {
    assert_eq!(problems.count(), problems.first().len() as u64);
    let first = problems.first().iter();
    first
        .map(|problem| (problem.name.as_str(), &problem.fault))
        .collect()
}

// REQ-NFR-007: every kind of damage has words of its own.
#[test]
fn every_problem_of_a_tree_has_its_words() {
    let of_ledger = [
        TreeProblem::NoFormat,
        TreeProblem::BadFormat,
        TreeProblem::Mode,
        TreeProblem::Shape,
        TreeProblem::TooLarge,
        TreeProblem::NotAtItsPath,
        TreeProblem::Repeated,
    ];
    let of_session = [
        SessionTreeProblem::NoFormat,
        SessionTreeProblem::BadFormat,
        SessionTreeProblem::Newer,
        SessionTreeProblem::Mode,
        SessionTreeProblem::Shape,
        SessionTreeProblem::TooLarge,
        SessionTreeProblem::NotItsId,
        SessionTreeProblem::OtherSession,
        SessionTreeProblem::NoManifest,
        SessionTreeProblem::NoTranscript,
        SessionTreeProblem::Size,
        SessionTreeProblem::Hash,
        SessionTreeProblem::Repeated,
        SessionTreeProblem::TooManySnapshots,
    ];
    let (one, other) = (of_ledger.len(), of_session.len());
    let words: BTreeSet<String> = of_ledger
        .into_iter()
        .map(|one| Fault::Ledger(one).to_string())
        .collect();
    assert_eq!(words.len(), one);
    assert!(words.iter().all(|words| words.len() > 10), "{words:?}");
    let words: BTreeSet<String> = of_session
        .into_iter()
        .map(|one| Fault::Session(one).to_string())
        .collect();
    assert_eq!(words.len(), other);
    assert!(words.iter().all(|words| words.len() > 10), "{words:?}");
}
