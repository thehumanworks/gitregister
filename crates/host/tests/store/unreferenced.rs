//! Removing from the store what nothing refers to any more, in whatever form it is there (REQ-PRIV-002).

use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use register_core::ids::CommitId;
use register_core::plan::{StorePlan, Word};
use register_host::{Leftover, Limits, Locked, RealHost, Store, StoreError};
use register_kernel::names::{remote_session_ref, session_ref};

use crate::make::{adding, at, link, manifest, redacted, session, snapshot};
use crate::plant::{self, file, git_with, session_files};
use crate::reader::{Noted, gits, host_with};
use crate::support::put_program;
use crate::watched::{Fault, Watched};
use crate::{FORMATS, Fixture, hold, host, moves};

/// Words that only the transcripts of the session that goes have.
const MARKER: &str = "zorblax";
const STAYS: &str = "text that stays";
/// A file that both sessions have.
const SHARED: &str = "text of both";

/// The content of every object of the store, in any form.
fn everything(store: &str) -> String {
    let args = ["cat-file", "--batch-all-objects", "--batch"];
    let printed = std::process::Command::new("git")
        .args(args)
        .current_dir(store)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(printed.status.success());
    String::from_utf8_lossy(&printed.stdout).into_owned()
}

/// A commit of a session with this transcript, and a file that another session has too. No ref names it.
fn commit_with(store: &str, number: u64, transcript: &str) -> CommitId {
    let of = session(number);
    let mut files = session_files(
        &manifest(&of, number, transcript.as_bytes()),
        transcript.as_bytes(),
    );
    files.push(file("shared", SHARED));
    plant::commit(store, &files)
}

fn point(store: &str, number: u64, commit: &CommitId) -> String {
    let name = session_ref(session(number).id().as_str()).unwrap();
    plant::point(store, &name, commit.as_str());
    name
}

fn set<'a>(commits: impl IntoIterator<Item = &'a CommitId>) -> BTreeSet<CommitId> {
    commits.into_iter().cloned().collect()
}

fn unpoint(store: &str, name: &str) {
    git_with(store, &["update-ref", "-d", name], b"");
}

/// Packs what refs name, with a pack for the rest when there is any.
fn pack(store: &str) {
    let args = [
        "-c",
        "gc.cruftPacks=true",
        "gc",
        "-q",
        "--prune=2.weeks.ago",
    ];
    git_with(store, &args, b"");
}

fn packs(store: &str, ending: &str) -> Vec<String> {
    let names = fs::read_dir(format!("{store}/objects/pack")).unwrap();
    let names = names.map(|entry| entry.unwrap().path().to_str().unwrap().to_string());
    names.filter(|name| name.ends_with(ending)).collect()
}

/// Whether nothing is there of the session that went, and all of the one that stays.
fn is_clean(host: &mut RealHost, fixture: &Fixture, kept: &CommitId) -> bool {
    let all = everything(&fixture.layout.store());
    assert!(all.contains(STAYS) && all.contains(SHARED));
    git_with(
        &fixture.layout.store(),
        &["fsck", "--strict", "--full"],
        b"",
    );
    let mut store = Store::new(host, &fixture.layout, Limits::default());
    assert_eq!(store.has_commit(kept), Ok(true));
    !all.contains(MARKER)
}

// REQ-PRIV-002: loose, in the pack of what is used, in a pack that somebody keeps, and in the pack of what nothing reaches;
// with both versions of Git. What another tree names too stays.
#[test]
fn what_no_ref_leads_to_goes_in_every_form() {
    type Form = fn(&str);
    let keep: Form = |store| {
        pack(store);
        for (number, pack) in packs(store, ".pack").iter().enumerate() {
            let reason = ["", "somebody", "fetch-pack 12 on host"][number % 3];
            fs::write(pack.replace(".pack", ".keep"), reason).unwrap();
        }
    };
    let forms: [(&str, Form); 4] = [
        ("loose", |_| {}),
        ("packed", pack),
        ("kept", keep),
        ("twice", |store| {
            pack(store);
            // The same objects once more, each in a file.
            for commit in ["one", "two"] {
                plant::object(store, "blob", format!("{MARKER} {commit}").as_bytes());
            }
        }),
    ];
    for git in gits() {
        for format in FORMATS {
            for (form, make) in forms {
                let site = Noted::new(format, &git);
                let store = site.store();
                let kept = commit_with(&store, 1, STAYS);
                point(&store, 1, &kept);
                let gone = commit_with(&store, 2, MARKER);
                let name = point(&store, 2, &gone);
                make(&store);
                unpoint(&store, &name);
                if form == "packed" {
                    // Into a pack of its own, as packing does with what nothing reaches.
                    pack(&store);
                }
                let mut host = site.host();
                let layout = &site.fixture.layout;
                let mut own = Store::new(&mut host, layout, Limits::default());
                assert_eq!(own.has_commit(&gone), Ok(true));
                assert_eq!(own.remove_unreferenced(Locked::Held), Ok(()), "{form}");
                assert_eq!(own.still_here(&set([&gone])), Ok(set([])), "{form}");
                assert_eq!(own.has_commit(&gone), Ok(false));
                assert!(is_clean(&mut host, &site.fixture, &kept), "{form} {format}");
                assert_eq!(packs(&store, ".keep"), [""; 0]);
                // There is nothing to do the second time, and that is no failure.
                let mut own = Store::new(&mut host, layout, Limits::default());
                assert_eq!(own.remove_unreferenced(Locked::Held), Ok(()));
                assert!(is_clean(&mut host, &site.fixture, &kept));
            }
        }
    }
}

