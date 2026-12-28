//! Reading a session, and the bytes of its commit.

use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::json::{self, Json, Limits as JsonLimits};
use register_core::ledger::Ledger;
use register_core::plan::{PlanError, Snapshot, Transcript};
use register_core::record::Manifest;
use register_core::session_tree::MAX_SNAPSHOTS;
use register_host::{Limits, SnapshotFiles, Store, StoreError};
use register_kernel::names::session_ref;

use crate::make::{AT, adding, entry, redacted, session, snapshot};
use crate::plant::{commit_at, file, git_with, point, session_format};
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host, moves, session_head};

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
        let moved = moves(fixture.apply(&plan));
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
                transcript: Transcript::Hashed(transcript),
            });
        let of = SessionKey::new(&text(case, "session")).unwrap();
        let mut plan = adding(None, vec![]);
        plan.replace_session(&of, None, snapshots.collect())
            .unwrap();
        let moved = moves(fixture.apply(&plan));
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

// REQ-CAPTURE-005, FORMATS section 4: a session as large as a writer makes it can be read and written again, and a larger
// one is refused by both, before a file of it is read.
#[test]
fn the_writer_makes_no_session_that_the_reader_refuses() {
    let limits = Limits::default();
    assert_eq!((MAX_SNAPSHOTS, limits.session_files), (511, 1023));
    let mut fixture = Fixture::new("sha1");
    let of = session(1);
    let texts: Vec<_> = (0..=MAX_SNAPSHOTS)
        .map(|number| redacted(&number.to_string()))
        .collect();
    let one = |number: usize| snapshot(&of, number as u64, &texts[number]);
    let plan_of = |fixture: &mut Fixture, kept: Vec<Snapshot<'static>>, new: Vec<usize>| {
        let old = session_head(&mut fixture.host, &fixture.layout, &of);
        let snapshots = kept.into_iter().chain(new.into_iter().map(one)).collect();
        let mut plan = adding(None, vec![]);
        plan.replace_session(&of, old, snapshots).map(|()| plan)
    };
    let kept_of = |fixture: &mut Fixture| -> Vec<Snapshot<'static>> {
        let read = fixture.store().read_session(&of).unwrap().unwrap();
        let ids = read.snapshots().into_iter();
        ids.map(|id| read.kept(id).unwrap()).collect()
    };

    // A new tree that is full, and one that becomes full with one more.
    for new in [0..511, 0..510, 510..511] {
        let is_new = new.start == 0;
        let kept = if is_new {
            vec![]
        } else {
            kept_of(&mut fixture)
        };
        let count = kept.len() + new.len();
        let plan = plan_of(&mut fixture, kept, new.collect()).unwrap();
        moves(fixture.apply(&plan));
        let content = fixture.store().read_session_content(&of, None).unwrap();
        assert_eq!(content.unwrap().tree().snapshots().len(), count);
    }
    let refs = fixture.refs();
    let kept = kept_of(&mut fixture);
    let more = plan_of(&mut fixture, kept, vec![511]);
    assert_eq!(more.err(), Some(PlanError::TooManySnapshots));
    let more = plan_of(&mut fixture, vec![], (0..512).collect());
    assert_eq!(more.err(), Some(PlanError::TooManySnapshots));
    assert_eq!(fixture.refs(), refs);

    // One that somebody else made, whole and without one transcript.
    let mut files = vec![session_format()];
    for (number, text) in texts.iter().enumerate() {
        let manifest = one(number).manifest;
        let directory = format!("snapshots/{}", manifest.snapshot_id().as_str());
        files.push(file(format!("{directory}/manifest"), manifest.encode()));
        files.push(file(format!("{directory}/transcript"), text.as_bytes()));
    }
    let id = of.id().as_str().to_string();
    let message = format!("session {id}\n");
    for count in [files.len(), files.len() - 1] {
        let store = fixture.layout.store();
        let commit = commit_at(&store, AT + 511, &message, None, &files[..count]);
        point(&store, &session_ref(&id).unwrap(), commit.as_str());
        let mut watched = Watched::new(host(&fixture.code));
        let mut reader = Store::new(&mut watched, &fixture.layout, limits);
        let error = reader.read_session(&of).err();
        let too_large = StoreError::TooLarge {
            commit: commit.clone(),
            limit: 1023,
        };
        assert_eq!(error, Some(too_large));
        assert_eq!(watched.asked("--batch"), [""; 0]);
        // A caller that allows more files still gets no session of that size.
        let wide = Limits {
            session_files: 5000,
            ..limits
        };
        let error = fixture.store_with(wide).read_session(&of).err().unwrap();
        assert!(
            error.to_string().contains("not a valid session tree"),
            "{error}"
        );
    }
}

