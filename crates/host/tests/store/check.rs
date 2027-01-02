//! The reads for `verify` and `repair`: they find everything that is wrong, one damaged object stops none of them, and
//! what is large is read in parts. What each kind of damage is called is tested with the commands.

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use register_core::ids::{CommitId, SessionId};
use register_core::session_tree::SessionTreeProblem;
use register_core::verify::{Contents, Fault, History, Lost, Outcome, Structure};
use register_host::{
    Earlier, Holds, HostError, Limits, Locked, MAX_OUTPUT_BYTES, Output, Packed, Store, StoreError,
};
use register_kernel::names::{LEDGER_REF, session_ref};
use register_kernel::sha256::hex_digest;

use crate::make::{adding, at, entry, link, manifest, manifest_of, redacted, session, snapshot};
use crate::plant::{
    self, File, file, git_with, ledger_format, session_commit, session_files, session_format,
};
use crate::watched::{OfInput, Watched};
use crate::{FORMATS, Fixture, host, moves, wait_until};

const TEXT: &[u8] = b"{\"kind\":\"prompt\",\"text\":\"hello\"}\n";

fn of(number: u64) -> File {
    let link = link(number, 1, 0);
    file(link.path(), link.encode())
}

/// The commits of a ledger that has one more link in each.
fn grow(fixture: &Fixture, count: u64) -> Vec<CommitId> {
    let store = fixture.layout.store();
    let mut files = vec![ledger_format()];
    let mut commits: Vec<CommitId> = Vec::new();
    for number in 1..=count {
        files.push(of(number));
        let parent = commits.last();
        commits.push(plant::commit_at(
            &store,
            number,
            "records\n",
            parent,
            &files,
        ));
    }
    plant::point(&store, LEDGER_REF, commits.last().unwrap().as_str());
    commits
}

fn is_good(history: &History) -> bool {
    history.outcome() == Outcome::Pass
}

/// The names and the words of the problems.
fn told(report: &Structure) -> Vec<(String, String)> {
    let problems = report.problems().first().iter();
    problems
        .map(|one| (one.name.clone(), one.fault.to_string()))
        .collect()
}

/// A whole number of sessions with one snapshot each, and the refs to them.
fn sessions(fixture: &Fixture, count: u64) -> Vec<(SessionId, CommitId)> {
    let of = |number| {
        let manifest = manifest(&session(number), number, TEXT);
        let commit = session_commit(&fixture.layout.store(), &manifest, TEXT);
        (session(number).id().clone(), commit)
    };
    (1..=count).map(of).collect()
}

/// The commit with another tree.
fn with_tree(fixture: &Fixture, commit: &CommitId, tree: &str) -> CommitId {
    let text = fixture.git(&["cat-file", "commit", commit.as_str()]);
    let (_, rest) = text.split_once('\n').unwrap();
    let text = format!("tree {tree}\n{rest}");
    CommitId::new(&plant::object(
        &fixture.layout.store(),
        "commit",
        text.as_bytes(),
    ))
    .unwrap()
}

/// What is wrong with a session at a commit.
fn wrong(fixture: &mut Fixture, of: &SessionId, commit: &CommitId) -> (Option<String>, Fault) {
    let read = fixture
        .store()
        .read_sessions(&[(of.clone(), commit.clone())]);
    let error = read.unwrap().remove(0).err().unwrap();
    error.in_session(commit).unwrap()
}

// REQ-LEDGER-003: each kind of damage in a session tree has its path in the tree, and what is no part of a session tree is
// not gone into.
#[test]
fn damage_in_a_session_tree_is_named() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let (of, commit) = sessions(&fixture, 1).remove(0);
    let list = |name: &str| fixture.git(&["rev-parse", &format!("{}:{name}", commit.as_str())]);
    let (format, snapshots) = (
        list("format").trim().to_string(),
        list("snapshots").trim().to_string(),
    );
    let empty = plant::tree(&store, []);
    let nonsense = plant::object(&store, "tree", b"nonsense");
    let missing = "1".repeat(40);
    let top = |more: &[(&'static str, &str, &str)]| {
        let mut entries = vec![("100644", "format", format.as_str())];
        entries.extend(more);
        plant::tree(
            &store,
            entries
                .into_iter()
                .map(|(mode, name, id)| (mode, name.to_string(), id)),
        )
    };
    let trees = [
        (nonsense.clone(), None, Fault::Lost(Lost::Missing)),
        (
            top(&[("40000", "snapshots", &missing)]),
            Some("snapshots"),
            Fault::Lost(Lost::Missing),
        ),
        (
            top(&[("40000", "snapshots", &nonsense)]),
            Some("snapshots"),
            Fault::Lost(Lost::Missing),
        ),
        (
            top(&[("40000", "snapshots", &snapshots), ("40000", "x", &empty)]),
            Some("x"),
            Fault::Session(SessionTreeProblem::Mode),
        ),
    ];
    let commits =
        trees.map(|(tree, path, fault)| (with_tree(&fixture, &commit, &tree), path, fault));
    for (commit, path, fault) in commits {
        assert_eq!(
            wrong(&mut fixture, &of, &commit),
            (path.map(str::to_string), fault)
        );
    }
    // Another text than the format fixes.
    let text = fixture.git(&["cat-file", "commit", commit.as_str()]);
    let other = plant::object(&store, "commit", format!("{text}more\n").as_bytes());
    let other = CommitId::new(&other).unwrap();
    assert_eq!(
        wrong(&mut fixture, &of, &other),
        (None, Fault::SessionCommit)
    );
}

// REQ-LEDGER-003: of two manifests in a tree, the one of another session is named, whichever comes first.
#[test]
fn the_manifest_of_another_session_is_named_beside_a_good_one() {
    for number in 2..10 {
        let mut fixture = Fixture::new("sha1");
        let own = manifest(&session(1), 1, TEXT);
        let foreign = manifest(&session(number), 1, TEXT);
        let mut files = session_files(&own, TEXT);
        files.extend(session_files(&foreign, TEXT).drain(1..));
        let commit = plant::session_at(&fixture.layout.store(), &session(1), 1, &files);
        let (path, fault) = wrong(&mut fixture, session(1).id(), &commit);
        let expected = format!("snapshots/{}/manifest", foreign.snapshot_id().as_str());
        assert_eq!(path, Some(expected));
        assert_eq!(fault, Fault::Session(SessionTreeProblem::OtherSession));
    }
}

// REQ-LEDGER-003, REQ-NFR-008: manifests with more bytes than are read together. Exactly as many as that go together, and a
// session with more goes alone.
#[test]
fn sessions_with_many_bytes_are_read_in_parts() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let (of, commit) = sessions(&fixture, 1).remove(0);
    let blob = plant::object(&store, "blob", &vec![b'x'; 65_536]);
    plant::pack(&store, &blob);
    let snapshot = plant::tree(&store, [("100644", "manifest".to_string(), blob.as_str())]);
    let with = |count: u64| {
        let entries =
            (0..count).map(|number| ("40000", format!("{number:064x}"), snapshot.as_str()));
        let snapshots = plant::tree(&store, entries);
        let top = plant::tree(
            &store,
            [("40000", "snapshots".to_string(), snapshots.as_str())],
        );
        (of.clone(), with_tree(&fixture, &commit, &top))
    };
    let (half, large) = (with(512), with(1025));
    let limits = Limits {
        session_files: 2000,
        ..Limits::default()
    };
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, limits);
    for (all, together) in [
        (vec![half.clone(), half.clone(), half.clone()], 2),
        (vec![large, half], 1),
    ] {
        assert_eq!(store.read_sessions(&all).unwrap().len(), together);
    }
}