// REQ-PRIV-002: an earlier state of the session that no ref names is not among what a caller can name, and goes as well. So
// does what a killed writer left, whole or in parts.
#[test]
fn what_is_left_of_other_writers_goes_too() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    commit_with(&store, 2, MARKER);
    let held = commit_with(&store, 2, &format!("{MARKER} held"));
    let temporary = "refs/register/tmp/1766430000000000000-2-3/ledger";
    plant::point(&store, temporary, held.as_str());
    for name in ["fast_import_crash_77", "objects/pack/tmp_pack_Ab12"] {
        fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
        fs::write(format!("{store}/{name}"), MARKER).unwrap();
    }
    let session_two = session(2).id().clone();
    let draft = commit_with(&store, 2, &format!("{MARKER} draft"));
    let of_session = format!(
        "refs/register/tmp/1766430000000000000-2-3/{}",
        session_two.as_str()
    );
    plant::point(&store, &of_session, draft.as_str());
    // That of the ledger has no session.
    let drafts = fixture.store().overview().unwrap().drafts;
    assert_eq!(drafts, [(session_two, draft.clone())]);
    assert_eq!(fixture.store().remove_unreferenced(Locked::Held), Ok(()));
    assert_eq!(
        fixture.store().still_here(&set([&held, &draft])),
        Ok(set([]))
    );
    let mut host = host(&fixture.code);
    assert!(is_clean(&mut host, &fixture, &kept));
    assert_eq!(packs(&store, "Ab12"), [""; 0]);
    assert!(!fs::exists(format!("{store}/fast_import_crash_77")).unwrap());
}

// REQ-PRIV-002: what a ref still leads to stays, and the caller is told, because it asked for that to go.
#[test]
fn what_a_ref_still_names_is_told() {
    let mut fixture = Fixture::new("sha256");
    let store = fixture.layout.store();
    let (one, two) = (
        commit_with(&store, 1, STAYS),
        commit_with(&store, 2, MARKER),
    );
    let of_remote = remote_session_ref("origin", session(1).id().as_str()).unwrap();
    plant::point(&store, &of_remote, one.as_str());
    // One of a person, on a commit after it.
    let later = plant::commit_at(&store, 9, "x", Some(&one), &[file("a", STAYS)]);
    plant::point(&store, "refs/heads/mine", later.as_str());
    plant::point(&store, "refs/heads/other", two.as_str());
    unpoint(&store, "refs/heads/other");
    assert_eq!(fixture.store().remove_unreferenced(Locked::Held), Ok(()));
    let left = fixture.store().still_here(&set([&one, &two]));
    assert_eq!(left, Ok(set([&one])));
    // Its own commit is what is not ours. What that stands on is reached by the ref of the remote too.
    let found = fixture.store().unreached().unwrap().unwrap();
    assert_eq!(found.refs.len(), 1);
    assert_eq!(found.refs[0].0, b"refs/heads/mine");
    unpoint(&store, "refs/heads/mine");
    assert_eq!(fixture.store().remove_unreferenced(Locked::Held), Ok(()));
    assert_eq!(fixture.store().unreached(), Ok(None));
    let mut host = host(&fixture.code);
    assert!(is_clean(&mut host, &fixture, &one));
}

