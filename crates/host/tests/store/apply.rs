//! Writing plans, without faults and without a second writer.

use std::collections::BTreeSet;
use std::fs;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::Ledger;
use register_core::plan::{BlobId, Moves, Snapshot, StorePlan, Transcript, Word};
use register_core::record::Record;
use register_host::{Applied, HostError, Limits, Locked, Output, Store, StoreError};
use register_kernel::names::LEDGER_REF;

use crate::make::{self, adding, at, entry, link, redacted, session, snapshot, tombstone};
use crate::plant::{self, file, ledger_format, record_path};
use crate::read::{Numbers, any_record};
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host, moves, session_head};

/// Adds records to the ledger as it is now.
fn add(fixture: &mut Fixture, records: Vec<Record>) -> Option<CommitId> {
    let plan = adding(fixture.head(), records);
    moves(fixture.apply(&plan)).ledger
}

/// The records of the ledger as it is now.
fn records(fixture: &mut Fixture) -> Ledger {
    let head = fixture.head().unwrap();
    fixture.store().read_ledger(&head).unwrap()
}

fn paths(ledger: &Ledger) -> Vec<&str> {
    let paths = ledger.files().map(|(path, _)| path);
    paths.filter(|path| *path != "format").collect()
}

/// Every ledger commit from `head` back has all records of its parents (REQ-LEDGER-001). Gives how many there are.
pub fn check_history(fixture: &mut Fixture, head: &CommitId) -> usize {
    let lines = fixture.git(&["rev-list", "--parents", head.as_str()]);
    for line in lines.lines() {
        let mut ids = line.split(' ').map(|id| CommitId::new(id).unwrap());
        let child = ids.next().unwrap();
        let ledger = fixture.store().read_ledger(&child).unwrap();
        for parent in ids {
            let parent = fixture.store().read_ledger(&parent).unwrap();
            assert_eq!(ledger.extends(&parent), Ok(()));
        }
    }
    lines.lines().count()
}

// REQ-STORE-002, REQ-STORE-006, REQ-LEDGER-001
#[test]
fn records_are_added_in_commits_of_their_own() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (one, two) = (link(1, 1, 0), link(2, 1, 0));
        let first = add(&mut fixture, vec![one.clone()]).unwrap();
        assert_eq!(fixture.head().as_ref(), Some(&first));
        let second = add(&mut fixture, vec![one.clone(), two.clone()]).unwrap();
        assert_ne!(first, second);
        let ledger = records(&mut fixture);
        assert_eq!(ledger.len(), 2);
        for record in [&one, &two] {
            assert_eq!(ledger.get(record.path()).unwrap().known(), Some(record));
        }
        let parents = format!(
            "{} {}\n{}\n",
            second.as_str(),
            first.as_str(),
            first.as_str()
        );
        assert_eq!(
            fixture.git(&["rev-list", "--parents", second.as_str()]),
            parents
        );
        let changed = [
            "diff-tree",
            "-r",
            "--name-status",
            first.as_str(),
            second.as_str(),
        ];
        assert_eq!(fixture.git(&changed), format!("A\t{}\n", two.path()));
        let text = fixture.git(&["cat-file", "commit", second.as_str()]);
        let (_, text) = text.split_once("\nauthor ").unwrap();
        let who = "gitregister <gitregister@localhost> 1766430100 +0000";
        assert_eq!(text, format!("{who}\ncommitter {who}\n\nrecords\n"));
        assert_eq!(
            fixture.refs(),
            format!("{LEDGER_REF} {}\n", second.as_str())
        );
        fixture.git(&["fsck", "--strict"]);
    }
}

// REQ-STORE-007: a plan with nothing new makes no commit, whether the ledger moved meanwhile or not.
#[test]
fn what_is_there_already_is_not_written_again() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (of, text) = (session(1), redacted("text"));
        let one = snapshot(&of, 1, &text);
        let mut plan = adding(None, vec![link(1, 1, 0), entry(&one.manifest)]);
        plan.replace_session(&of, None, vec![one.clone()]).unwrap();
        let first = moves(fixture.apply(&plan));
        assert!(first.ledger.is_some() && first.sessions.len() == 1);
        assert_eq!(fixture.store().has_draft_marker(of.id()), Ok(false));
        let refs = fixture.refs();

        // The same plan, which was computed when there was no ledger.
        assert_eq!(moves(fixture.apply(&plan)), Moves::default());
        assert_eq!(fixture.refs(), refs);
        // D112: neither a successful capture nor its replay abandoned the session.
        assert_eq!(fixture.store().has_draft_marker(of.id()), Ok(false));
        // Another process went on.
        let second = add(&mut fixture, vec![link(2, 1, 0)]).unwrap();
        assert_eq!(moves(fixture.apply(&plan)), Moves::default());
        assert_eq!(fixture.head(), Some(second.clone()));
        // Only a part is there: the plan is out of date.
        let more = adding(first.ledger, vec![link(1, 1, 0), link(3, 1, 0)]);
        assert_eq!(fixture.apply(&more), Ok(Applied::Moved));
        assert_eq!(fixture.head(), Some(second));

        // More paths than are looked up one by one.
        let many: Vec<Record> = (0..1200).map(|number| link(number, 1, 0)).collect();
        add(&mut fixture, many.clone()).unwrap();
        assert_eq!(records(&mut fixture).len(), 1201);
        assert_eq!(add(&mut fixture, many), None);
    }
}

