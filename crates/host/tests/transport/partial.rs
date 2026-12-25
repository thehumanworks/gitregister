//! The lock of the store during a push. In a clone that leaves files out an old Git can fetch during a push, and what it
//! fetches goes to the store (DECISIONS D51).

use std::fs::{File, TryLockError};
use std::io::ErrorKind;

use register_core::ids::CommitId;
use register_core::sync::transport::Change;
use register_host::transport::{End, TransportError};
use register_host::{Host, Locked, StoreError};

use crate::support::git;
use crate::{Clone, Field, PROJECT, assert_same, each_git, feed, script, session, wait_until};

/// A place where a program stops and waits for the test, for two minutes at most.
struct Gate(String);

impl Gate {
    fn new(field: &Field, name: &str) -> Gate {
        Gate(field.at(name))
    }

    /// The lines of a shell that stop there.
    fn stop(&self) -> String {
        let at = &self.0;
        format!(
            "echo > '{at}.waits'; i=0
            while [ ! -e '{at}.go' ] && [ $i -lt 6000 ]; do sleep 0.02; i=$((i + 1)); done"
        )
    }

    fn is_waiting(&self) -> bool {
        std::fs::exists(format!("{}.waits", self.0)).unwrap()
    }

    fn open(&self) {
        std::fs::write(format!("{}.go", self.0), "").unwrap();
    }
}

/// Whether somebody else can have the lock of this clone now. The question leaves nothing behind. A host gives a lock back
/// by closing its file, and a program that another test starts at that moment has the file too until it runs, so the next
/// question could find the lock of this one. Here it is released, which counts for every copy of the open file.
fn is_free(lock: &str) -> bool {
    let file = match File::open(lock) {
        Err(error) if error.kind() == ErrorKind::NotFound => return true,
        file => file.unwrap(),
    };
    match file.try_lock() {
        Ok(()) => file.unlock().map(|()| true).unwrap(),
        Err(TryLockError::WouldBlock) => false,
        Err(error) => panic!("{error}"),
    }
}

/// Waits until the lock can be had. A host that gave it back can still have left a copy, as above.
fn wait_for(lock: &str) {
    wait_until("the lock", || is_free(lock));
}

/// The old value of a session on the remote, and a clone whose store has that commit and nothing of its files, with a new
/// commit that continues it. An old Git fetches when that one is pushed.
fn with_a_reason_to_fetch(field: &Field, options: &[&str]) -> (Clone, CommitId, CommitId) {
    let mut a = field.clone("a");
    let old = a.commit(&[("old", "1\n")], &[]);
    let change = Change::write(session('7'), old.clone(), None);
    assert_eq!(a.push_one(change), End::Taken);
    let b = field.clone_with("b", options);
    let raw = git(a.layout.store(), &["cat-file", "commit", old.as_str()]);
    let write = ["hash-object", "-w", "-t", "commit", "--stdin"];
    feed(&b.layout.store(), &write, &raw);
    let new = b.commit(&[("new", "1\n")], &[&old]);
    (b, old, new)
}

const BLOBLESS: [&str; 1] = ["--filter=blob:none"];

