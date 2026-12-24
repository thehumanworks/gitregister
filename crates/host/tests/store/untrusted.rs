//! What a reader refuses (ARCHITECTURE section 7.2). Each bad object is planted with plain Git commands.

use register_core::ids::CommitId;
use register_core::ledger::{TreeError, TreeProblem};
use register_core::session_tree::{SessionTreeError, SessionTreeProblem};
use register_host::{Damage, Limits, ObjectKind, StoreError};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::make::{self, link, manifest, session};
use crate::plant::{self, File, file, ledger_format, session_format, with_mode};
use crate::{FORMATS, Fixture};

/// Text that must not be in any error.
const SECRET: &str = "top-secret-text";

const NOBODY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

/// The one error that reading the whole ledger and reading the part about commit 1 and session 1 give, and also listing
/// the paths, unless it is about content.
fn refused(fixture: &mut Fixture, commit: &CommitId, limits: Limits) -> StoreError {
    let whole = fixture.store_with(limits).read_ledger(commit).unwrap_err();
    let (commits, sessions) = ([make::commit(1)], [session(1).id().clone()]);
    let mut store = fixture.store_with(limits);
    let part = store.read_ledger_part(commit, &commits, &sessions);
    assert_eq!(part.unwrap_err(), whole);
    let is_about_paths = match &whole {
        StoreError::Ledger { error, .. } => matches!(
            error.problem,
            TreeProblem::Mode | TreeProblem::Shape | TreeProblem::Repeated
        ),
        StoreError::TooLarge { limit, .. } => *limit == limits.ledger_files as u64,
        _ => false,
    };
    let paths = fixture.store_with(limits).ledger_paths(commit);
    match is_about_paths {
        true => assert_eq!(paths.unwrap_err(), whole),
        false => drop(paths),
    }
    checked(whole)
}

/// An error whose text gives nothing away.
fn checked(error: StoreError) -> StoreError {
    assert!(!format!("{error} {error:?}").contains(SECRET), "{error:?}");
    assert!(!error.to_string().contains(['\n', '\u{1b}']), "{error}");
    error
}

fn ledger_error(commit: &CommitId, path: &str, problem: TreeProblem) -> StoreError {
    let error = TreeError {
        path: path.to_string(),
        problem,
    };
    let commit = commit.clone();
    StoreError::Ledger { commit, error }
}

fn plant_ledger(fixture: &Fixture, files: &[File]) -> CommitId {
    plant::commit(
        &fixture.layout.store(),
        &[files, &[ledger_format()]].concat(),
    )
}

// REQ-NFR-008: a symbolic link, a submodule and an executable file, as a record and as a directory on the way.
#[test]
fn a_ledger_with_another_mode_is_refused() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let good = link(1, 1, 0);
        let path = good.path();
        let id = NOBODY[..if format == "sha1" { 40 } else { 64 }].to_string();
        for (mode, content) in [
            ("100755", good.encode()),
            ("120000", SECRET.as_bytes()),
            ("160000", id.as_bytes()),
        ] {
            let commit = plant_ledger(&fixture, &[with_mode(mode, path, content)]);
            let error = refused(&mut fixture, &commit, Limits::default());
            assert_eq!(
                error,
                ledger_error(&commit, path, TreeProblem::Mode),
                "{mode}"
            );

            for ends in path.match_indices('/').map(|(end, _)| end) {
                let above = &path[..ends];
                let commit = plant_ledger(&fixture, &[with_mode(mode, above, content)]);
                let error = refused(&mut fixture, &commit, Limits::default());
                let expected = ledger_error(&commit, above, TreeProblem::Mode);
                assert_eq!(error, expected, "{mode} {above}");
            }
        }
        let top = [with_mode("100755", "format", "gitregister-ledger 1\n")];
        let commit = plant::commit(&fixture.layout.store(), &top);
        let error = refused(&mut fixture, &commit, Limits::default());
        assert_eq!(error, ledger_error(&commit, "format", TreeProblem::Mode));
    }
}