// REQ-STORE-007
#[test]
fn an_empty_plan_and_a_busy_store_run_nothing() {
    use register_host::fake::FakeHost;
    let fixture = Fixture::new("sha1");
    let mut fake = FakeHost::new();
    let mut store = Store::new(&mut fake, &fixture.layout, Limits::default());
    let empty = Ledger::new();
    let merge = StorePlan::merge(Some(make::commit(1)), at(0), make::commit(2), &empty);
    for plan in [
        adding(None, vec![]),
        adding(Some(make::commit(1)), vec![]),
        merge,
    ] {
        assert_eq!(moves(store.apply(&plan, Locked::Held)), Moves::default());
    }
    let plan = adding(None, vec![link(1, 1, 0)]);
    assert_eq!(store.apply(&plan, Locked::Busy), Err(StoreError::Busy));
    assert_eq!(fake.unexpected(), []);
}

// REQ-STORE-007
#[test]
fn a_plan_from_another_state_moves_nothing() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (of, texts) = (session(1), [redacted("a"), redacted("b"), redacted("c")]);
        let one = |number: usize| snapshot(&of, number as u64, &texts[number]);
        let mut plan = adding(None, vec![link(1, 1, 0)]);
        plan.replace_session(&of, None, vec![one(0)]).unwrap();
        let first = moves(fixture.apply(&plan));
        let (ledger, old) = (first.ledger, first.sessions[of.id()].clone());
        let mut plan = adding(ledger.clone(), vec![]);
        plan.replace_session(&of, old.clone(), vec![one(1)])
            .unwrap();
        let second = moves(fixture.apply(&plan));
        assert_eq!(second.ledger, None);
        let new = second.sessions[of.id()].clone();
        let refs = fixture.refs();

        let mut late = vec![adding(None, vec![link(9, 1, 0)])];
        late.push(adding(Some(new.clone().unwrap()), vec![link(9, 1, 0)]));
        for (base, at) in [
            (&ledger, &old),
            (&ledger, &None),
            (&None, &new),
            (&old, &new),
        ] {
            let mut plan = adding(base.clone(), vec![]);
            plan.replace_session(&of, at.clone(), vec![one(2)]).unwrap();
            late.push(plan);
            let mut both = adding(base.clone(), vec![link(9, 1, 0)]);
            both.replace_session(&of, at.clone(), vec![one(2)]).unwrap();
            late.push(both);
        }
        let mut deletion = adding(ledger.clone(), vec![]);
        deletion.delete_session(&of, old.clone().unwrap()).unwrap();
        late.push(deletion);
        // A session that is planned as new, and is there.
        for plan in &late {
            for applied in [
                fixture.apply(plan),
                fixture.store().apply(plan, Locked::Unsupported),
            ] {
                assert_eq!(applied, Ok(Applied::Moved));
                assert_eq!(fixture.refs(), refs, "no temporary ref stays either");
            }
        }
        // From the state as it is the same is done.
        let mut plan = adding(ledger, vec![]);
        plan.delete_session(&of, new.unwrap()).unwrap();
        let moved = moves(fixture.store().apply(&plan, Locked::Unsupported));
        assert_eq!(moved.sessions[of.id()], None);
        let gone = session_head(&mut fixture.host, &fixture.layout, &of);
        assert_eq!(gone, None);
        assert_eq!(moves(fixture.apply(&plan)), Moves::default());
    }
}