// REQ-LEDGER-003, REQ-NFR-008: a transcript with another size than its manifest states, and one that is more than an answer of
// Git can be, are named without a read. One that is only large is read.
#[test]
fn a_transcript_that_cannot_pass_is_not_read() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let path = format!("{store}/large");
    let huge = MAX_OUTPUT_BYTES - 1023;
    fs::File::create(&path).unwrap().set_len(huge).unwrap();
    let huge_id = fixture
        .git(&["hash-object", "-w", "large"])
        .trim()
        .to_string();
    fs::remove_file(path).unwrap();
    let text = vec![b'x'; 300_000];
    let large_id = plant::object(&store, "blob", &text);
    let other_id = plant::object(&store, "blob", b"another size");
    let mut heads = fixture.store().heads().unwrap();
    for (number, blob, bytes) in [
        (1, &huge_id, huge),
        (2, &large_id, text.len() as u64),
        (3, &other_id, 5),
    ] {
        let manifest = manifest_of(&session(number), 1, bytes, &hex_digest(&text));
        let commit = session_commit(&store, &manifest, b"x");
        let id = plant::object(&store, "blob", manifest.encode());
        let files = [
            ("100644", "manifest".to_string(), id.as_str()),
            ("100644", "transcript".to_string(), blob.as_str()),
        ];
        let tree = plant::tree(&store, files);
        let name = manifest.snapshot_id().as_str().to_string();
        let tree = plant::tree(&store, [("40000", name, tree.as_str())]);
        let format = plant::object(&store, "blob", &session_format().content);
        let files = [
            ("100644", "format".to_string(), format.as_str()),
            ("40000", "snapshots".to_string(), tree.as_str()),
        ];
        let commit = with_tree(&fixture, &commit, &plant::tree(&store, files));
        heads.sessions.insert(session(number).id().clone(), commit);
    }
    let mut watched = Watched::new(host(&fixture.code));
    let mut asked = Store::new(&mut watched, &fixture.layout, Limits::default());
    let structure = Structure::without_ledger();
    let mut contents = Contents::new(&structure);
    asked.check_sessions(&heads, &mut contents).unwrap();
    let mut found: Vec<String> = contents
        .problems()
        .first()
        .iter()
        .filter(|one| {
            one.file
                .as_deref()
                .is_some_and(|file| file.ends_with("/transcript"))
        })
        .map(|one| one.fault.to_string())
        .collect();
    found.sort();
    let expected = [
        "the transcript has another size than its manifest says".to_string(),
        Fault::Lost(Lost::TooLarge).to_string(),
    ];
    assert_eq!(found, expected);
    let read = watched.asked("--batch");
    assert!(read.contains(&large_id));
    assert!(!read.contains(&huge_id) && !read.contains(&other_id));
}

// REQ-LEDGER-003, REQ-NFR-008: the largest directory and the largest commit that are read, and what is too large or is none.
#[test]
fn the_limits_of_a_walk_are_exact() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let blob = plant::object(&store, "blob", b"x");
    plant::pack(&store, &blob);
    // 92 bytes for each entry but the last, which has 96, and 16 MiB together.
    let entries = (0..182_361u64).map(|number| match number {
        182_360 => ("100644", format!("{number:068x}"), blob.as_str()),
        _ => ("100644", format!("{number:064x}"), blob.as_str()),
    });
    let full = plant::tree(&store, entries);
    assert_eq!(fixture.git(&["cat-file", "-s", &full]).trim(), "16777216");
    let [full, none] = [("ab", full), ("cd", blob)].map(|(key, id)| {
        let tree = plant::tree(&store, [("40000", key.repeat(20), id.as_str())]);
        (key, tree)
    });
    let links = [
        ("40000", full.0.to_string(), full.1.as_str()),
        ("40000", none.0.to_string(), none.1.as_str()),
    ];
    let links = plant::tree(&store, links);
    let top = plant::tree(&store, [("40000", "links".to_string(), links.as_str())]);
    let text = |length: usize| {
        let start = format!("tree {top}\nauthor x <x> 1 +0000\ncommitter x <x> 1 +0000\n\n");
        format!("{start}{}", "x".repeat(length - start.len()))
    };
    let largest = plant::object(&store, "commit", text(1024 * 1024).as_bytes());
    let report = fixture
        .store()
        .check_ledger(&CommitId::new(&largest).unwrap(), None)
        .unwrap();
    assert_eq!(report.records(), 182_361);
    let lost: Vec<_> = report
        .problems()
        .first()
        .iter()
        .filter(|one| matches!(one.fault, Fault::Lost(_)))
        .map(|one| (one.name.clone(), one.fault.clone()))
        .collect();
    let name = format!("links/cd/{}", "cd".repeat(20));
    assert_eq!(lost, [(name, Fault::Lost(Lost::Kind))]);

    let large = plant::object(&store, "commit", text(1024 * 1024 + 1).as_bytes());
    let report = fixture
        .store()
        .check_ledger(&CommitId::new(&large).unwrap(), None)
        .unwrap();
    let [problem] = report.problems().first() else {
        panic!("{:?}", report.problems().first());
    };
    assert_eq!(problem.fault, Fault::Lost(Lost::TooLarge));
}

// REQ-LEDGER-001, REQ-LEDGER-003: the commits after one that was checked, all of them, and none.
#[test]
fn a_history_is_checked_from_a_commit_on() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let commits = grow(&fixture, 4);
        let mut store = fixture.store();
        for (since, count) in [(None, 4), (Some(0), 3), (Some(2), 1), (Some(3), 0)] {
            let since = since.map(|at: usize| &commits[at]);
            let history = store.check_history(&commits[3], since).unwrap();
            assert_eq!((history.commits(), is_good(&history)), (count, true));
        }
        let head = &commits[2];
        assert_eq!(store.earlier(head, head), Ok(Earlier::Ancestor));
        assert_eq!(store.earlier(&commits[0], head), Ok(Earlier::Ancestor));
        assert_eq!(store.earlier(&commits[3], head), Ok(Earlier::Elsewhere));
        let absent = CommitId::new(&"1".repeat(head.as_str().len())).unwrap();
        assert_eq!(store.earlier(&absent, head), Ok(Earlier::Absent));
        // A tree is no commit.
        let tree = fixture.git(&["rev-parse", &format!("{}^{{tree}}", head.as_str())]);
        let tree = CommitId::new(tree.trim()).unwrap();
        let mut store = fixture.store();
        assert_eq!(store.has_commit(head), Ok(true));
        assert_eq!(store.has_commit(&tree), Ok(false));
        assert_eq!(store.earlier(&tree, head), Ok(Earlier::Absent));
    }
}

// REQ-LEDGER-003: a file in the store that makes Git leave out parents. The commits before are not looked at, and that is
// said, also when they are only cut from the part that is new.
#[test]
fn a_history_that_a_file_cuts_short_does_not_pass() {
    let mut fixture = Fixture::new("sha1");
    let commits = grow(&fixture, 4);
    let shallow = format!("{}/shallow", fixture.layout.store());
    fs::write(&shallow, format!("{}\n", commits[1].as_str())).unwrap();
    let head = &commits[3];
    let history = fixture.store().check_history(head, None).unwrap();
    assert_eq!(history.commits(), 3);
    let [problem] = history.problems().first() else {
        panic!("{:?}", history.problems().first());
    };
    assert_eq!(problem.commit.as_ref(), Some(&commits[1]));
    assert_eq!(problem.fault, Fault::NoDifferences);
    let newer = fixture.store().check_history(head, Some(&commits[1]));
    assert!(is_good(&newer.unwrap()));
}

// REQ-LEDGER-003: Git ends at a comparison that it cannot make. That one is named, and those after it are made.
#[test]
fn a_comparison_that_git_cannot_make_stops_no_other() {
    let fixture = Fixture::new("sha1");
    let commits = grow(&fixture, 6);
    let tree = fixture.git(&["rev-parse", &format!("{}^{{tree}}", commits[2].as_str())]);
    let (fan, rest) = tree.trim().split_at(2);
    fs::remove_file(format!("{}/objects/{fan}/{rest}", fixture.layout.store())).unwrap();
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    let history = store.check_history(&commits[5], None).unwrap();
    let mut found: Vec<_> = history
        .problems()
        .first()
        .iter()
        .map(|one| (one.commit.clone().unwrap(), one.fault.clone()))
        .collect();
    found.sort_by_key(|(commit, _)| commits.iter().position(|one| one == commit));
    let expected = [&commits[2], &commits[3]].map(|one| (one.clone(), Fault::NoDifferences));
    assert_eq!(found, expected);
    // Newest first: five with the bad one third, two that begin with a bad one, and the last.
    let compares = watched
        .git
        .iter()
        .filter(|(args, _)| args[0] == "diff-tree");
    let sizes: Vec<usize> = compares
        .map(|(_, input)| input.iter().filter(|byte| **byte == b'\n').count())
        .collect();
    assert_eq!(sizes, [5, 2, 1]);
}

