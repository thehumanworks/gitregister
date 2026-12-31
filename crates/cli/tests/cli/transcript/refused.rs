//! What a remote has in the place of a transcript and is no transcript of the session (ARCHITECTURE section 7.2): it gets no ref,
//! nothing of it stays in the store, and the message has a word for the reason.

use super::world::*;
use crate::make;
use crate::plant::{self, File, file, session_files};
use crate::processes::gits;
use crate::recorded::{key, tombstone};
use crate::sync::{Two, session_name};
use crate::{Fixture, git, run_on};

/// A word that only what is refused has.
const FALSE: &str = "quuxfrob";

/// Asks for the transcript, which the remote has under a commit that has to be refused for this reason.
#[track_caller]
fn is_refused(two: &Two, of: &Fixture, commit: &str, reason: &str) {
    let said = says(two, of, &FETCH);
    let expected = format!("origin: refused ({reason})");
    assert!(said.contains(&expected), "{expected}: {said}");
    assert!(!said.contains(FALSE));
    assert!(refs_of(of, SESSION).is_empty());
    assert!(
        !holds(of, FALSE),
        "{reason}: something of it is still there"
    );
    let found = plant::git_with(
        &of.store(),
        &["cat-file", "--batch-check"],
        commit.as_bytes(),
    );
    assert!(found.ends_with("missing"), "{found}");
    let ran = two.run(of, &[&FETCH[..], &["--json"]].concat());
    let json = ran.json();
    assert_eq!(ran.status, 2);
    assert_eq!(word(&json, &["transcript", "state"]), Some("not here"));
    assert!(word(&json, &["error"]).unwrap().contains(&expected));
}

/// Puts files where `origin` has the session, asks, and expects the reason.
#[track_caller]
fn refuses(two: &Two, files: &[File], reason: &str) {
    let ended = captured(&two.a, SESSION).0.body().ended().seconds();
    refuses_at(two, ended, files, reason);
}

/// The same for a tree whose newest state ended then.
#[track_caller]
fn refuses_at(two: &Two, ended: u64, files: &[File], reason: &str) {
    let commit = put(&two.remote, SESSION, ended, files);
    is_refused(two, &two.b, &commit, reason);
}

// REQ-SYNC-006, REQ-SYNC-007
#[test]
fn a_transcript_with_other_bytes_is_refused() {
    for git_program in gits() {
        let two = shared(git_program);
        let (manifest, text) = captured(&two.a, SESSION);
        let text = String::from_utf8(text).unwrap();
        let same_size = text.replacen("is what ", FALSE, 1);
        assert_eq!(same_size.len(), text.len());
        assert_ne!(same_size, text);
        refuses(
            &two,
            &session_files(&manifest, same_size.as_bytes()),
            "wrong transcript",
        );
        let longer = format!("{text}{FALSE}");
        refuses(
            &two,
            &session_files(&manifest, longer.as_bytes()),
            "wrong transcript",
        );
    }
}

