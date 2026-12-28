//! What the store has beside what the refs of the register reach, and what keeps it (ARCHITECTURE section 5.6).

use std::fs;

use register_core::ids::CommitId;
use register_host::{HostError, Limits, Locked, Store, StoreError, Unreached};
use register_kernel::names::{LEDGER_REF, remote_ledger_ref, remote_session_ref, session_ref};

use crate::make::{adding, link, session};
use crate::plant::{self, File, file, git_with};
use crate::reader::{Noted, gits};
use crate::watched::{Fault, Watched};
use crate::{FORMATS, moves};

/// The ID of what a commit has at a path, or its tree when that is empty.
fn within(store: &str, commit: &CommitId, path: &str) -> String {
    let name = format!("{}^{{tree}}", commit.as_str());
    let name = match path {
        "" => name,
        path => format!("{}:{path}", commit.as_str()),
    };
    git_with(store, &["rev-parse", &name], b"")
        .trim()
        .to_string()
}

/// A store with a ledger of four commits, one of them a merge, and three sessions: an own one, one that is kept of a remote,
/// and one that a killed writer left.
struct Planted {
    store: String,
    /// The first commit of the ledger. A later one does not have all of its directories any more.
    first: CommitId,
    merge: CommitId,
    head: CommitId,
    sessions: [CommitId; 3],
}

fn planted(store: String) -> Planted {
    let commit = |files: &[File], parents: &[&CommitId]| {
        let made = plant::commit(&store, files);
        let tree = within(&store, &made, "");
        let mut args = vec!["-c", "user.name=t", "-c", "user.email=t@example.com"];
        args.extend(["commit-tree", "-m", "ledger", &tree]);
        for parent in parents {
            args.extend(["-p", parent.as_str()]);
        }
        CommitId::new(git_with(&store, &args, b"").trim()).unwrap()
    };
    let first = commit(&[file("a/x/1", "one"), file("a/x/2", "two")], &[]);
    let other = commit(&[file("b/y/1", "three")], &[]);
    let merge = commit(
        &[
            file("a/x/1", "one"),
            file("a/x/2", "two"),
            file("b/y/1", "three"),
            file("b/y/2", "four"),
        ],
        &[&first, &other],
    );
    // It still has a directory that no commit but the merge made.
    let head = commit(
        &[
            file("b/y/1", "three"),
            file("b/y/2", "four"),
            file("c", "one"),
        ],
        &[&merge],
    );
    let of_session = |text: &str| {
        commit(
            &[file("m/1", text), file("t/1", format!("words of {text}"))],
            &[],
        )
    };
    let sessions = ["own", "kept", "draft"].map(of_session);
    let id = |number: u64| session(number).id().as_str().to_string();
    for (name, commit) in [
        (LEDGER_REF.to_string(), &head),
        (remote_ledger_ref("origin").unwrap(), &merge),
        (session_ref(&id(1)).unwrap(), &sessions[0]),
        (remote_session_ref("origin", &id(2)).unwrap(), &sessions[1]),
        (
            format!("refs/register/tmp/9999999999999999999-2-3/{}", id(3)),
            &sessions[2],
        ),
    ] {
        plant::point(&store, &name, commit.as_str());
    }
    Planted {
        store,
        first,
        merge,
        head,
        sessions,
    }
}

