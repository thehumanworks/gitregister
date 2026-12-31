//! Removing from the store what nothing refers to any more, in whatever form it is there (REQ-PRIV-002).

use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use register_core::ids::CommitId;
use register_core::plan::{StorePlan, Word};
use register_host::{Host, Leftover, Limits, Locked, RealHost, Store, StoreError};
use register_kernel::names::{remote_session_ref, session_ref};

use crate::make::{adding, at, link, manifest, redacted, session, snapshot};
use crate::plant::{self, file, git_with, session_files};
use crate::reader::{Noted, gits};
use crate::watched::{Fault, Watched};
use crate::{FORMATS, Fixture, host, moves};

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

/// The store steps of repair on the person's word, for fixtures where the session ref is already gone (D94).
/// The CLI test what_ends_a_removal_left_nothing_of_the_session covers the announcement and deletion note.
fn recover(store: &mut Store<'_, impl Host>) -> Result<(), StoreError> {
    store.probe_gc()?;
    let tidied = store.tidy_undisturbed()?;
    if let Some(error) = tidied.problem {
        return Err(error);
    }
    assert!(tidied.without_index.is_empty());
    store.unkeep()
}

/// Even when the prune or the check fails, release the ledger's lock file.
fn prune(host: &mut RealHost, fixture: &Fixture) -> Result<(), StoreError> {
    let mut store = Store::new(host, &fixture.layout, Limits::default());
    let lock = format!("{}/refs/register/ledger.lock", fixture.layout.store());
    store.start_removal()?;
    assert!(fs::exists(&lock).unwrap());
    let checked = store
        .remove_no_objects()
        .and_then(|_| store.prune_now())
        .and_then(|()| store.unreached());
    store.end_removal()?;
    assert!(!fs::exists(&lock).unwrap());
    assert_eq!(checked?, None);
    Ok(())
}

// REQ-PRIV-002, REQ-STORE-003, DECISIONS D94: without locks the pack, its keep file and a crash report all wait
// for repair on the person's word.
#[test]
fn without_locks_every_object_and_every_kept_pack_stays() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    let gone = commit_with(&store, 2, MARKER);
    git_with(&store, &["repack", "-q", "-a", "-d"], b"");
    let pack = packs(&store, ".pack").remove(0);
    let bytes = fs::read(&pack).unwrap();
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
        assert!(watched.git.is_empty());
        assert!(watched.log.is_empty());
        assert_eq!(fs::read(&pack).unwrap(), bytes);
        assert_eq!(fs::read_to_string(&keep).unwrap(), reason);
        assert_eq!(fs::read_to_string(&crash).unwrap(), MARKER);
    }
    fs::remove_file(&graph).unwrap();
    assert!(everything(&store) == before);
    assert_eq!(fixture.store().still_here(&set([&gone])), Ok(set([&gone])));
    recover(&mut fixture.store()).unwrap();
    assert!(!fs::exists(&crash).unwrap());
    assert!(!fs::exists(&keep).unwrap());
    prune(&mut host(&fixture.code), &fixture).unwrap();
    assert!(is_clean(&mut host(&fixture.code), &fixture, &kept));
}

// REQ-PRIV-002, REQ-STORE-007: a pack without its index can hold what is to go and what a ref needs.
// With locks the removal gives it the index and prunes it. Without locks repair does both (D94).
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
            let pack = packs(&store, ".pack").remove(0);
            let bytes = fs::read(&pack).unwrap();
            let mut own = Watched::new(site.host());
            let mut of_store = Store::new(&mut own, &site.fixture.layout, Limits::default());
            assert_eq!(of_store.remove_unreferenced(lock), Ok(()));
            if lock == Locked::Unsupported {
                assert!(own.git.is_empty());
                assert!(own.log.is_empty());
                assert_eq!(fs::read(&pack).unwrap(), bytes);
                assert!(packs(&store, ".idx").is_empty());
                let mut of_store = Store::new(&mut own, &site.fixture.layout, Limits::default());
                recover(&mut of_store).unwrap();
                assert_eq!(of_store.has_commit(&gone), Ok(true));
                assert!(!is_clean(&mut own.inner, &site.fixture, &kept));
                prune(&mut own.inner, &site.fixture).unwrap();
            }
            let mut of_store = Store::new(&mut own, &site.fixture.layout, Limits::default());
            assert_eq!(of_store.has_commit(&gone), Ok(false));
            assert!(is_clean(&mut own.inner, &site.fixture, &kept));
            assert_eq!(packs(&store, ".idx").len(), packs(&store, ".pack").len());
        }
    }
}

