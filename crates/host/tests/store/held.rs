//! What a list of sessions asks the store for: the manifests of many snapshots at once, and the sessions that the records
//! of some commits name.

use std::collections::BTreeSet;
use std::slice;

use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use register_core::record::Manifest;
use register_host::{HeldSnapshot, Limits, Store, StoreError};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::session_ref;

use crate::make::{adding, commit, entry, link, manifest, redacted, session, snapshot, void};
use crate::plant::{self, File, file, session_files, session_format, with_mode};
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host, moves};

/// What the store has of these, in a word, and the manifest of the ones that are here.
fn held(
    fixture: &mut Fixture,
    snapshots: &[(&SessionKey, &SnapshotId)],
) -> Vec<(&'static str, Option<Manifest>)> {
    let held = fixture.store().held(snapshots).unwrap();
    let held = held.into_iter().map(|one| match one {
        HeldSnapshot::Here(manifest) => ("here", Some(*manifest)),
        HeldSnapshot::NotHere => ("not here", None),
        HeldSnapshot::Newer => ("newer", None),
        HeldSnapshot::Damaged => ("damaged", None),
    });
    held.collect()
}

// REQ-NFR-005, REQ-QUERY-001: the answers are in the order of the questions, whichever sessions they are about.
#[test]
fn the_manifests_of_many_snapshots_are_read_together() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let texts = [redacted("one\n"), redacted("two\n"), redacted("three\n")];
        let (one, two) = (session(1), session(2));
        let first = [snapshot(&one, 1, &texts[0]), snapshot(&one, 2, &texts[1])];
        let second = snapshot(&two, 3, &texts[2]);
        let manifests = [&first[0], &first[1], &second].map(|one| one.manifest.clone());
        let mut plan = adding(None, manifests.iter().map(entry).collect());
        plan.replace_session(&one, None, first.to_vec()).unwrap();
        plan.replace_session(&two, None, vec![second]).unwrap();
        moves(fixture.apply(&plan));

        let ids = manifests.each_ref().map(|one| one.snapshot_id());
        let nowhere = session(3);
        let asked = [
            (&two, ids[2]),
            (&nowhere, ids[0]),
            (&one, ids[1]),
            // A snapshot of another session, or one that was replaced.
            (&one, ids[2]),
            (&one, ids[0]),
            (&two, ids[2]),
        ];
        let here = |number: usize| ("here", Some(manifests[number].clone()));
        let none = ("not here", None);
        assert_eq!(
            held(&mut fixture, &asked),
            [here(2), none.clone(), here(1), none, here(0), here(2)]
        );
        assert_eq!(held(&mut fixture, &[]), []);

        // One question about the sizes and one for the manifests. No transcript is among them.
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        store.held(&asked).unwrap();
        let asked = watched.asked("--batch");
        for text in &texts {
            let blob = plant::object(&fixture.layout.store(), "blob", text.as_bytes());
            assert!(!asked.contains(&blob));
        }
        // The format, which is the same file in both, and three manifests.
        assert_eq!(asked.len(), 4);
    }
}

// REQ-NFR-008, REQ-CAPTURE-005: whatever is under the ref of a session, a list goes on and says what it is worth.
#[test]
fn what_is_no_snapshot_of_the_session_is_told_apart() {
    let of = session(1);
    let text = b"text\n";
    let stated = manifest(&of, 1, text);
    let id = stated.snapshot_id().as_str();
    let [manifest_path, transcript_path] =
        ["manifest", "transcript"].map(|name| format!("snapshots/{id}/{name}"));
    let whole = session_files(&stated, text);
    // The whole tree with other files in the place of those that have the same path.
    let with = |others: &[File]| -> Vec<File> {
        let is_other = |one: &&File| others.iter().any(|other| other.path == one.path);
        let kept = whole.iter().filter(|one| !is_other(one)).cloned();
        kept.chain(others.iter().cloned()).collect()
    };
    let without = |path: &str| -> Vec<File> {
        let kept = whole.iter().filter(|one| one.path != path.as_bytes());
        kept.cloned().collect()
    };
    let manifest_of_another = manifest(&session(2), 1, text);
    let bytes_of_another = session_files(&manifest_of_another, text)
        .into_iter()
        .find(|one| one.path.ends_with(b"manifest"))
        .unwrap()
        .content;
    let below = |path: &str| file(format!("{path}/file"), "x");
    let newer = String::from_utf8(session_format().content).unwrap();
    let newer = newer.replace('1', "2");
    let cases = [
        ("here", whole.clone()),
        ("newer", with(&[file("format", newer)])),
        ("damaged", with(&[file("format", "nonsense")])),
        ("damaged", without("format")),
        ("damaged", without(&transcript_path)),
        ("damaged", with(&[file(&transcript_path, "another size\n")])),
        ("damaged", with(&[file(&manifest_path, "{}")])),
        ("damaged", with(&[file(&manifest_path, bytes_of_another)])),
        (
            "damaged",
            with(&[file(&manifest_path, vec![b' '; MAX_CANONICAL_BYTES + 1])]),
        ),
        (
            "damaged",
            without(&transcript_path)
                .into_iter()
                .chain([below(&transcript_path)])
                .collect(),
        ),
        (
            "damaged",
            without(&manifest_path)
                .into_iter()
                .chain([below(&manifest_path)])
                .collect(),
        ),
        ("not here", vec![session_format()]),
    ];
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        for (number, (expected, files)) in cases.iter().enumerate() {
            let store = fixture.layout.store();
            let commit = plant::commit(&store, files);
            plant::point(
                &store,
                &session_ref(of.id().as_str()).unwrap(),
                commit.as_str(),
            );
            let found = held(&mut fixture, &[(&of, stated.snapshot_id())]);
            let is_here = *expected == "here";
            let expected = (*expected, is_here.then(|| stated.clone()));
            assert_eq!(found, [expected], "case {number}");
        }
    }
}

