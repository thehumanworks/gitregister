//! What killed writers leave, and who may take it away when (REQ-STORE-007, DECISIONS D31 and D35).

use std::fs::{self, File};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, UNIX_EPOCH};

use register_core::plan::StorePlan;
use register_host::Leftover::{self, *};
use register_host::{
    Applied, Damaged, Host, HostError, Leftovers, Limits, Locked, NoObjects, Output, Repo, Store,
    StoreError, Tidied, Why,
};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::apply::leftovers;
use crate::make::{adding, link, redacted, session, snapshot};
use crate::plant::git_with;
use crate::reader::{Noted, gits};
use crate::watched::{Fault, Watched, denied};
use crate::{FORMATS, Fixture, host, moves, plant, wait_until};

const HOUR: u64 = 3_600_000_000_000;
/// When everything here was left behind.
const LEFT: u64 = 1_766_430_000_000_000_000;

/// Everything that an interrupted Git leaves, by kind.
const LEFT_FILES: [(Leftover, &str); 19] = [
    (RefLock, "refs/register/ledger.lock"),
    (RefLock, "refs/register/sessions/ab/codex_1.lock"),
    (RefLock, "refs/register/tmp/5-6-7/ledger.lock"),
    (RefLock, "refs/register/tmp/other.lock"),
    (RefLock, "refs/register/a/b/c/d.lock"),
    (PackedRefsLock, "packed-refs.lock"),
    (PackedRefsLock, "packed-refs.new"),
    (GcPid, "gc.pid"),
    (GcLock, "gc.pid.lock"),
    (ConfigLock, "config.lock"),
    (UnfinishedPack, "objects/pack/.tmp-12-pack-ab.pack"),
    (UnfinishedPack, "objects/pack/tmp_pack_Ab12"),
    (UnfinishedPack, "objects/pack/tmp_idx_Ab12"),
    (UnfinishedObject, "objects/ab/tmp_obj_Ab12"),
    (UnfinishedObject, "objects/tmp_obj_Ab12"),
    (Keep, "objects/pack/pack-1.keep"),
    (CrashReport, "fast_import_crash_77"),
    (Signature, "../signing/1766430000000000000-2-3/lock"),
    (
        TemporaryRef,
        "refs/register/tmp/1766430000000000000-2-3/ledger",
    ),
];

/// What looks like it and is not.
const OTHER_FILES: [(&str, &str); 15] = [
    (
        "objects/pack/pack-6.keep",
        "fetch-pack 1234 on workstation\n",
    ),
    ("objects/pack/pack-2.keep", ""),
    ("objects/pack/pack-3.keep", "reason\n"),
    ("objects/pack/pack-4.keep", "fast-import\n"),
    (
        "objects/pack/pack-5.keep",
        "fast-import, and many more words that say why somebody keeps this pack",
    ),
    ("objects/pack/pack-2.pack", "fast-import"),
    ("objects/pack/pack-2.idx", ""),
    ("objects/pack/other.pack", ""),
    ("objects/pack/keep", "fast-import"),
    ("objects/ab/keep.keep", "fast-import"),
    ("objects/ab/lock.lock", ""),
    ("objects/info/tmp_obj_Ab12", ""),
    ("hooks/tmp_pack_Ab12", ""),
    ("refs/other.lock", ""),
    ("old_fast_import_crash_7", ""),
];

fn put(store: &str, path: &str, content: &str) -> String {
    let path = format!("{store}/{path}");
    fs::create_dir_all(path.rsplit_once('/').unwrap().0).unwrap();
    fs::write(&path, content).unwrap();
    let time = UNIX_EPOCH + Duration::from_nanos(LEFT);
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(time).unwrap();
    path
}

/// A host whose clock shows this.
fn at(fixture: &Fixture, time: u64) -> Watched {
    let mut watched = Watched::new(host(&fixture.code));
    watched.time = Some(time);
    watched
}

/// How many there are of each kind.
fn counts(found: &Leftovers) -> Vec<(Leftover, usize)> {
    let all = [
        TemporaryRef,
        RefLock,
        PackedRefsLock,
        GcPid,
        GcLock,
        ConfigLock,
        EmptyObject,
        UnfinishedPack,
        PackWithoutIndex,
        UnfinishedObject,
        Keep,
        CrashReport,
        Signature,
    ];
    let counts = all.map(|kind| (kind, found.of(kind)));
    let some: Vec<_> = counts.into_iter().filter(|(_, count)| *count > 0).collect();
    assert_eq!(found.is_empty(), some.is_empty());
    some
}

/// Who asks for tidying up.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Who {
    WithLock,
    WithoutLocks,
    /// A person who says that nothing else is running.
    Person,
}

fn tidy(watched: &mut Watched, fixture: &Fixture, who: Who) -> Tidied {
    let mut store = Store::new(watched, &fixture.layout, Limits::default());
    let tidied = match who {
        Who::WithLock => store.tidy(Locked::Held),
        Who::WithoutLocks => store.tidy(Locked::Unsupported),
        Who::Person => store.tidy_undisturbed(),
    };
    tidied.unwrap()
}