// REQ-STORE-004, REQ-NFR-009, REQ-PRIV-001: an old Git fetches what a partial clone lacks although it is asked not to. What
// it fetches goes to the store: here the old value of a session, which only the remote has.
#[test]
fn a_push_from_a_clone_that_lacks_something_changes_nothing_in_it() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let first = a.commit(&[("one", PROJECT)], &[]);
        a.publish(&first, None);
        let theirs = a.commit(&[("theirs", "1\n")], &[]);
        for (name, options) in [
            ("shallow", &["--depth=1"][..]),
            ("blobless", &["--filter=blob:none"]),
            ("treeless", &["--filter=tree:0"]),
        ] {
            let mut b = field.clone_with(name, options);
            let before = b.footprint();
            let old = field.value(session('7').as_str());
            let old = CommitId::new(&old);
            let change = Change::write(session('7'), theirs.clone(), old);
            assert_eq!(a.push_one(change), End::Taken);
            let mine = b.commit(&[("mine", name)], &[]);
            let change = Change::write(session('7'), mine.clone(), Some(theirs.clone()));
            let not_here = TransportError::NotInStore {
                name: session('7'),
                expected: theirs.clone(),
            };
            assert_eq!(b.push(std::slice::from_ref(&change)), Err(not_here));
            assert_eq!(field.value(session('7').as_str()), theirs.as_str());
            // The commit without its files. It should not be, and an old Git fetches the rest when the new commit continues it.
            let raw = git(&field.remote, &["cat-file", "commit", theirs.as_str()]);
            let command = ["hash-object", "-w", "-t", "commit", "--stdin"];
            let made = feed(&b.layout.store(), &command, &raw);
            assert_eq!(made, theirs.as_str());
            let mine = b.commit(&[("mine", name)], &[&theirs]);
            let change = Change::write(session('7'), mine.clone(), Some(theirs.clone()));
            assert_eq!(b.push_one(change), End::Taken);
            let gone = Change::delete(session('7'), mine.clone()).unwrap();
            assert_eq!(b.push_one(gone), End::Taken);
            let expected = b.fetch_ledger(None);
            let next = b.commit(&[("next", name)], &[&expected]);
            b.publish(&next, Some(&expected));
            assert_same(&before, &b.footprint());
        }
    });
}

// REQ-STORE-007, DECISIONS D51: from before Git starts until it has ended, whether the remote takes it or not.
#[test]
fn a_push_from_a_partial_clone_has_the_lock() {
    each_git(|program| {
        for (hook_ends_with, expected) in [(0, End::Taken), (1, End::Refused)] {
            let field = Field::new(program, "sha1");
            let (mut b, old, new) = with_a_reason_to_fetch(&field, &BLOBLESS);
            let (fetching, receiving) = (Gate::new(&field, "fetch"), Gate::new(&field, "push"));
            let program_there = field.at("upload");
            let serve = format!("{}\nexec git-upload-pack \"$@\"", fetching.stop());
            script(&program_there, &serve);
            git(
                &b.code,
                &["config", "remote.origin.uploadpack", &program_there],
            );
            let body = format!("{}\nexit {hook_ends_with}", receiving.stop());
            field.remote_hook("pre-receive", &body);
            let before = b.footprint();
            let lock = b.layout.lock();
            let change = Change::write(session('7'), new, Some(old));
            let end = std::thread::scope(|scope| {
                let pushing = scope.spawn(|| b.push_one(change));
                if !program.is_empty() {
                    wait_until("the fetch", || fetching.is_waiting());
                    let while_fetching = is_free(&lock);
                    fetching.open();
                    assert!(!while_fetching, "an old Git fetches without the lock");
                }
                wait_until("the push", || receiving.is_waiting());
                assert_eq!(fetching.is_waiting(), !program.is_empty());
                let while_pushing = is_free(&lock);
                // The look after a push that was refused goes through the first one.
                fetching.open();
                receiving.open();
                assert!(!while_pushing, "the push has no lock");
                pushing.join().unwrap()
            });
            assert_eq!(end, expected);
            wait_for(&lock);
            assert_same(&before, &b.footprint());
        }
    });
}