// REQ-SYNC-006, REQ-SYNC-007
#[test]
fn a_manifest_under_another_id_is_refused() {
    let two = plain();
    let (manifest, text) = captured(&two.a, SESSION);
    let other = String::from_utf8(manifest.encode().to_vec()).unwrap();
    let other = other.replacen("is what ", FALSE, 1);
    assert!(other.contains(FALSE), "{other}");
    let mut files = session_files(&manifest, &text);
    files[1].content = other.into_bytes();
    refuses(&two, &files, "wrong manifest");
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D78: the ledger does not name the snapshot, and has not moved by the second look.
#[test]
fn a_snapshot_without_an_entry_is_refused_after_a_second_look() {
    for git_program in gits() {
        let two = shared(git_program);
        let c = Fixture::with_store("sha1");
        c.did(SESSION, FALSE, 2, "HEAD");
        let (stranger, text) = captured(&c, SESSION);
        let files = session_files(&stranger, &text);
        let ended = stranger.body().ended().seconds();
        refuses_at(&two, ended, &files, "not in the ledger");
        let (_, commands) = asked(&two, &two.b, &FETCH);
        let count = |word| commands.iter().filter(|one| one.contains(word)).count();
        // The second look decides, and nothing is fetched for it again.
        assert_eq!((count("ls-remote"), count(" fetch ")), (2, 1));
        // Beside the right one it is refused too.
        let (manifest, text) = captured(&two.a, SESSION);
        let both = [files, session_files(&manifest, &text)[1..].to_vec()].concat();
        refuses_at(&two, ended, &both, "not in the ledger");
    }
}

// REQ-SYNC-006, REQ-NFR-008: more files than the tree of a session can have, whatever they are.
#[test]
fn a_tree_with_too_many_files_is_refused() {
    let two = plain();
    let (manifest, text) = captured(&two.a, SESSION);
    let mut files = session_files(&manifest, &text);
    let more = (0..512u64).flat_map(|number| {
        let directory = format!("snapshots/{number:064x}");
        ["manifest", "transcript"].map(|name| file(format!("{directory}/{name}"), FALSE))
    });
    files.extend(more);
    assert!(files.len() > 1_023);
    refuses(&two, &files, "over a limit");
}

// REQ-SYNC-006, REQ-NFR-008: the transcript is larger than this user lets one be.
#[test]
fn a_transcript_over_the_limit_of_the_user_is_refused() {
    let two = plain();
    let size = captured(&two.a, SESSION).1.len();
    let limit = |bytes: usize| {
        let bytes = bytes.to_string();
        git(
            &two.b.code,
            &["config", "register.maxTranscriptBytes", &bytes],
        );
    };
    limit(size - 1);
    let commit = two.session_on_remote(SESSION).unwrap();
    is_refused(&two, &two.b, &commit, "over a limit");
    limit(size);
    assert!(prints(&two, &two.b, &FETCH).contains(MARKER));
}

// REQ-SYNC-006, REQ-NFR-007: a newer version wrote the tree.
#[test]
fn a_tree_of_a_newer_format_is_refused() {
    let two = plain();
    let (manifest, text) = captured(&two.a, SESSION);
    let mut files = session_files(&manifest, &text);
    files[0] = file("format", "gitregister-session 2\n");
    files.push(file("new", FALSE));
    refuses(&two, &files, "newer format");
}

// REQ-SYNC-006: anything else that is no session tree: another file, no format, another message, a parent, no commit.
#[test]
fn what_is_no_session_tree_is_refused() {
    let two = plain();
    let (manifest, text) = captured(&two.a, SESSION);
    let whole = session_files(&manifest, &text);
    refuses(
        &two,
        &[&whole[..], &[file("more", FALSE)]].concat(),
        "not a session",
    );
    refuses(
        &two,
        &[&whole[1..], &[file("x", FALSE)]].concat(),
        "not a session",
    );
    let points = |commit: &str| plant::point(&two.remote, &session_name(SESSION), commit);
    let ended = manifest.body().ended().seconds();
    let other = plant::commit_at(&two.remote, ended, FALSE, None, &whole);
    points(other.as_str());
    is_refused(&two, &two.b, other.as_str(), "not a session");
    let message = format!("session {}\n", key(SESSION).id().as_str());
    let child = plant::commit_at(&two.remote, ended, &message, Some(&other), &whole);
    points(child.as_str());
    is_refused(&two, &two.b, child.as_str(), "not a session");
    let blob = plant::object(&two.remote, "blob", FALSE.as_bytes());
    points(&blob);
    is_refused(&two, &two.b, &blob, "not a session");
}

// REQ-SYNC-006, REQ-PRIV-003: a snapshot that was scrubbed does not come back with a remote that still has it, and what is left of
// the session is read from the next one.
#[test]
fn a_scrubbed_snapshot_does_not_come_back() {
    for git_program in gits() {
        let two = shared(git_program);
        let (old, _) = captured(&two.a, SESSION);
        // The state without the text that had to go replaces the old one, whose tombstone only this clone has.
        let c = Fixture::with_store("sha1");
        c.did(SESSION, "nothing to hide", 2, "HEAD");
        let (new, text) = captured(&c, SESSION);
        let gone = tombstone(SESSION, Some(old.snapshot_id()));
        two.b.add(vec![make::entry(&new), gone]);
        let said = says(&two, &two.b, &FETCH);
        assert!(said.contains("origin: refused (scrubbed)"), "{said}");
        assert!(!holds(&two.b, MARKER) && refs_of(&two.b, SESSION).is_empty());

        let beta = second(&two.b, "beta");
        git(&two.b.code, &["config", "register.beta.fetch", "true"]);
        put(
            &beta,
            SESSION,
            new.body().ended().seconds(),
            &session_files(&new, &text),
        );
        let (ran, _) = asked(&two, &two.b, &FETCH);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!(ran.out.contains("nothing to hide"));
        // The remote that knows the session was asked first.
        assert!(
            ran.err.contains("origin: refused (scrubbed)"),
            "{}",
            ran.err
        );
        assert!(!holds(&two.b, MARKER));
        assert_eq!(refs_of(&two.b, SESSION), [kept_as("beta", SESSION)]);

        // What an earlier run fetched and was killed over goes too, also when nothing is refused now (DECISIONS D77).
        git(&two.b.code, &["config", "register.origin.fetch", "false"]);
        let kept = kept_as("beta", SESSION);
        git(two.b.store(), &["update-ref", "-d", &kept]);
        // The commit of beta goes too, so that it comes anew: what was here before is a reason of its own to remove.
        git(two.b.store(), &["gc", "-q", "--prune=now"]);
        assert!(!holds(&two.b, "nothing to hide"));
        let left = ["fetch", "-q", "--no-write-fetch-head", &two.remote];
        let name = session_name(SESSION);
        git(two.b.store(), &[&left[..], &[&name]].concat());
        assert!(holds(&two.b, MARKER));
        assert!(prints(&two, &two.b, &FETCH).contains("nothing to hide"));
        assert!(!holds(&two.b, MARKER));
    }
}

// REQ-SYNC-006, REQ-SYNC-007: what one remote has in its place does not keep the next one from serving it.
#[test]
fn the_next_remote_is_asked_after_a_refusal() {
    let two = plain();
    let beta = second(&two.b, "beta");
    mirror(&two.remote, &beta);
    assert_eq!(two.run(&two.b, &["fetch", "beta"]).status, 0);
    let (manifest, text) = captured(&two.a, SESSION);
    let ended = manifest.body().ended().seconds();
    let text = String::from_utf8(text)
        .unwrap()
        .replacen("is what ", FALSE, 1);
    put(
        &beta,
        SESSION,
        ended,
        &session_files(&manifest, text.as_bytes()),
    );
    let (ran, _) = asked(&two, &two.b, &FETCH);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert_eq!(ran.out, two.a.ok(&READ));
    assert!(
        ran.err.contains("beta: refused (wrong transcript)"),
        "{}",
        ran.err
    );
    assert_eq!(refs_of(&two.b, SESSION), [kept_as("origin", SESSION)]);
    assert!(!holds(&two.b, FALSE));
}

// REQ-SYNC-006, REQ-NFR-008, DECISIONS D93: a small tree with a listing that has no end, because its levels share their subtrees. That is
// the fault of whoever wrote it, and the next remote is asked.
#[test]
fn a_tree_whose_listing_has_no_end_is_refused() {
    let two = plain();
    let beta = second(&two.b, "beta");
    mirror(&two.remote, &beta);
    assert_eq!(two.run(&two.b, &["fetch", "beta"]).status, 0);
    let blob = plant::object(&beta, "blob", FALSE.as_bytes());
    let make = |lines: String| plant::git_with(&beta, &["mktree"], lines.as_bytes());
    let mut tree = make(format!("100644 blob {blob}\tfile\n"));
    for _ in 0..23 {
        let below = tree.trim();
        tree = make(format!(
            "040000 tree {below}\taaaaaaaa\n040000 tree {below}\tbbbbbbbb\n"
        ));
    }
    let author = ["-c", "user.name=a", "-c", "user.email=a@example.test"];
    let commit = ["commit-tree", tree.trim(), "-m", "x"];
    let commit = plant::git_with(&beta, &[&author[..], &commit].concat(), b"");
    plant::point(&beta, &session_name(SESSION), commit.trim());
    let (ran, _) = asked(&two, &two.b, &FETCH);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert_eq!(ran.out, two.a.ok(&READ));
    let said = "gitregister: beta: refused (over a limit).\n";
    assert_eq!(ran.err, said);
    assert_eq!(refs_of(&two.b, SESSION), [kept_as("origin", SESSION)]);
    assert!(!holds(&two.b, FALSE));
}

// REQ-LEDGER-005, REQ-SYNC-006: a remote whose history was replaced is passed over with its session ref, and nothing of it is fetched.
#[test]
fn a_remote_whose_ledger_is_refused_is_passed_over() {
    let two = plain();
    let other = plant::commit(&two.remote, &[plant::ledger_format()]);
    plant::point(&two.remote, "refs/register/ledger", other.as_str());
    let (ran, commands) = asked(&two, &two.b, &FETCH);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("origin: replaced"), "{}", ran.err);
    assert!(!holds(&two.b, MARKER) && refs_of(&two.b, SESSION).is_empty());
    // A fetch of the session names the commit.
    let commit = two.session_on_remote(SESSION).unwrap();
    let of_session = |one: &&String| one.contains(" fetch ") && one.contains(&commit);
    assert_eq!(commands.iter().filter(of_session).count(), 0);
}