// REQ-STORE-007: each alone, so that none is found only beside another.
#[test]
fn each_kind_is_found_and_removed() {
    let mut fixture = Fixture::new("sha1");
    let first = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let (store, commit) = (fixture.layout.store(), first.ledger.unwrap());
    let refs = fixture.refs();
    for (kind, path) in LEFT_FILES {
        for who in [Who::WithLock, Who::WithoutLocks, Who::Person] {
            let full = match kind {
                TemporaryRef => {
                    plant::point(&store, path, commit.as_str());
                    format!("{store}/{path}")
                }
                Keep => put(&store, path, "fast-import"),
                _ => put(&store, path, ""),
            };
            // An hour is not more than an hour, and a time that is still to come is no age at all.
            for time in [LEFT - 1, LEFT + HOUR] {
                let mut early = at(&fixture, time);
                let lock = match who {
                    Who::WithoutLocks => Locked::Unsupported,
                    Who::WithLock => Locked::Held,
                    Who::Person => Locked::Busy,
                };
                let mut reader = Store::new(&mut early, &fixture.layout, Limits::default());
                let found = reader.leftovers(lock).unwrap();
                if who != Who::WithoutLocks {
                    assert_eq!(counts(&found), [(kind, 1)], "{path} {who:?}");
                    continue;
                }
                assert_eq!(counts(&found), [], "{path}");
                assert_eq!(tidy(&mut early, &fixture, who), Tidied::default(), "{path}");
                assert!(fs::exists(&full).unwrap(), "{path}");
            }
            let mut late = at(&fixture, LEFT + HOUR + 1);
            let mut reader = Store::new(&mut late, &fixture.layout, Limits::default());
            let found = reader.leftovers(Locked::Unsupported).unwrap();
            assert_eq!(counts(&found), [(kind, 1)], "{path}");
            assert!(fs::exists(&full).unwrap(), "looking removes nothing");
            let expected = Tidied {
                removed: found,
                ..Tidied::default()
            };
            // Only without locks the time matters.
            let time = LEFT + u64::from(who == Who::WithoutLocks) * (HOUR + 1);
            let mut who = who;
            let stays = |who: Who| {
                for time in [time, LEFT + 1000 * HOUR] {
                    let mut late = at(&fixture, time);
                    assert_eq!(tidy(&mut late, &fixture, who), Tidied::default(), "{path}");
                    assert!(fs::exists(&full).unwrap(), "{path}");
                }
            };
            let is_fixed = matches!(kind, RefLock | PackedRefsLock);
            if (who == Who::WithoutLocks && is_fixed)
                || (who != Who::Person && matches!(kind, GcPid | GcLock | ConfigLock))
            {
                // A name that others take again stays, however old the file is, until a person says so (D35). Those of a `git gc`
                // stay with locks too, because a person starts one without the lock of the store (D76).
                stays(who);
                who = Who::Person;
            }
            if kind == GcPid {
                // Only Git can tell whose it is, so nobody's word is enough (D89).
                stays(who);
                fs::remove_file(&full).unwrap();
                continue;
            }
            assert_eq!(
                tidy(&mut at(&fixture, time), &fixture, who),
                expected,
                "{path}"
            );
            assert!(!fs::exists(&full).unwrap(), "{path} {who:?}");
            assert_eq!(leftovers(&fixture), [""; 0], "{path} {who:?}");
            assert_eq!(fixture.refs(), refs);
            let mut after = Store::new(&mut late, &fixture.layout, Limits::default());
            assert!(after.leftovers(Locked::Held).unwrap().is_empty());
        }
    }
}

// REQ-STORE-007: the things of others stay, whoever asks and however old they are.
#[test]
fn what_no_killed_writer_left_stays() {
    let mut fixture = Fixture::new("sha1");
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let store = fixture.layout.store();
    let mut paths: Vec<String> = OTHER_FILES
        .iter()
        .map(|(path, content)| put(&store, path, content))
        .collect();
    // Names of leftovers on things that are no files.
    for path in [
        "refs/register/x.lock",
        "objects/pack/tmp_x",
        "objects/pack/.tmp-x",
        "gc.pid.lock",
        "packed-refs.new",
    ] {
        let path = format!("{store}/{path}");
        fs::create_dir_all(&path).unwrap();
        paths.push(path);
    }
    let link_to_lock = format!("{store}/refs/register/link.lock");
    std::os::unix::fs::symlink("/nowhere", &link_to_lock).unwrap();
    let refs = fixture.refs();
    for who in [Who::WithLock, Who::WithoutLocks, Who::Person] {
        let mut late = at(&fixture, LEFT + 1000 * HOUR);
        let mut reader = Store::new(&mut late, &fixture.layout, Limits::default());
        assert!(reader.leftovers(Locked::Held).unwrap().is_empty());
        assert_eq!(tidy(&mut late, &fixture, who), Tidied::default());
        for path in &paths {
            assert!(fs::exists(path).unwrap(), "{path}");
        }
        assert!(fs::symlink_metadata(&link_to_lock).is_ok());
        assert_eq!(fixture.refs(), refs);
    }
}

// REQ-STORE-007: together they are counted by kind, and an attempt's empty directory goes too.
#[test]
fn everything_goes_at_once_and_is_counted() {
    let mut fixture = Fixture::new("sha256");
    let first = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let store = fixture.layout.store();
    for (kind, path) in LEFT_FILES {
        match kind {
            TemporaryRef => plant::point(&store, path, first.ledger.as_ref().unwrap().as_str()),
            _ => drop(put(&store, path, "fast-import")),
        }
    }
    let run = |time: u64| format!("{store}/refs/register/tmp/{time}-1-2");
    let (old, new) = (run(LEFT), run(LEFT + HOUR));
    let odd = format!("{store}/refs/register/tmp/odd");
    let make = || [&old, &new, &odd].map(|run| fs::create_dir_all(run).unwrap());
    let own_files = [
        (UnfinishedPack, 3),
        (UnfinishedObject, 2),
        (Keep, 1),
        (CrashReport, 1),
        (Signature, 1),
    ];
    let rest = [
        (TemporaryRef, 1),
        (RefLock, 5),
        (PackedRefsLock, 2),
        (GcPid, 1),
        (GcLock, 1),
        (ConfigLock, 1),
    ];
    let mut late = at(&fixture, LEFT + HOUR + 1);
    // Without locks the locks of Git stay (D35), and with them the ref that Git cannot delete meanwhile. They are found.
    let mut reader = Store::new(&mut late, &fixture.layout, Limits::default());
    let found = reader.leftovers(Locked::Unsupported).unwrap();
    assert_eq!(counts(&found), [&rest[..], &own_files].concat());
    let tidied = tidy(&mut late, &fixture, Who::WithoutLocks);
    assert_eq!(counts(&tidied.removed), own_files);
    let refused = HostError::GitFailed {
        operation: "update-ref",
        status: 128,
    };
    assert_eq!(tidied.problem, Some(StoreError::Host(refused)));
    let mut reader = Store::new(&mut late, &fixture.layout, Limits::default());
    let found = reader.leftovers(Locked::Unsupported).unwrap();
    assert_eq!(counts(&found), rest);
    let tidied = tidy(&mut late, &fixture, Who::Person);
    // Nobody removes the `gc.pid`.
    let mut gone = rest.to_vec();
    gone.retain(|(kind, _)| *kind != GcPid);
    assert_eq!((counts(&tidied.removed), tidied.problem), (gone, None));
    assert!(fs::exists(format!("{store}/gc.pid")).unwrap());

    // Where no lock of Git is in the way, everything with a name of its own goes without locks too.
    let is_own = |kind| !matches!(kind, RefLock | PackedRefsLock | GcPid | GcLock | ConfigLock);
    for (kind, path) in LEFT_FILES.into_iter().filter(|(kind, _)| is_own(*kind)) {
        match kind {
            TemporaryRef => plant::point(&store, path, first.ledger.as_ref().unwrap().as_str()),
            _ => drop(put(&store, path, "fast-import")),
        }
    }
    make();
    late.not_utf8 = Some(format!("{store}/refs/register"));
    let tidied = tidy(&mut late, &fixture, Who::WithoutLocks);
    let own = [&[(TemporaryRef, 1)][..], &own_files].concat();
    assert_eq!(counts(&tidied.removed), own);
    assert_eq!((tidied.not_utf8, tidied.problem), (1, None));
    let are_there = || [&old, &new, &odd].map(|run| fs::exists(run).unwrap());
    // Another writer can be about to put a ref into the new one, and the name of the third says nothing.
    assert_eq!(are_there(), [false, true, true]);
    make();
    assert_eq!(tidy(&mut late, &fixture, Who::WithLock).problem, None);
    assert_eq!(are_there(), [false, false, false]);
}

