//! Ledgers that are not merged (REQ-LEDGER-005), and what is remembered about them.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use register_cli::sync::receive::{Asked, Outcome, receive};
use register_core::event::RemoteName;
use register_host::{Layout, Limits};
use register_kernel::names::LEDGER_REF;

use super::*;
use crate::make::link;
use crate::plant::{record_path, with_mode};
use crate::real;

/// A pair whose clone accepted a ledger with the links 1 and 2.
fn accepted() -> (Pair, CommitId) {
    let pair = Pair::new("sha1");
    let first = pair.share(None, &[link(1, 1, 0), link(2, 1, 0)]);
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
    (pair, first)
}

/// Fetches from a remote that has to be refused, twice, and checks that nothing moved. Gives the sentence.
fn stays(pair: &Pair, word: &str, kind: Option<&str>) -> String {
    let (refs, trusted) = (pair.left().0, fs::read(pair.trusted_path()).ok());
    let one = pair.fetch(2);
    assert_eq!(text(&one, "fetched"), word);
    assert!(one.get("arrived").is_none());
    assert_eq!(pair.error(), kind);
    pair.fetch(2);
    let after = (pair.left().0, fs::read(pair.trusted_path()).ok());
    assert_eq!(after, (refs, trusted), "{word}: something moved");
    text(&one, "error")
}

// REQ-LEDGER-005: somebody replaced the history, or took a part of it back.
#[test]
fn a_ledger_that_does_not_continue_the_accepted_one_is_replaced() {
    let (pair, first) = accepted();
    let second = pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0), link(3, 1, 0)]);
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
    // Another start, and an earlier commit of the same history.
    let other = pair.share(None, &[link(4, 1, 0)]);
    for commit in [&other, &first] {
        plant::point(&pair.remote, LEDGER_REF, commit.as_str());
        let said = stays(&pair, "replaced", Some("replaced"));
        assert!(
            said.contains("'gitregister sync --accept origin'"),
            "{said}"
        );
        assert_eq!(pair.records().len(), 3);
        // The text form has no commit there, which would look like one that was taken.
        assert_eq!(pair.here.run(&["fetch"]).out, "origin  replaced\n");
    }
    // When it is put right, the note goes.
    plant::point(&pair.remote, LEDGER_REF, second.as_str());
    assert_eq!(text(&pair.fetch(0), "fetched"), "unchanged");
    assert_eq!(pair.error(), None);
}

// REQ-LEDGER-005, REQ-SYNC-006: a ledger that is gone is not an empty one, and the message names both ways out.
#[test]
fn a_ledger_that_is_gone_is_missing() {
    let (pair, first) = accepted();
    git(&pair.remote, &["update-ref", "-d", LEDGER_REF]);
    let said = stays(&pair, "missing", Some("missing"));
    for next in [
        "'gitregister sync --restore origin'",
        "'gitregister sync --accept origin'",
    ] {
        assert!(said.contains(next), "{said}");
    }
    assert!(!said.contains("URL"), "there is one URL only: {said}");
    // With another push URL that can be the cause. Neither is shown with a password.
    let push = "https://ada:hunter2@push.example.com/x?t=1";
    git(
        &pair.here.code,
        &["remote", "set-url", "--push", "origin", push],
    );
    let said = stays(&pair, "missing", Some("missing"));
    let cause = format!(
        "The URL for fetch is {} and the URL for push is https://push.example.com/x: ",
        pair.remote
    );
    assert!(said.contains(&cause) && !said.contains("hunter2"), "{said}");
    // Two that look the same are not said to be two others.
    let one = format!("file://{}", pair.remote);
    let (shown, other) = (&one, one.replacen("//", "//ada:hunter2@", 1));
    git(&pair.here.code, &["remote", "set-url", "origin", &one]);
    let set = ["remote", "set-url", "--push", "origin", &other];
    git(&pair.here.code, &set);
    let said = stays(&pair, "missing", Some("missing"));
    let cause = format!(
        " The URLs for fetch and for push are both shown as {shown} and differ only in a part that is not shown: if they are not one repository, "
    );
    assert!(said.contains(&cause) && !said.contains("hunter2"), "{said}");
    // The same when only the ref in the store or only the file knows of it.
    fs::remove_file(pair.trusted_path()).unwrap();
    stays(&pair, "missing", Some("missing"));
    plant::point(&pair.remote, LEDGER_REF, first.as_str());
    assert_eq!(text(&pair.fetch(0), "fetched"), "unchanged");
    git(pair.here.store(), &["update-ref", "-d", KEPT]);
    git(&pair.remote, &["update-ref", "-d", LEDGER_REF]);
    stays(&pair, "missing", Some("missing"));
}