// REQ-STORE-002, REQ-PRIV-002: nothing leads to the old content of a session (DECISIONS D14).
#[test]
fn a_session_is_replaced_and_not_appended_to() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (of, texts) = (session(1), [redacted("old text"), redacted("new text")]);
        let snapshots = [snapshot(&of, 1, &texts[0]), snapshot(&of, 2, &texts[1])];
        let mut plan = adding(None, vec![]);
        plan.replace_session(&of, None, vec![snapshots[0].clone()])
            .unwrap();
        let first = moves(fixture.apply(&plan));
        let old = first.sessions[of.id()].clone().unwrap();

        // Once with the old snapshot kept as it is, and once without it.
        let read = fixture.store().read_session(&of).unwrap().unwrap();
        let kept = read.kept(snapshots[0].manifest.snapshot_id()).unwrap();
        let mut plan = adding(None, vec![]);
        let both = vec![kept, snapshots[1].clone()];
        plan.replace_session(&of, Some(old.clone()), both).unwrap();
        let second = moves(fixture.apply(&plan));
        let both = second.sessions[of.id()].clone().unwrap();
        let mut plan = adding(None, vec![]);
        // The commit that new content for both would give, too.
        plan.replace_session(&of, None, snapshots.to_vec()).unwrap();
        assert_eq!(moves(fixture.apply(&plan)), Moves::default());
        for (one, text) in snapshots.iter().zip(&texts) {
            let id = one.manifest.snapshot_id();
            let content = fixture.store().read_session_content(&of, Some(id));
            assert_eq!(
                content.unwrap().unwrap().transcript(),
                Some(text.as_bytes())
            );
        }
        let mut plan = adding(None, vec![]);
        plan.replace_session(&of, Some(both.clone()), vec![snapshots[1].clone()])
            .unwrap();
        let third = moves(fixture.apply(&plan));
        let new = third.sessions[of.id()].clone().unwrap();

        assert_eq!(
            fixture.git(&["rev-list", "--all"]),
            format!("{}\n", new.as_str())
        );
        let reachable = fixture.git(&["rev-list", "--all", "--objects", "--reflog"]);
        let blob = plant::object(&fixture.layout.store(), "blob", b"old text");
        assert!(!reachable.contains(&blob) && !reachable.contains(both.as_str()));
        let logs = format!("{}/logs", fixture.layout.store());
        assert!(!fs::exists(logs).unwrap());
    }
}

// REQ-NFR-004, REQ-STORE-007: a large import keeps its pack, with the same objects as an unpacked import.
#[test]
fn a_large_import_keeps_the_same_objects_in_a_pack() {
    let of = session(1);
    let text = redacted(&"x".repeat(16 * 1024 * 1024));
    let large = snapshot(&of, 1, &text);
    let mut plan = adding(None, vec![entry(&large.manifest)]);
    plan.replace_session(&of, None, vec![large.clone()])
        .unwrap();
    let missing = Snapshot {
        manifest: make::manifest(&of, 2, b"missing"),
        transcript: Transcript::Kept(BlobId::new(&"1".repeat(40)).unwrap()),
    };
    let mut bad = adding(None, vec![]);
    bad.replace_session(&of, None, vec![large, missing])
        .unwrap();

    for git in crate::reader::gits() {
        let failed = crate::reader::Noted::new("sha1", &git);
        let error = Watched::new(failed.host())
            .apply(&failed.fixture.layout, &bad, Locked::Held)
            .unwrap_err();
        assert_eq!(
            error,
            StoreError::Host(HostError::GitFailed {
                operation: "fast-import",
                status: 128,
            })
        );
        assert!(failed.fixture.refs().is_empty());
        assert!(leftovers(&failed.fixture).is_empty());

        // A failed Git can already have written unreachable objects. Compare two empty stores.
        let site = crate::reader::Noted::new("sha1", &git);
        let mut watched = Watched::new(site.host());
        let fixture = &site.fixture;
        moves(watched.apply(&fixture.layout, &plan, Locked::Held));
        let (_, stream) = watched
            .git
            .iter()
            .find(|(args, _)| args.iter().any(|s| s == "fast-import"))
            .unwrap();
        let other = Fixture::new("sha1");
        let old = [
            "-c",
            "core.fsync=loose-object",
            "-c",
            "pack.compression=1",
            "fast-import",
            "--depth=0",
            "--quiet",
        ];
        plant::git_with(&other.layout.store(), &old, stream);
        let all = ["cat-file", "--batch-all-objects", "--batch-check"];
        assert_eq!(fixture.git(&all), other.git(&all));
        assert!(
            fixture
                .git(&["count-objects", "-v"])
                .lines()
                .any(|line| line == "packs: 1")
        );
        assert!(leftovers(fixture).is_empty());
    }
}