// REQ-STORE-007, REQ-PRIV-002, REQ-PRIV-003: an unrelated write tidies before a later fetch.
// model: Draft.TypeOK
// model: Draft.NoFileForNothing
// model: Draft.OtherSessionStays
#[test]
fn only_abandoned_session_refs_leave_markers() {
    for git in gits() {
        for format in FORMATS {
            let site = Noted::new(format, &git);
            let layout = &site.fixture.layout;
            let store = site.store();
            let drafts = format!("{}/state/drafts", layout.register());
            let [a, b, other, young] = [1, 2, 3, 4].map(session);
            let old = |id: &str| format!("refs/register/tmp/{LEFT}-2-3/{id}");
            let packed = old(a.id().as_str());
            let loose = old(b.id().as_str());
            let foreign = format!("refs/register/tmp/other/{}", other.id().as_str());
            let now = LEFT + 2 * HOUR;
            let live = format!("refs/register/tmp/{now}-2-3/{}", young.id().as_str());
            let commit = plant::commit(&store, &[plant::session_format()]);
            plant::point_packed(&store, packed.as_bytes(), commit.as_str());
            for name in [&loose, &old("ledger"), &foreign, &live] {
                plant::point(&store, name, commit.as_str());
            }
            let mut watched = Watched::new(site.host());
            watched.time = Some(now);
            // At the first delete both markers must already be on disk.
            let markers = [&a, &b].map(|of| format!("{drafts}/{}", of.id().as_str()));
            watched.before = Some((
                "update-ref",
                Box::new(move || {
                    for path in markers {
                        assert!(fs::read(path).unwrap().is_empty());
                    }
                }),
            ));
            let plan = adding(None, vec![link(1, 5, 0)]);
            moves(watched.apply(layout, &plan, Locked::Unsupported));
            assert!(watched.before.is_none());
            let refs = site.fixture.refs();
            assert!(
                !refs.contains(&packed) && !refs.contains(&loose) && !refs.contains(&old("ledger"))
            );
            assert!(refs.contains(&foreign) && refs.contains(&live));
            assert_eq!(fs::read_dir(&drafts).unwrap().count(), 2);
            let mut again = Store::new(&mut watched, layout, Limits::default());
            assert_eq!(again.has_draft_marker(other.id()), Ok(false));
            assert_eq!(again.has_draft_marker(a.id()), Ok(true));
            again.clear_draft_marker(a.id()).unwrap();
            again.clear_draft_marker(a.id()).unwrap();
            assert_eq!(again.has_draft_marker(a.id()), Ok(false));
            assert_eq!(again.has_draft_marker(b.id()), Ok(true));
        }
    }
}

// REQ-STORE-007, REQ-PRIV-002: even a broken ref may be the session's last name.
// model: Draft.EvidenceSurvives
// model: Draft.RetryFinishes
#[test]
fn a_failed_marker_write_leaves_the_draft_for_a_retry() {
    for git in gits() {
        let site = Noted::new("sha1", &git);
        let layout = &site.fixture.layout;
        let mut watched = Watched::new(site.host());
        let mut store = Store::new(&mut watched, layout, Limits::default());
        let commit = plant::commit(&site.store(), &[plant::session_format()]);
        for (of, content) in [(session(1), commit.as_str()), (session(2), "")] {
            let name = format!("refs/register/tmp/1-2-3/{}", of.id().as_str());
            let file = put(&site.store(), &name, content);
            let blocked = put(&layout.register(), "state/drafts", "not a directory");
            assert!(store.has_draft_marker(of.id()).is_err());
            assert!(store.clear_draft_marker(of.id()).is_err());
            for _ in 0..2 {
                assert!(matches!(store.tidy(Locked::Held), Err(StoreError::Host(_))));
                assert_eq!(fs::read_to_string(&file).unwrap(), content);
            }
            fs::remove_file(&blocked).unwrap();
            let tidied = store.tidy(Locked::Held).unwrap();
            assert_eq!(tidied.problem, None);
            assert_eq!(tidied.removed.of(TemporaryRef), 1);
            assert!(!fs::exists(file).unwrap());
            assert_eq!(store.has_draft_marker(of.id()), Ok(true));
            store.clear_draft_marker(of.id()).unwrap();
            fs::remove_dir(blocked).unwrap();
        }
    }
}