// REQ-LEDGER-005, REQ-NFR-006, DECISIONS D93: a ledger that lost or changed a record, or that has something no ledger has. The message
// names the fault. It never has what is there, nor the name of a file, which the remote chose.
#[test]
fn a_ledger_that_breaks_a_rule_is_invalid() {
    const TEXT: &str = "a private word";
    const FILE: &str = "one of its files: ";
    let (one, two) = (link(1, 1, 0), link(2, 1, 0));
    let (kept, path) = (files(&[one.clone(), two.clone()]), two.path().to_string());
    let and = |more: File| [kept.clone(), vec![more]].concat();
    let instead = |of: File| {
        let others = kept.iter().filter(|file| file.path != of.path).cloned();
        others.chain([of.clone()]).collect::<Vec<File>>()
    };
    let large = format!("{{\"a\":\"{}\"}}", "x".repeat(70_000));
    let commit = &path[9..49];
    let cases = [
        (
            files(std::slice::from_ref(&one)),
            "removed by this commit",
            FILE,
        ),
        (instead(file(&path, TEXT)), "not a valid ledger", FILE),
        // The record of one path at another, which would be a valid record there.
        (
            and(file(
                path.replace(&path[50..], &"0".repeat(64)),
                two.encode(),
            )),
            "belongs at another path",
            FILE,
        ),
        (
            and(file(record_path("links", commit, large.as_bytes()), &large)),
            "larger than the",
            FILE,
        ),
        (and(file("notes/a", TEXT)), "no file at such a path", FILE),
        (
            and(with_mode("100755", record_path("links", commit, b"x"), "x")),
            "not a regular file",
            FILE,
        ),
        (kept[1..].to_vec(), "this file is missing", "format"),
        (
            instead(file("format", "other\n")),
            "not ledger format 1",
            "format",
        ),
        (
            instead(file("format", "gitregister-ledger 2\n")),
            "written by a newer gitregister",
            "Update",
        ),
    ];
    for (files, says, place) in cases {
        let (pair, first) = accepted();
        pair.publish(Some(&first), &files);
        let said = stays(&pair, "invalid", Some("invalid"));
        assert!(
            said.contains(says) && said.contains(place),
            "{says}: {said}"
        );
        for theirs in [TEXT, "links/", "notes/", commit] {
            assert!(!said.contains(theirs), "{said}");
        }
        assert_eq!(pair.records().len(), 2);
    }
}

// REQ-LEDGER-005: a record that one commit removes and the next one puts back shows that the history was written by
// something else than gitregister. A first fetch looks at the whole history too.
#[test]
fn every_commit_since_the_accepted_one_is_looked_at() {
    let (one, two) = (link(1, 1, 0), link(2, 1, 0));
    for is_first in [false, true] {
        let (pair, first) = match is_first {
            false => accepted(),
            true => {
                let pair = Pair::new("sha1");
                real(&pair.here.code).ensure_store().unwrap();
                let first = pair.share(None, &[one.clone(), two.clone()]);
                (pair, first)
            }
        };
        let gap = pair.share(Some(&first), std::slice::from_ref(&one));
        pair.share(Some(&gap), &[one.clone(), two.clone()]);
        let said = stays(&pair, "invalid", Some("invalid"));
        assert!(
            said.contains(gap.as_str()) && !said.contains(two.path()),
            "{said}"
        );
    }
}

// REQ-LEDGER-005: the ref can lead to anything that Git has.
#[test]
fn a_ref_that_leads_to_no_ledger_is_invalid() {
    let pair = Pair::new("sha1");
    real(&pair.here.code).ensure_store().unwrap();
    let identity = ["-c", "user.name=T", "-c", "user.email=t@localhost"];
    git(
        &pair.remote,
        &[&identity[..], &["tag", "-am", "x", "note", "main"]].concat(),
    );
    // A commit of code, a tag of it, its tree and a file.
    for name in ["main", "note", "main^{tree}", "main:file"] {
        let id = git(&pair.remote, &["rev-parse", name]);
        plant::point(&pair.remote, LEDGER_REF, id.trim());
        let said = stays(&pair, "invalid", Some("invalid"));
        assert!(said.contains("nothing was merged"), "{name}: {said}");
    }
}