// REQ-STORE-007: a snapshot cannot be kept that the store does not have. The report of Git's failure goes unread.
#[test]
fn a_failed_import_leaves_nothing_behind() {
    let mut fixture = Fixture::new("sha1");
    let of = session(1);
    let kept = Snapshot {
        manifest: make::manifest(&of, 1, b"text"),
        transcript: Transcript::Kept(BlobId::new(&"1".repeat(40)).unwrap()),
    };
    let mut plan = adding(None, vec![link(1, 1, 0)]);
    plan.replace_session(&of, None, vec![kept]).unwrap();
    let error = fixture.apply(&plan).unwrap_err();
    let (operation, status) = ("fast-import", 128);
    let expected = StoreError::Host(HostError::GitFailed { operation, status });
    assert_eq!(error, expected);
    assert_eq!(fixture.refs(), "");
    assert_eq!(leftovers(&fixture), [""; 0]);
}

/// The files in the store that only an interrupted Git leaves.
pub fn leftovers(fixture: &Fixture) -> Vec<String> {
    let mut files = Default::default();
    let store = fixture.layout.store();
    crate::support::collect(store.as_ref(), "/none".as_ref(), &mut files);
    let names = files.keys().map(|path| path.to_str().unwrap().to_string());
    names
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap();
            name.starts_with("fast_import_crash_")
                || name.contains("tmp_")
                || name.ends_with(".lock")
                || name.ends_with(".keep")
                || path.contains("/refs/register/tmp/")
        })
        .collect()
}

// REQ-LEDGER-002, REQ-NFR-007: the union of two ledgers, with both as parents.
#[test]
fn a_merge_has_the_records_of_both_ledgers() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let (both, ours, theirs) = (link(1, 1, 0), link(2, 1, 0), link(3, 1, 0));
        let newer = r#"{"t":"note","v":1}"#;
        let newer_path = record_path("notes", make::commit(1).as_str(), newer.as_bytes());
        let files = [&both, &theirs].map(|record| file(record.path(), record.encode()));
        let files = [&files[..], &[file(&newer_path, newer), ledger_format()]].concat();
        let other = plant::commit(&store, &files);
        let their_ledger = fixture.store().read_ledger(&other).unwrap();

        // Without a ledger the other one is taken as it is.
        let plan = StorePlan::merge(None, at(0), other.clone(), &their_ledger);
        let taken = moves(fixture.apply(&plan));
        assert_eq!(taken.ledger, Some(other.clone()));
        assert_eq!(fixture.head(), Some(other.clone()));
        plant::git_with(&store, &["update-ref", "-d", LEDGER_REF], b"");

        let base = add(&mut fixture, vec![both.clone(), ours.clone()]).unwrap();
        let plan = StorePlan::merge(Some(base.clone()), at(0), other.clone(), &their_ledger);
        let merged = moves(fixture.apply(&plan)).ledger.unwrap();
        let parents = format!("{} {} {}", merged.as_str(), base.as_str(), other.as_str());
        let line = fixture.git(&["rev-list", "--parents", "-1", merged.as_str()]);
        assert_eq!(line.trim_end(), parents);
        let ledger = records(&mut fixture);
        let mut expected = vec![both.path(), ours.path(), theirs.path(), &newer_path];
        expected.sort_unstable();
        assert_eq!(paths(&ledger), expected);
        assert_eq!(ledger.get(&newer_path).unwrap().bytes(), newer.as_bytes());
        assert_eq!(check_history(&mut fixture, &merged), 3);
        assert!(
            fixture
                .git(&["log", "-1", "--format=%B", merged.as_str()])
                .starts_with("merge\n")
        );

        // Nothing new in it now, so no commit.
        let again = StorePlan::merge(Some(merged.clone()), at(0), other, &their_ledger);
        assert_eq!(moves(fixture.apply(&again)), Moves::default());
        assert_eq!(fixture.head(), Some(merged));
    }
}