// REQ-NFR-008: the target of a link and the content of a large blob are not even asked for.
#[test]
fn what_is_refused_by_mode_or_size_is_not_read() {
    use crate::host;
    use crate::watched::Watched;
    use register_host::Store;

    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let large = vec![b'x'; 65_537];
    let path = link(1, 1, 0).path().to_string();
    for bad in [
        with_mode("120000", &path, "/etc/passwd"),
        file(&path, &large),
    ] {
        let blob = plant::object(&store, "blob", &bad.content);
        let commit = plant_ledger(&fixture, &[bad]);
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        store.read_ledger(&commit).unwrap_err();
        let commits = [make::commit(1)];
        store.read_ledger_part(&commit, &commits, &[]).unwrap_err();
        let read = watched.asked("--batch");
        assert!(!read.is_empty() && !read.contains(&blob));
    }
}

// REQ-NFR-008
#[test]
fn a_ledger_with_a_path_or_a_size_that_no_record_has_is_refused() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let good = link(1, 1, 0);
        let directory = good.path().rsplit_once('/').unwrap().0.to_string();
        let limits = Limits::default();
        for (name, shown) in [
            ("a\nb".as_bytes(), "a\nb"),
            (b"a\"b", "a\"b"),
            (b"\"a\\n\"", "\"a\\n\""),
            (b"a\xffb", "a\u{fffd}b"),
            (b"a\x1b[2Jb", "a\u{1b}[2Jb"),
            (b"-rf", "-rf"),
            // The name of a class of records.
            (b"notes", "notes"),
        ] {
            // Beside a record, and at the top.
            let path = [directory.as_bytes(), b"/", name].concat();
            for (path, shown) in [
                (path, format!("{directory}/{shown}")),
                (name.to_vec(), shown.to_string()),
            ] {
                let commit = plant_ledger(&fixture, &[file(path, SECRET)]);
                let error = refused(&mut fixture, &commit, limits);
                assert_eq!(error, ledger_error(&commit, &shown, TreeProblem::Shape));
            }
        }
        // A directory where a record would be, and a file where a directory would be.
        let commit = plant_ledger(&fixture, &[file(&directory, SECRET)]);
        let error = refused(&mut fixture, &commit, limits);
        assert_eq!(error, ledger_error(&commit, &directory, TreeProblem::Shape));

        let large = vec![b'x'; 65_537];
        let commit = plant_ledger(&fixture, &[file(good.path(), &large)]);
        let error = refused(&mut fixture, &commit, limits);
        let expected = ledger_error(&commit, good.path(), TreeProblem::TooLarge);
        assert_eq!(error, expected);
        // One byte less is read, and found not to be a record.
        let commit = plant_ledger(&fixture, &[file(good.path(), &large[1..])]);
        let error = refused(&mut fixture, &commit, limits);
        let StoreError::Ledger { error, .. } = error else {
            panic!("{error:?}");
        };
        assert!(matches!(error.problem, TreeProblem::Record(_)), "{error:?}");

        // A valid record at the path of another.
        let commit = plant_ledger(&fixture, &[file(good.path(), link(1, 1, 1).encode())]);
        let error = refused(&mut fixture, &commit, limits);
        let expected = ledger_error(&commit, good.path(), TreeProblem::NotAtItsPath);
        assert_eq!(error, expected);
        // No `format`.
        let commit = plant::commit(&fixture.layout.store(), &[file(good.path(), good.encode())]);
        let error = refused(&mut fixture, &commit, limits);
        assert_eq!(
            error,
            ledger_error(&commit, "format", TreeProblem::NoFormat)
        );
    }
}

// REQ-NFR-008
#[test]
fn a_ledger_with_more_than_one_read_accepts_is_refused() {
    let mut fixture = Fixture::new("sha1");
    let records = [link(1, 1, 0), link(1, 2, 0), link(1, 3, 0)];
    let files: Vec<File> = records
        .iter()
        .map(|record| file(record.path(), record.encode()))
        .collect();
    let commit = plant_ledger(&fixture, &files);
    let with_files = |ledger_files| Limits {
        ledger_files,
        ..Limits::default()
    };
    // The records and `format`.
    assert_eq!(
        fixture
            .store_with(with_files(4))
            .read_ledger(&commit)
            .unwrap()
            .len(),
        3
    );
    let error = refused(&mut fixture, &commit, with_files(3));
    let too_large = |limit| StoreError::TooLarge {
        commit: commit.clone(),
        limit,
    };
    assert_eq!(error, too_large(3));

    let bytes: usize = files.iter().map(|file| file.content.len()).sum();
    let bytes = bytes as u64 + 21;
    let with_bytes = |ledger_bytes| Limits {
        ledger_bytes,
        ..Limits::default()
    };
    let read = fixture.store_with(with_bytes(bytes)).read_ledger(&commit);
    assert_eq!(read.unwrap().len(), 3);
    let error = refused(&mut fixture, &commit, with_bytes(bytes - 1));
    assert_eq!(error, too_large(bytes - 1));
}