// REQ-STORE-007: whoever does not have the lock although there are locks does nothing at all.
#[test]
fn a_busy_store_is_not_tidied() {
    let fixture = Fixture::new("sha1");
    let mut watched = at(&fixture, LEFT);
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    assert_eq!(store.tidy(Locked::Busy), Err(StoreError::Busy));
    assert_eq!(watched.calls, 0);
}

// REQ-STORE-007, REQ-NFR-006: one thing that fails is reported and does not keep the others from going.
#[test]
fn a_failure_does_not_stop_the_rest() {
    let mut fixture = Fixture::new("sha1");
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    fixture.git(&["repack", "-a", "-d", "-q"]);
    let store = fixture.layout.store();
    let paths = [
        "packed-refs.lock",
        "refs/register/ledger.lock",
        "objects/pack/pack-1.keep",
        "objects/tmp_obj_x",
    ];
    let failure = Some(StoreError::Host(HostError::Killed {
        program: "test".to_string(),
        signal: 9,
    }));
    for who in [Who::WithLock, Who::WithoutLocks] {
        let mut calls = 1;
        let mut failed = 0;
        for call in 1.. {
            if call > calls {
                break;
            }
            for path in paths {
                put(&store, path, "fast-import");
            }
            let mut watched = at(&fixture, LEFT + 2 * HOUR);
            watched.fault = Some((call, Fault::Fails));
            let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
            let lock = match who {
                Who::WithLock => Locked::Held,
                _ => Locked::Unsupported,
            };
            let tidied = store.tidy(lock);
            calls = watched.calls;
            // Only the refs have to be readable.
            let Ok(tidied) = tidied else {
                failed += 1;
                // Without locks the two locks of Git stay in any case (D35).
                let staying = 2 * usize::from(who == Who::WithoutLocks);
                assert_eq!(leftovers(&fixture).len(), staying);
                continue;
            };
            assert_eq!(tidied.problem, failure, "{who:?} {call}");
            let left = leftovers(&fixture).len();
            assert!(left < paths.len(), "{who:?} {call}");
            let removed: usize = counts(&tidied.removed).iter().map(|(_, count)| count).sum();
            assert_eq!(removed + left, paths.len(), "{who:?} {call}");
            // The check says that it cannot say, instead of saying that there is nothing.
            let mut watched = at(&fixture, LEFT + 2 * HOUR);
            watched.fault = Some((call.min(5), Fault::Fails));
            let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
            assert_eq!(store.leftovers(lock).err(), failure);
        }
        assert_eq!(failed, 1);
    }
}

/// A plan with a record and a session.
fn plan_of(fixture: &mut Fixture, number: u64) -> StorePlan<'static> {
    adding(fixture.head(), vec![link(number, 1, 0)])
}

// REQ-STORE-007: the next plan has nothing to do with what the killed one was about, and still leaves nothing behind.
#[test]
fn a_write_about_something_else_takes_the_locks_away() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let (of, text) = (session(1), redacted("text"));
    let plan = plan_of(&mut fixture, 1);
    moves(fixture.apply(&plan));
    let mut plan = adding(fixture.head(), vec![]);
    plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
        .unwrap();
    moves(fixture.apply(&plan));
    // Git was killed while it replaced the session.
    let name = session_ref(of.id().as_str()).unwrap();
    for path in [
        &*format!("{name}.lock"),
        "packed-refs.lock",
        "packed-refs.new",
    ] {
        put(&store, path, "");
    }
    let plan = plan_of(&mut fixture, 2);
    moves(fixture.apply(&plan));
    assert_eq!(leftovers(&fixture), [""; 0]);
    // The session can be replaced at once.
    let mut plan = adding(fixture.head(), vec![]);
    let old = crate::session_head(&mut fixture.host, &fixture.layout, &of);
    plan.replace_session(&of, old, vec![snapshot(&of, 2, &text)])
        .unwrap();
    assert_eq!(moves(fixture.apply(&plan)).sessions.len(), 1);
}