// REQ-PRIV-002: a ref of somebody else, on every kind of object. What a ref of the register leads to is no object of its own,
// also when only an old commit of the ledger, or a merge, has it. With both versions of Git and both kinds of names.
#[test]
fn a_ref_of_somebody_else_holds_what_no_ref_of_ours_reaches() {
    for git in gits() {
        for format in FORMATS {
            let site = Noted::new(format, &git);
            let planted = planted(site.store());
            let store = &planted.store;
            // A ledger that somebody signed, and a program that has something to say about each signature.
            let signed = git_with(store, &["cat-file", "commit", planted.head.as_str()], b"");
            let signature =
                "gpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----\n\n";
            let signed = signed.replacen("\n\n", &format!("\n{signature}"), 1);
            let signed = plant::object(store, "commit", format!("{signed}\n").as_bytes());
            plant::point(store, &remote_ledger_ref("signed").unwrap(), &signed);
            let program = format!("{store}/says");
            std::fs::write(&program, "#!/bin/sh\n: > \"$0.ran\"\n").unwrap();
            let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&program, runs).unwrap();
            // Settings of a person change nothing.
            for (name, value) in [
                ("log.showRoot", "false"),
                ("diff.renames", "copies"),
                ("log.showSignature", "true"),
                ("gpg.program", &program),
            ] {
                git_with(store, &["config", name, value], b"");
            }
            let gone = plant::commit(store, &[file("m/9", "gone"), file("t/9", "words of gone")]);
            let another =
                plant::commit_at(store, 9, "x", Some(&planted.head), &[file("a/x/1", "one")]);
            let same_tree = plant::commit_at(
                store,
                9,
                "x",
                None,
                &[file("m/1", "own"), file("t/1", "words of own")],
            );
            let tag = format!(
                "object {}\ntype commit\ntag v\ntagger t <t@e> 1 +0000\n\nx\n",
                planted.head.as_str()
            );
            let tag = plant::object(store, "tag", tag.as_bytes());
            let at = |commit: &CommitId, path: &str| within(store, commit, path);
            let id = |commit: &CommitId| commit.as_str().to_string();
            let first = &planted.first;
            let [own, kept, draft] = &planted.sessions;
            let cases = [
                ("the head", id(&planted.head), false),
                ("an old commit", id(first), false),
                ("an old tree at the top", at(first, ""), false),
                ("an old directory", at(first, "a"), false),
                ("an old directory below", at(first, "a/x"), false),
                ("an old file", at(first, "a/x/2"), false),
                ("what only the merge has", at(&planted.merge, "b/y"), false),
                ("a session", id(own), false),
                ("the tree of a session", at(own, ""), false),
                ("a transcript", at(own, "t/1"), false),
                ("a session of a remote", id(kept), false),
                ("its transcript", at(kept, "t/1"), false),
                ("the transcript of a draft", at(draft, "t/1"), false),
                ("a commit that is gone", id(&gone), true),
                ("its tree", at(&gone, ""), true),
                ("its directory", at(&gone, "t"), true),
                ("its transcript", at(&gone, "t/9"), true),
                ("a commit of its own after ours", id(&another), true),
                ("a commit of its own with our tree", id(&same_tree), true),
                ("a tag on ours", tag, true),
            ];
            let mut host = site.host();
            // The objects that nothing names are there all the time.
            let mut held = || {
                let mut own = Store::new(&mut host, &site.fixture.layout, Limits::default());
                let found = own.unreached().unwrap().unwrap();
                assert_eq!(found.files, [""; 0]);
                found.refs
            };
            assert_eq!(held(), []);
            // Of a remote whose name gitregister refuses.
            let odd = format!("refs/register/remotes/-odd/sessions/ab/{}", "ab".repeat(32));
            let odd = odd.as_str();
            for (what, id, is_own) in cases {
                // Below the register's own place too, where a later version may keep something. Git lets a branch name commits only.
                for name in ["refs/mine/x", "refs/register/later/x", odd] {
                    plant::point(store, name, &id);
                    let id = git_with(store, &["rev-parse", name], b"");
                    let of_ref = (name.into(), CommitId::new(id.trim()).unwrap());
                    let expected = is_own.then_some(of_ref);
                    assert_eq!(held(), Vec::from_iter(expected), "{what} {format}");
                    git_with(store, &["update-ref", "-d", name], b"");
                }
            }
            // No program of the settings was started for it.
            assert!(!std::fs::exists(format!("{program}.ran")).unwrap());
        }
    }
}