// REQ-LEDGER-005, REQ-NFR-004: the history that was accepted before is not walked again. The first time all of it is.
#[test]
fn only_what_is_new_in_the_history_is_looked_at() {
    let pair = Pair::new("sha1");
    let first = pair.share(None, &[link(1, 1, 0)]);
    let walked = |commit: &CommitId| {
        let mut machine = Disturbed::new(&pair.here.code);
        pair.fetch_on(&mut machine, 0);
        let walks = machine.git.iter().filter_map(|command| {
            let (_, asked) = command.split_once("rev-list --parents ")?;
            Some(asked.replace(commit.as_str(), "<head>"))
        });
        walks.collect::<Vec<String>>()
    };
    assert_eq!(walked(&first), ["<head>"]);
    let second = pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0)]);
    assert_eq!(walked(&second), [format!("<head> ^{}", first.as_str())]);
    assert_eq!(walked(&second), ["<head> ^<head>"]);
}

// REQ-LEDGER-005, ARCHITECTURE section 7.2: what is over the limits is not merged, and neither is what would put the
// ledger of this clone over them: it could not be read any more.
#[test]
fn a_ledger_over_the_limits_is_invalid() {
    let pair = Pair::new("sha1");
    real(&pair.here.code).ensure_store().unwrap();
    pair.here.add(vec![link(1, 1, 0), link(2, 1, 0)]);
    pair.share(None, &[link(3, 1, 0), link(4, 1, 0)]);
    let bytes = |records: &[Record]| {
        let files = files(records);
        files
            .iter()
            .map(|file| file.content.len() as u64)
            .sum::<u64>()
    };
    let theirs = bytes(&[link(3, 1, 0), link(4, 1, 0)]);
    let all = bytes(&[link(1, 1, 0), link(2, 1, 0), link(3, 1, 0), link(4, 1, 0)]);
    assert!(all < 1_000, "numbers are printed with commas");
    let layout: Layout = pair.here.layout();
    let origin = RemoteName::new("origin").unwrap();
    let fetch = |ledger_files: usize, ledger_bytes: u64| {
        let limits = Limits {
            ledger_files,
            ledger_bytes,
            ..Limits::default()
        };
        let asked = Asked {
            accept: false,
            with_heads: false,
            with_sessions: false,
            is_dry: false,
            limits,
            program: "gitregister",
            before: None,
        };
        receive(
            &mut &mut Disturbed::new(&pair.here.code),
            &layout,
            &origin,
            &asked,
        )
    };
    // Somebody fetched it by hand, so its objects are in the code repository. Then the transport sees the size.
    let by_hand = format!("{LEDGER_REF}:refs/by-hand");
    git(&pair.here.code, &["fetch", "-q", "origin", &by_hand]);
    let received = fetch(2, all);
    let said = received.problem.unwrap();
    assert_eq!(received.outcome, Outcome::Invalid, "{said}");
    assert!(
        said.contains("its ledger is not valid") && said.contains("larger than the limit of 2"),
        "{said}"
    );
    assert_eq!(pair.error(), Some("invalid"));
    git(&pair.here.code, &["update-ref", "-d", "refs/by-hand"]);

    // The file `format` is one of them.
    for (files, bytes, says) in [
        (2, all, "larger than the limit of 2"),
        (4, all, "are together over the limit of 4 files"),
        (5, theirs - 1, "larger than the limit of"),
        (
            5,
            all - 1,
            &format!("are together over the limit of {} bytes", all - 1),
        ),
    ] {
        let received = fetch(files, bytes);
        assert_eq!(received.outcome, Outcome::Invalid);
        let said = received.problem.unwrap();
        assert!(said.contains(says), "{said}");
        // Neither side did anything wrong when only both together are too large.
        let blames = said.contains("those who push") || said.contains("not valid");
        assert_eq!(blames, !says.contains("together"), "{said}");
        assert_eq!((pair.records().len(), pair.kept()), (2, None));
        assert_eq!(pair.error(), Some("invalid"));
    }
    assert_eq!(fetch(5, all).outcome, Outcome::Merged);
    assert_eq!((pair.records().len(), pair.error()), (4, None));
}

// REQ-LEDGER-005: without a readable note nobody can say whether the history was replaced.
#[test]
fn a_damaged_note_about_the_accepted_ledger_stops_the_merge() {
    let (pair, first) = accepted();
    let good = fs::read(pair.trusted_path()).unwrap();
    let newer = String::from_utf8(good.clone())
        .unwrap()
        .replace("\"v\":1", "\"v\":2");
    let huge = vec![b'x'; 2 * 1024 * 1024];
    for bytes in [b"x", &newer.into_bytes()[..], b"", &huge] {
        fs::write(pair.trusted_path(), bytes).unwrap();
        let said = stays(&pair, "replaced", Some("replaced"));
        assert!(
            said.contains("the record of what was accepted from it cannot be read")
                && said.contains("'gitregister sync --accept origin'"),
            "{said}"
        );
    }
    // A note that was lost is made again from the ref in the store.
    fs::remove_file(pair.trusted_path()).unwrap();
    assert_eq!(text(&pair.fetch(0), "fetched"), "unchanged");
    assert_eq!((pair.trusted(), pair.error()), (Some(first.clone()), None));
    // And it still guards the history.
    fs::remove_file(pair.trusted_path()).unwrap();
    pair.share(None, &[link(4, 1, 0)]);
    stays(&pair, "replaced", Some("replaced"));
}