// REQ-LEDGER-003, REQ-NFR-008: differences that do not go into one answer are asked for in parts, and a commit whose own do not
// is a problem and is not passed over in silence.
#[test]
fn differences_that_are_too_large_together_are_compared_in_parts() {
    let fixture = Fixture::new("sha1");
    let commits = grow(&fixture, 6);
    let head = &commits[5];
    let cases: [(OfInput, usize, &[usize]); 3] = [
        (|_| false, 0, &[5]),
        // Five, two, one at a time.
        (|input| input.lines().count() > 1, 0, &[5, 2, 1, 1, 1, 1, 1]),
        (|_| true, 5, &[5, 2, 1, 1, 1, 1, 1]),
    ];
    for (is_large, problems, asked) in cases {
        let mut watched = Watched::new(host(&fixture.code));
        watched.too_large = Some(("diff-tree", is_large));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let history = store.check_history(head, None).unwrap();
        let mut found: Vec<&CommitId> = history
            .problems()
            .first()
            .iter()
            .filter_map(|one| one.commit.as_ref())
            .collect();
        found.sort();
        let mut expected: Vec<&CommitId> = commits.iter().skip(6 - problems).collect();
        expected.sort();
        assert_eq!(found, expected);
        assert_eq!(history.commits(), 6);
        let compares = watched
            .git
            .iter()
            .filter(|(args, _)| args[0] == "diff-tree");
        let sizes: Vec<usize> = compares
            .map(|(_, input)| input.iter().filter(|byte| **byte == b'\n').count())
            .collect();
        assert_eq!(sizes, asked);
    }
}

// REQ-LEDGER-003: an answer that Git would not give is an error and never a history without a problem.
#[test]
fn an_answer_about_the_history_that_git_would_not_give_is_an_error() {
    let fixture = Fixture::new("sha1");
    let commits = grow(&fixture, 3);
    let [first, second, third] = [0, 1, 2].map(|at| commits[at].as_str());
    let answers: [(&'static str, i32, String); 10] = [
        ("rev-list", 0, "x\n".to_string()),
        ("rev-list", 0, "\n".to_string()),
        ("rev-list", 0, third.to_string()),
        ("rev-list", 0, format!("{third}  {second}\n")),
        // Fewer or other commits than were asked for, or a change of none.
        ("diff-tree", 0, String::new()),
        ("diff-tree", 0, format!("{third}\0")),
        ("diff-tree", 0, format!("{second}\0{third}\0")),
        ("diff-tree", 0, format!("{third}\0{second}\0{first}\0")),
        ("diff-tree", 0, "D\0links\0".to_string()),
        ("diff-tree", 0, format!("{third}\0D\0")),
    ];
    for (word, status, printed) in answers {
        let mut watched = Watched::new(host(&fixture.code));
        let output = Output {
            status,
            stdout: printed.clone().into_bytes(),
            stderr: Vec::new(),
        };
        watched.answer = Some((word, output));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let checked = store.check_history(&commits[2], None);
        let expected = Err(StoreError::Unexpected { operation: word });
        assert_eq!(checked.map(|_| ()), expected, "{word} {printed:?}");
    }
    // A Git that ends early is no proof of anything either: what is left is not called good.
    for printed in [format!("{third} {second}\n{second}"), String::new()] {
        let mut watched = Watched::new(host(&fixture.code));
        let output = Output {
            status: 128,
            stdout: printed.into_bytes(),
            stderr: Vec::new(),
        };
        watched.answer = Some(("rev-list", output));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let history = store.check_history(&commits[2], None).unwrap();
        let problems = history.problems().first();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].fault, Fault::NoDifferences);
    }
}

// REQ-NFR-008, REQ-LEDGER-003: a directory with more bytes than are read is one problem with its path, and the rest is
// judged.
#[test]
fn a_directory_that_is_too_large_is_named() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let good = of(1);
    let head = plant::commit(&store, &[ledger_format(), good]);
    let blob = plant::object(&store, "blob", b"x");
    // 17 MiB, with 92 bytes for each entry.
    let entries = (0..195_000).map(|number| ("100644", format!("{number:064x}"), blob.as_str()));
    let large = plant::tree(&store, entries);
    let key = "ab".repeat(20);
    let fan = git_with(
        &store,
        &["mktree"],
        format!("040000 tree {large}\t{key}\n").as_bytes(),
    );
    let links = fixture.git(&["ls-tree", &format!("{}:links", head.as_str())]);
    let links = format!("{links}040000 tree {fan}\tab\n");
    let links = git_with(&store, &["mktree"], links.as_bytes());
    let format = fixture.git(&["ls-tree", head.as_str(), "format"]);
    let top = format!("{format}040000 tree {links}\tlinks\n");
    let top = git_with(&store, &["mktree"], top.as_bytes());
    let head = fixture.git(&["commit-tree", "-m", "x", &top]);
    let head = CommitId::new(head.trim()).unwrap();
    let report = fixture.store().check_ledger(&head, None).unwrap();
    assert_eq!(report.records(), 1);
    let [problem] = report.problems().first() else {
        panic!("{:?}", report.problems().first());
    };
    assert_eq!(problem.name, format!("links/ab/{key}"));
    assert_eq!(problem.fault, Fault::Lost(Lost::TooLarge));
}

// REQ-LEDGER-003, REQ-NFR-008: what is not a record of the right kind and size is judged without its content, and a directory
// that no ledger has is not entered.
#[test]
fn what_cannot_be_a_record_is_not_read() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let good = link(1, 1, 0);
    let (path, name) = good.path().rsplit_once('/').unwrap();
    let blob = plant::object(&store, "blob", good.encode());
    let huge = plant::object(&store, "blob", &vec![b'x'; 2 * 1024 * 1024]);
    // As large as a record can be, so it is read, and is none.
    let largest = plant::object(&store, "blob", &vec![b'x'; 65_536]);
    let tree = git_with(&store, &["mktree"], b"");
    let entries = format!(
        "120000 blob {blob}\t{name}\n100644 blob {huge}\t{:064x}\n100644 blob {largest}\t{:064x}\n",
        2, 4
    );
    // Git refuses to make a file of a tree, so these bytes are written as they are.
    let as_file = plant::tree(&store, [("100644", format!("{:064x}", 3), tree.as_str())]);
    let list = |id: &str| fixture.git(&["ls-tree", id]);
    let first = git_with(&store, &["mktree"], entries.as_bytes());
    let mut lines = String::new();
    for (parent, id) in [
        (path, &first),
        (&*format!("links/ab/{}", "ab".repeat(20)), &as_file),
    ] {
        let parts: Vec<&str> = parent.split('/').collect();
        let line = format!("040000 tree {id}\t{}\n", parts[2]);
        let fan = git_with(&store, &["mktree"], line.as_bytes());
        lines.push_str(&format!("040000 tree {fan}\t{}\n", parts[1]));
    }
    let links = git_with(&store, &["mktree"], lines.as_bytes());
    let strange = plant::commit(
        &store,
        &[ledger_format(), file("Other/a", "x"), file("Other/b", "x")],
    );
    let top = format!("{}040000 tree {links}\tlinks\n", list(strange.as_str()));
    let top = git_with(&store, &["mktree"], top.as_bytes());
    let head = fixture.git(&["commit-tree", "-m", "x", &top]);
    let head = CommitId::new(head.trim()).unwrap();

    let mut watched = Watched::new(host(&fixture.code));
    let mut checked = Store::new(&mut watched, &fixture.layout, Limits::default());
    let report = checked.check_ledger(&head, None).unwrap();
    let mut found: Vec<(String, String)> = report
        .problems()
        .first()
        .iter()
        .map(|one| (one.name.clone(), one.fault.to_string()))
        .collect();
    found.sort();
    let own = format!("{path}/{:064x}", 4);
    let at = found.iter().position(|(name, _)| *name == own).unwrap();
    assert!(!found.remove(at).1.contains("larger"));
    let mut expected = vec![
        (
            good.path().to_string(),
            "not a regular file with mode 100644".to_string(),
        ),
        (
            format!("{path}/{:064x}", 2),
            "larger than the 65536 bytes of a record".to_string(),
        ),
        (
            format!("links/ab/{}/{:064x}", "ab".repeat(20), 3),
            Fault::Lost(Lost::Kind).to_string(),
        ),
        (
            "Other".to_string(),
            "a ledger has nothing at such a path".to_string(),
        ),
    ];
    expected.sort();
    assert_eq!(found, expected);
    let read = watched.asked("--batch");
    assert!(!read.contains(&blob) && !read.contains(&huge));
    assert!(read.contains(&largest));

    // Without the commit there is one problem, with its reason.
    for (id, why) in [("1".repeat(40), Lost::Missing), (tree, Lost::Kind)] {
        let report = fixture
            .store()
            .check_ledger(&CommitId::new(&id).unwrap(), None);
        let report = report.unwrap();
        let [problem] = report.problems().first() else {
            panic!("{:?}", report.problems().first());
        };
        assert_eq!(
            (problem.name.as_str(), &problem.fault),
            (LEDGER_REF, &Fault::Lost(why))
        );
    }
}

