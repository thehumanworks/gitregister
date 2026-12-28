//! A fetch that fails because the store cannot be written is a fault of this clone and not of the remote. Git's words are
//! not read for that: a file is made and removed.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use register_core::sync::transport::{Offer, RemoteRef, What};
use register_host::Host;
use register_host::fake::FakeHost;
use register_host::transport::{Fetched, TransportError};

use crate::answers::{answer, commit, expect, layout, machine};
use crate::support::git;
use crate::{Clone, Field, each_git};

/// Every file and directory of the store.
fn names(clone: &Clone) -> Vec<String> {
    let mut found = Vec::new();
    let mut open = vec![clone.layout.store()];
    while let Some(directory) = open.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path().to_str().unwrap().to_string();
            if entry.file_type().unwrap().is_dir() {
                open.push(path.clone());
            }
            found.push(path);
        }
    }
    found.sort();
    found
}

fn unwritten(directory: &str) -> TransportError {
    TransportError::StoreNotWritten {
        directory: directory.to_string(),
    }
}

// REQ-SYNC-005, REQ-SYNC-006
#[test]
fn a_store_that_cannot_be_written_is_named() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        a.publish(&one, None);
        let mut b = field.clone("b");
        let ledger = RemoteRef::ledger();
        let objects = format!("{}/objects", b.layout.store());
        let packs = format!("{objects}/pack");
        let allow = |path: &str, mode| fs::set_permissions(path, Permissions::from_mode(mode));
        let before = names(&b);
        for closed in [&[objects.as_str(), packs.as_str()][..], &[&packs]] {
            closed.iter().for_each(|path| allow(path, 0o500).unwrap());
            // Without many objects Git writes no pack, unless it is told to.
            git(&b.code, &["config", "fetch.unpackLimit", "1"]);
            let failed = b.fetch(&ledger, &one, None);
            closed.iter().for_each(|path| allow(path, 0o700).unwrap());
            assert_eq!(failed, Err(unwritten(closed[0])));
        }
        assert_eq!(names(&b), before);

        // A remote that cannot send all of it is no fault of the store, and the look at the store leaves nothing there.
        let blob = format!("{}:records/one", one.as_str());
        let blob = git(&field.remote, &["rev-parse", &blob]);
        let (start, rest) = blob.trim_end().split_at(2);
        let lost = format!("{}/objects/{start}/{rest}", field.remote);
        fs::rename(&lost, field.at("lost")).unwrap();
        let mut fails_there = || {
            let failed = b.fetch(&ledger, &one, None).unwrap_err();
            assert!(matches!(failed, TransportError::NotFetched { .. }));
            names(&b)
        };
        assert_eq!(fails_there(), before);
        // The file has one name from its start, which is one of those that `git prune` takes away. So nothing else is left
        // of a look that was ended, and the next one ends it as well.
        let taken = [&objects, &packs].map(|path| format!("{path}/.gitregister.tmp"));
        taken.iter().for_each(|path| fs::create_dir(path).unwrap());
        let left = [&objects, &packs].map(|path| format!("{path}/tmp_gitregister"));
        left.iter().for_each(|path| fs::write(path, "").unwrap());
        let now = fails_there();
        taken.iter().for_each(|path| fs::remove_dir(path).unwrap());
        assert!(!left.iter().any(|path| now.contains(path)), "{now:?}");
        left.iter().for_each(|path| fs::write(path, "").unwrap());
        git(b.layout.store(), &["prune", "--expire=now"]);
        assert!(!left.iter().any(|path| fs::exists(path).unwrap()));
        fs::rename(field.at("lost"), &lost).unwrap();
        assert_eq!(b.fetch(&ledger, &one, None), Ok(Fetched::Whole));
    });
}

// REQ-SYNC-006, REQ-INST-005: the store can also be broken, and then the look makes no directory of it. One for packs is made
// by Git when it needs it.
#[test]
fn a_store_without_a_directory_for_objects_is_named() {
    let one = commit('a');
    let fetched = |host: &mut FakeHost| {
        let what = What::Fetch(RemoteRef::ledger(), Offer::Nothing);
        crate::answers::expect_kind(host, &one, false);
        expect(host, what, answer(128, ""));
    };
    let objects = format!("{}/objects", layout().store());
    let mut host = machine();
    fetched(&mut host);
    host.create_dir(&layout().store()).unwrap();
    let failed = crate::answers::fetch(&mut host, &one).unwrap_err();
    assert_eq!(failed, unwritten(&objects));
    assert!(host.metadata(&objects).unwrap_err().is_not_found());
    let debugged = format!("StoreNotWritten {{ directory: {objects:?} }}");
    assert_eq!(format!("{failed:?}"), debugged);
    let said = failed.to_string();
    assert!(said.contains("store") && said.contains("cannot be written"));
    assert!(said.contains(&format!("{objects:?}")), "{said}");
    assert!(said.contains("run the command again"), "{said}");

    let mut host = machine();
    fetched(&mut host);
    host.create_dir(&objects).unwrap();
    crate::answers::expect_look(&mut host, None);
    let missing = crate::answers::fetch(&mut host, &one);
    assert_eq!(missing, Ok(Fetched::Missing));
    let packs = format!("{objects}/pack");
    assert!(host.metadata(&packs).unwrap_err().is_not_found());
    assert_eq!(host.list_dir(&objects).unwrap().entries, []);
}