// REQ-PRIV-002: many refs. The first ten that hold something are named, whatever stands before them.
#[test]
fn ten_of_them_are_named() {
    let site = Noted::new("sha1", &gits()[0]);
    let planted = planted(site.store());
    let gone = plant::commit(&planted.store, &[file("t/9", "gone")]);
    for number in 10..40 {
        let commit = if number < 20 { &planted.first } else { &gone };
        plant::point(
            &planted.store,
            &format!("refs/heads/{number}"),
            commit.as_str(),
        );
    }
    let mut host = site.host();
    let mut own = Store::new(&mut host, &site.fixture.layout, Limits::default());
    let expected: Vec<(Vec<u8>, CommitId)> = (20..30)
        .map(|number| (format!("refs/heads/{number}").into(), gone.clone()))
        .collect();
    let found = own.unreached().unwrap().unwrap();
    assert_eq!(found.refs, expected);
}

fn unreached(site: &Noted) -> Result<Option<Unreached>, StoreError> {
    let mut host = site.host();
    Store::new(&mut host, &site.fixture.layout, Limits::default()).unreached()
}

fn removed(site: &Noted) -> Option<Unreached> {
    let mut host = site.host();
    let mut own = Store::new(&mut host, &site.fixture.layout, Limits::default());
    assert_eq!(own.remove_unreferenced(Locked::Held), Ok(()));
    unreached(site).unwrap()
}

// REQ-PRIV-002: after a removal there is nothing, in an empty store too. A ref of somebody else on what is reached all the same
// changes nothing. The code repository has objects of its own, and nothing is said of them.
#[test]
fn a_removal_leaves_nothing() {
    for git in gits() {
        for format in FORMATS {
            let site = Noted::new(format, &git);
            assert_eq!(removed(&site), None);
            let planted = planted(site.store());
            plant::commit(&planted.store, &[file("t/9", "gone")]);
            assert_eq!(unreached(&site), Ok(Some(Unreached::default())));
            plant::point(&planted.store, "refs/notes/x", planted.first.as_str());
            assert_eq!(removed(&site), None, "{format}");
        }
    }
}

// REQ-PRIV-002: what is no ref can keep something too: a HEAD, a reflog at any depth, a pack that Git keeps whole. Each is named
// by its path, and only when it does.
#[test]
fn a_file_that_keeps_something_is_named() {
    for git in gits() {
        for format in FORMATS {
            let site = Noted::new(format, &git);
            let planted = planted(site.store());
            let store = &planted.store;
            let gone = plant::commit(store, &[file("t/9", "gone")]);
            let kept = |files: &[&str]| {
                Some(Unreached {
                    refs: vec![],
                    files: files.iter().map(|name| format!("{store}/{name}")).collect(),
                })
            };
            let head = std::fs::read(format!("{store}/HEAD")).unwrap();
            let point = |commit: &CommitId| {
                git_with(
                    store,
                    &["update-ref", "--no-deref", "HEAD", commit.as_str()],
                    b"",
                );
            };
            point(&gone);
            assert_eq!(removed(&site), kept(&["HEAD"]), "{format}");
            // Detached at a commit that is reached, it keeps nothing.
            point(&planted.first);
            assert_eq!(removed(&site), None);
            std::fs::write(format!("{store}/HEAD"), head).unwrap();

            let gone = plant::commit(store, &[file("t/9", "gone")]);
            for commit in [&gone, &planted.first] {
                let args = [
                    "update-ref",
                    "--create-reflog",
                    "refs/kept/a/b/c",
                    commit.as_str(),
                ];
                git_with(store, &args, b"");
            }
            assert_eq!(removed(&site), kept(&["logs/refs/kept/a/b/c"]));
            // A log of refs that are gone says the same.
            std::fs::remove_dir_all(format!("{store}/logs")).unwrap();
            assert_eq!(removed(&site), None);

            plant::commit(store, &[file("t/9", "gone")]);
            let blob = plant::object(store, "blob", b"in a pack");
            let pack = git_with(
                store,
                &["pack-objects", "-q", "objects/pack/pack"],
                format!("{blob}\n").as_bytes(),
            );
            let mark = format!("objects/pack/pack-{}.promisor", pack.trim());
            std::fs::write(format!("{store}/{mark}"), "").unwrap();
            assert_eq!(removed(&site), kept(&[&mark]), "{format}");
            std::fs::remove_file(format!("{store}/{mark}")).unwrap();
            assert_eq!(removed(&site), None);

            // An index of a person has no name here, and it is still told that something is kept.
            let blob = plant::object(store, "blob", b"staged");
            let entry = format!("100644 {blob}\tx\n");
            git_with(store, &["update-index", "--index-info"], entry.as_bytes());
            assert_eq!(removed(&site), Some(Unreached::default()), "{format}");
        }
    }
}