// REQ-CAPTURE-005, REQ-NFR-004: whether snapshots are here is one question for all of them, and one more for what their trees
// say of their format. Both files have to be there, as files, in the tree of the very commit.
#[test]
fn the_snapshots_that_are_here_are_found_with_two_commands() {
    use SnapshotFiles::{Absent, Here};
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let ids =
            ["a", "b", "c", "d", "e"].map(|digit| SnapshotId::new(&digit.repeat(64)).unwrap());
        let path = |at: usize, name: &str| format!("snapshots/{}/{name}", ids[at].as_str());
        let store = fixture.layout.store();
        let files = [
            session_format(),
            file(path(0, "manifest"), "x"),
            file(path(0, "transcript"), ""),
            file(path(1, "manifest"), "x"),
            file(path(2, "transcript"), "x"),
            file(path(3, "manifest"), "x"),
            file(path(3, "transcript/x"), "x"),
        ];
        let commit = commit_at(&store, AT, "x", None, &files);
        let other = commit_at(&store, AT, "x", None, &[session_format()]);
        let gone = CommitId::new(&"1".repeat(commit.as_str().len())).unwrap();
        let mut asked: Vec<_> = ids.iter().map(|id| (commit.clone(), id.clone())).collect();
        asked.push((other, ids[0].clone()));
        asked.push((gone, ids[0].clone()));
        asked.push((commit, ids[0].clone()));

        let mut watched = Watched::new(host(&fixture.code));
        let mut reader = Store::new(&mut watched, &fixture.layout, Limits::default());
        let found = reader.have_snapshots(&asked).unwrap();
        assert_eq!(
            found,
            [Here, Absent, Absent, Absent, Absent, Absent, Absent, Here]
        );
        assert_eq!(watched.asked("--batch-check").len(), 3 * asked.len());
        assert_eq!(watched.asked("--batch").len(), 1);
        assert_eq!(watched.git.len(), 2);
        assert_eq!(fixture.store().have_snapshots(&[]), Ok(vec![]));
    }
}

// REQ-NFR-007, REQ-CAPTURE-005: a tree of a newer format is known as one, whatever else is in it. One that does not say what
// it is counts as if the snapshot was not there, so that somebody looks at it.
#[test]
fn a_snapshot_in_a_tree_of_another_format_is_not_here() {
    use SnapshotFiles::{Absent, Here, Newer};
    let id = SnapshotId::new(&"a".repeat(64)).unwrap();
    let long = format!("gitregister-session 1{}\n", "0".repeat(5000));
    let cases = [
        (Some("gitregister-session 1\n"), Here),
        (Some("gitregister-session 2\n"), Newer),
        (Some("gitregister-session 1"), Absent),
        (Some("gitregister-ledger 2\n"), Absent),
        (Some(long.as_str()), Absent),
        (Some(""), Absent),
        (None, Absent),
    ];
    for object_format in FORMATS {
        let fixture = Fixture::new(object_format);
        let store = fixture.layout.store();
        let mut asked = Vec::new();
        for (format, _) in cases {
            let mut files: Vec<_> = format.iter().map(|text| file("format", *text)).collect();
            for name in ["manifest", "transcript"] {
                files.push(file(format!("snapshots/{}/{name}", id.as_str()), "x"));
            }
            asked.push((commit_at(&store, AT, "x", None, &files), id.clone()));
        }
        let bare = commit_at(
            &store,
            AT,
            "x",
            None,
            &[file("format", "gitregister-session 2\n")],
        );
        asked.push((bare, id.clone()));
        let mut watched = Watched::new(host(&fixture.code));
        let found = Store::new(&mut watched, &fixture.layout, Limits::default())
            .have_snapshots(&asked)
            .unwrap();
        let mut expected = cases.map(|(_, expected)| expected).to_vec();
        expected.push(Newer);
        assert_eq!(found, expected);
        // The formats of all trees together, without the one that is too long.
        assert_eq!((watched.git.len(), watched.asked("--batch").len()), (2, 5));
    }
}