// REQ-LEDGER-001: whatever is in the ledger stays, also what should not be there.
#[test]
fn a_plan_that_would_take_something_away_is_refused() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        let record = link(1, 1, 0);
        let path = record.path();
        let plant = |files: &[plant::File]| {
            let commit = plant::commit(&store, &[files, &[ledger_format()]].concat());
            plant::point(&store, LEDGER_REF, commit.as_str());
            commit
        };
        // A file where the record needs a directory: Git would replace it.
        for (end, _) in path.match_indices('/') {
            let parent = plant(&[file(&path[..end], "in the way")]);
            let plan = adding(Some(parent.clone()), vec![record.clone()]);
            let error = fixture.apply(&plan);
            assert_eq!(
                error,
                Err(StoreError::NotAnAddition {
                    parent: parent.clone()
                })
            );
            assert_eq!(
                fixture.refs(),
                format!("{LEDGER_REF} {}\n", parent.as_str())
            );
        }
        // Other content at the path of the record, of the same size and of another.
        let mut other = record.encode().to_vec();
        other[0] = b'!';
        for content in [other.as_slice(), b"short"] {
            let parent = plant(&[file(path, content)]);
            let plan = adding(Some(parent.clone()), vec![record.clone()]);
            let error = fixture.apply(&plan);
            let path = path.to_string();
            assert_eq!(error, Err(StoreError::Conflict { path }));
            assert_eq!(fixture.head(), Some(parent));
        }
        // The same when so many are planned that the ledger is listed.
        let parent = plant(&[file(path, &other)]);
        let many = (0..1100).map(|number| link(number, 1, 0)).collect();
        let error = fixture.apply(&adding(Some(parent), many));
        assert_eq!(
            error,
            Err(StoreError::Conflict {
                path: path.to_string()
            })
        );

        // A merge that is given less than the other ledger has.
        let theirs = plant(&[
            file(link(2, 1, 0).path(), link(2, 1, 0).encode()),
            file(link(3, 1, 0).path(), link(3, 1, 0).encode()),
        ]);
        let base = plant(&[file(path, record.encode())]);
        let mut less = Ledger::new();
        less.insert(link(2, 1, 0));
        let plan = StorePlan::merge(Some(base.clone()), at(0), theirs.clone(), &less);
        let error = fixture.apply(&plan);
        assert_eq!(error, Err(StoreError::NotAnAddition { parent: theirs }));
        assert_eq!(fixture.refs(), format!("{LEDGER_REF} {}\n", base.as_str()));
    }
}

// REQ-LEDGER-001: after any plans, each commit has everything of its parents.
#[test]
fn a_ledger_only_grows() {
    for (format, seed) in [("sha1", 1), ("sha1", 2), ("sha256", 3)] {
        let mut fixture = Fixture::new(format);
        let mut numbers = Numbers::new(seed);
        let mut expected: BTreeSet<String> = BTreeSet::new();
        // Heads that a merge can bring in again.
        let mut heads: Vec<CommitId> = Vec::new();
        for _ in 0..12 {
            let count = numbers.below(5);
            let new: Vec<Record> = (0..count).map(|_| any_record(&mut numbers)).collect();
            let head = fixture.head();
            let of = session(numbers.below(3));
            let text = redacted(&"x".repeat(numbers.below(9) as usize));
            let old = session_head(&mut fixture.host, &fixture.layout, &of);
            if numbers.below(3) == 0 && !heads.is_empty() {
                // A ledger that grew from an older head, on another machine.
                let start = heads[numbers.below(heads.len() as u64) as usize].clone();
                let mut ledger = fixture.store().read_ledger(&start).unwrap();
                new.iter().for_each(|record| {
                    assert!(ledger.insert(record.clone()) || ledger.get(record.path()).is_some())
                });
                let files: Vec<_> = ledger
                    .files()
                    .map(|(path, bytes)| file(path, bytes))
                    .collect();
                let store = fixture.layout.store();
                let other = plant::commit_at(&store, 1, "records\n", Some(&start), &files);
                let plan = StorePlan::merge(head, at(0), other, &ledger);
                moves(fixture.apply(&plan));
            } else {
                let word = [Word::Records, Word::Purge, Word::Scrub][numbers.below(3) as usize];
                let mut plan = StorePlan::records(head, at(0), word, new.clone());
                match (numbers.below(3), old) {
                    (0, Some(old)) => plan.delete_session(&of, old).unwrap(),
                    (_, old) => {
                        let one = snapshot(&of, numbers.below(3), &text);
                        plan.replace_session(&of, old, vec![one]).unwrap();
                    }
                }
                moves(fixture.apply(&plan));
            }
            expected.extend(new.iter().map(|record| record.path().to_string()));
            let head = fixture.head();
            if !expected.is_empty() {
                let ledger = records(&mut fixture);
                assert!(
                    paths(&ledger)
                        .into_iter()
                        .eq(expected.iter().map(String::as_str))
                );
            }
            heads.extend(head);
        }
        let last = heads.last().unwrap().clone();
        assert!(check_history(&mut fixture, &last) > 5);
        fixture.git(&["fsck", "--strict"]);
    }
}