// REQ-STORE-007: the ledger and what the ledger commits after it need stay readable, and a later write goes on from there.
#[test]
fn a_store_is_written_to_afterwards() {
    let mut fixture = Fixture::new("sha1");
    let (stays, goes) = (redacted(STAYS), redacted(MARKER));
    let mut plan = adding(None, vec![link(1, 1, 0)]);
    plan.replace_session(&session(1), None, vec![snapshot(&session(1), 1, &stays)])
        .unwrap();
    plan.replace_session(&session(2), None, vec![snapshot(&session(2), 2, &goes)])
        .unwrap();
    let first = moves(fixture.apply(&plan));
    let old = first
        .sessions
        .get(session(2).id())
        .unwrap()
        .clone()
        .unwrap();
    let mut plan = StorePlan::records(
        first.ledger.clone(),
        at(200),
        Word::Purge,
        vec![link(2, 1, 0)],
    );
    plan.delete_session(&session(2), old.clone()).unwrap();
    let second = moves(fixture.apply(&plan)).ledger;
    assert_eq!(fixture.store().remove_unreferenced(Locked::Held), Ok(()));
    assert!(!everything(&fixture.layout.store()).contains(MARKER));
    let head = fixture.head();
    assert_eq!(head, second);
    moves(fixture.apply(&adding(head, vec![link(3, 1, 0)])));
    let head = fixture.head().unwrap();
    assert_eq!(fixture.store().read_ledger(&head).unwrap().len(), 3);
    assert!(fixture.store().read_session(&session(1)).unwrap().is_some());
}

// REQ-STORE-003, REQ-PRIV-002: somebody else has the lock, or a file that may hold content cannot be removed. That is never
// told as done.
#[test]
fn what_could_not_be_done_is_an_error() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    commit_with(&store, 2, MARKER);
    let busy = fixture.store().remove_unreferenced(Locked::Busy);
    assert_eq!(busy, Err(StoreError::Busy));
    assert!(everything(&store).contains(MARKER));

    pack(&store);
    let pack = packs(&store, ".pack").remove(0);
    let keep = pack.replace(".pack", ".keep");
    fs::create_dir(&keep).unwrap();
    let failed = fixture.store().remove_unreferenced(Locked::Held);
    assert!(matches!(failed, Err(StoreError::Host(_))), "{failed:?}");
    fs::remove_dir(&keep).unwrap();

    // Without locks no object goes, and that is no failure: the caller asks what is left.
    let done = fixture.store().remove_unreferenced(Locked::Unsupported);
    assert_eq!(done, Ok(()));
    assert!(everything(&store).contains(MARKER));
    assert!(fixture.store().unreached().unwrap().is_some());
}

// REQ-PRIV-002, REQ-STORE-003, DECISIONS D89: without locks a crash report goes at any age, because nobody reads one. Every pack
// stays, and the file that keeps one, whoever wrote it: Git is not asked to delete anything.
#[test]
fn without_locks_every_object_and_every_kept_pack_stays() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    let gone = commit_with(&store, 2, MARKER);
    git_with(&store, &["repack", "-q", "-a", "-d"], b"");
    let pack = packs(&store, ".pack").remove(0);
    let keep = pack.replace(".pack", ".keep");
    let crash = format!("{store}/fast_import_crash_77");
    plant::object(&store, "blob", b"of a writer that no ref names yet");
    let graph = format!("{store}/objects/info/commit-graph");
    fs::write(&graph, "of a person").unwrap();
    let before = everything(&store);
    for reason in ["fast-import", "fetch-pack 12 on host"] {
        fs::write(&keep, reason).unwrap();
        fs::write(&crash, MARKER).unwrap();
        let mut watched = Watched::new(host(&fixture.code));
        let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
        assert_eq!(own.remove_unreferenced(Locked::Unsupported), Ok(()));
        assert!(!watched.log.iter().any(|call| call.contains(" gc ")));
        assert_eq!(fs::read_to_string(&keep).unwrap(), reason);
        assert!(!fs::exists(&crash).unwrap(), "{reason}");
    }
    fs::remove_file(&graph).unwrap();
    assert!(everything(&store) == before);
    assert_eq!(fixture.store().still_here(&set([&gone])), Ok(set([&gone])));
}

// REQ-PRIV-002, REQ-STORE-007: a pack without its index can hold what is to go, and no Git reads it. It gets the index, so what
// nothing leads to goes in the same run, or is seen where nobody has the lock. The ref can lead into that pack too.
#[test]
fn what_is_in_a_pack_without_its_index_goes() {
    for git in gits() {
        for lock in [Locked::Held, Locked::Unsupported] {
            let site = Noted::new("sha1", &git);
            let store = site.store();
            let kept = commit_with(&store, 1, STAYS);
            point(&store, 1, &kept);
            let gone = commit_with(&store, 2, MARKER);
            let name = point(&store, 2, &gone);
            git_with(&store, &["gc", "-q"], b"");
            unpoint(&store, &name);
            for index in packs(&store, ".idx") {
                fs::remove_file(index).unwrap();
            }
            let mut own = site.host();
            let mut of_store = Store::new(&mut own, &site.fixture.layout, Limits::default());
            assert_eq!(of_store.remove_unreferenced(lock), Ok(()));
            assert_eq!(of_store.has_commit(&gone), Ok(lock != Locked::Held));
            let is_clean = is_clean(&mut own, &site.fixture, &kept);
            assert_eq!(is_clean, lock == Locked::Held);
            assert_eq!(packs(&store, ".idx").len(), packs(&store, ".pack").len());
        }
    }
}