// REQ-LEDGER-003: Git prints the size of an object that was cut off, and ends when it comes to where the rest should be. The
// ones after it are read all the same.
#[test]
fn an_object_that_was_cut_off_stops_no_other() {
    let mut fixture = Fixture::new("sha1");
    let head = grow(&fixture, 5).pop().unwrap();
    for number in 1..=5 {
        let link = link(number, 1, 0);
        let id = fixture.git(&["rev-parse", &format!("{}:{}", head.as_str(), link.path())]);
        let (fan, rest) = id.trim().split_at(2);
        let path = format!("{}/objects/{fan}/{rest}", fixture.layout.store());
        let whole = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&path, &whole[..whole.len() - 20]).unwrap();
        let report = fixture.store().check_ledger(&head, None).unwrap();
        let [problem] = report.problems().first() else {
            panic!("{:?}", report.problems().first());
        };
        assert_eq!(
            (problem.name.as_str(), &problem.fault),
            (link.path(), &Fault::Lost(Lost::Missing))
        );
        fs::remove_file(&path).unwrap();
        fs::write(&path, &whole).unwrap();
    }
    assert_eq!(
        fixture.store().check_ledger(&head, None).unwrap().outcome(),
        Outcome::Pass
    );
}

// REQ-NFR-008: the bytes of the directories and not only their number decide what is read at once. No answer of Git has more
// than 16 MiB of them.
#[test]
fn directories_with_many_bytes_are_read_in_parts() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let blob = plant::object(&store, "blob", b"x");
    plant::pack(&store, &blob);
    let entries = |from: u64| {
        let one = |number: u64| ("100644", format!("{number:064x}"), blob.as_str());
        (from..from + 100_000).map(one)
    };
    let mut fan = String::new();
    for number in 0..3u64 {
        let one = plant::tree(&store, entries(number));
        fan.push_str(&format!("040000 tree {one}\tab{number:038x}\n"));
    }
    let fan = git_with(&store, &["mktree"], fan.as_bytes());
    let links = git_with(
        &store,
        &["mktree"],
        format!("040000 tree {fan}\tab\n").as_bytes(),
    );
    let top = format!("040000 tree {links}\tlinks\n");
    let top = git_with(&store, &["mktree"], top.as_bytes());
    let head = fixture.git(&["commit-tree", "-m", "x", &top]);
    let head = CommitId::new(head.trim()).unwrap();
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    let report = store.check_ledger(&head, None).unwrap();
    // Each file is no record, and there is no `format`.
    assert_eq!(report.records(), 300_000);
    assert_eq!(report.problems().count(), 300_001);
    let trees = watched.git.iter().filter(|(args, input)| {
        args[1] == "--batch" && input.iter().filter(|byte| **byte == b'\n').count() < 10
    });
    // The commit, the top, `links`, `ab`, and the three one at a time.
    assert_eq!(trees.count(), 7);
    drop(fixture.head());
}

// REQ-LEDGER-003, REQ-NFR-008: more sessions than are read together, with a damaged one among them.
#[test]
fn sessions_are_read_in_parts_and_a_damaged_one_stops_none() {
    let mut fixture = Fixture::new("sha1");
    let mut all = sessions(&fixture, 6);
    let good = all[0].clone();
    // The same session many times is as good as many.
    all.extend((0..294).map(|_| good.clone()));
    let bad = &all[2].1;
    let id = bad.as_str();
    let path = format!(
        "{}/objects/{}/{}",
        fixture.layout.store(),
        &id[..2],
        &id[2..]
    );
    fs::remove_file(path).unwrap();
    let mut store = fixture.store();
    let first = store.read_sessions(&all).unwrap();
    assert_eq!(first.len(), 256);
    let rest = store.read_sessions(&all[256..]).unwrap();
    assert_eq!(rest.len(), 44);
    for (number, (read, (_, commit))) in first.iter().chain(&rest).zip(&all).enumerate() {
        match read {
            Ok(manifests) => assert_eq!(manifests.commit(), commit),
            Err(error) => {
                assert_eq!(number, 2);
                let fault = error.in_session(commit).unwrap();
                assert_eq!(fault, (None, Fault::Lost(Lost::Missing)));
            }
        }
    }
    assert!(first[2].is_err());
    assert_eq!(store.read_sessions(&[]).unwrap().len(), 0);
}

// REQ-LEDGER-003, REQ-NFR-008: manifests with more bytes than are read together, and a session with more files than one can
// have.
#[test]
fn a_session_tree_with_too_many_files_is_refused_alone() {
    let mut fixture = Fixture::new("sha1");
    let mut all = sessions(&fixture, 2);
    let mut files = vec![session_format()];
    files.extend((0..5).map(|n| file(format!("x{n}"), "x")));
    all[0].1 = plant::commit(&fixture.layout.store(), &files);
    let limits = Limits {
        session_files: 5,
        ..Limits::default()
    };
    let read = fixture.store_with(limits).read_sessions(&all).unwrap();
    let fault = read[0].as_ref().err().unwrap().in_session(&all[0].1);
    assert_eq!(fault.unwrap(), (None, Fault::Lost(Lost::TooLarge)));
    assert!(read[1].is_ok());
}

// REQ-LEDGER-003, REQ-NFR-006: what a failure of Git is not: a problem of a session.
#[test]
fn a_failure_of_git_is_no_problem_of_a_session() {
    let fixture = Fixture::new("sha1");
    let commit = CommitId::new(&"1".repeat(40)).unwrap();
    for error in [
        StoreError::Host(HostError::GitFailed {
            operation: "cat-file",
            status: 1,
        }),
        StoreError::Unexpected {
            operation: "cat-file",
        },
    ] {
        assert_eq!(error.in_session(&commit), None);
    }
    drop(fixture);
}

// REQ-LEDGER-003: the transcripts of a session go through one command, each is compared, and no more is read than there is.
#[test]
fn transcripts_are_checked_together() {
    let mut fixture = Fixture::new("sha256");
    let store = fixture.layout.store();
    let mut files = vec![ledger_format()];
    for number in 1..=3 {
        let manifest = manifest(&session(number), number, TEXT);
        let entry = entry(&manifest);
        files.push(file(entry.path(), entry.encode()));
    }
    sessions(&fixture, 3);
    let head = plant::commit(&store, &files);
    plant::point(&store, LEDGER_REF, head.as_str());
    let mut watched = Watched::new(host(&fixture.code));
    let mut asked = Store::new(&mut watched, &fixture.layout, Limits::default());
    let heads = asked.heads().unwrap();
    // Nobody wrote meanwhile, so one look at the sessions between two at the ledger is enough.
    assert_eq!(watched.git.len(), 3);
    assert_eq!(heads.ledger, Ok(Some(head.clone())));
    assert_eq!((heads.sessions.len(), heads.broken.len()), (3, 0));
    let structure = fixture.store().check_ledger(&head, None).unwrap();
    assert_eq!(structure.outcome(), Outcome::Pass);
    let mut contents = Contents::new(&structure);
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    store.check_sessions(&heads, &mut contents).unwrap();
    assert_eq!(contents.outcome(), Outcome::Pass);
    assert_eq!(contents.transcripts(), 3);
    let reads = watched.log.iter().filter(|call| call.contains("--batch "));
    // The commits, the top, `snapshots`, the snapshots, the manifests with `format`, the transcripts.
    assert_eq!(reads.count(), 6);
}

// REQ-LEDGER-003, REQ-CAPTURE-005: one transcript is read, and a damaged one beside it does not matter.
#[test]
fn one_transcript_is_read_without_the_others() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let of = session(1);
    let [one, two] = [1, 2].map(|seconds| manifest(&of, seconds, TEXT));
    let mut files = session_files(&two, TEXT);
    let mut damaged = session_files(&one, TEXT);
    damaged[2].content[3] ^= 1;
    files.extend(damaged.drain(1..));
    let commit = plant::session_at(&store, &of, two.body().ended().seconds(), &files);
    let mut store = fixture.store();
    let read = store.read_session(&of).unwrap().unwrap();
    assert_eq!(read.commit(), &commit);
    let text = store.read_transcript(&read, two.snapshot_id()).unwrap();
    assert_eq!(text.as_deref(), Some(TEXT));
    let error = store.read_transcript(&read, one.snapshot_id()).unwrap_err();
    let (path, fault) = error.in_session(&commit).unwrap();
    let expected = format!("snapshots/{}/transcript", one.snapshot_id().as_str());
    assert_eq!(path, Some(expected));
    let words = "the transcript has another hash than its manifest says";
    assert_eq!(fault.to_string(), words);
    let other = manifest(&of, 3, TEXT);
    assert_eq!(store.read_transcript(&read, other.snapshot_id()), Ok(None));
    let limits = Limits {
        transcript_bytes: TEXT.len() as u64 - 1,
        ..Limits::default()
    };
    let mut store = fixture.store_with(limits);
    assert!(store.read_transcript(&read, two.snapshot_id()).is_err());
}