fn named(fixture: &mut Fixture, head: &CommitId, commits: &[CommitId]) -> BTreeSet<SessionId> {
    fixture.store().sessions_named_by(head, commits).unwrap()
}

fn ids(sessions: &[u64]) -> BTreeSet<SessionId> {
    let ids = sessions.iter().map(|number| session(*number).id().clone());
    ids.collect()
}

// REQ-NFR-005, REQ-QUERY-001: links and voids of the commits that were asked for, and no others.
#[test]
fn the_records_of_commits_name_their_sessions() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let records = vec![
            link(1, 1, 0),
            link(1, 2, 0),
            void(2, 3, 0),
            link(3, 4, 0),
            link(4, 1, 0),
        ];
        let head = moves(fixture.apply(&adding(None, records))).ledger.unwrap();
        assert_eq!(named(&mut fixture, &head, &[commit(1)]), ids(&[1, 2]));
        assert_eq!(named(&mut fixture, &head, &[commit(2)]), ids(&[3]));
        assert_eq!(
            named(&mut fixture, &head, &[commit(4), commit(3)]),
            ids(&[1, 4])
        );
        assert_eq!(named(&mut fixture, &head, &[commit(5)]), ids(&[]));
        // More than one command can list, with the ones that count at both ends.
        let many: Vec<CommitId> = [1]
            .into_iter()
            .chain(10..2_020)
            .chain([2])
            .map(commit)
            .collect();
        assert_eq!(named(&mut fixture, &head, &many), ids(&[1, 2, 3]));
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        store.sessions_named_by(&head, &many).unwrap();
        // No record is asked for twice, and none that is not of these commits.
        assert_eq!(watched.asked("--batch").len(), 3);
    }
}

// REQ-NFR-008, REQ-LEDGER-004: it judges nothing. What it cannot read, a reader of the ledger speaks of.
#[test]
fn records_that_cannot_be_read_name_nobody() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let right = link(1, 1, 0);
    let of = commit(1);
    let directory = format!("links/{}/{}", &of.as_str()[..2], of.as_str());
    let head = plant::commit(
        &store,
        &[
            plant::ledger_format(),
            file(right.path(), right.encode()),
            file(format!("{directory}/a"), "nonsense"),
            file(
                format!("{directory}/b"),
                vec![b' '; MAX_CANONICAL_BYTES + 1],
            ),
            file(format!("{directory}/c/d"), "below"),
            file(b"links/\xff".as_slice(), "x"),
            with_mode("120000", format!("{directory}/e"), "elsewhere"),
        ],
    );
    assert_eq!(named(&mut fixture, &head, slice::from_ref(&of)), ids(&[1]));

    // One that is larger than any record is not even asked for.
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    store
        .sessions_named_by(&head, slice::from_ref(&of))
        .unwrap();
    let blob = |path: String| fixture.git(&["rev-parse", &format!("{}:{path}", head.as_str())]);
    let is_asked = |path: String| {
        let id = blob(path);
        watched
            .asked("--batch")
            .iter()
            .any(|asked| asked == id.trim_end())
    };
    assert!(is_asked(format!("{directory}/a")));
    assert!(!is_asked(format!("{directory}/b")));

    let nowhere = CommitId::new(&"1".repeat(40)).unwrap();
    let error = fixture.store().sessions_named_by(&nowhere, &[of]);
    assert!(matches!(error, Err(StoreError::Host(_))), "{error:?}");
}