// REQ-PRIV-002, D94: a young crash report can hold part of a transcript. Without locks repair on the person's
// word takes it away or says why it could not. The check of the store names one that stays.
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
        watched.time = Some(host(&fixture.code).now());
        watched.fault = fault;
        let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
        assert_eq!(own.remove_unreferenced(Locked::Unsupported), Ok(()));
        assert_eq!(fs::read_to_string(&crash).unwrap(), MARKER);
        let done = recover(&mut own);
        let call = format!("remove {crash}");
        let at = watched.log.iter().position(|one| *one == call);
        (done, at.unwrap() + 1)
    };
    let (done, at) = run(None);
    assert_eq!(done, Ok(()));
    assert!(!fs::exists(&crash).unwrap());
    let (done, _) = run(Some((at, Fault::Fails)));
    assert!(matches!(done, Err(StoreError::Host(_))), "{done:?}");
    assert_eq!(fs::read_to_string(&crash).unwrap(), MARKER);
    let mut own = host(&fixture.code);
    let mut of_store = Store::new(&mut own, &fixture.layout, Limits::default());
    assert!(
        of_store
            .unreached()
            .unwrap()
            .unwrap()
            .files
            .contains(&crash)
    );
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

// REQ-PRIV-002: inject a failure at each call of the removal with locks, and each call of recovery
// before the ledger lock file without them. The CLI tests of purge/lockless cover kills during the prune.
#[test]
fn a_removal_in_which_one_call_fails_says_so() {
    let fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let kept = commit_with(&store, 1, STAYS);
    point(&store, 1, &kept);
    let odd = ["fast_import_crash_77", "objects/pack/tmp_pack_Ab12"];
    for lock in [Locked::Held, Locked::Unsupported] {
        let mut failed = 0;
        for call in 1.. {
            commit_with(&store, 2, MARKER);
            fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
            for name in odd {
                fs::write(format!("{store}/{name}"), MARKER).unwrap();
            }
            let mut watched = Watched::new(host(&fixture.code));
            watched.fault = Some((call, Fault::Fails));
            let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
            let done = if lock == Locked::Unsupported {
                assert_eq!(own.remove_unreferenced(lock), Ok(()));
                assert!(watched.git.is_empty());
                assert!(watched.log.is_empty());
                for name in odd {
                    assert_eq!(
                        fs::read_to_string(format!("{store}/{name}")).unwrap(),
                        MARKER
                    );
                }
                let mut own = Store::new(&mut watched, &fixture.layout, Limits::default());
                recover(&mut own).and_then(|()| prune(&mut watched.inner, &fixture))
            } else {
                own.remove_unreferenced(lock)
            };
            if done.is_err() {
                assert!(watched.calls >= call, "{lock:?} {call}: {done:?}");
                failed += 1;
                continue;
            }
            assert!(is_clean(&mut host(&fixture.code), &fixture, &kept));
            for name in odd {
                assert!(
                    !fs::exists(format!("{store}/{name}")).unwrap(),
                    "{call}: {name}"
                );
            }
            if watched.calls < call {
                assert!(failed > 3, "{failed} of {}", watched.calls);
                break;
            }
        }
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