// REQ-STORE-007, REQ-NFR-006, DECISIONS D35: on a filesystem without locks, all the way. Each lock alone is in the way at
// any age, until a person says that nothing else is running.
// REQ-LEDGER-001: an interrupted write can leave the new snapshot before its entry.
// model: Store.AnEntryHasItsSnapshot
#[test]
fn without_locks_a_lock_of_git_is_in_the_way_until_a_person_says_that_nothing_is_running() {
    let (of, gone) = (session(1), session(2));
    let text = redacted("text");
    let capture = snapshot(&of, 1, &text);
    let entry = crate::make::entry(&capture.manifest);
    let (one, two) = (link(1, 1, 0), link(2, 1, 0));
    let mut initial = adding(None, vec![one.clone()]);
    initial
        .replace_session(&gone, None, vec![snapshot(&gone, 1, &text)])
        .unwrap();

    // The same plans without an interruption give the exact commits to expect.
    let mut control = Fixture::new("sha1");
    let first = moves(control.store().apply(&initial, Locked::Unsupported));
    let previous = first.sessions[gone.id()].as_ref().unwrap();
    let before = format!(
        "{LEDGER_REF} {}\n{} {}\n",
        first.ledger.as_ref().unwrap().as_str(),
        session_ref(gone.id().as_str()).unwrap(),
        previous.as_str()
    );
    let mut plan = adding(first.ledger.clone(), vec![two.clone(), entry.clone()]);
    plan.replace_session(&of, None, vec![capture.clone()])
        .unwrap();
    plan.delete_session(&gone, previous.clone()).unwrap();
    let complete = moves(control.store().apply(&plan, Locked::Unsupported));
    assert_eq!(complete.sessions.len(), 2);
    assert_eq!(complete.sessions[gone.id()], None);
    let head = complete.ledger.as_ref().unwrap();
    let ledger = control.store().read_ledger(head).unwrap();
    assert_eq!(ledger.len(), 3);
    for record in [&one, &two, &entry] {
        assert_eq!(ledger.get(record.path()).unwrap().known(), Some(record));
    }
    let name = session_ref(of.id().as_str()).unwrap();
    let commit = complete.sessions[of.id()].as_ref().unwrap();
    let installed = format!("{name} {}", commit.as_str());
    let finished = format!("{LEDGER_REF} {}\n{installed}\n", head.as_str());
    assert_eq!(control.refs(), finished);

    let session_lock = format!("{name}.lock");
    let ledger_lock = format!("{LEDGER_REF}.lock");
    let all = [
        &ledger_lock,
        &session_lock,
        "packed-refs.lock",
        "packed-refs.new",
    ];
    // What is reported when all are there is the first of them.
    for stale in [&all[..], &all[..1], &all[1..2], &all[2..3], &all[3..]] {
        let mut fixture = Fixture::new("sha1");
        let store = fixture.layout.store();
        assert_eq!(
            moves(fixture.store().apply(&initial, Locked::Unsupported)),
            first
        );
        // To delete a packed ref Git must rewrite the file. Only packed-refs.new
        // lets the first transaction through and blocks that rewrite in the
        // second. The old ledger and the packed session must stay (D72, D94).
        fixture.git(&["pack-refs", "--all"]);
        assert_eq!(fixture.refs(), before);
        let mut expected: Vec<_> = before.lines().collect();
        let mut remaining = complete.clone();
        if stale == ["packed-refs.new"] {
            expected.push(&installed);
            expected.sort_unstable();
            remaining.sessions.remove(of.id());
        }
        let locks: Vec<String> = stale.iter().map(|path| put(&store, path, "")).collect();
        for time in [LEFT + 1, LEFT + HOUR, LEFT + 1000 * HOUR] {
            let mut watched = at(&fixture, time);
            let error = watched.apply(&fixture.layout, &plan, Locked::Unsupported);
            let error = error.unwrap_err();
            let path = locks[0].clone();
            assert_eq!(error, StoreError::LockedByGit { path });
            let text = error.to_string();
            for part in [&*locks[0], "`git register repair --nothing-running`"] {
                assert!(text.contains(part), "{text}");
            }
            assert!(
                !text.contains("hour") && !text.contains("automatic"),
                "{text}"
            );
            assert!(locks.iter().all(|lock| fs::exists(lock).unwrap()));
            let now = fixture.refs();
            let real = now.lines().filter(|line| !line.contains("/tmp/"));
            assert_eq!(real.collect::<Vec<_>>(), expected, "{stale:?} at {time}");
        }
        let mut later = at(&fixture, LEFT + 1);
        let tidied = tidy(&mut later, &fixture, Who::Person);
        assert_eq!(tidied.problem, None);
        assert!(locks.iter().all(|lock| !fs::exists(lock).unwrap()));
        let moved = moves(later.apply(&fixture.layout, &plan, Locked::Unsupported));
        assert_eq!(moved, remaining);
        assert_eq!(leftovers(&fixture), [""; 0]);
        assert_eq!(fixture.refs(), finished);
        let id = capture.manifest.snapshot_id();
        let read = fixture.store().read_session_content(&of, Some(id));
        assert_eq!(read.unwrap().unwrap().transcript(), Some(text.as_bytes()));
        let replay = moves(later.apply(&fixture.layout, &plan, Locked::Unsupported));
        assert_eq!(replay, register_core::plan::Moves::default());
        assert_eq!(fixture.refs(), finished);
        assert_eq!(leftovers(&fixture), [""; 0]);
    }
}

/// Every file below a directory, with its size.
fn files_below(directory: &str) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path().to_str().unwrap().to_string();
        match entry.file_type().unwrap().is_dir() {
            true => found.extend(files_below(&path)),
            false => found.push((path, entry.metadata().unwrap().len())),
        }
    }
    found.sort();
    found
}

// REQ-STORE-007, REQ-NFR-006, DECISIONS D35: without locks a stale lock of Git stays until a person comes, so what fails
// because of it must not leave more in the store each time.
#[test]
fn without_locks_writes_that_a_lock_stops_leave_nothing_behind() {
    let of = session(1);
    let text = redacted("text");
    let session_lock = format!("{}.lock", session_ref(of.id().as_str()).unwrap());
    let ledger_lock = format!("{LEDGER_REF}.lock");
    for lock in [&ledger_lock, &session_lock, "packed-refs.lock"] {
        let mut fixture = Fixture::new("sha1");
        let store = fixture.layout.store();
        let first = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
        let mut plan = adding(first.ledger.clone(), vec![link(2, 1, 0)]);
        plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
            .unwrap();
        let path = put(&store, lock, "");
        let before = files_below(&store);
        for time in 0..10 {
            let mut watched = at(&fixture, LEFT + time * HOUR);
            let applied = watched.apply(&fixture.layout, &plan, Locked::Unsupported);
            let path = path.clone();
            assert_eq!(applied, Err(StoreError::LockedByGit { path }));
            assert_eq!(files_below(&store), before, "{lock}");
            let ran = |word: &str| {
                watched
                    .git
                    .iter()
                    .any(|(args, _)| args.contains(&word.into()))
            };
            assert!(!ran("fast-import") && !ran("update-ref"), "{lock}");
        }
        // A plan without anything to create, and one that is out of date, hear what they always did.
        let same = adding(first.ledger.clone(), vec![link(1, 1, 0)]);
        let mut watched = at(&fixture, LEFT);
        let applied = watched.apply(&fixture.layout, &same, Locked::Unsupported);
        assert_eq!(applied, Ok(Applied::Done(Default::default())), "{lock}");
        let late = adding(None, vec![link(3, 1, 0)]);
        let applied = watched.apply(&fixture.layout, &late, Locked::Unsupported);
        assert_eq!(applied, Ok(Applied::Moved), "{lock}");
        // With the lock of the store, whoever writes takes it away.
        assert!(moves(fixture.apply(&plan)).ledger.is_some());
        assert!(!fs::exists(&path).unwrap());
    }
}