// REQ-SYNC-006, REQ-PRIV-002, DECISIONS D96: a write that a power cut ended can leave a loose file that is no object. Git stops at it and
// would remove nothing, and that is nobody's reason to keep what was refused.
// model: OnDemand.NothingStaysWithoutARef
#[test]
fn what_is_refused_goes_beside_a_file_that_is_no_object() {
    for git_program in gits() {
        let two = shared(git_program);
        let (manifest, text) = captured(&two.a, SESSION);
        let text = String::from_utf8(text).unwrap();
        let text = text.replacen("is what ", FALSE, 1);
        let objects = format!("{}/objects", two.b.store());
        let no_objects = [("ab", ""), ("cd", "no object")].map(|(directory, content)| {
            let directory = format!("{objects}/{directory}");
            std::fs::create_dir_all(&directory).unwrap();
            let path = format!("{directory}/{}", "0".repeat(38));
            std::fs::write(&path, content).unwrap();
            path
        });
        refuses(
            &two,
            &session_files(&manifest, text.as_bytes()),
            "wrong transcript",
        );
        for path in no_objects {
            assert!(!std::path::Path::new(&path).exists(), "{path}");
        }
        let (ran, _) = asked(&two, &two.b, &FETCH);
        assert!(!ran.err.contains("may still be"), "{}", ran.err);
    }
}