/// The refs that are in the way, by name.
fn in_the_way(fixture: &mut Fixture) -> Vec<(String, Holds)> {
    let strangers = fixture.store().strangers().unwrap().into_iter();
    let strangers = strangers.filter(|stranger| stranger.is_in_the_way);
    let name = |name: Vec<u8>| String::from_utf8(name).unwrap();
    strangers
        .map(|stranger| (name(stranger.name), stranger.holds))
        .collect()
}

fn delete(fixture: &Fixture, name: &str, id: &str) {
    fixture.git(&["update-ref", "--no-deref", "-d", name, id]);
}

// REQ-INST-006, DECISIONS D101: only a ref that keeps Git from making one of the register is in the way, and with the command
// that a person is given for it a write gets through.
#[test]
fn the_refs_in_the_way_are_those_below_or_above_a_ref_of_the_register() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let own = session_ref(session(1).id().as_str()).unwrap();
    let blob = plant::object(&store, "blob", b"x");
    let holds = Holds::Object(CommitId::new(&blob).unwrap());
    let harmless = [
        "refs/register/ledgers",
        "refs/register/other/ledger/x",
        "refs/register/sessions/xyz",
        "refs/register/sessions/EF",
        "refs/register/sessions/ab/x/y",
        "refs/register/tmp/a/b",
        "refs/register/remotes/origin/ledgers",
        "refs/register/remotes/origin/sessions/xyz",
        "refs/register/remotes/origin/x/ledger/y",
        "refs/register/remotes/-x/ledger/y",
        "refs/registers",
        "refs/other/main",
    ];
    for name in harmless {
        plant::point(&store, name, &blob);
    }
    let before = fixture.refs();
    assert_eq!(in_the_way(&mut fixture), []);
    let strangers = fixture.store().strangers().unwrap();
    let mut names: Vec<&[u8]> = harmless.map(str::as_bytes).to_vec();
    names.sort_unstable();
    let found: Vec<&[u8]> = strangers.iter().map(|one| &*one.name).collect();
    assert_eq!(found, names);
    let temporary = strangers.iter().filter(|one| one.is_temporary);
    assert_eq!(temporary.count(), 1);

    let (of, text) = (session(1), redacted("text"));
    let mut plan = adding(None, vec![link(1, 1, 0)]);
    plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
        .unwrap();
    let below = format!("{own}/x");
    let shard = own.rsplit_once('/').unwrap().0;
    for name in [
        "refs/register/ledger/x",
        "refs/register/ledger/x/y",
        shard,
        &below,
    ] {
        plant::point(&store, name, &blob);
        let expected = [(name.to_string(), holds.clone())];
        assert_eq!(in_the_way(&mut fixture), expected);
        assert!(fixture.apply(&plan).is_err(), "{name}");
        delete(&fixture, name, &blob);
        assert_eq!(fixture.refs(), before);
        assert_eq!(in_the_way(&mut fixture), []);
    }
    moves(fixture.apply(&plan));
    // The same below the name of each remote, where the copies of its refs are (DECISIONS D101, point 2).
    let of_remote = |name: &str| name.replace("refs/register", "refs/register/remotes/origin");
    let kept = [LEDGER_REF, &own].map(of_remote);
    let kept_shard = of_remote(shard);
    for name in [
        "refs/register/remotes",
        "refs/register/remotes/origin",
        "refs/register/remotes/origin/ledger/x",
        "refs/register/remotes/origin/sessions",
        &kept_shard,
        &format!("{}/x", kept[1]),
    ] {
        fixture = Fixture::new("sha1");
        let store = fixture.layout.store();
        plant::object(&store, "blob", b"x");
        plant::point(&store, name, &blob);
        let expected = [(name.to_string(), holds.clone())];
        assert_eq!(in_the_way(&mut fixture), expected);
        let is_made = |name: &str| {
            let git = Command::new("git")
                .envs([crate::support::ceiling()])
                .args(["-C", &store, "update-ref", name, &blob])
                .output();
            git.unwrap().status.success()
        };
        let blocked = kept.iter().filter(|kept| !is_made(kept)).count();
        assert!(blocked > 0, "{name}");
        fixture.git(&["update-ref", "--no-deref", "-d", name, &blob]);
        assert!(kept.iter().all(|kept| is_made(kept)), "{name}");
        assert_eq!(in_the_way(&mut fixture), []);
        let strangers = fixture.store().strangers().unwrap();
        assert!(strangers.len() == 2 && strangers.iter().all(|one| one.is_copy));
    }
    for name in [
        "refs/register",
        "refs/register/sessions",
        "refs/register/tmp",
    ] {
        let mut fixture = Fixture::new("sha1");
        let store = fixture.layout.store();
        let blob = plant::object(&store, "blob", b"x");
        plant::point(&store, name, &blob);
        let expected = [(name.to_string(), holds.clone())];
        assert_eq!(in_the_way(&mut fixture), expected);
        assert!(fixture.apply(&plan).is_err(), "{name}");
        delete(&fixture, name, &blob);
        assert_eq!(fixture.refs(), "");
        moves(fixture.apply(&plan));
    }
}

// REQ-INST-006, DECISIONS D101: what Git lists no ref for: a file without an object ID, one with a name that Git does not take,
// and one that stands for a ref that is not there, which matters only in the way. The ledger and the sessions are told of elsewhere.
#[test]
fn a_ref_that_git_does_not_list_is_found() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let head = grow(&fixture, 1).pop().unwrap();
    let own = session_ref(session(1).id().as_str()).unwrap();
    fs::create_dir_all(format!("{store}/{}", own.rsplit_once('/').unwrap().0)).unwrap();
    for name in ["refs/register/sessions/cd", "refs/register/other", &own] {
        fs::write(format!("{store}/{name}"), "garbage\n").unwrap();
    }
    // One of ours is what a killed writer left.
    fs::create_dir_all(format!("{store}/refs/register/tmp/1-2-3")).unwrap();
    fs::write(format!("{store}/refs/register/tmp/1-2-3/ledger"), "").unwrap();
    // This one has no file.
    plant::point_packed(&store, b"refs/heads/\xff..b", head.as_str());
    fs::write(
        format!("{store}/refs/heads/a b"),
        format!("{}\n", head.as_str()),
    )
    .unwrap();
    for name in ["refs/register/sessions/ef", "refs/register/another"] {
        fs::write(format!("{store}/{name}"), "ref: refs/heads/nowhere\n").unwrap();
    }
    let strangers = fixture.store().strangers().unwrap();
    let found: Vec<(&str, &Holds, bool)> = strangers
        .iter()
        .map(|one| {
            let name = std::str::from_utf8(&one.name).unwrap_or("no text");
            assert_eq!(one.has_file, name != "no text");
            (name, &one.holds, one.is_in_the_way)
        })
        .collect();
    let expected = [
        ("refs/heads/a b", &Holds::BadName, false),
        ("no text", &Holds::BadName, false),
        ("refs/register/other", &Holds::Nothing, false),
        ("refs/register/sessions/cd", &Holds::Nothing, true),
        ("refs/register/sessions/ef", &Holds::Nowhere, true),
    ];
    assert_eq!(found, expected);
    let unread = fixture.store().unreadable(&mut BTreeSet::new()).unwrap();
    assert!(unread.has_broken_ref);
    let heads = fixture.store().heads().unwrap();
    assert_eq!(heads.ledger, Ok(Some(head)));
    assert_eq!(heads.broken, [session(1).id().clone()]);
}

// REQ-NFR-008: a ref that has a name which Git does not take, below that of the ledger or beside it, is no damage to the ledger.
#[test]
fn a_name_with_a_space_is_not_taken_for_its_last_word() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    fs::create_dir_all(format!("{store}/refs/register")).unwrap();
    for name in ["refs/register/ledger x", "refs/register/a refs/register"] {
        let file = format!("{store}/{name}");
        fs::create_dir_all(file.rsplit_once('/').unwrap().0).unwrap();
        fs::write(file, "garbage\n").unwrap();
    }
    assert_eq!(fixture.store().ledger_head(), Ok(None));
    let unread = fixture.store().unreadable(&mut BTreeSet::new()).unwrap();
    assert!(unread.has_broken_ref);
}

