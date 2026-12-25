//! Git's pack writer goes on for a moment after `git fetch` was killed, and it does not have the lock. Whoever has the lock
//! then takes the unfinished pack away under it. The store stays whole (DECISIONS D51, the rejected finding).

use std::io::Write;
use std::process::{Command, Stdio};

use register_core::sync::transport::RemoteRef;
use register_host::{Host, Leftover, Limits, Locked, Repo, Store};

use crate::support::git;
use crate::{Clone, Field, each_git, wait_until};

/// Everything that a reader of the store gets by its refs.
fn read(a: &mut Clone) -> (String, Vec<u8>) {
    let refs = git(a.layout.store(), &["for-each-ref"]);
    let head = Store::new(&mut a.host, &a.layout, Limits::default()).ledger_head();
    let head = head.unwrap().unwrap();
    let list = ["rev-list", "--objects", "--no-object-names", head.as_str()];
    let ids = a.host.git(Repo::Store, &list, b"").unwrap();
    assert_eq!(ids.status, 0);
    let contents = a
        .host
        .git(Repo::Store, &["cat-file", "--batch"], &ids.stdout);
    let contents = contents.unwrap();
    assert_eq!(contents.status, 0);
    (refs, contents.stdout)
}

// REQ-STORE-007
#[test]
fn a_cleanup_under_a_pack_writer_loses_nothing() {
    each_git(|program| {
        for halves in [false, true] {
            let field = Field::new(program, "sha1");
            let mut a = field.clone("a");
            let one = a.commit(&[("one", "1\n")], &[]);
            let ledger = RemoteRef::ledger();
            git(
                a.layout.store(),
                &["update-ref", ledger.as_str(), one.as_str()],
            );
            let before = read(&mut a);

            // A pack of a ledger that this store does not have.
            let b = field.clone("b");
            let large = |digit: &str| digit.repeat(300_000);
            let next = b.commit(&[("two", &large("2")), ("three", &large("3"))], &[]);
            let list = ["rev-list", "--objects", "--no-object-names", next.as_str()];
            let ids = git(b.layout.store(), &list);
            let mut there = field.host(&b.code, &[]);
            let make = ["pack-objects", "--stdout", "-q", "--compression=0"];
            let pack = there.git(Repo::Store, &make, ids.as_bytes()).unwrap();
            assert_eq!(pack.status, 0);
            let pack = pack.stdout;

            // Its input ends with this test, and with that the program.
            let mut command = Command::new(field.real_git());
            command
                .args(["index-pack", "--stdin"])
                .current_dir(a.layout.store())
                .env_clear()
                .envs([crate::support::ceiling()])
                .env("PATH", field.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("HOME", "/dev/null")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut writer = command.spawn().unwrap();
            let mut input = writer.stdin.take().unwrap();
            // The second half is there or not when the pack goes away, but for its last bytes.
            let first = if halves {
                pack.len() / 2
            } else {
                pack.len() - 20
            };
            input.write_all(&pack[..first]).unwrap();
            let packs = format!("{}/objects/pack", a.layout.store());
            let unfinished = || {
                let names = std::fs::read_dir(&packs).unwrap();
                let mut names = names.map(|entry| entry.unwrap().file_name());
                names.any(|name| name.to_str().unwrap().starts_with("tmp_pack_"))
            };
            wait_until("an unfinished pack", unfinished);
            let lock = a.layout.lock();
            wait_until("the lock", || a.host.try_lock(&lock) == Ok(Locked::Held));
            let tidied = Store::new(&mut a.host, &a.layout, Limits::default()).tidy(Locked::Held);
            let tidied = tidied.unwrap();
            assert_eq!(tidied.problem, None);
            assert_eq!(tidied.removed.of(Leftover::UnfinishedPack), 1);
            assert!(!unfinished());
            assert_eq!(read(&mut a), before);

            // It can have given up already.
            let is_fed = input.write_all(&pack[first..]).is_ok();
            drop(input);
            let ended = writer.wait_with_output().unwrap();
            eprintln!(
                "the pack writer of {} read on: {is_fed}, and ended with {}: {}",
                field.real_git(),
                ended.status,
                String::from_utf8_lossy(&ended.stderr).trim_end()
            );
            git(a.layout.store(), &["fsck", "--full", "--strict"]);
            assert_eq!(read(&mut a), before);
            // What it left, if it left something, goes with the next cleanup.
            Store::new(&mut a.host, &a.layout, Limits::default())
                .tidy(Locked::Held)
                .unwrap();
            let left = Store::new(&mut a.host, &a.layout, Limits::default());
            let left = { left }.leftovers(Locked::Held).unwrap();
            assert!(left.is_empty(), "{left:?}");
            git(a.layout.store(), &["fsck", "--full", "--strict"]);
            assert_eq!(read(&mut a), before);
            a.host.unlock(&lock).unwrap();
        }
    });
}