// REQ-SYNC-006, REQ-NFR-009, ARCHITECTURE section 5.6: somebody's own ref in the store. What was refused is deleted all the same, and the
// message does not say that this failed. It names the ref, which nobody can tell from one that keeps some of it.
#[test]
fn what_is_refused_beside_a_ref_of_somebody_else_is_deleted() {
    let two = plain();
    let (manifest, text) = captured(&two.a, SESSION);
    let text = String::from_utf8(text).unwrap();
    let text = text.replacen("is what ", FALSE, 1);
    let ended = manifest.body().ended().seconds();
    let files = session_files(&manifest, text.as_bytes());
    put(&two.remote, SESSION, ended, &files);
    let blob = plant::object(&two.b.store(), "blob", b"of somebody else");
    git(two.b.store(), &["update-ref", "refs/mine/x", &blob]);
    let said = says(&two, &two.b, &FETCH);
    assert!(said.contains("origin: refused (wrong transcript)"));
    assert!(!holds(&two.b, FALSE));
    assert!(!said.contains("could not be cleaned"), "{said}");
    let expected =
        "What was fetched and is not kept was deleted, but some of it may still be in the store: ";
    assert!(
        said.contains(expected) && said.contains("refs/mine/x"),
        "{said}"
    );
}

// REQ-SYNC-006, REQ-NFR-009: what was refused and cannot be taken out of the store again is said.
#[test]
fn what_cannot_be_removed_is_said() {
    let two = plain();
    let (manifest, text) = captured(&two.a, SESSION);
    let text = String::from_utf8(text)
        .unwrap()
        .replacen("is what ", FALSE, 1);
    let ended = manifest.body().ended().seconds();
    put(
        &two.remote,
        SESSION,
        ended,
        &session_files(&manifest, text.as_bytes()),
    );
    let mut machine = two.machine(&two.b);
    machine.refuses = Some(" gc ");
    let ran = run_on(&FETCH, &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(
        ran.err.contains("origin: refused (wrong transcript)"),
        "{}",
        ran.err
    );
    assert!(ran.err.contains("may still be in the store"), "{}", ran.err);
    assert!(refs_of(&two.b, SESSION).is_empty());
}

// REQ-PRIV-002, REQ-SYNC-007. D94. No purge file. The only residue can be in a cruft pack.
// model: Store.WhatIsRefusedIsGone
// model: OnDemand.WhatStaysIsNamed
#[test]
fn what_a_fetch_refused_goes_when_nothing_is_running() {
    for program in gits() {
        let two = shared(program);
        let (manifest, text) = captured(&two.a, SESSION);
        let text = String::from_utf8(text)
            .unwrap()
            .replacen("is what ", FALSE, 1);
        let ended = manifest.body().ended().seconds();
        put(
            &two.remote,
            SESSION,
            ended,
            &session_files(&manifest, text.as_bytes()),
        );
        let mut machine = two.machine(&two.b);
        machine.without_locks = true;
        let ran = run_on(&FETCH, &mut machine);
        assert_eq!(ran.status, 2, "{ran:?}");
        assert!(
            ran.err.contains("repair --nothing-running") && ran.err.contains("wrong transcript"),
            "{ran:?}"
        );
        assert!(!ran.err.contains(FALSE));
        assert!(refs_of(&two.b, SESSION).is_empty());
        assert!(holds(&two.b, FALSE));
        assert!(!machine.git.iter().any(|s| s.contains(" gc ")));
        let store = two.b.store();
        let packed = run_on(&["repair"], &mut machine);
        assert_eq!(packed.status, 0, "{packed:?}");
        assert!(holds(&two.b, FALSE));
        let refused = run_on(&FETCH, &mut machine);
        assert_eq!(refused.status, 2, "{refused:?}");
        assert!(
            refused.err.contains("repair --nothing-running"),
            "{refused:?}"
        );
        // Git 2.34 leaves some objects loose. Make a pack containing them also on that Git.
        git(
            &store,
            &[
                "-c",
                "gc.cruftPacks=true",
                "gc",
                "--quiet",
                "--prune=2.weeks.ago",
            ],
        );
        let packs = format!("{store}/objects/pack");
        let keeps: Vec<_> = std::fs::read_dir(&packs)
            .unwrap()
            .filter_map(|file| {
                let file = file.unwrap().path();
                (file.extension()?.to_str()? == "pack").then(|| file.with_extension("keep"))
            })
            .collect();
        assert!(!keeps.is_empty());
        for keep in &keeps {
            std::fs::write(keep, b"fetch killed").unwrap();
        }
        assert!(holds(&two.b, FALSE));
        let ran = run_on(&["repair", "--nothing-running"], &mut machine);
        assert_eq!(ran.status, 0, "{ran:?}");
        assert!(keeps.iter().all(|keep| !keep.exists()));
        assert!(!holds(&two.b, FALSE));
    }
}