// REQ-INST-006, DECISIONS D101: the command for a symbolic ref in the way takes it away, and not what it stands for. A `HEAD` that
// names an object by itself keeps that as a ref does.
#[test]
fn a_symbolic_ref_in_the_way_goes_without_the_ref_that_it_stands_for() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let blob = plant::object(&store, "blob", b"x");
    plant::point(&store, "refs/other/main", &blob);
    let name = "refs/register/ledger/x";
    fixture.git(&["symbolic-ref", name, "refs/other/main"]);
    let id = CommitId::new(&blob).unwrap();
    let expected = [(name.to_string(), Holds::Object(id.clone()))];
    assert_eq!(in_the_way(&mut fixture), expected);
    delete(&fixture, name, &blob);
    assert_eq!(fixture.refs(), format!("refs/other/main {blob}\n"));

    fs::write(format!("{store}/HEAD"), format!("{blob}\n")).unwrap();
    let strangers = fixture.store().strangers().unwrap();
    assert_eq!(strangers.len(), 2);
    assert_eq!(strangers[0].name, b"HEAD");
    assert_eq!(strangers[0].holds, Holds::Object(id));
}

// REQ-INST-006, DECISIONS D30: packing keeps what nothing reaches, does nothing the second time, and needs the lock.
#[test]
fn a_store_is_packed_once_and_loses_nothing() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        assert_eq!(fixture.store().pack(Locked::Held), Ok(Packed::Before));
        grow(&fixture, 2);
        let lonely = plant::object(&fixture.layout.store(), "blob", b"of nobody");
        let all = |fixture: &Fixture| {
            let printed = fixture.git(&["cat-file", "--batch-all-objects", "--batch-check"]);
            assert!(printed.contains(&lonely));
            printed
        };
        let before = (all(&fixture), fixture.refs());
        let loose = before.0.lines().count() as u64;
        let busy = fixture.store().pack(Locked::Busy);
        assert!(busy.is_err(), "{busy:?}");
        let packed = Packed::Now { loose, packs: 0 };
        assert_eq!(fixture.store().pack(Locked::Held), Ok(packed));
        assert_eq!((all(&fixture), fixture.refs()), before);
        // One pack, and one of what nothing reaches.
        assert_eq!(
            fixture.store().pack(Locked::Unsupported),
            Ok(Packed::Before)
        );
        // One new object is enough for another time.
        plant::object(&fixture.layout.store(), "blob", b"new");
        let packed = Packed::Now { loose: 1, packs: 1 };
        assert_eq!(fixture.store().pack(Locked::Held), Ok(packed));
        assert_eq!(fixture.store().pack(Locked::Held), Ok(Packed::Before));
    }
}

// REQ-STORE-007, DECISIONS D72, D102: our own packing gives its values on the command line, whatever the store's `config` says. With
// locks what nothing reaches goes when it is two weeks old. Without them it stays, because a writer that nobody sees can have found
// it and not written it again.
// model: Store.RefsNameWhatIsThere
#[test]
fn only_with_locks_what_is_old_is_dropped() {
    for git in crate::reader::gits() {
        for lock in [Locked::Unsupported, Locked::Held] {
            let mut site = crate::reader::Noted::new("sha1", &git);
            let mut own = site.host();
            let fixture = &mut site.fixture;
            grow(fixture, 1);
            let store = fixture.layout.store();
            let lonely = plant::object(&store, "blob", b"of nobody");
            let path = format!("{store}/objects/{}/{}", &lonely[..2], &lonely[2..]);
            let weeks = std::time::Duration::from_secs(15 * 86_400);
            let file = fs::File::open(path).unwrap();
            file.set_modified(std::time::SystemTime::now() - weeks)
                .unwrap();
            assert!(!fs::exists(format!("{store}/packed-refs")).unwrap());
            let refs = fixture.refs();

            let mut packing = Store::new(&mut own, &fixture.layout, Limits::default());
            assert!(matches!(packing.pack(lock), Ok(Packed::Now { .. })));
            let all = fixture.git(&["cat-file", "--batch-all-objects", "--batch-check"]);
            assert_eq!(
                all.contains(&lonely),
                lock == Locked::Unsupported,
                "{git:?}"
            );
            assert_eq!(fixture.refs(), refs);
            assert!(fs::exists(format!("{store}/packed-refs")).unwrap());
        }
    }
}

// REQ-INST-006: a pack that somebody keeps is no reason to pack again.
#[test]
fn a_pack_that_somebody_keeps_is_not_counted() {
    let mut fixture = Fixture::new("sha1");
    grow(&fixture, 1);
    assert!(matches!(
        fixture.store().pack(Locked::Held),
        Ok(Packed::Now { .. })
    ));
    let packs = format!("{}/objects/pack", fixture.layout.store());
    let names = fs::read_dir(&packs).unwrap();
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let pack = names.into_iter().find(|name| name.ends_with(".pack"));
    let keep = format!("{packs}/{}", pack.unwrap().replace(".pack", ".keep"));
    fs::write(keep, "of somebody").unwrap();
    grow(&fixture, 3);
    let packed = fixture.store().pack(Locked::Held).unwrap();
    assert!(matches!(packed, Packed::Now { packs: 0, .. }), "{packed:?}");
    assert_eq!(fixture.store().pack(Locked::Held), Ok(Packed::Before));
}

// REQ-STORE-007: Git is not started while a pack has no index, of any age, because an older one deletes it then. `tidy` gives it the
// index before.
#[test]
fn nothing_is_packed_beside_a_pack_without_an_index() {
    let fixture = Fixture::new("sha1");
    grow(&fixture, 2);
    let path = "objects/pack/pack-7.pack";
    let odd = format!("{}/{path}", fixture.layout.store());
    std::fs::create_dir_all(format!("{}/objects/pack", fixture.layout.store())).unwrap();
    std::fs::write(&odd, "PACK").unwrap();
    let now = register_host::Host::now(&host(&fixture.code));
    for hours in [0, 1000] {
        let mut watched = Watched::new(host(&fixture.code));
        watched.time = Some(now + hours * 3_600_000_000_000);
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let path = path.to_string();
        assert_eq!(
            store.pack(Locked::Held),
            Err(StoreError::PackWithoutIndex { path })
        );
        assert!(!watched.log.iter().any(|call| call.contains(" gc ")));
        assert!(std::fs::exists(&odd).unwrap());
    }
}

// REQ-INST-006: two packs of what nothing reaches become one. A store without the directory of the packs has none, and one
// whose directory cannot be listed is not said to be packed.
#[test]
fn the_packs_are_counted_or_that_fails() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    grow(&fixture, 1);
    plant::object(&store, "blob", b"of nobody");
    fixture.store().pack(Locked::Held).unwrap();
    let packs = format!("{store}/objects/pack");
    let names = fs::read_dir(&packs).unwrap();
    let names: Vec<String> = names
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let cruft = names
        .iter()
        .find_map(|name| name.strip_suffix(".mtimes"))
        .unwrap();
    for name in names.iter().filter(|name| name.starts_with(cruft)) {
        let other = name.replace(cruft, &format!("pack-{}", "ab".repeat(20)));
        fs::copy(format!("{packs}/{name}"), format!("{packs}/{other}")).unwrap();
    }
    let packed = Packed::Now { loose: 0, packs: 1 };
    assert_eq!(fixture.store().pack(Locked::Held), Ok(packed));
    assert_eq!(fixture.store().pack(Locked::Held), Ok(Packed::Before));

    let mut watched = Watched::new(host(&fixture.code));
    watched.denied = Some(packs);
    let mut denied = Store::new(&mut watched, &fixture.layout, Limits::default());
    assert!(matches!(
        denied.pack(Locked::Held),
        Err(StoreError::Host(_))
    ));

    let mut fixture = Fixture::new("sha1");
    fs::remove_dir(format!("{}/objects/pack", fixture.layout.store())).unwrap();
    assert_eq!(fixture.store().pack(Locked::Held), Ok(Packed::Before));
}

// REQ-INST-006: an answer about the number of objects that Git would not give.
#[test]
fn a_count_that_git_would_not_give_is_an_error() {
    let fixture = Fixture::new("sha1");
    for printed in ["", "count: x\n", "size: 0\n"] {
        let mut watched = Watched::new(host(&fixture.code));
        let output = Output {
            status: 0,
            stdout: printed.into(),
            stderr: Vec::new(),
        };
        watched.answer = Some(("count-objects", output));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let expected = StoreError::Unexpected {
            operation: "count-objects",
        };
        assert_eq!(store.pack(Locked::Held), Err(expected));
    }
}