// REQ-STORE-007: what killed processes left, of our own and of Git.
#[test]
fn leftovers_of_a_killed_writer_are_removed() {
    for lock in [Locked::Held, Locked::Unsupported] {
        let mut fixture = Fixture::new("sha1");
        let store = fixture.layout.store();
        let base = add(&mut fixture, vec![link(1, 1, 0)]).unwrap();
        let hour = 3_600_000_000_000u64;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = now.unwrap().as_nanos() as u64;
        let id: SessionId = session(1).id().clone();
        let old = format!("refs/register/tmp/{}-1-0/{}", now - 2 * hour, id.as_str());
        let new = format!("refs/register/tmp/{}-1-0/ledger", now - hour / 2);
        // Not made by this program, so it stays.
        let foreign = "refs/register/tmp/other".to_string();
        for name in [&old, &new, &foreign] {
            plant::point(&store, name, base.as_str());
        }
        // Only the holder of the lock knows that no other Git is at work.
        let in_use = [
            "objects/pack/tmp_pack_Ab12",
            "objects/pack/tmp_idx_Ab12",
            "objects/ab/tmp_obj_Ab12",
            "fast_import_crash_77",
        ];
        fs::create_dir_all(format!("{store}/objects/ab")).unwrap();
        for name in in_use {
            fs::write(format!("{store}/{name}"), "rest").unwrap();
        }
        let plan = adding(Some(base), vec![link(2, 1, 0)]);
        let is_alone = lock == Locked::Held;
        moves(match is_alone {
            true => fixture.apply(&plan),
            false => fixture.store().apply(&plan, lock),
        });
        let refs = fixture.refs();
        assert!(!refs.contains(&old) && refs.contains(&foreign));
        assert_eq!(refs.contains(&new), !is_alone);
        for name in in_use {
            let is_there = fs::exists(format!("{store}/{name}")).unwrap();
            assert_eq!(is_there, !is_alone, "{name}");
        }
    }
}

// REQ-NFR-006, REQ-REDACT-001: no text of a transcript or a title is in an error, in whatever way a plan fails.
#[test]
fn no_error_holds_content() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let of = session(1);
    let text = redacted("top-secret-text");
    // Git repeats a part of its input when it fails.
    let mut plan = adding(Some(make::commit(5)), vec![tombstone(2, None)]);
    plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
        .unwrap();
    plant::git_with(&store, &["pack-refs"], b"");
    fs::write(
        format!("{store}/{LEDGER_REF}"),
        format!("{}\n", make::commit(5).as_str()),
    )
    .or_else(|_| {
        fs::create_dir_all(format!("{store}/refs/register")).unwrap();
        fs::write(
            format!("{store}/{LEDGER_REF}"),
            format!("{}\n", make::commit(5).as_str()),
        )
    })
    .unwrap();
    let error = fixture.apply(&plan).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(
        !shown.contains("secret") && !shown.contains("a title"),
        "{shown}"
    );
    assert!(!shown.contains("fatal"), "{shown}");
    assert_eq!(leftovers(&fixture), [""; 0]);
}

// REQ-STORE-003: in a bare repository and from a linked worktree it is the same store.
#[test]
fn every_worktree_writes_to_one_store() {
    let mut fixture = Fixture::new("sha1");
    add(&mut fixture, vec![link(1, 1, 0)]);
    let linked = fixture.dir.at("linked");
    // The new worktree changes the repository, so this one is made in a copy.
    let copy = fixture.dir.at("copy");
    crate::support::git("/", &["clone", "-q", &fixture.code, &copy]);
    crate::support::git(&copy, &["worktree", "add", "-q", &linked, "HEAD"]);
    let mut heads = Vec::new();
    for place in [&copy, &linked] {
        let mut host = host(place);
        host.ensure_store().unwrap();
        let layout = host.discover().unwrap();
        let mut store = Store::new(&mut host, &layout, Limits::default());
        let head = store.ledger_head().unwrap();
        let plan = adding(head, vec![link(heads.len() as u64, 1, 0)]);
        let lock = crate::hold(&mut host, &layout);
        let mut store = Store::new(&mut host, &layout, Limits::default());
        moves(store.apply(&plan, lock));
        heads.push(store.ledger_head().unwrap());
        let head = heads.last().unwrap().clone().unwrap();
        assert_eq!(store.read_ledger(&head).unwrap().len(), heads.len());
    }
}

// REQ-STORE-007, REQ-NFR-008: a plan that cannot go through costs no objects, and content of the wrong size is not
// read.
#[test]
fn a_plan_that_cannot_be_applied_makes_and_reads_nothing_more() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let record = link(1, 1, 0);
    let content = vec![b'x'; 100_000];
    let files = [file(record.path(), &content), ledger_format()];
    let commit = plant::commit(&store, &files);
    plant::point(&store, LEDGER_REF, commit.as_str());
    let mut watched = Watched::new(host(&fixture.code));
    let mut apply = |plan: &StorePlan<'_>| watched.apply(&fixture.layout, plan, Locked::Held);
    let path = record.path().to_string();
    let conflict = apply(&adding(Some(commit), vec![record]));
    assert_eq!(conflict, Err(StoreError::Conflict { path }));
    assert_eq!(
        apply(&adding(None, vec![link(2, 1, 0)])),
        Ok(Applied::Moved)
    );
    assert_eq!(watched.asked("--batch"), [""; 0]);
    let is_import = |arg: &String| arg == "fast-import";
    assert!(
        !watched
            .git
            .iter()
            .any(|(args, _)| args.iter().any(is_import))
    );
    assert!(fixture.head().is_some());
}

