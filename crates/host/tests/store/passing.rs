//! What must not go wrong between two writers when the lock does not keep them apart, on the machine in memory, where
//! another writer comes between any two calls (REQ-STORE-007, DECISIONS D35).

use register_host::fake::{Call, FakeHost};
use register_host::{
    Applied, EntryKind, Host, HostError, Layout, Limits, Locked, Metadata, Output, Repo, Store,
    StoreError,
};

use crate::Fixture;
use crate::make::{adding, link};

const HOUR: u64 = 3_600_000_000_000;
const NOW: u64 = 1_766_430_000_000_000_000;

/// The names that every later writer takes again.
const FIXED: [&str; 5] = [
    "refs/register/ledger.lock",
    "refs/register/sessions/ab/codex_1.lock",
    "refs/register/tmp/5-6-7/ledger.lock",
    "packed-refs.lock",
    "packed-refs.new",
];

/// A machine with this file in the store, made that long ago, and an answer for the one question that tidying up asks
/// Git: there are no temporary refs.
fn with_file(layout: &Layout, path: &str, age: u64) -> FakeHost {
    let mut fake = FakeHost::new();
    fake.now = NOW;
    fake.write_file_atomic(path, b"of a killed writer").unwrap();
    let made = Metadata {
        mode: 0o600,
        modified: NOW - age,
        size: 0,
        kind: EntryKind::File,
    };
    fake.metadata.insert(path.to_string(), made);
    fake.write_file_atomic(&layout.lock(), b"").unwrap();
    let format = "--format=%(refname) %(objectname)";
    let args = ["for-each-ref", format, "refs/register/tmp"];
    let nothing = Output {
        status: 0,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    fake.expect(Call::git(Repo::Store, &args, b""), Ok(nothing));
    fake.calls = 0;
    fake
}

// REQ-STORE-007, DECISIONS D35: the lock of a killed writer is found, somebody else removes it and starts a transaction,
// for which Git makes a new one at the same name. Whenever that happens, the new one stays.
#[test]
fn without_locks_the_new_lock_of_another_writer_is_never_removed() {
    let fixture = Fixture::new("sha1");
    let layout = &fixture.layout;
    for name in FIXED {
        let path = format!("{}/{name}", layout.store());
        let mut at = 0;
        loop {
            at += 1;
            let mut fake = with_file(layout, &path, 1000 * HOUR);
            fake.meanwhile = Some((at, path.clone(), b"of a writer at work".to_vec()));
            let mut store = Store::new(&mut fake, layout, Limits::default());
            let tidied = store.tidy(Locked::Unsupported).unwrap();
            assert_eq!(tidied.problem, None);
            assert_eq!((fake.unexpected(), fake.missing()), (&[][..], 0));
            if fake.meanwhile.is_some() {
                break;
            }
            let there = fake.file(&path);
            assert_eq!(there, Some(&b"of a writer at work"[..]), "{name} at {at}");
        }
        assert!(at > 5, "the other writer came before each of {at} calls");
    }
}

/// What a command does that writes: it asks for the lock first.
fn write(host: &mut FakeHost, layout: &Layout) -> Result<Applied, StoreError> {
    let lock = host.try_lock(&layout.lock())?;
    let plan = adding(None, vec![link(1, 1, 0)]);
    Store::new(host, layout, Limits::default()).apply(&plan, lock)
}

// REQ-STORE-007, DECISIONS D35: a writer that cannot get the lock for a passing reason writes nothing. So the next one,
// which has the lock, is right to take what it finds for that of a killed writer.
#[test]
fn a_writer_whose_lock_fails_writes_nothing_that_the_next_one_could_remove() {
    let fixture = Fixture::new("sha1");
    let layout = &fixture.layout;
    let left = format!("{}/objects/pack/tmp_pack_x", layout.store());
    let mut one = with_file(layout, &left, 0);
    one.lock_errors.push_back(std::io::ErrorKind::OutOfMemory);
    let error = write(&mut one, layout).unwrap_err();
    let StoreError::Host(HostError::Io { operation, .. }) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(*operation, "lock");
    assert_eq!((one.calls, one.unexpected()), (1, &[][..]), "nothing else");

    // The next writer on the same machine.
    let mut two = one;
    let lock = two.try_lock(&layout.lock()).unwrap();
    assert_eq!(lock, Locked::Held);
    let mut store = Store::new(&mut two, layout, Limits::default());
    let tidied = store.tidy(lock).unwrap();
    assert_eq!(tidied.problem, None);
    assert_eq!(two.file(&left), None, "that of the writer before");
}