// REQ-LEDGER-003: an answer without the content that was asked for, from a Git that says all is well, is no damage of the store.
#[test]
fn an_answer_without_the_content_is_an_error() {
    let fixture = Fixture::new("sha1");
    let head = grow(&fixture, 1).remove(0);
    let mut watched = Watched::new(host(&fixture.code));
    let output = Output {
        status: 0,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    watched.answer = Some(("--batch", output));
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    let error = store.check_ledger(&head, None).unwrap_err();
    assert!(matches!(error, StoreError::Unexpected { .. }), "{error:?}");
}

// REQ-LEDGER-003: Git leaves out a ref that holds no object ID, and so does nobody who checks the store.
#[test]
fn a_session_whose_ref_holds_nothing_is_a_problem() {
    let mut fixture = Fixture::new("sha1");
    let all = sessions(&fixture, 2);
    let name = session_ref(all[0].0.as_str()).unwrap();
    fs::write(format!("{}/{name}", fixture.layout.store()), "nonsense\n").unwrap();
    let mut store = fixture.store();
    let heads = store.heads().unwrap();
    assert_eq!(heads.sessions.keys().collect::<Vec<_>>(), [&all[1].0]);
    assert_eq!(heads.broken, [all[0].0.clone()]);
    let structure = Structure::without_ledger();
    let mut contents = Contents::new(&structure);
    store.check_sessions(&heads, &mut contents).unwrap();
    let mut problems = contents.problems().first().iter();
    assert!(problems.any(|one| one.name == name && one.fault == Fault::Lost(Lost::Ref)));
}

// REQ-LEDGER-003: a writer that moves the ledger while the refs are read. What is read fits together: the ledger has the
// entry of every session.
#[test]
fn the_refs_that_are_read_fit_together() {
    let mut fixture = Fixture::new("sha1");
    let commits = grow(&fixture, 2);
    let store = fixture.layout.store();
    plant::point(&store, LEDGER_REF, commits[0].as_str());
    let mut watched = Watched::new(host(&fixture.code));
    let (to, at) = (commits[1].as_str().to_string(), store.clone());
    let pattern = "refs/register/sessions";
    let moves = move || plant::point(&at, LEDGER_REF, &to);
    watched.before = Some((pattern, Box::new(moves)));
    let mut reader = Store::new(&mut watched, &fixture.layout, Limits::default());
    let heads = reader.heads().unwrap();
    assert_eq!(heads.ledger, Ok(Some(commits[1].clone())));
    wait_until("the ledger", || {
        fixture.head().as_ref() == Some(&commits[1])
    });
    assert_eq!(Structure::without_ledger().problems().count(), 0);
}

// REQ-LEDGER-003, REQ-NFR-005, ARCHITECTURE section 5.8: since an earlier commit, what is new is judged as in a full check, and
// of the rest nothing is read but the directories that something was added to, and the entries of a session that has a new one.
#[test]
fn since_an_earlier_commit_only_what_is_new_is_read() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let (one, two) = (
            manifest(&session(1), 1, TEXT),
            manifest(&session(2), 2, TEXT),
        );
        let later = manifest(&session(1), 3, TEXT);
        let mut files = vec![ledger_format(), of(1), of(2), of(3)];
        files.extend([&one, &two].map(|one| file(entry(one).path(), entry(one).encode())));
        let before = plant::commit(&store, &files);
        let beside = link(1, 2, 0);
        files.extend([
            of(9),
            // Beside a record from before, in the same directory.
            file(beside.path(), beside.encode()),
            file(entry(&later).path(), entry(&later).encode()),
            file("links/readme", "x"),
            file("Strange/a", "x"),
        ]);
        let head = plant::commit_at(&store, 2, "records\n", Some(&before), &files);

        let mut watched = Watched::new(host(&fixture.code));
        let mut reader = Store::new(&mut watched, &fixture.layout, Limits::default());
        let report = reader.check_ledger(&head, Some(&before)).unwrap();
        assert!(report.is_since());
        assert_eq!(report.records(), 4);
        let shape = "a ledger has nothing at such a path".to_string();
        let mut found = told(&report);
        found.sort();
        let expected = ["Strange", "links/readme"].map(|name| (name.to_string(), shape.clone()));
        assert_eq!(found, expected);
        let read = watched.asked("--batch");
        let id = |path: &str| fixture.git(&["rev-parse", &format!("{}:{path}", head.as_str())]);
        let is_read = |path: &str| read.contains(&id(path).trim().to_string());
        for record in [&link(9, 1, 0), &beside, &entry(&later), &entry(&one)] {
            assert!(is_read(record.path()), "{}", record.path());
        }
        for record in [&link(1, 1, 0), &link(2, 1, 0), &link(3, 1, 0), &entry(&two)] {
            assert!(!is_read(record.path()), "{}", record.path());
        }
        let own = link(2, 1, 0);
        let directory = own.path().rsplit_once('/').unwrap().0;
        assert!(!is_read(directory) && is_read("links"));

        // Everything, and nothing.
        let full = fixture.store().check_ledger(&head, None).unwrap();
        assert!(!full.is_since());
        assert_eq!(full.records(), 9);
        let mut all = told(&full);
        all.sort();
        assert_eq!(all, expected);
        let same = fixture.store().check_ledger(&head, Some(&head)).unwrap();
        assert_eq!((same.records(), same.outcome()), (0, Outcome::Pass));
        assert!(same.is_since() && !same.has_entries());
    }
}

// REQ-LEDGER-003: a file that is another one now, a mode that is another one, a file in the place of a directory, and a name
// that is there twice are new, also when half of it was there before.
#[test]
fn what_took_the_place_of_something_is_new() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let before = grow(&fixture, 2).pop().unwrap();
    let id = |path: &str| {
        let id = fixture.git(&["rev-parse", &format!("{}:{path}", before.as_str())]);
        id.trim().to_string()
    };
    let (own, other) = (link(1, 1, 0), link(2, 1, 0));
    let parts: Vec<&str> = own.path().split('/').collect();
    let [links, fan, commit, name] = parts[..] else {
        panic!("{}", own.path())
    };
    let (top_format, links_id) = (id("format"), id(links));
    let (fan_id, commit_id) = (
        id(&format!("links/{fan}")),
        id(&format!("links/{fan}/{commit}")),
    );
    let (blob, foreign) = (id(own.path()), id(other.path()));
    let empty = plant::object(&store, "tree", b"");
    let mut check = |entries: &[(&str, &str, &str)], levels: &[&str]| {
        let named = |(mode, name, id)| (mode, String::from(name), id);
        let mut tree = plant::tree(&store, entries.iter().copied().map(named));
        for (at, level) in levels.iter().enumerate().rev() {
            let format = ("100644", "format".to_string(), top_format.as_str());
            let level = ("40000", level.to_string(), tree.as_str());
            let entries = [(at == 0).then_some(format), Some(level)];
            tree = plant::tree(&store, entries.into_iter().flatten());
        }
        let head = with_tree(&fixture, &before, &tree);
        let report = fixture.store().check_ledger(&head, Some(&before)).unwrap();
        told(&report)
    };
    let path = own.path().to_string();
    let twice = "the tree has this path more than once";
    let levels = [links, fan, commit];
    for (entries, levels, name, words) in [
        (
            vec![("100644", name, &*foreign)],
            &levels[..],
            &*path,
            "the record belongs at another path",
        ),
        (
            vec![("100755", name, &*blob)],
            &levels,
            &path,
            "not a regular file with mode 100644",
        ),
        (
            vec![("40000", name, &*empty)],
            &levels,
            &path,
            "not a regular file with mode 100644",
        ),
        (
            vec![("100644", commit, &*blob)],
            &levels[..2],
            &format!("links/{fan}/{commit}"),
            "a ledger has nothing at such a path",
        ),
        (
            vec![("100644", name, &*blob), ("100644", name, &*blob)],
            &levels,
            &path,
            twice,
        ),
        (
            vec![("100644", name, &*blob), ("100644", name, &*foreign)],
            &levels,
            &path,
            twice,
        ),
        (
            vec![
                ("40000", commit, &*commit_id),
                ("40000", commit, &*commit_id),
            ],
            &levels[..2],
            &format!("links/{fan}/{commit}"),
            twice,
        ),
        (
            vec![("40000", fan, &*fan_id), ("40000", fan, &*empty)],
            &levels[..1],
            &format!("links/{fan}"),
            twice,
        ),
    ] {
        let found = check(&entries, levels);
        assert_eq!(
            found,
            [(name.to_string(), words.to_string())],
            "{entries:?}"
        );
    }
    // An unchanged tree, but for the file `format`.
    let found = check(&[("40000", links, &links_id)], &[]);
    assert_eq!(
        found,
        [("format".to_string(), "this file is missing".to_string())]
    );
}