fn printed(stdout: String) -> Output {
    Output {
        status: 0,
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    }
}

// REQ-LEDGER-001: the new ledger is compared with the old one before any ref moves, and has to be exactly the plan.
#[test]
fn a_new_ledger_that_is_not_the_old_one_and_the_plan_is_refused() {
    let mut fixture = Fixture::new("sha1");
    let base = add(&mut fixture, vec![link(1, 1, 0)]).unwrap();
    let refs = fixture.refs();
    let plan = adding(Some(base.clone()), vec![link(2, 1, 0)]);
    let (new, other) = (link(2, 1, 0), link(3, 1, 0));
    let line = |old: &str, mode: &str, kind: &str, path: &str| {
        let (zeros, id) = ("0".repeat(40), "1".repeat(40));
        format!(":{old} {mode} {zeros} {id} {kind}\0{path}\0")
    };
    let good = line("000000", "100644", "A", new.path());
    for bad in [
        String::new(),
        line("000000", "100644", "A", other.path()),
        good.clone() + &line("000000", "100644", "A", other.path()),
        good.clone() + &line("000000", "100644", "A", "format"),
        good.clone() + &line("100644", "000000", "D", other.path()),
        line("100644", "100644", "M", new.path()),
        line("000000", "100644", "M", new.path()),
        line("000000", "120000", "A", new.path()),
        "x".to_string(),
    ] {
        let mut watched = Watched::new(host(&fixture.code));
        watched.answer = Some(("diff-tree", printed(bad.clone())));
        let error = watched.apply(&fixture.layout, &plan, Locked::Held);
        let parent = base.clone();
        assert_eq!(error, Err(StoreError::NotAnAddition { parent }), "{bad:?}");
        assert!(watched.answer.is_none());
        assert_eq!(fixture.refs(), refs);
    }
}

// REQ-STORE-007: Git says nothing and calls it a success when a transaction breaks off before its end.
#[test]
fn a_transaction_that_was_not_committed_is_not_taken_for_done() {
    let mut fixture = Fixture::new("sha1");
    let base = add(&mut fixture, vec![link(1, 1, 0)]);
    let refs = fixture.refs();
    let plan = adding(base, vec![link(2, 1, 0)]);
    let apply = |lock| {
        let mut watched = Watched::new(host(&fixture.code));
        watched.answer = Some(("update-ref", printed("start: ok\n".to_string())));
        let applied = watched.apply(&fixture.layout, &plan, lock);
        assert!(watched.answer.is_none());
        (applied, fixture.refs())
    };
    let (operation, status) = ("update-ref", -1);
    let error = StoreError::Host(HostError::GitFailed { operation, status });
    for lock in [Locked::Unsupported, Locked::Held] {
        assert_eq!(apply(lock), (Err(error.clone()), refs.clone()));
    }
    assert_eq!(leftovers(&fixture), [""; 0]);
}

// REQ-STORE-007: Git killed at the end of a transaction. The refs were moved, so the next writer has nothing to move, and
// still takes away the locks and its own temporary refs.
#[test]
fn locks_that_a_killed_git_left_after_its_work_are_removed() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let (of, text) = (session(1), redacted("text"));
    let mut plan = adding(None, vec![link(1, 1, 0)]);
    plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
        .unwrap();
    moves(fixture.apply(&plan));
    let refs = fixture.refs();
    let directory = format!("{store}/refs/register/tmp/5-6-7");
    fs::create_dir_all(&directory).unwrap();
    let id = of.id().as_str();
    let locks = [
        format!("{store}/packed-refs.lock"),
        format!("{directory}/ledger.lock"),
        format!("{directory}/{id}.lock"),
    ];
    // No ref can have a name that ends like this, so this one is a lock too.
    let other = format!("{directory}/other.lock");
    for lock in locks.iter().chain([&other]) {
        fs::write(lock, "").unwrap();
    }
    let again = fixture.apply(&plan);
    assert_eq!(moves(again), Moves::default());
    assert_eq!(fixture.refs(), refs);
    assert_eq!(leftovers(&fixture), [""; 0]);
}