// REQ-NFR-008: a tree of few objects that has millions of files.
#[test]
fn a_ledger_that_repeats_one_directory_many_times_is_refused() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let mut kind = "100644 blob";
    let mut id = plant::object(&store, "blob", b"x");
    let mut packed = format!("{id}\n");
    for _ in 0..4 {
        let line = |number| format!("{kind} {id}\t{number:03}\n");
        let lines: String = (0..100).map(line).collect();
        id = plant::git_with(&store, &["mktree"], lines.as_bytes());
        kind = "040000 tree";
        packed += &format!("{id}\n");
    }
    // As it would be after a fetch.
    let pack = ["pack-objects", "-q", "objects/pack/pack"];
    plant::git_with(&store, &pack, packed.as_bytes());
    plant::git_with(&store, &["prune-packed", "-q"], b"");
    let author = "gitregister <gitregister@localhost> 1 +0000";
    let text = format!("tree {id}\nauthor {author}\ncommitter {author}\n\nrecords\n");
    let commit = CommitId::new(&plant::object(&store, "commit", text.as_bytes())).unwrap();
    match checked(fixture.store().read_ledger(&commit).unwrap_err()) {
        StoreError::TooLarge { limit, .. } => assert_eq!(limit, 1_000_000),
        StoreError::Host(register_host::HostError::OutputTooLarge { .. }) => {}
        error => panic!("{error:?}"),
    }
}

/// An annotated tag, and the blob and the tree of a commit.
fn other_objects(fixture: &Fixture, commit: &CommitId) -> [(String, ObjectKind); 3] {
    let store = fixture.layout.store();
    let commit = commit.as_str();
    let tag = format!(
        "object {commit}\ntype commit\ntag t\ntagger gitregister <gitregister@localhost> 1 +0000\n\n{SECRET}\n"
    );
    let ask = |name: String| fixture.git(&["rev-parse", &name]).trim_end().to_string();
    [
        (
            plant::object(&store, "tag", tag.as_bytes()),
            ObjectKind::Tag,
        ),
        (ask(format!("{commit}:format")), ObjectKind::Blob),
        (ask(format!("{commit}^{{tree}}")), ObjectKind::Tree),
    ]
}