// REQ-LEDGER-003, REQ-NFR-007: parts of the earlier ledger that cannot be read hide nothing of the new one. Without its tree
// there is nothing to compare with, and the check is a full one.
#[test]
fn an_earlier_ledger_that_is_damaged_makes_the_check_larger() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let commits = grow(&fixture, 3);
    let (before, head) = (&commits[1], &commits[2]);
    let id = |name: &str| {
        let id = fixture.git(&["rev-parse", &format!("{}{name}", before.as_str())]);
        id.trim().to_string()
    };
    let (links, tree) = (id(":links"), id("^{tree}"));
    let mut check = || fixture.store().check_ledger(head, Some(before)).unwrap();
    assert_eq!(check().records(), 1);
    for (id, records, is_since) in [(links, 3, true), (tree, 3, false)] {
        fs::remove_file(format!("{store}/objects/{}/{}", &id[..2], &id[2..])).unwrap();
        let report = check();
        assert_eq!((report.records(), report.is_since()), (records, is_since));
        assert_eq!(report.outcome(), Outcome::Pass);
    }
}

// REQ-NFR-008: an earlier directory counts for how much is read at once.
#[test]
fn two_large_directories_are_read_with_the_earlier_ones_in_parts() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let blob = plant::object(&store, "blob", b"x");
    plant::pack(&store, &blob);
    let tree = |count: u64| {
        let one = |number: u64| ("100644", format!("{number:064x}"), blob.as_str());
        plant::tree(&store, (0..count).map(one))
    };
    // About 5.5 MB each.
    let (old, new) = (tree(60_000), tree(60_001));
    let head = |tree: &str| {
        let keys = [1, 2].map(|number: u64| format!("ab{number:038x}"));
        let entries = keys.map(|key| ("40000", key, tree));
        let fan = plant::tree(&store, entries);
        let links = plant::tree(&store, [("40000", "ab".to_string(), fan.as_str())]);
        let top = plant::tree(&store, [("40000", "links".to_string(), links.as_str())]);
        CommitId::new(fixture.git(&["commit-tree", "-m", "x", &top]).trim()).unwrap()
    };
    let (before, head) = (head(&old), head(&new));
    let mut watched = Watched::new(host(&fixture.code));
    let mut reader = Store::new(&mut watched, &fixture.layout, Limits::default());
    let report = reader.check_ledger(&head, Some(&before)).unwrap();
    assert_eq!(report.records(), 2);
    let pairs = format!("{old}\n{new}\n");
    let reads = watched
        .git
        .iter()
        .filter(|(args, input)| args[1] == "--batch" && *input == pairs.as_bytes());
    assert_eq!(reads.count(), 2, "one pair at a time");
    drop(fixture.head());
}

// REQ-LEDGER-003, REQ-NFR-008: a transcript of the most bytes that an answer of Git can have is read. Git says here that a
// small one is that large.
#[test]
fn a_transcript_at_the_limit_is_read() {
    let fixture = Fixture::new("sha1");
    let largest = MAX_OUTPUT_BYTES - 1024;
    let manifest = manifest_of(&session(1), 1, largest, &hex_digest(TEXT));
    session_commit(&fixture.layout.store(), &manifest, TEXT);
    let name = session_ref(session(1).id().as_str()).unwrap();
    let path = format!(
        "{name}:snapshots/{}/transcript",
        manifest.snapshot_id().as_str()
    );
    let id = fixture.git(&["rev-parse", &path]).trim().to_string();
    for (size, is_read) in [(largest, true), (largest + 1, false)] {
        let mut watched = Watched::new(host(&fixture.code));
        watched.size = Some((id.clone(), size));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let heads = store.heads().unwrap();
        let structure = Structure::new();
        // What Git gives then is not what it announced.
        let _ = store.check_sessions(&heads, &mut Contents::new(&structure));
        assert_eq!(watched.asked("--batch").contains(&id), is_read, "{size}");
    }
}

// REQ-LEDGER-003, REQ-NFR-005: without a new entry no session is opened, and with one only that session, and only the
// transcript that the entry names.
#[test]
fn only_the_sessions_of_new_entries_are_opened() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let (one, two) = (
        manifest(&session(1), 1, b"one\n"),
        manifest(&session(1), 2, b"two\n"),
    );
    let other = manifest(&session(2), 1, b"other\n");
    let mut files = session_files(&one, b"one\n");
    files.extend(session_files(&two, b"two\n").into_iter().skip(1));
    let commit = plant::session_at(&store, &session(1), at(2).seconds(), &files);
    session_commit(&store, &other, b"other\n");
    let mut files = vec![ledger_format()];
    files.extend([&one, &other].map(|one| file(entry(one).path(), entry(one).encode())));
    let before = plant::commit(&store, &files);
    files.push(file(entry(&two).path(), entry(&two).encode()));
    let head = plant::commit_at(&store, 2, "records\n", Some(&before), &files);
    plant::point(&store, LEDGER_REF, head.as_str());
    let blobs =
        [b"one\n".as_slice(), b"two\n", b"other\n"].map(|text| plant::object(&store, "blob", text));
    for (since, expected) in [
        (Some(&head), [false, false, false]),
        (Some(&before), [false, true, false]),
        (None, [true, true, true]),
    ] {
        let mut watched = Watched::new(host(&fixture.code));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let heads = store.heads().unwrap();
        let structure = store.check_ledger(&head, since).unwrap();
        let mut report = Contents::new(&structure);
        store.check_sessions(&heads, &mut report).unwrap();
        assert_eq!(report.problems().first(), []);
        let read = watched.asked("--batch");
        assert_eq!(blobs.each_ref().map(|blob| read.contains(blob)), expected);
        assert_eq!(
            read.contains(&commit.as_str().to_string()),
            since != Some(&head)
        );
    }
}

// REQ-NFR-008: directories of 16 MiB together are read at once, and one of 16 MiB is read. Git says here that a small one is
// that large.
#[test]
fn directories_at_the_limit_are_read_at_once() {
    const AT_ONCE: u64 = 16 * 1024 * 1024;
    let fixture = Fixture::new("sha1");
    let head = grow(&fixture, 2).pop().unwrap();
    let id = |path: &str| {
        let id = fixture.git(&["rev-parse", &format!("{}:{path}", head.as_str())]);
        id.trim().to_string()
    };
    let commits = [link(1, 1, 0), link(2, 1, 0)]
        .map(|link| link.path().rsplit_once('/').unwrap().0.to_string());
    let trees = commits.map(|path| id(&path));
    assert_ne!(trees[0], trees[1]);
    let of_second = fixture.git(&["cat-file", "-s", &trees[1]]);
    let of_second: u64 = of_second.trim().parse().unwrap();
    // Whether the first is read, and whether the second is read with it.
    for (size, is_read, is_with_it) in [
        (AT_ONCE - of_second, true, true),
        (AT_ONCE - of_second + 1, true, false),
        (AT_ONCE, true, false),
        (AT_ONCE + 1, false, false),
    ] {
        let mut watched = Watched::new(host(&fixture.code));
        watched.size = Some((trees[0].clone(), size));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        // What Git gives then is not what it announced.
        let _ = store.check_ledger(&head, None);
        let reads = watched.git.iter().filter(|(args, _)| args[1] == "--batch");
        let reads = reads.map(|(_, input)| String::from_utf8(input.clone()).unwrap());
        let read = reads.into_iter().find(|input| input.contains(&trees[0]));
        assert_eq!(read.is_some(), is_read, "{size}");
        let is_with = read.is_some_and(|input| input.contains(&trees[1]));
        assert_eq!(is_with, is_with_it, "{size}");
    }
}

// REQ-NFR-008: an earlier directory of more than 16 MiB is not read, and what is in the new one counts as new.
#[test]
fn an_earlier_directory_over_the_limit_is_not_read() {
    const AT_ONCE: u64 = 16 * 1024 * 1024;
    let fixture = Fixture::new("sha1");
    let commits = grow(&fixture, 2);
    let earlier = fixture.git(&["rev-parse", &format!("{}:links", commits[0].as_str())]);
    let earlier = earlier.trim().to_string();
    for (size, is_read) in [(AT_ONCE, true), (AT_ONCE + 1, false)] {
        let mut watched = Watched::new(host(&fixture.code));
        watched.size = Some((earlier.clone(), size));
        let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
        let report = store.check_ledger(&commits[1], Some(&commits[0]));
        if !is_read {
            let report = report.unwrap();
            assert_eq!((report.records(), report.is_since()), (2, true));
        }
        assert_eq!(watched.asked("--batch").contains(&earlier), is_read);
    }
}