// REQ-STORE-007, D72. A failure with no "commit: ok" in the first answer
// can only be followed by cleanup. No ledger update is sent.
// model: Store.AnEntryHasItsSnapshot
// model: Draft.EvidenceSurvives
#[test]
fn a_failed_session_transaction_is_followed_only_by_cleanup() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let (of, text) = (session(1), redacted("one"));
        let new = snapshot(&of, 1, &text);
        let mut plan = adding(None, vec![entry(&new.manifest)]);
        plan.replace_session(&of, None, vec![new]).unwrap();
        let mut watched = Watched::new(host(&fixture.code));
        watched.answer = Some(("update-ref", printed("start: ok\n".to_string())));
        let error = watched
            .apply(&fixture.layout, &plan, Locked::Held)
            .unwrap_err();
        assert!(matches!(
            error,
            StoreError::Host(HostError::GitFailed {
                operation: "update-ref",
                status: -1
            })
        ));
        let sent = watched
            .git
            .iter()
            .filter(|(args, _)| args.iter().any(|a| a == "update-ref"));
        let texts: Vec<_> = sent
            .map(|(_, bytes)| std::str::from_utf8(bytes).unwrap())
            .collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].contains("verify refs/register/ledger\n"));
        assert!(texts[0].contains("create refs/register/sessions/"));
        assert!(!texts[0].contains("create refs/register/ledger"));
        assert!(texts[1].contains("delete refs/register/tmp/"));
        assert!(!texts[1].contains("refs/register/ledger"));
        assert_eq!(fixture.head(), None);
        assert_eq!(fixture.refs(), "");
        assert_eq!(fixture.store().has_draft_marker(of.id()), Ok(true));
    }
}

// REQ-STORE-007, REQ-PRIV-002: if marking fails, even the writer's own draft must stay.
// model: Draft.EvidenceSurvives
#[test]
fn a_writer_cannot_discard_an_unmarked_session_draft() {
    let mut fixture = Fixture::new("sha1");
    let (of, text) = (session(1), redacted("one"));
    let new = snapshot(&of, 1, &text);
    let mut plan = adding(None, vec![entry(&new.manifest)]);
    plan.replace_session(&of, None, vec![new]).unwrap();
    let mut watched = Watched::new(host(&fixture.code));
    watched.answer = Some(("update-ref", printed("start: ok\n".to_string())));
    let marker = format!(
        "{}/state/drafts/{}",
        fixture.layout.register(),
        of.id().as_str()
    );
    watched.denied = Some(marker.clone());
    let applied = watched.apply(&fixture.layout, &plan, Locked::Held);
    assert_eq!(
        applied,
        Err(StoreError::Host(crate::watched::denied(&marker)))
    );
    let found = fixture.store().overview().unwrap();
    assert!(found.sessions.is_empty() && found.ledger.is_none());
    assert_eq!(found.drafts_of(of.id()).count(), 1);
    assert_eq!(fixture.store().has_draft_marker(of.id()), Ok(false));
    moves(fixture.apply(&plan));
    assert!(fixture.store().overview().unwrap().drafts.is_empty());
    assert_eq!(fixture.store().has_draft_marker(of.id()), Ok(true));
}

// REQ-STORE-007. The second transaction must see exactly what the first one
// installed. A writer without locks lost the session in between, even though
// the ledger is still at the expected value.
// model: Store.AnEntryHasItsSnapshot
#[test]
fn a_session_lost_between_the_two_transactions_stops_the_ledger() {
    for format in FORMATS {
        let (of, text) = (session(1), redacted("one"));
        let new = snapshot(&of, 1, &text);
        let mut plan = adding(None, vec![entry(&new.manifest)]);
        plan.replace_session(&of, None, vec![new]).unwrap();
        let measure = Fixture::new(format);
        let mut watched = Watched::new(host(&measure.code));
        moves(watched.apply(&measure.layout, &plan, Locked::Unsupported));
        let updates: Vec<_> = watched
            .log
            .iter()
            .enumerate()
            .filter(|(_, line)| line.contains("update-ref"))
            .map(|(i, _)| i + 1)
            .collect();
        let [_, second] = updates[..] else {
            panic!("{:?}", watched.log)
        };
        let mut fixture = Fixture::new(format);
        let mut watched = Watched::new(host(&fixture.code));
        let path = fixture.layout.store();
        let name = register_kernel::names::session_ref(of.id().as_str()).unwrap();
        watched.before_call = Some((
            second,
            Box::new(move || {
                let first = plant::git_with(&path, &["rev-parse", &name], b"");
                assert!(!first.trim().is_empty());
                plant::git_with(&path, &["update-ref", "-d", &name], b"");
            }),
        ));
        let applied = watched.apply(&fixture.layout, &plan, Locked::Unsupported);
        assert!(watched.before_call.is_none());
        assert_eq!(applied, Ok(Applied::Moved));
        assert_eq!(fixture.head(), None);
        assert_eq!(fixture.refs(), "");
        assert_eq!(fixture.store().has_draft_marker(of.id()), Ok(true));
    }
}