// REQ-SYNC-006: a remote that has the commit without all that belongs to it.
#[test]
fn a_ledger_that_does_not_come_whole_is_incomplete() {
    let (pair, first) = accepted();
    pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0), link(3, 1, 0)]);
    let blob = plant::git_with(
        &pair.remote,
        &["hash-object", "--stdin"],
        link(3, 1, 0).encode(),
    );
    let path = format!("{}/objects/{}/{}", pair.remote, &blob[..2], &blob[2..]);
    // fast-import leaves a pack: unpack it, so that one object can be lost.
    let packs = format!("{}/objects/pack", pair.remote);
    for entry in fs::read_dir(&packs).unwrap() {
        let from = entry.unwrap().path();
        if from.extension().is_some_and(|end| end == "pack") {
            let pack = fs::read(&from).unwrap();
            fs::remove_file(from.with_extension("idx")).unwrap();
            fs::remove_file(&from).unwrap();
            plant::git_with(&pair.remote, &["unpack-objects", "-q"], &pack);
        }
    }
    fs::remove_file(path).unwrap();
    stays(&pair, "incomplete", Some("incomplete"));
    let out = pair.here.run(&["fetch"]).out;
    assert!(out.starts_with("origin  incomplete\n  Git: "), "{out}");
    let error = fs::read_to_string(pair.error_path()).unwrap();
    assert!(error.contains("\"words\":\""), "{error}");
    assert_eq!(pair.records().len(), 2);
}

// REQ-SYNC-005, FORMATS section 8: what is wrong in this clone is no error of a remote. It is said, and nothing is
// remembered about the remote; what was remembered before stays.
#[test]
fn a_fault_of_this_clone_is_not_remembered_about_the_remote() {
    let (pair, first) = accepted();
    pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0), link(3, 1, 0)]);
    let bad = plant::commit(&pair.here.store(), &[file("format", "other\n")]);
    plant::point(&pair.here.store(), LEDGER_REF, bad.as_str());
    let said = stays(&pair, "incomplete", None);
    assert!(said.contains("gitregister"), "{said}");
    assert!(!said.contains("those who push"), "{said}");
    fs::write(pair.error_path(), "what was before").unwrap();
    pair.fetch(2);
    assert_eq!(fs::read(pair.error_path()).unwrap(), b"what was before");
}

// REQ-SYNC-005, REQ-SYNC-006, REQ-INST-005: Git cannot finish a fetch into a store that cannot be written. That is no
// error of the remote, and the sentence names what is wrong here.
#[test]
fn a_store_that_cannot_be_written_is_a_fault_of_this_clone() {
    let (pair, first) = accepted();
    pair.share(Some(&first), &[link(1, 1, 0), link(2, 1, 0), link(3, 1, 0)]);
    let objects = format!("{}/objects", pair.here.store());
    let packs = format!("{objects}/pack");
    let allow = |path: &str, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    git(&pair.here.code, &["config", "fetch.unpackLimit", "1"]);
    for before in [None, Some("what was before")] {
        if let Some(before) = before {
            fs::write(pair.error_path(), before).unwrap();
        }
        for closed in [&objects, &packs] {
            allow(&packs, 0o500);
            allow(&objects, 0o500);
            if closed == &packs {
                allow(&objects, 0o700);
            }
            let ran = pair.here.run(&["fetch", "origin", "--json"]);
            allow(&objects, 0o700);
            allow(&packs, 0o700);
            assert_eq!(ran.status, 2);
            let one = about(&ran, "origin");
            assert_eq!(text(&one, "fetched"), "incomplete");
            let said = text(&one, "error");
            assert!(said.contains("The store of this clone cannot be written"));
            assert!(said.contains(&format!("{closed:?}")), "{said}");
            assert!(!said.contains("from the remote"), "{said}");
            let left = fs::read_to_string(pair.error_path()).ok();
            assert_eq!(left.as_deref(), before);
        }
    }
    assert_eq!(text(&pair.fetch(0), "fetched"), "merged");
    assert!(!fs::exists(pair.error_path()).unwrap());
}