// REQ-CAPTURE-008, DECISIONS D51: a slow push would keep every drain waiting.
#[test]
fn a_push_from_another_clone_has_no_lock() {
    each_git(|program| {
        for options in [&[][..], &["--depth=1"]] {
            let field = Field::new(program, "sha1");
            let mut b = field.clone_with("b", options);
            let receiving = Gate::new(&field, "push");
            field.remote_hook("pre-receive", &receiving.stop());
            let lock = b.layout.lock();
            let mut other = field.open(&b.code).host;
            let one = b.commit(&[("one", "1\n")], &[]);
            let two = b.commit(&[("two", "2\n")], &[]);
            let before = b.footprint();
            std::thread::scope(|scope| {
                let change = Change::write(session('7'), one.clone(), None);
                let pushing = scope.spawn(|| b.push_one(change));
                wait_until("the push", || receiving.is_waiting());
                let while_pushing = is_free(&lock);
                receiving.open();
                assert!(while_pushing, "the push has the lock");
                assert_eq!(pushing.join().unwrap(), End::Taken);
            });
            // It does not ask for it either.
            wait_until("the lock", || other.try_lock(&lock) == Ok(Locked::Held));
            let change = Change::write(session('7'), two, Some(one));
            assert_eq!(b.push_one(change), End::Taken);
            assert_same(&before, &b.footprint());
        }
    });
}

// REQ-STORE-007, DECISIONS D51: a caller who has the lock says so, and nobody waits for himself.
#[test]
fn a_push_never_waits_for_the_lock() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (mut b, old, new) = with_a_reason_to_fetch(&field, &BLOBLESS);
        let lock = b.layout.lock();
        let mut other = field.open(&b.code).host;
        let change = [Change::write(session('7'), new.clone(), Some(old.clone()))];
        let busy = || Err(TransportError::Store(StoreError::Busy));

        // Somebody else has it, whether the caller asked for it or not.
        wait_until("the lock", || other.try_lock(&lock) == Ok(Locked::Held));
        assert_eq!(b.push_with(&change, None), busy());
        assert_eq!(b.push_with(&change, Some(Locked::Busy)), busy());
        other.unlock(&lock).unwrap();
        // The caller has it and does not say so.
        wait_until("the lock", || b.host.try_lock(&lock) == Ok(Locked::Held));
        assert_eq!(b.push_with(&change, None), busy());
        assert_eq!(field.value(session('7').as_str()), old.as_str());
        // The caller says so, and still has it afterwards.
        let pushed = b.push_with(&change, Some(Locked::Held)).unwrap();
        assert_eq!(pushed.ends[0].1, End::Taken);
        assert!(!is_free(&lock));
        b.host.unlock(&lock).unwrap();
        wait_for(&lock);
        // What is refused before Git starts leaves no lock.
        let lost = [Change::write(session('8'), new, Some(old.clone()))];
        std::fs::remove_dir_all(b.layout.store()).unwrap();
        b.host.ensure_store().unwrap();
        let failed = b.push_with(&lost, None);
        assert!(matches!(failed, Err(TransportError::NotInStore { .. })));
        wait_for(&lock);
    });
}

// REQ-STORE-007, DECISIONS D31 and D51: when this process is killed during such a push, Git can still be fetching. It has
// the lock itself until its last program has ended.
#[test]
fn a_git_that_pushes_keeps_the_lock_until_its_last_program_ends() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (b, old, new) = with_a_reason_to_fetch(&field, &BLOBLESS);
        let left = Gate::new(&field, "left");
        let body = format!(
            "for arg; do [ \"$arg\" = push ] && found=yes; done
            [ -z \"$found\" ] && exec '{}' \"$@\"
            exec 3<&0
            ( {} ) <&3 > /dev/null 2>&1 &
            exit 1",
            field.real_git(),
            left.stop()
        );
        script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());
        let mut there = field.open_with(&b.code, &[("PATH", &path)]);
        let change = Change::write(session('7'), new, Some(old));
        assert_eq!(there.push_one(change), End::Refused);
        wait_until("the program", || left.is_waiting());
        let lock = there.layout.lock();
        drop(there);
        for _ in 0..3 {
            let is_free = is_free(&lock);
            if is_free {
                left.open();
            }
            assert!(!is_free);
        }
        left.open();
        wait_for(&lock);
        assert_eq!(std::fs::read(&lock).unwrap(), b"");
    });
}
