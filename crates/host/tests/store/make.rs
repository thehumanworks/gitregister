//! Valid records, snapshots and ledgers, made from small numbers.

use register_core::hashed::Hashed;
use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::plan::{Snapshot, StorePlan, Transcript, Word};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Manifest, Provider, Record, Scope, SessionBody, SessionParts,
    Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::redact;
use register_kernel::sha256::hex_digest;

pub const AT: u64 = 1_766_430_000;

/// A commit ID that looks like any other. All of them are of the length of SHA-1, whatever the store: a ledger can
/// speak of the commits of any repository.
pub fn commit(number: u64) -> CommitId {
    let id = hex_digest(&number.to_be_bytes());
    CommitId::new(&id[..40]).unwrap()
}

pub fn session(number: u64) -> SessionKey {
    SessionKey::new(&format!("codex:{number}")).unwrap()
}

pub fn at(seconds: u64) -> Time {
    Time::new(AT + seconds).unwrap()
}

/// The link of a commit and a session that a hook saw at a time.
pub fn link(commit_number: u64, session_number: u64, seconds: u64) -> Record {
    let link = Link::new(
        commit(commit_number),
        session(session_number),
        LinkKind::Agent,
        vec![Evidence::ToolCommit],
        None,
        vec![],
        at(seconds),
    );
    Record::new(Body::Link(link.unwrap())).unwrap()
}

pub fn void(commit_number: u64, session_number: u64, seconds: u64) -> Record {
    let void = Void::new(commit(commit_number), session(session_number), at(seconds));
    Record::new(Body::Void(void)).unwrap()
}

pub fn tombstone(session_number: u64, snapshot: Option<SnapshotId>) -> Record {
    let tombstone = Tombstone::new(session(session_number), snapshot, at(0));
    Record::new(Body::Tombstone(tombstone)).unwrap()
}

pub fn redacted(text: &str) -> Hashed {
    Hashed::new(redact::replace(text, &[]).unwrap())
}

pub fn manifest(of: &SessionKey, seconds: u64, transcript: &[u8]) -> Manifest {
    manifest_of(
        of,
        seconds,
        transcript.len() as u64,
        &hex_digest(transcript),
    )
}

/// The manifest of a transcript with this size and this hash.
pub fn manifest_of(of: &SessionKey, seconds: u64, bytes: u64, sha256: &str) -> Manifest {
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        session: of.clone(),
        parent: None,
        provider: Provider::new(of.provider(), None, None, None, None).unwrap(),
        started: None,
        ended: at(seconds),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(bytes, "x", sha256).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    Manifest::new(body.unwrap(), Some("a title".to_string())).unwrap()
}

pub fn entry(manifest: &Manifest) -> Record {
    Record::new(Body::Session(manifest.entry().clone())).unwrap()
}

pub fn snapshot<'a>(of: &SessionKey, seconds: u64, transcript: &'a Hashed) -> Snapshot<'a> {
    Snapshot {
        manifest: manifest(of, seconds, transcript.as_bytes()),
        transcript: Transcript::Hashed(transcript),
    }
}

/// A plan that adds records, at a fixed time.
pub fn adding(base: Option<CommitId>, records: Vec<Record>) -> StorePlan<'static> {
    StorePlan::records(base, at(100), Word::Records, records)
}