// REQ-PRIV-002: many files. The first ten are named.
#[test]
fn ten_files_are_named() {
    let site = Noted::new("sha1", &gits()[0]);
    let planted = planted(site.store());
    let gone = plant::commit(&planted.store, &[file("t/9", "gone")]);
    let logs = format!("{}/logs/refs/kept", planted.store);
    std::fs::create_dir_all(&logs).unwrap();
    for number in 10..40 {
        let line = format!(
            "{} {} t <t@e> 1 +0000\tx\n",
            gone.as_str(),
            planted.first.as_str()
        );
        std::fs::write(format!("{logs}/{number}"), line).unwrap();
    }
    let expected: Vec<String> = (10..20).map(|number| format!("{logs}/{number}")).collect();
    let found = unreached(&site).unwrap().unwrap();
    assert_eq!((found.refs.len(), found.files), (0, expected));
}

// REQ-PRIV-002: whichever call fails, it is an error and never that there is nothing.
#[test]
fn a_question_that_fails_is_no_answer() {
    let site = Noted::new("sha1", &gits()[0]);
    let planted = planted(site.store());
    let gone = plant::commit(&planted.store, &[file("t/9", "gone")]);
    git_with(
        &planted.store,
        &[
            "update-ref",
            "--create-reflog",
            "refs/kept/x",
            gone.as_str(),
        ],
        b"",
    );
    let ask = |fault| {
        let mut watched = Watched::new(site.host());
        watched.fault = fault;
        let mut own = Store::new(&mut watched, &site.fixture.layout, Limits::default());
        let found = own.unreached();
        (found, watched.calls)
    };
    let (found, calls) = ask(None);
    assert!(calls > 4 && found.is_ok_and(|found| found.is_some()));
    for call in 1..=calls {
        let (found, _) = ask(Some((call, Fault::Fails)));
        assert!(found.is_err(), "{call}: {found:?}");
    }
}

// REQ-PRIV-002: a graph of commits names what is gone. With it the question what the refs reach would have an answer although a
// commit of the ledger is missing, and nobody would hear that the answer rests on less than the store should have.
#[test]
fn a_graph_of_commits_does_not_stand_for_a_commit() {
    for git in gits() {
        let mut site = Noted::new("sha1", &git);
        let mut heads = Vec::new();
        for number in 1..=3 {
            let head = heads.last().cloned();
            let plan = adding(head, vec![link(number, 1, 0)]);
            heads.extend(moves(site.fixture.apply(&plan)).ledger);
        }
        let store = site.store();
        git_with(&store, &["commit-graph", "write", "--reachable"], b"");
        assert!(fs::exists(format!("{store}/objects/info/commit-graph")).unwrap());
        let mut own = site.host();
        let layout = &site.fixture.layout;
        let ask = |own: &mut _| Store::new(own, layout, Limits::default()).unreached();
        assert_eq!(ask(&mut own), Ok(None));
        let middle = heads[1].as_str();
        let (start, end) = middle.split_at(2);
        fs::remove_file(format!("{store}/objects/{start}/{end}")).unwrap();
        let refused = HostError::GitFailed {
            operation: "rev-list",
            status: 128,
        };
        assert_eq!(ask(&mut own), Err(StoreError::Host(refused)));
    }
}