// REQ-STORE-007, REQ-NFR-006, DECISIONS D35: a fixed name that is not in the way of this plan stops nothing.
#[test]
fn without_locks_a_lock_of_something_else_stops_no_write() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let other = session_ref(session(9).id().as_str()).unwrap();
    let paths = [
        format!("{other}.lock"),
        "refs/register/tmp/5-6-7/ledger.lock".to_string(),
        "packed-refs.new".to_string(),
    ];
    let paths = paths.map(|path| put(&store, &path, ""));
    let plan = plan_of(&mut fixture, 2);
    let mut watched = at(&fixture, LEFT + 1000 * HOUR);
    let moved = moves(watched.apply(&fixture.layout, &plan, Locked::Unsupported));
    assert!(moved.ledger.is_some());
    assert!(paths.iter().all(|path| fs::exists(path).unwrap()));
}

// REQ-STORE-007, REQ-NFR-006: the lock of a writer at work is gone a moment later. It is looked at again before anything
// fails because of it.
#[test]
fn without_locks_a_lock_that_goes_meanwhile_stops_no_write() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let plan = plan_of(&mut fixture, 2);
    let path = put(&store, &format!("{LEDGER_REF}.lock"), "");
    let mut watched = at(&fixture, LEFT);
    watched.before = Some(("cat-file", Box::new(move || fs::remove_file(path).unwrap())));
    let moved = moves(watched.apply(&fixture.layout, &plan, Locked::Unsupported));
    assert!(moved.ledger.is_some());
}

// REQ-STORE-007: what has a name of its own is in nobody's way. The write goes through at once, and takes it away when it
// is more than an hour old.
#[test]
fn without_locks_a_write_takes_away_what_has_its_own_name_after_an_hour() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let first = moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let old_ref = format!("refs/register/tmp/{LEFT}-2-3/ledger");
    plant::point(&store, &old_ref, first.ledger.unwrap().as_str());
    let pack = put(&store, "objects/pack/tmp_pack_Ab12", "");
    let both = [format!("{store}/{old_ref}"), pack];
    for (number, time, stays) in [(2, LEFT + HOUR, true), (3, LEFT + HOUR + 1, false)] {
        let plan = plan_of(&mut fixture, number);
        let mut watched = at(&fixture, time);
        let moved = moves(watched.apply(&fixture.layout, &plan, Locked::Unsupported));
        assert!(moved.ledger.is_some());
        for path in &both {
            assert_eq!(fs::exists(path).unwrap(), stays, "{path}");
        }
    }
    assert_eq!(leftovers(&fixture), [""; 0]);
}

// REQ-STORE-007, REQ-NFR-006: with the lock, a Git lock that comes after tidying up belongs to somebody at work.
#[test]
fn a_lock_that_comes_during_the_write_is_reported_and_stays() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let plan = plan_of(&mut fixture, 1);
    moves(fixture.apply(&plan));
    let plan = plan_of(&mut fixture, 2);
    let path = format!("{store}/{LEDGER_REF}.lock");
    let mut watched = Watched::new(host(&fixture.code));
    let of_somebody = path.clone();
    watched.before = Some((
        "update-ref",
        Box::new(move || fs::write(of_somebody, "").unwrap()),
    ));
    let error = watched.apply(&fixture.layout, &plan, Locked::Held);
    assert_eq!(error, Err(StoreError::LockedByGit { path: path.clone() }));
    assert!(fs::exists(&path).unwrap());
    moves(fixture.apply(&plan));
    assert_eq!(leftovers(&fixture), [""; 0]);
}

// REQ-STORE-007: a pack that somebody keeps on purpose is kept, and can be read.
#[test]
fn a_pack_that_somebody_keeps_stays() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let blob = plant::object(&store, "blob", b"kept on purpose");
    let pack = Command::new("git")
        .envs([crate::support::ceiling()])
        .args(["pack-objects", "--stdout", "-q"])
        .current_dir(&store)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut git| {
            git.stdin
                .take()
                .unwrap()
                .write_all(format!("{blob}\n").as_bytes())?;
            git.wait_with_output()
        });
    let pack = pack.unwrap().stdout;
    let printed = plant::git_with(&store, &["index-pack", "--stdin", "--keep=reason"], &pack);
    let name = printed.trim_end().strip_prefix("keep\t").unwrap();
    let keep = format!("{store}/objects/pack/pack-{name}.keep");
    assert!(fs::exists(&keep).unwrap());
    // From now on only the pack has it.
    fs::remove_file(format!("{store}/objects/{}/{}", &blob[..2], &blob[2..])).unwrap();
    for number in 1..3 {
        let plan = plan_of(&mut fixture, number);
        moves(fixture.apply(&plan));
        assert_eq!(fs::read(&keep).unwrap(), b"reason\n");
        fixture.git(&["repack", "-a", "-d", "-q"]);
        assert_eq!(fixture.git(&["cat-file", "blob", &blob]), "kept on purpose");
    }
}

// REQ-STORE-007: the word in the file is Git's, so a real `fast-import` has to show it.
#[test]
fn the_file_with_which_fast_import_keeps_its_pack_is_known() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let mut git = Command::new("git")
        .envs([crate::support::ceiling()])
        .args(["-c", "fastimport.unpackLimit=0", "fast-import", "--quiet"])
        .current_dir(&store)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = git.stdin.take().unwrap();
    // At a checkpoint the pack is finished and kept. The next one is begun.
    input
        .write_all(b"blob\nmark :1\ndata 4\nkept\ncheckpoint\nblob\ndata 4\nmore\n")
        .unwrap();
    input.flush().unwrap();
    let packs = format!("{store}/objects/pack");
    let names = || -> Vec<String> {
        let entries = fs::read_dir(&packs).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.collect()
    };
    let is_there = |test: &dyn Fn(&str) -> bool| names().iter().any(|name| test(name));
    wait_until("a kept pack and one that is not finished", || {
        is_there(&|name| name.ends_with(".idx") && !name.starts_with("tmp_"))
            && is_there(&|name| name.ends_with(".keep"))
            && is_there(&|name| name.starts_with("tmp_pack_"))
    });
    git.kill().unwrap();
    git.wait().unwrap();
    let found = fixture.store().leftovers(Locked::Held).unwrap();
    assert_eq!(counts(&found), [(UnfinishedPack, 1), (Keep, 1)]);
    let tidied = fixture.store().tidy(Locked::Held).unwrap();
    assert_eq!(tidied.removed, found);
    assert_eq!(leftovers(&fixture), [""; 0]);
    let of_blob = plant::git_with(&store, &["hash-object", "--stdin"], b"kept");
    assert_eq!(
        fixture.git(&["cat-file", "blob", of_blob.trim_end()]),
        "kept"
    );
}

