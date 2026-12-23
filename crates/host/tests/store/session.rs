//! Reading a session, and the bytes of its commit.

use register_core::ids::{SessionKey, SnapshotId};
use register_core::json::{self, Json, Limits as JsonLimits};
use register_core::ledger::Ledger;
use register_core::plan::{Snapshot, Transcript};
use register_core::record::Manifest;
use register_host::{Limits, Locked, Store};

use crate::make::{adding, entry, redacted, session, snapshot};
use crate::plant::git_with;
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host, moves};

// REQ-STORE-002, REQ-CAPTURE-005
#[test]
fn a_session_is_read_by_its_manifests_or_whole() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (of, texts) = (session(1), [redacted("first\n"), redacted("second é\n")]);
        let snapshots = [snapshot(&of, 1, &texts[0]), snapshot(&of, 2, &texts[1])];
        let ids = snapshots
            .clone()
            .map(|one| one.manifest.snapshot_id().clone());
        let records = vec![entry(&snapshots[0].manifest)];
        let ledger = {
            let mut ledger = Ledger::new();
            ledger.insert(records[0].clone());
            ledger
        };
        let mut plan = adding(None, records);
        plan.replace_session(&of, None, snapshots.to_vec()).unwrap();
        let moved = moves(fixture.store().apply(&plan, Locked::Held));
        let commit = moved.sessions[of.id()].clone().unwrap();

        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let read = store.read_session(&of).unwrap().unwrap();
        assert_eq!(read.commit(), &commit);
        let mut sorted: Vec<&SnapshotId> = ids.iter().collect();
        sorted.sort();
        assert_eq!(read.snapshots(), sorted);
        for one in &snapshots {
            let id = one.manifest.snapshot_id();
            assert_eq!(read.manifest(id), Some(&one.manifest));
            let kept = read.kept(id).unwrap();
            assert_eq!(kept.manifest, one.manifest);
            let Transcript::Kept(blob) = kept.transcript else {
                panic!("a kept transcript is a blob");
            };
            // The transcript was not read, not even by the kind that says what the tree has.
            assert!(
                !watched
                    .asked("--batch")
                    .iter()
                    .any(|line| line == blob.as_str())
            );
            let path = format!("{}:snapshots/{}/transcript", commit.as_str(), id.as_str());
            assert_eq!(fixture.git(&["rev-parse", &path]).trim_end(), blob.as_str());
        }
        assert_eq!(read.judge(&ledger).used, [ids[0].clone()]);
        assert_eq!(read.judge(&ledger).ignored, [ids[1].clone()]);
        let unknown = SnapshotId::new(&"0".repeat(64)).unwrap();
        assert!(read.kept(&unknown).is_none() && read.manifest(&unknown).is_none());

        for (id, text) in ids.iter().zip(&texts) {
            let mut store = fixture.store();
            let content = store.read_session_content(&of, Some(id)).unwrap().unwrap();
            assert_eq!(content.commit(), &commit);
            assert_eq!(content.tree().snapshots(), sorted);
            assert_eq!(content.transcript(), Some(text.as_bytes()));
            assert_eq!(content.kept(id), read.kept(id));
        }
        for chosen in [None, Some(&unknown)] {
            let content = fixture.store().read_session_content(&of, chosen).unwrap();
            assert_eq!(content.unwrap().transcript(), None);
        }
        assert!(fixture.store().read_session(&session(2)).unwrap().is_none());
    }
}

// REQ-STORE-002: the same snapshots give the same commit on every machine, and it is the one of the vectors.
#[test]
fn git_gives_a_session_commit_the_id_of_its_vector() {
    const VECTORS: &str = include_str!("../../../../docs/spec/vectors/trees.json");
    let limits = JsonLimits {
        max_bytes: VECTORS.len(),
        ..JsonLimits::TRANSCRIPT_LINE
    };
    let file = json::parse(VECTORS.as_bytes(), limits).unwrap();
    let cases = file.get("session_commits").unwrap().as_array().unwrap();
    let text = |value: &Json, key: &str| value.get(key).unwrap().as_str().unwrap().to_string();
    let mut seen = [0, 0];
    for case in cases {
        let commit = text(case, "commit");
        let is_sha256 = text(case, "tree").len() == 64;
        seen[usize::from(is_sha256)] += 1;
        let mut fixture = Fixture::new(FORMATS[usize::from(is_sha256)]);
        let entries = case.get("entries").unwrap().as_array().unwrap();
        let of_kind = |end: &str| -> Vec<String> {
            let entries = entries
                .iter()
                .filter(|one| text(one, "path").ends_with(end));
            entries.map(|one| text(one, "text")).collect()
        };
        let transcripts: Vec<_> = of_kind("/transcript")
            .iter()
            .map(|one| redacted(one))
            .collect();
        let snapshots = of_kind("/manifest");
        let snapshots = snapshots
            .iter()
            .zip(&transcripts)
            .map(|(manifest, transcript)| Snapshot {
                manifest: Manifest::parse(manifest.as_bytes()).unwrap(),
                transcript: Transcript::New(transcript),
            });
        let of = SessionKey::new(&text(case, "session")).unwrap();
        let mut plan = adding(None, vec![]);
        plan.replace_session(&of, None, snapshots.collect())
            .unwrap();
        let moved = moves(fixture.store().apply(&plan, Locked::Held));
        let store = fixture.layout.store();
        let args = ["hash-object", "-t", "commit", "--stdin"];
        let expected = git_with(&store, &args, commit.as_bytes());
        assert_eq!(moved.sessions[of.id()].as_ref().unwrap().as_str(), expected);
        let tree = format!("{expected}^{{tree}}");
        assert_eq!(
            fixture.git(&["rev-parse", &tree]).trim_end(),
            text(case, "tree")
        );
    }
    assert!(seen[0] > 0 && seen[1] > 0, "{seen:?}");
}