// REQ-NFR-008, REQ-NFR-009: the errors name the ref and the object that a repair needs.
#[test]
fn a_ref_that_does_not_lead_to_a_whole_commit_is_a_damaged_store() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let good = plant_ledger(&fixture, &[]);
        let of = session(1);
        let session_name = session_ref(of.id().as_str()).unwrap();
        let kind = |found| Damage::Kind {
            found,
            expected: ObjectKind::Commit,
        };
        let damaged = |name: &str, id: Option<&str>, damage| StoreError::Damaged {
            name: name.to_string(),
            id: id.map(str::to_string),
            damage,
        };
        for (id, found) in other_objects(&fixture, &good) {
            for name in [LEDGER_REF, &session_name] {
                plant::point(&store, name, &id);
            }
            let error = checked(fixture.store().ledger_head().unwrap_err());
            assert_eq!(error, damaged(LEDGER_REF, Some(&id), kind(found)));
            let word = match found {
                ObjectKind::Commit => "commit",
                ObjectKind::Tree => "tree",
                ObjectKind::Blob => "blob",
                ObjectKind::Tag => "tag",
            };
            let text = format!("{LEDGER_REF} ({id}) is a {word} and not a commit.");
            assert!(error.to_string().contains(&text), "{error}");
            let error = checked(fixture.store().read_session(&of).err().unwrap());
            assert_eq!(error, damaged(&session_name, Some(&id), kind(found)));
            assert!(error.to_string().contains("repair"));
            // The same by its ID.
            let id = CommitId::new(&id).unwrap();
            let error = refused(&mut fixture, &id, Limits::default());
            assert_eq!(error, damaged(id.as_str(), None, kind(found)));
        }

        // Nothing at all under the ID, and nothing that is an ID.
        let nobody = &NOBODY[..good.as_str().len()];
        for name in [LEDGER_REF, &session_name] {
            std::fs::write(format!("{store}/{name}"), format!("{nobody}\n")).unwrap();
        }
        let missing = |name: &str| damaged(name, Some(nobody), Damage::Missing);
        assert_eq!(fixture.store().ledger_head(), Err(missing(LEDGER_REF)));
        let error = fixture.store().read_session(&of).err();
        assert_eq!(error, Some(missing(&session_name)));
        let id = CommitId::new(nobody).unwrap();
        let error = refused(&mut fixture, &id, Limits::default());
        assert_eq!(error, damaged(nobody, None, Damage::Missing));
        for name in [LEDGER_REF, &session_name] {
            std::fs::write(format!("{store}/{name}"), "").unwrap();
        }
        let unreadable = |name: &str| damaged(name, None, Damage::Unreadable);
        assert_eq!(fixture.store().ledger_head(), Err(unreadable(LEDGER_REF)));
        let error = fixture.store().read_session(&of).err();
        assert_eq!(error, Some(unreadable(&session_name)));
        let mut plan = make::adding(None, vec![link(1, 1, 0)]);
        let error = fixture.apply(&plan);
        assert_eq!(error, Err(unreadable(LEDGER_REF)), "damaged is not empty");
        std::fs::remove_file(format!("{store}/{LEDGER_REF}")).unwrap();
        plan.delete_session(&of, good.clone()).unwrap();
        let error = fixture.apply(&plan);
        assert_eq!(error, Err(unreadable(&session_name)));

        // A commit without its tree.
        let author = "gitregister <gitregister@localhost> 1 +0000";
        let text = format!("tree {nobody}\nauthor {author}\ncommitter {author}\n\n{SECRET}\n");
        let commit = plant::object(&store, "commit", text.as_bytes());
        for name in [LEDGER_REF, &session_name] {
            std::fs::write(format!("{store}/{name}"), format!("{commit}\n")).unwrap();
        }
        let tree = damaged(&format!("{commit}^{{tree}}"), None, Damage::Missing);
        let commit = CommitId::new(&commit).unwrap();
        assert_eq!(refused(&mut fixture, &commit, Limits::default()), tree);
        assert_eq!(fixture.store().read_session(&of).err(), Some(tree));
    }
}

// REQ-NFR-009
#[test]
fn a_ledger_that_lacks_a_blob_or_a_directory_is_damaged() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let good = link(1, 1, 0);
    let commit = plant_ledger(&fixture, &[file(good.path(), good.encode())]);
    let remove = |fixture: &Fixture, path: &str| {
        let name = format!("{}:{path}", commit.as_str());
        let id = fixture.git(&["rev-parse", &name]).trim_end().to_string();
        std::fs::remove_file(format!("{store}/objects/{}/{}", &id[..2], &id[2..])).unwrap();
        id
    };
    let id = remove(&fixture, good.path());
    let damaged = |path: &str, id| StoreError::Damaged {
        name: path.to_string(),
        id: Some(id),
        damage: Damage::Missing,
    };
    let error = refused(&mut fixture, &commit, Limits::default());
    assert_eq!(error, damaged(good.path(), id));

    let directory = &good.path()[..8];
    let id = remove(&fixture, directory);
    let commits = [make::commit(1)];
    let part = fixture.store().read_ledger_part(&commit, &commits, &[]);
    assert_eq!(part, Err(damaged(directory, id)));
    // Git itself fails while it lists the whole.
    let whole = fixture.store().read_ledger(&commit).unwrap_err();
    assert!(matches!(checked(whole), StoreError::Host(_)));
}

// REQ-NFR-008: Git itself would show only the first of two directories with one name.
#[test]
fn a_directory_that_is_there_twice_is_refused() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let [one, two] = [link(1, 1, 0), link(1, 2, 0)]
        .map(|record| plant_ledger(&fixture, &[file(record.path(), record.encode())]));
    let ask = |name: String| fixture.git(&["rev-parse", &name]).trim_end().to_string();
    let entry = |mode: &str, name: &str, id: String| {
        let id = register_kernel::hex::decode(&id).unwrap();
        [format!("{mode} {name}\0").as_bytes(), &id].concat()
    };
    let tree = [
        entry("100644", "format", ask(format!("{}:format", one.as_str()))),
        entry("40000", "links", ask(format!("{}:links", one.as_str()))),
        entry("40000", "links", ask(format!("{}:links", two.as_str()))),
    ];
    let tree = plant::object(&store, "tree", &tree.concat());
    let author = "gitregister <gitregister@localhost> 1 +0000";
    let text = format!("tree {tree}\nauthor {author}\ncommitter {author}\n\nrecords\n");
    let commit = CommitId::new(&plant::object(&store, "commit", text.as_bytes())).unwrap();
    let commits = [make::commit(1)];
    let part = fixture.store().read_ledger_part(&commit, &commits, &[]);
    let error = ledger_error(&commit, "links", TreeProblem::Repeated);
    assert_eq!(part, Err(error));
}