// REQ-PRIV-002: a crash report holds a part of what was written. Without locks a young one is no leftover of a write, and a
// removal takes it all the same, or says that it could not.
#[test]
fn a_young_crash_report_that_stays_is_told() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    let crash = format!("{store}/fast_import_crash_77");
    let run = |fault| {
        fs::write(&crash, MARKER).unwrap();
        let mut watched = Watched::new(host(&fixture.code));
        watched.time = Some(register_host::Host::now(&host(&fixture.code)));
        watched.fault = fault;
        let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
        let done = own.remove_unreferenced(Locked::Unsupported);
        let call = format!("remove {crash}");
        let at = watched.log.iter().position(|one| *one == call);
        (done, at.unwrap() + 1)
    };
    let (done, at) = run(None);
    assert_eq!(done, Ok(()));
    let (done, _) = run(Some((at, Fault::Fails)));
    assert!(matches!(done, Err(StoreError::Host(_))), "{done:?}");
    assert!(fs::exists(&crash).unwrap());
}

// REQ-PRIV-002, REQ-STORE-007: nothing of a session is in the directory of a signature. One that cannot be taken away does not keep
// a removal open, and the tidying of a repair says so.
#[test]
fn a_directory_of_a_signature_that_stays_keeps_no_removal_open() {
    for format in FORMATS {
        let fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let kept = commit_with(&store, 1, STAYS);
        point(&store, 1, &kept);
        commit_with(&store, 2, MARKER);
        let own = format!("{}/1766430000000000000-2-3", fixture.layout.signing());
        fs::create_dir_all(&own).unwrap();
        fs::write(format!("{own}/lock"), "").unwrap();
        let mode = |mode| fs::set_permissions(&own, Permissions::from_mode(mode)).unwrap();
        mode(0o500);
        let mut own_host = host(&fixture.code);
        let mut of_store = Store::new(&mut own_host, &fixture.layout, Limits::default());
        assert_eq!(of_store.remove_unreferenced(Locked::Held), Ok(()));
        let tidied = of_store.tidy(Locked::Held).unwrap();
        assert!(tidied.problem.is_some());
        assert_eq!(tidied.removed.of(Leftover::Signature), 0);
        assert!(is_clean(&mut own_host, &fixture, &kept));
        assert!(fs::exists(&own).unwrap());
        mode(0o700);
        let mut of_store = Store::new(&mut own_host, &fixture.layout, Limits::default());
        assert_eq!(of_store.remove_unreferenced(Locked::Held), Ok(()));
        assert!(!fs::exists(&own).unwrap());
    }
}

// REQ-PRIV-002: whichever call fails, it is told, or nothing of the session is left all the same.
#[test]
fn a_removal_in_which_one_call_fails_says_so() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    let odd = ["fast_import_crash_77", "objects/pack/tmp_pack_Ab12"];
    for lock in [Locked::Held, Locked::Unsupported] {
        let (mut calls, mut failed) = (1, 0);
        for call in 1.. {
            if call > calls {
                break;
            }
            commit_with(&store, 2, MARKER);
            fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
            for name in odd {
                fs::write(format!("{store}/{name}"), MARKER).unwrap();
            }
            let mut watched = Watched::new(host(&fixture.code));
            watched.fault = Some((call, Fault::Fails));
            let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
            let done = own.remove_unreferenced(lock);
            calls = watched.calls;
            if done.is_err() {
                failed += 1;
                continue;
            }
            // Without locks the objects stay, and the caller finds them.
            let is_clean = is_clean(&mut host(&fixture.code), &fixture, &kept);
            assert_eq!(is_clean, lock == Locked::Held);
            // Nothing of a session is in the directories of signatures. When the look at them fails, the rest goes on as if no call
            // had failed, and without locks that lets a young pack stay.
            let of_signatures = format!("list {}/signing", fixture.layout.register());
            let is_of_signatures = watched.log.get(call - 1) == Some(&of_signatures);
            for name in odd {
                let is_young = is_of_signatures && lock != Locked::Held && name == odd[1];
                let is_there = fs::exists(format!("{store}/{name}")).unwrap();
                assert_eq!(is_there, is_young, "{call}: {name}");
            }
        }
        assert!(failed > 3, "{failed} of {calls}");
    }
}