// REQ-STORE-007: a real file and the real clock, which a wrong unit of either would show.
#[test]
fn the_age_is_that_of_the_file_and_the_clock_of_the_host() {
    let fixture = Fixture::new("sha1");
    let path = format!("{}/objects/pack/tmp_pack_x", fixture.layout.store());
    fs::create_dir_all(path.rsplit_once('/').unwrap().0).unwrap();
    fs::write(&path, "").unwrap();
    let mut watched = Watched::new(host(&fixture.code));
    assert_eq!(
        tidy(&mut watched, &fixture, Who::WithoutLocks),
        Tidied::default()
    );
    watched.time = Some(watched.inner.now() + HOUR + HOUR / 60);
    let tidied = tidy(&mut watched, &fixture, Who::WithoutLocks);
    assert_eq!(counts(&tidied.removed), [(UnfinishedPack, 1)]);
}

// REQ-STORE-007: a file that somebody else takes away while this looks is no problem.
#[test]
fn what_vanishes_meanwhile_is_no_problem() {
    let fixture = Fixture::new("sha1");
    for who in [Who::WithLock, Who::WithoutLocks] {
        let store = fixture.layout.store();
        let path = put(&store, "objects/pack/pack-1.keep", "fast-import");
        let mut watched = at(&fixture, LEFT + 2 * HOUR);
        watched.vanishes = Some(path);
        assert_eq!(tidy(&mut watched, &fixture, who), Tidied::default());
        assert_eq!(watched.vanishes, None);
    }
    let path = put(&fixture.layout.store(), "objects/pack/tmp_pack_x", "");
    let mut watched = at(&fixture, LEFT + 2 * HOUR);
    watched.vanishes = Some(path);
    let tidied = tidy(&mut watched, &fixture, Who::WithoutLocks);
    assert_eq!(tidied, Tidied::default());
    assert_eq!(watched.vanishes, None);
    // A lock of Git is only looked at to count it.
    let path = put(&fixture.layout.store(), "packed-refs.lock", "");
    watched.vanishes = Some(path);
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    assert!(store.leftovers(Locked::Unsupported).unwrap().is_empty());
    assert_eq!(watched.vanishes, None);
}

// REQ-STORE-007: the directory of a signature goes while this takes it away: its own run ends, or another command is at the same.
// model: Signing.NothingStaysOfAKilledRun
#[test]
fn a_directory_of_a_signature_that_goes_meanwhile_is_no_problem() {
    let fixture = Fixture::new("sha1");
    let run = "../signing/1766430000000000000-2-3";
    let own = format!("{}/{run}", fixture.layout.store());
    for who in [Who::WithLock, Who::WithoutLocks, Who::Person] {
        let (mut calls, mut of_directory) = (1, 0);
        for call in 1.. {
            if call > calls {
                break;
            }
            for name in ["about", "lock", "pack/pack-1.pack"] {
                put(&fixture.layout.store(), &format!("{run}/{name}"), "");
            }
            let mut watched = at(&fixture, LEFT + 2 * HOUR);
            let gone = own.clone();
            watched.before_call = Some((
                call,
                Box::new(move || {
                    let _ = fs::remove_dir_all(gone);
                }),
            ));
            let tidied = tidy(&mut watched, &fixture, who);
            assert_eq!(tidied.problem, None, "{who:?} {call}: {:#?}", watched.log);
            assert!(!fs::exists(&own).unwrap());
            of_directory += usize::from(watched.log[call - 1].contains("/signing/"));
            calls = watched.calls;
        }
        assert!(of_directory > 5, "{of_directory} of {calls}");
    }
}