/// The files of a session with one snapshot, and the paths of its manifest and its transcript.
fn session_files(transcript: &[u8]) -> (Vec<File>, String, String) {
    let manifest = manifest(&session(1), 1, transcript);
    let directory = format!("snapshots/{}", manifest.snapshot_id().as_str());
    let paths = ["manifest", "transcript"].map(|name| format!("{directory}/{name}"));
    let files = vec![
        session_format(),
        file(&paths[0], manifest.encode()),
        file(&paths[1], transcript),
    ];
    let [manifest, transcript] = paths;
    (files, manifest, transcript)
}

/// Points the session at a commit with these files that is otherwise as the format fixes it.
fn plant_session(fixture: &Fixture, files: &[File]) -> CommitId {
    let store = fixture.layout.store();
    let id = session(1).id().as_str().to_string();
    let message = format!("session {id}\n");
    let commit = plant::commit_at(&store, make::AT + 1, &message, None, files);
    plant::point(&store, &session_ref(&id).unwrap(), commit.as_str());
    commit
}

/// The errors of the reader of manifests and the reader of everything.
fn session_errors(fixture: &mut Fixture, limits: Limits) -> [Option<StoreError>; 2] {
    let of = session(1);
    let manifests = fixture.store_with(limits).read_session(&of).err();
    let content = fixture.store_with(limits).read_session_content(&of, None);
    [manifests, content.err()].map(|error| error.map(checked))
}

// REQ-NFR-008, REQ-LEDGER-003
#[test]
fn a_session_tree_that_is_not_valid_is_refused() {
    use SessionTreeProblem::*;
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (files, manifest, transcript) = session_files(SECRET.as_bytes());
        plant_session(&fixture, &files);
        assert_eq!(
            session_errors(&mut fixture, Limits::default()),
            [None, None]
        );

        let id = NOBODY[..if format == "sha1" { 40 } else { 64 }].to_string();
        let change = |at: usize, new: File| {
            let mut files = files.clone();
            files[at] = new;
            files
        };
        let add = |new: File| [files.as_slice(), &[new]].concat();
        let newer = r#"{"t":"snapshot","v":2}"#;
        let cases: Vec<(Vec<File>, &str, SessionTreeProblem)> = vec![
            (
                change(2, with_mode("100755", &transcript, SECRET)),
                &transcript,
                Mode,
            ),
            (
                change(2, with_mode("120000", &transcript, SECRET)),
                &transcript,
                Mode,
            ),
            (
                change(2, with_mode("160000", &transcript, &id)),
                &transcript,
                Mode,
            ),
            (
                change(1, with_mode("120000", &manifest, SECRET)),
                &manifest,
                Mode,
            ),
            (add(file("a\nb", SECRET)), "a\nb", Shape),
            (add(file("a\"b", SECRET)), "a\"b", Shape),
            (add(file(b"a\xffb", SECRET)), "a\u{fffd}b", Shape),
            (
                change(1, file(&manifest, vec![b'x'; 65_537])),
                &manifest,
                TooLarge,
            ),
            (
                change(0, file("format", vec![b'x'; 65_537])),
                "format",
                TooLarge,
            ),
            (change(2, file(&transcript, "shorter")), &transcript, Size),
            (files[..2].to_vec(), &transcript, NoTranscript),
            (
                change(0, file("format", "gitregister-session 2\n")),
                "format",
                Newer,
            ),
            (change(1, file(&manifest, newer)), &manifest, Newer),
        ];
        for (files, path, problem) in cases {
            let commit = plant_session(&fixture, &files);
            let path = path.to_string();
            let error = SessionTreeError { path, problem };
            let error = Some(StoreError::Session { commit, error });
            let found = session_errors(&mut fixture, Limits::default());
            assert_eq!(found, [error.clone(), error]);
        }

        // The hash is the one thing that takes a look at the transcript.
        let same_size = SECRET.to_uppercase();
        let commit = plant_session(&fixture, &change(2, file(&transcript, same_size)));
        let error = |problem| {
            let path = transcript.clone();
            let error = SessionTreeError { path, problem };
            let commit = commit.clone();
            Some(StoreError::Session { commit, error })
        };
        assert_eq!(
            session_errors(&mut fixture, Limits::default()),
            [None, error(Hash)]
        );

        // The limit for transcripts is the user's, with the same default (REQ-STORE-005); what a manifest says about a larger one can still be read.
        assert_eq!(Limits::default().transcript_bytes, 134_217_728);
        let small = Limits {
            transcript_bytes: SECRET.len() as u64 - 1,
            ..Limits::default()
        };
        assert_eq!(session_errors(&mut fixture, small), [None, error(TooLarge)]);
        let commit = plant_session(&fixture, &files);
        let few = Limits {
            session_files: 2,
            ..Limits::default()
        };
        let error = Some(StoreError::TooLarge { commit, limit: 2 });
        assert_eq!(session_errors(&mut fixture, few), [error.clone(), error]);
        let exact = Limits {
            session_files: 3,
            transcript_bytes: SECRET.len() as u64,
            ..Limits::default()
        };
        assert_eq!(session_errors(&mut fixture, exact), [None, None]);
    }
}