// REQ-PRIV-002, DECISIONS D76 and D89: Git refuses beside the file of another `git gc`. The removal does not take the file
// away, however old a `gc.pid.lock` is, and says which one it is. A `gc.pid` that nobody has any more is Git's to take over.
#[test]
fn a_removal_names_the_file_of_another_gc() {
    for git in gits() {
        for (name, hours, is_refused) in [
            ("gc.pid", 1, true),
            ("gc.pid", 13, false),
            ("gc.pid.lock", 1000, true),
        ] {
            let site = Noted::new("sha1", &git);
            let store = site.store();
            let kept = commit_with(&store, 1, STAYS);
            point(&store, 1, &kept);
            let gone = commit_with(&store, 2, MARKER);
            let path = format!("{store}/{name}");
            fs::write(&path, "1 another-machine").unwrap();
            let time = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3_600);
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(time).unwrap();
            let mut own = site.host();
            let mut of_store = Store::new(&mut own, &site.fixture.layout, Limits::default());
            let done = of_store.remove_unreferenced(Locked::Held);
            let refused = StoreError::GcAtWork {
                file: name.to_string(),
            };
            let expected = if is_refused { Err(refused) } else { Ok(()) };
            assert_eq!(done, expected, "{name} {hours}");
            assert_eq!(of_store.has_commit(&gone), Ok(is_refused));
            assert_eq!(fs::exists(&path).unwrap(), is_refused);
        }
    }
}

// REQ-INST-006, REQ-PRIV-002: the other `git gc` ends right after Git refused ours because of it, and its file is gone when we look. So
// ours is tried once more, and that try counts, whether it gets through or fails for a reason of its own. The lock is held as in a
// command, so nobody hears what Git says (DECISIONS D31).
#[test]
fn a_gc_is_tried_again_when_the_other_one_has_ended() {
    for git in gits() {
        for fails_again in [false, true] {
            for name in ["gc.pid", "gc.pid.lock"] {
                for is_removal in [true, false] {
                    let mut fixture = Fixture::new("sha1");
                    let store = fixture.layout.store();
                    let (path, tries) = (format!("{store}/{name}"), fixture.dir.at("tries"));
                    point(&store, 1, &commit_with(&store, 1, STAYS));
                    fs::write(&path, "1 another-machine").unwrap();
                    let script = format!(
                        "#!/bin/sh
                        case \" $* \" in *' gc '*) ;; *) exec '{git}' \"$@\";; esac
                        [ -s '{tries}' ] && {fails_again} && {{ echo again >> '{tries}'; exit 128; }}
                        '{git}' \"$@\"; status=$?
                        echo $status >> '{tries}'
                        rm -f '{path}'
                        exit $status
                        ",
                        git = git.display()
                    );
                    let bin = fixture.dir.at("ends");
                    put_program(format!("{bin}/git"), script, 0o755);
                    let paths = format!("{bin}:{}", std::env::var("PATH").unwrap());
                    fixture.host = host_with(&fixture.code, &paths);
                    let lock = hold(&mut fixture.host, &fixture.layout);
                    let layout = &fixture.layout;
                    let mut own = Store::new(&mut fixture.host, layout, Limits::default());
                    let told = match is_removal {
                        true => own.remove_unreferenced(lock),
                        false => own.pack(lock).map(drop),
                    };
                    let failed = register_host::HostError::GitFailed {
                        operation: "gc",
                        status: 128,
                    };
                    let (expected, last) = match fails_again {
                        true => (Err(StoreError::Host(failed)), "again"),
                        false => (Ok(()), "0"),
                    };
                    assert_eq!(told, expected, "{name} {is_removal}");
                    let tries = fs::read_to_string(&tries).unwrap();
                    assert_eq!(tries, format!("128\n{last}\n"));
                }
            }
        }
    }
}

// REQ-PRIV-002: a `gc` that fails without such a file failed for a reason of its own.
#[test]
fn a_gc_that_fails_alone_is_told_as_it_is() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    point(&store, 1, &commit_with(&store, 1, STAYS));
    let mut watched = Watched::new(host(&fixture.code));
    let output = register_host::Output {
        status: 128,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    watched.answer = Some(("gc", output));
    let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
    let refused = register_host::HostError::GitFailed {
        operation: "gc",
        status: 128,
    };
    assert_eq!(
        own.remove_unreferenced(Locked::Held),
        Err(StoreError::Host(refused))
    );
}