// REQ-STORE-007: a transaction that fails is explained by a lock only when there is one, and what cannot be looked at is
// said.
#[test]
fn a_transaction_that_fails_for_no_reason_that_can_be_seen() {
    let fixture = Fixture::new("sha1");
    let lock = format!("{}/refs/register/ledger.lock", fixture.layout.store());
    let failed = HostError::GitFailed {
        operation: "update-ref",
        status: 128,
    };
    for (path, expected) in [(None, failed), (Some(lock.clone()), denied(&lock))] {
        let mut watched = at(&fixture, LEFT);
        watched.denied = path;
        let printed = Output {
            status: 128,
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        watched.answer = Some(("update-ref", printed));
        let plan = adding(None, vec![link(1, 1, 0)]);
        let applied = watched.apply(&fixture.layout, &plan, Locked::Held);
        assert_eq!(applied, Err(StoreError::Host(expected)));
        assert_eq!(fixture.refs(), "");
    }
}

/// What the directory of the register has in it.
fn in_register(fixture: &Fixture) -> Vec<String> {
    let names = fs::read_dir(fixture.layout.register()).unwrap();
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

// REQ-STORE-007, DECISIONS D96 point 7: which files are no object, with both Gits and both hash functions. Git ends at some of them, one
// after the other and at both ends, and the names after each are asked again. Only what loses nothing goes, and the question leaves
// nothing beside the store.
#[test]
fn git_says_which_files_are_no_object() {
    // `blob` with a bit turned, in a block of `zlib` that is not packed.
    let stops = b"\x78\x01\x01\x0c\x00\xf3\xffblnb 5\0hello\x19\xa0\x04\x08";
    for git in gits() {
        for format in FORMATS {
            let mut noted = Noted::new(format, &git);
            let fixture = &mut noted.fixture;
            moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
            let store = fixture.layout.store();
            let digits = if format == "sha1" { 38 } else { 62 };
            let path = |two: &str| format!("objects/{two}/{}", "1".repeat(digits));
            let all = [
                ("00", &stops[..]),
                ("01", b""),
                ("02", b"garbage"),
                ("03", stops),
                ("04", stops),
                ("05", b"\x78\x01"),
                ("fe", b""),
                ("ff", stops),
            ];
            for (two, content) in all {
                put(&store, &path(two), "");
                fs::write(format!("{store}/{}", path(two)), content).unwrap();
            }
            // These have no name of an object.
            for other in ["objects/03/xyz", "objects/xy/11", "objects/FF/11"] {
                put(&store, other, "");
            }
            // And this is one that a ref needs, of which nothing else is left.
            let args = ["rev-parse", "refs/register/ledger:format"];
            let needed = git_with(&store, &args, b"");
            let (start, end) = needed.trim().split_at(2);
            let needed = format!("objects/{start}/{end}");
            fs::remove_file(format!("{store}/{needed}")).unwrap();
            put(&store, &needed, "garbage");

            let before = in_register(&noted.fixture);
            let mut host = noted.host();
            let mut asked = Store::new(&mut host, &noted.fixture.layout, Limits::default());
            let mut every: Vec<String> = all.iter().map(|(two, _)| path(two)).collect();
            every.push(needed.clone());
            every.sort();
            assert_eq!(asked.no_objects().unwrap(), every, "{format}");

            let stay = |two: &str| Damaged {
                path: path(two),
                why: Why::GitStops,
            };
            let mut stay = vec![stay("00"), stay("03"), stay("04"), stay("ff")];
            stay.push(Damaged {
                path: needed,
                why: Why::LastTrace,
            });
            stay.sort_by(|one, other| one.path.cmp(&other.path));
            let found = NoObjects { removed: 4, stay };
            assert_eq!(asked.remove_no_objects().unwrap(), found, "{format}");
            let again = NoObjects {
                removed: 0,
                ..found
            };
            assert_eq!(asked.remove_no_objects().unwrap(), again, "{format}");
            assert_eq!(in_register(&noted.fixture), before);
            assert!(fs::exists(format!("{store}/objects/xy/11")).unwrap());
        }
    }
}

// REQ-STORE-004, REQ-STORE-007: on a part of the store runs nothing but the two questions about objects, because everything else could
// write through the links. What a killed one left goes with the next creator, and what its links lead to stays.
#[test]
fn a_part_of_the_store_is_only_read() {
    let mut fixture = Fixture::new("sha1");
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let mut host = host(&fixture.code);
    for repo in [Repo::Loose, Repo::Packs] {
        for args in [
            &["gc"][..],
            &["cat-file", "--batch-all-objects", "--batch-check"],
            &["update-ref", "--stdin"],
        ] {
            let command = args[0].to_string();
            assert_eq!(
                host.git(repo, args, b""),
                Err(HostError::NotReading { command })
            );
        }
    }
    let store = fixture.layout.store();
    let left = format!("{}/store.git.new.1.0", fixture.layout.register());
    fs::create_dir_all(format!("{left}/objects")).unwrap();
    std::os::unix::fs::symlink(format!("{store}/refs"), format!("{left}/objects/00")).unwrap();
    wait_until("the part is gone", || {
        host.ensure_store().unwrap();
        !fs::exists(&left).unwrap()
    });
    assert!(fs::exists(format!("{store}/{LEDGER_REF}")).unwrap());
}

// REQ-STORE-007, D96 point 10. A killed writer left an empty file with the
// name of the blob, tree or commit that will be written next.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_write_over_an_empty_file_can_be_read() {
    for program in gits() {
        for format in FORMATS {
            let mut wanted = Fixture::new(format);
            let plan = adding(None, vec![link(1, 1, 0)]);
            let commit = moves(wanted.apply(&plan)).ledger.unwrap();
            let objects = wanted.git(&["rev-list", "--objects", "--all"]);
            for line in objects.lines() {
                let id = line.split_whitespace().next().unwrap();
                let noted = Noted::new(format, &program);
                let path = format!("objects/{}/{}", &id[..2], &id[2..]);
                put(&noted.store(), &path, "");
                let mut host = noted.host();
                let mut store = Store::new(&mut host, &noted.fixture.layout, Limits::default());
                let written = moves(store.apply(&plan, Locked::Held)).ledger.unwrap();
                assert_eq!(written, commit, "{program:?}, {id}");
                assert_eq!(
                    noted.fixture.git(&["rev-list", "--objects", "--all"]),
                    objects
                );
                assert!(
                    !noted.fixture.git(&["cat-file", "-p", id]).is_empty(),
                    "{id}"
                );
            }
        }
    }
}

// REQ-STORE-007, D35, D96. Its name is fixed, but is no reason to refuse a write.
// model: Store.OnlyLeftoversAreRemoved, Store.ACommandFailsForAReason
#[test]
fn an_empty_file_waits_for_the_word_without_locks() {
    for program in gits() {
        for format in FORMATS {
            let noted = Noted::new(format, &program);
            let bytes = if format == "sha1" { 19 } else { 31 };
            let path = format!("objects/12/{}", "ab".repeat(bytes));
            let empty = put(&noted.store(), &path, "");
            let other = put(&noted.store(), &format!("{path}a"), "");
            let mut host = noted.host();
            let mut store = Store::new(&mut host, &noted.fixture.layout, Limits::default());
            assert_eq!(store.leftovers(Locked::Held).unwrap().of(EmptyObject), 1);
            assert_eq!(
                store
                    .tidy(Locked::Unsupported)
                    .unwrap()
                    .removed
                    .of(EmptyObject),
                0
            );
            moves(store.apply(&adding(None, vec![link(1, 1, 0)]), Locked::Unsupported));
            assert!(fs::exists(&empty).unwrap());
            assert_eq!(store.tidy_undisturbed().unwrap().removed.of(EmptyObject), 1);
            assert!(!fs::exists(&empty).unwrap());
            assert!(fs::exists(other).unwrap());
        }
    }
}
