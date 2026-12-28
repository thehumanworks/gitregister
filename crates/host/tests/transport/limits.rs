//! What is copied from the code repository is within the limits of a reader, each kind of file within its own
//! (ARCHITECTURE section 7.2, DECISIONS D51).

use register_core::hashed::Hashed;
use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::plan::{Snapshot, StorePlan, Transcript, Word};
use register_core::record::{
    Body, Manifest, Provider, Record, Scope, SessionBody, SessionParts, Stats, StatsParts,
    TranscriptInfo,
};
use register_core::sync::transport::{Change, RemoteRef};
use register_host::transport::{End, Fetched, TransportError};
use register_host::{Host, Limits, Locked, Store, StoreError};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::redact;
use register_kernel::sha256::hex_digest;

use crate::support::git;
use crate::{Clone, Field, assert_same, each_git, feed, session};

fn manifest(of: &SessionKey, transcript: &str) -> Manifest {
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let sha256 = hex_digest(transcript.as_bytes());
    let body = SessionBody::new(SessionParts {
        session: of.clone(),
        parent: None,
        provider: Provider::new(of.provider(), None, None, None, None).unwrap(),
        started: None,
        ended: Time::new(1_766_430_000).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(transcript.len() as u64, "x", &sha256).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    Manifest::new(body.unwrap(), None).unwrap()
}

/// Writes a session with one snapshot to the store, as a drain does. Gives its ref, its commit and the snapshot.
fn capture(a: &mut Clone, of: &SessionKey, text: &str) -> (RemoteRef, CommitId, SnapshotId) {
    let transcript = Hashed::new(redact::replace(text, &[]).unwrap());
    let manifest = manifest(of, text);
    let snapshot = manifest.snapshot_id().clone();
    let entry = Record::new(Body::Session(manifest.entry().clone())).unwrap();
    let at = Time::new(1_766_430_100).unwrap();
    let mut plan = StorePlan::records(None, at, Word::Records, vec![entry]);
    let new = Snapshot {
        manifest,
        transcript: Transcript::Hashed(&transcript),
    };
    plan.replace_session(of, None, vec![new]).unwrap();
    let mut store = Store::new(&mut a.host, &a.layout, Limits::default());
    // Nobody else knows this clone.
    store.apply(&plan, Locked::Held).unwrap();
    let name = RemoteRef::session(of.id()).unwrap();
    let commit = CommitId::new(&crate::value(&a.layout.store(), name.as_str())).unwrap();
    (name, commit, snapshot)
}

/// Two clones without the session in their stores: one that has nothing of it, and one whose code repository has it.
fn readers(field: &Field, name: &RemoteRef, round: &str) -> [Clone; 2] {
    let direct = field.clone(&format!("direct-{round}"));
    let copying = field.clone(&format!("copying-{round}"));
    let by_hand = format!("{}:refs/kept/session", name.as_str());
    git(&copying.code, &["fetch", "-q", "origin", &by_hand]);
    [direct, copying]
}

fn with_transcripts(transcript_bytes: u64) -> Limits {
    Limits {
        transcript_bytes,
        ..Limits::default()
    }
}

// REQ-NFR-008, REQ-SYNC-007: how a session comes makes no difference. A limit of a few bytes is for the transcripts alone,
// and so is one that is larger than what a manifest can have.
#[test]
fn a_session_is_fetched_and_copied_alike() {
    each_git(|program| {
        let long = "x".repeat(MAX_CANONICAL_BYTES + 1);
        for (round, text, limit) in [("small", "0123456789", 16), ("large", &long, 100_000)] {
            let field = Field::new(program, "sha1");
            let mut a = field.clone("a");
            let of = SessionKey::new("codex:1").unwrap();
            let (name, commit, snapshot) = capture(&mut a, &of, text);
            let change = Change::write(name.clone(), commit.clone(), None);
            assert_eq!(a.push_one(change), End::Taken);
            for mut b in readers(&field, &name, round) {
                let limits = with_transcripts(limit);
                let before = b.footprint();
                let fetched = b.fetch_with(&name, &commit, None, limits);
                assert_eq!(fetched, Ok(Fetched::Whole), "{}", b.code);
                assert_same(&before, &b.footprint());
                b.assert_whole(&commit);
                let store = b.layout.store();
                git(&store, &["update-ref", name.as_str(), commit.as_str()]);
                let mut store = Store::new(&mut b.host, &b.layout, limits);
                let read = store.read_session_content(&of, Some(&snapshot)).unwrap();
                assert_eq!(read.unwrap().transcript(), Some(text.as_bytes()));
            }
        }
    });
}

/// Makes a commit with the tree of a session in a repository, whatever its files hold.
fn make_session(repository: &str, format: &str, manifest: &str, transcript: &str) -> CommitId {
    let blob = |text| feed(repository, &["hash-object", "-w", "--stdin"], text);
    let tree = |entries: &str| feed(repository, &["mktree"], entries);
    let (manifest, transcript) = (blob(manifest), blob(transcript));
    let files = format!("100644 blob {manifest}\tmanifest\n100644 blob {transcript}\ttranscript\n");
    let snapshots = tree(&format!(
        "040000 tree {}\t{}\n",
        tree(&files),
        "5".repeat(64)
    ));
    let top = format!(
        "100644 blob {}\tformat\n040000 tree {snapshots}\tsnapshots\n",
        blob(format)
    );
    CommitId::new(&feed(repository, &["commit-tree", &tree(&top)], "x\n")).unwrap()
}

// REQ-NFR-008: a file that is larger than the limit of its kind stops the copy, and nothing is copied.
#[test]
fn each_file_of_a_session_has_the_limit_of_its_kind() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let most = MAX_CANONICAL_BYTES;
        let text = |bytes: usize| "x".repeat(bytes);
        let metadata = most as u64;
        for (round, (format, manifest, transcript), limit, expected) in [
            ("fit", (text(most), text(most), text(16)), 16, None),
            (
                "format",
                (text(most + 1), text(20), text(3)),
                1_000_000,
                Some(metadata),
            ),
            (
                "manifest",
                (text(20), text(most + 1), text(3)),
                1_000_000,
                Some(metadata),
            ),
            (
                "manifest-small",
                (text(20), text(most + 1), text(3)),
                16,
                Some(metadata),
            ),
            ("transcript", (text(20), text(21), text(17)), 16, Some(16)),
            (
                "transcript-large",
                (text(20), text(21), text(most + 2)),
                metadata + 1,
                Some(metadata + 1),
            ),
            ("none", (text(20), text(21), text(1)), 0, Some(0)),
            // One object in both places is a transcript.
            ("same", (text(20), text(17), text(17)), 16, Some(16)),
        ] {
            let one = make_session(&a.layout.store(), &format, &manifest, &transcript);
            let name = session('7');
            let old = CommitId::new(&field.value(name.as_str()));
            let change = Change::write(name.clone(), one.clone(), old);
            assert_eq!(a.push_one(change), End::Taken);
            let [_, mut b] = readers(&field, &name, round);
            let before = b.footprint();
            let fetched = b.fetch_with(&name, &one, None, with_transcripts(limit));
            assert_same(&before, &b.footprint());
            let commit = one.clone();
            let too_large = |limit| Err(StoreError::TooLarge { commit, limit }.into());
            let expected: Result<Fetched, TransportError> =
                expected.map_or(Ok(Fetched::Whole), too_large);
            assert_eq!(fetched, expected, "{round}");
            assert_eq!(b.packs().is_empty(), expected.is_err(), "{round}");
        }
        assert_eq!(a.host.unlock(&a.layout.lock()), Ok(()));
    });
}