// REQ-STORE-002, REQ-PRIV-002: a session commit is exactly the one that the format fixes. With a parent it would keep
// content that was purged, and other text in it was never redacted.
#[test]
fn a_session_commit_with_a_parent_or_other_text_is_refused() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let (files, ..) = session_files(b"text");
        let good = plant_session(&fixture, &files);
        assert_eq!(
            session_errors(&mut fixture, Limits::default()),
            [None, None]
        );
        let id = session(1).id().as_str().to_string();
        let message = format!("session {id}\n");
        let end = make::AT + 1;
        let long = format!("{message}{}", SECRET.repeat(100));
        for (seconds, message, parent) in [
            (end, message.as_str(), Some(&good)),
            (end + 1, &message, None),
            (end, SECRET, None),
            (end, &long, None),
        ] {
            let commit = plant::commit_at(&store, seconds, message, parent, &files);
            plant::point(&store, &session_ref(&id).unwrap(), commit.as_str());
            let error = Some(StoreError::SessionCommit { commit });
            let found = session_errors(&mut fixture, Limits::default());
            assert_eq!(found, [error.clone(), error]);
        }
        // Also when there is nothing in the tree.
        let commit = plant_session(&fixture, &files[..1]);
        let error = Some(StoreError::SessionCommit { commit });
        assert_eq!(session_errors(&mut fixture, Limits::default())[0], error);
    }
}

// REQ-NFR-008: an answer of Git that makes no sense is an error, whatever it is.
#[test]
fn an_answer_that_git_would_not_give_is_an_error() {
    use register_host::fake::{Call, FakeHost};
    use register_host::{GitVersion, Layout, ObjectFormat, Output, Repo, Store};

    let layout = Layout {
        common_dir: "/code/.git".to_string(),
        git_dir: "/code/.git".to_string(),
        worktree: None,
        is_bare: false,
        object_format: ObjectFormat::Sha1,
        git_version: GitVersion {
            major: 2,
            minor: 34,
        },
    };
    let id = make::commit(1);
    let names = format!("{0}\n{0}^{{tree}}\n", id.as_str());
    let answers = ["", "\n", "x", "commit\n", "\0\n\0\n\0\n", "a commit 1\n"];
    for answer in answers {
        let output = |text: &str| {
            Ok(Output {
                status: 0,
                stdout: text.into(),
                stderr: Vec::new(),
            })
        };
        let mut fake = FakeHost::new();
        let check = Call::git(
            Repo::Store,
            &["cat-file", "--batch-check", "--buffer"],
            names.as_bytes(),
        );
        fake.expect(check, output(answer));
        let mut store = Store::new(&mut fake, &layout, Limits::default());
        checked(store.read_ledger(&id).unwrap_err());
        assert_eq!(
            (fake.missing(), fake.unexpected()),
            (0, &[][..]),
            "{answer:?}"
        );

        let head = [
            "for-each-ref",
            "--format=%(objectname) %(objecttype)",
            "refs/register/ledge[r]",
        ];
        fake.expect(Call::git(Repo::Store, &head, b""), output(answer));
        let mut store = Store::new(&mut fake, &layout, Limits::default());
        let head = store.ledger_head();
        assert_eq!(head.is_ok(), answer.is_empty(), "{answer:?}");
    }
}
